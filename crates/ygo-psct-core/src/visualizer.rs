use crate::db::CardIndex;
use crate::lexer::{
    has_self_ref, is_active_tribute_verb_at, slice_tokens_in_span, tokenize_psct,
    verb_targets_self, ActionVerbToken, ClauseTokenView, HeadCategory, SpannedToken, SubTypeToken,
    Token,
};
use crate::parser::resolve_negate_scope;
use crate::query::CardQuery;
use crate::types::{
    AffectedItemClass, Block, CardDocument, ClausePolarity, ConjunctionKind, NegateScope,
    ParsedSentence, Span, SummonMechanic, TargetController,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StepTiming {
    Condition,
    Cost,
    Target,
    Resolution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionKind {
    Move,
    Target,
    Negate,
    ChangeStat,
    PayLP,
    RollOrCoin,
    DamageLP,
    RecoverLP,
    ChangeLevelRankScale,
    ChangePosition,
    ChangeControl,
    CounterAction,
    BattleModifier,
    RevealOrLook,
    CopyOrChangeProperty,
    DeclareOrRule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MoveReason {
    Send,
    Discard,
    Tribute,
    Destroy,
    Banish,
    Return,
    AddToHand,
    Draw,
    SpecialSummon,
    NormalSummon,
    Set,
    Attach,
    Detach,
    Equip,
    Excavate,
}

/// Fine-grained sub-mechanic discriminator on `VisualStep` so `gist.rs` and `duel_board.rs`
/// can generate exact, untruncated recipe summaries without re-lexing raw text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SubActionDetail {
    #[default]
    None,
    // Stat & Level details
    StatGain,
    StatLose,
    StatSetZero,
    StatBecome,
    StatDouble,
    StatHalve,
    StatSwitch,
    IncreaseLevel,
    DecreaseLevel,
    // Position details
    FlipFaceDown,
    FlipFaceUp,
    ToAttackPosition,
    ToDefensePosition,
    SwitchBattlePosition,
    // Control details
    TakeControl,
    SwitchControl,
    GiveControl,
    // Counter details
    PlaceCounter,
    RemoveCounter,
    DistributeCounters,
    // Battle details
    DirectAttack,
    MultiAttack,
    PiercingDamage,
    PreventDamage,
    RedirectOrForceAttack,
    EndBattlePhase,
    DoubleBattleDamage,
    HalveBattleDamage,
    DefensePositionAttack,
    DefensePositionAttackApplyDef,
    // Property / Copy details
    CopyEffect,
    BecomeName,
    TreatAsTuner,
    ChangeAttributeOrRace,
    MaterialExtension,
    // Rule / Info details
    RevealHandOrDeck,
    LookAtDeckOrHand,
    DeclareCardOrType,
    MoveMonsterZone,
    SkipPhaseOrTurn,
    ActivateFromHandRule,
    WinDuel,
    // Gamble details
    CoinToss,
    DiceRoll,
    // Zone placement details
    PlaceOnTopOrBottomOfDeck,
    PlaceInSpellTrapZone,
    PlaceInPendulumZone,
    PlaceInFieldZone,
    ShuffleIntoDeck,
    ReturnBanishedToGy,
    ReturnToField,
    AddToExtraDeckFaceUp,
    TemporaryBanishUntilEndPhase,
    ByBanishingMaterials,
    ByShufflingMaterials,
    /// Reflects battle or effect damage back to the opponent (e.g., Dimension Wall, Mikanko).
    ReflectDamage,
}

/// Structured LP delta magnitude extracted from PSCT tokens during Pass 3B.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LpAmountSpec {
    #[default]
    Unspecified,
    /// Fixed LP amount (e.g., `1000`, `2000`, `500`).
    Exact(u32),
    /// Distinct fixed LP amounts applied simultaneously to Player and Opponent
    /// (e.g., `Tremendous Fire`: 1000 to opponent and 500 to yourself).
    Split { self_lp: u32, opp_lp: u32 },
    /// Per-card / per-monster LP multiplier (e.g., `500` for each Effect Monster on Ceasefire).
    PerItem(u32),
    /// Half of a player's current LP (e.g., `Pay half your LP` on Solemn Judgment).
    HalfLp,
    /// Derived from a monster's ATK (e.g., Magic Cylinder, Ring of Destruction, Time Wizard).
    EqualAtk,
    /// Derived from a monster's DEF (e.g., Cyber Angel Benten, Barrier Wave, Earthbound Immortal Chacu Challhua).
    EqualDef,
    /// Derived from both ATK and DEF or an unspecified stat.
    EqualStat,
    /// Variable or reflected battle/effect damage (e.g., Dimension Wall, Mikanko).
    Variable,
}

/// Canonical turn phases of a Yu-Gi-Oh! Duel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DuelPhase {
    Draw,
    Standby,
    Main1,
    Battle,
    Main2,
    End,
}

impl DuelPhase {
    pub const ALL: [DuelPhase; 6] = [
        DuelPhase::Draw,
        DuelPhase::Standby,
        DuelPhase::Main1,
        DuelPhase::Battle,
        DuelPhase::Main2,
        DuelPhase::End,
    ];

    #[inline]
    pub const fn short_label(self) -> &'static str {
        match self {
            DuelPhase::Draw => "DP",
            DuelPhase::Standby => "SP",
            DuelPhase::Main1 => "MP1",
            DuelPhase::Battle => "BP",
            DuelPhase::Main2 => "MP2",
            DuelPhase::End => "EP",
        }
    }

    #[inline]
    pub const fn index(self) -> usize {
        match self {
            DuelPhase::Draw => 0,
            DuelPhase::Standby => 1,
            DuelPhase::Main1 => 2,
            DuelPhase::Battle => 3,
            DuelPhase::Main2 => 4,
            DuelPhase::End => 5,
        }
    }
}

/// Structured phase/turn timing metadata for phase skips, Battle Phase stops,
/// delayed Standby/End Phase triggers, and turn-countdown win conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct PhaseTimingSpec {
    /// Phase skipped by `SkipPhaseOrTurn` or terminated by `EndBattlePhase`.
    #[serde(default)]
    pub target_phase: Option<DuelPhase>,
    /// `true` when the effect skips an entire turn rather than a single phase.
    #[serde(default)]
    pub skips_whole_turn: bool,
    /// Delayed resolution/trigger phase marker (e.g., Standby Phase on Snatch Steal, End Phase on Destiny Board).
    #[serde(default)]
    pub delayed_phase: Option<DuelPhase>,
    /// Optional turn countdown target (e.g., `20` on Final Countdown).
    #[serde(default)]
    pub turn_countdown: Option<u8>,
}

/// Kind of property or identifier declared by `SubActionDetail::DeclareCardOrType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DeclarationKind {
    #[default]
    Unspecified,
    CardName,
    MonsterType,
    Attribute,
    LevelOrNumber,
    CardCategory,
}

impl DeclarationKind {
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            DeclarationKind::Unspecified => "CARD / PROP",
            DeclarationKind::CardName => "CARD NAME",
            DeclarationKind::MonsterType => "MONSTER TYPE",
            DeclarationKind::Attribute => "ATTRIBUTE",
            DeclarationKind::LevelOrNumber => "LEVEL / NUM",
            DeclarationKind::CardCategory => "CARD TYPE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CountSpec {
    Exact(u8),
    UpTo(u8),
    Variable,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DuelZone {
    Hand,
    Deck,
    ExtraDeck,
    MonsterZone,
    SpellTrapZone,
    Field,
    GY,
    Banished,
    XyzMaterial,
}

impl DuelZone {
    pub const ALL: [DuelZone; 9] = [
        DuelZone::Field,
        DuelZone::MonsterZone,
        DuelZone::XyzMaterial,
        DuelZone::Banished,
        DuelZone::ExtraDeck,
        DuelZone::SpellTrapZone,
        DuelZone::GY,
        DuelZone::Deck,
        DuelZone::Hand,
    ];

    pub const fn id_str(self) -> &'static str {
        match self {
            DuelZone::Hand => "Hand",
            DuelZone::Deck => "Deck",
            DuelZone::ExtraDeck => "ExtraDeck",
            DuelZone::MonsterZone => "MonsterZone",
            DuelZone::SpellTrapZone => "SpellTrapZone",
            DuelZone::Field => "Field",
            DuelZone::GY => "GY",
            DuelZone::Banished => "Banished",
            DuelZone::XyzMaterial => "XyzMaterial",
        }
    }
}

/// Returns `true` if any step in `steps` uses `DuelZone::XyzMaterial` as a source or destination.
#[inline]
pub fn is_xyz_material_active(steps: &[VisualStep]) -> bool {
    steps.iter().any(|step| {
        step.to_zone == Some(DuelZone::XyzMaterial)
            || step.from_zones.contains(&DuelZone::XyzMaterial)
    })
}

impl StepTiming {
    pub const fn as_str(self) -> &'static str {
        match self {
            StepTiming::Condition => "Condition",
            StepTiming::Cost => "Cost",
            StepTiming::Target => "Target",
            StepTiming::Resolution => "Resolution",
        }
    }

    pub const fn upper_label(self) -> &'static str {
        match self {
            StepTiming::Condition => "CONDITION",
            StepTiming::Cost => "COST",
            StepTiming::Target => "TARGET",
            StepTiming::Resolution => "RESOLUTION",
        }
    }
}

impl ActionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ActionKind::Move => "Move",
            ActionKind::Target => "Target",
            ActionKind::Negate => "Negate",
            ActionKind::ChangeStat => "Change ATK/DEF",
            ActionKind::PayLP => "Pay LP",
            ActionKind::RollOrCoin => "Dice / Coin Effect",
            ActionKind::DamageLP => "Burn Damage",
            ActionKind::RecoverLP => "Gain LP",
            ActionKind::ChangeLevelRankScale => "Modulate Level/Rank/Scale",
            ActionKind::ChangePosition => "Change Position",
            ActionKind::ChangeControl => "Change Control",
            ActionKind::CounterAction => "Counter Effect",
            ActionKind::BattleModifier => "Battle Modifier",
            ActionKind::RevealOrLook => "Reveal / Inspect",
            ActionKind::CopyOrChangeProperty => "Modify Property / Copy",
            ActionKind::DeclareOrRule => "Declare / Rule Effect",
        }
    }
}

impl MoveReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            MoveReason::Send => "Send",
            MoveReason::Discard => "Discard",
            MoveReason::Tribute => "Tribute",
            MoveReason::Destroy => "Destroy",
            MoveReason::Banish => "Banish",
            MoveReason::Return => "Return",
            MoveReason::AddToHand => "Add to Hand",
            MoveReason::Draw => "Draw",
            MoveReason::SpecialSummon => "Special Summon",
            MoveReason::NormalSummon => "Normal Summon",
            MoveReason::Set => "Set",
            MoveReason::Attach => "Attach",
            MoveReason::Detach => "Detach",
            MoveReason::Equip => "Equip",
            MoveReason::Excavate => "Excavate",
        }
    }
}

impl CountSpec {
    pub fn display_label(self) -> String {
        match self {
            CountSpec::Exact(n) => n.to_string(),
            CountSpec::UpTo(n) => format!("Up to {n}"),
            CountSpec::Variable => "Up to N".to_string(),
            CountSpec::All => "All".to_string(),
        }
    }

    pub const fn numeric_delta(self) -> i32 {
        match self {
            CountSpec::Exact(n) | CountSpec::UpTo(n) => n as i32,
            CountSpec::Variable => 1,
            CountSpec::All => 2,
        }
    }
}

/// A conjunction-grouped playback frame on the 2D Duel Board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackFrame {
    pub indices: Vec<usize>,
    pub steps: Vec<VisualStep>,
    pub timeline_label: String,
}

pub const fn is_simultaneous_conjunction(conj: Option<ConjunctionKind>) -> bool {
    matches!(
        conj,
        Some(ConjunctionKind::AndIfYouDo | ConjunctionKind::Also | ConjunctionKind::And)
    )
}

pub const fn describe_conjunction_badge(conj: Option<ConjunctionKind>) -> &'static str {
    match conj {
        Some(ConjunctionKind::AndIfYouDo) => ", and if you do, • Simultaneous (A → B)",
        Some(ConjunctionKind::Then) => ", then • Sequential (A → B)",
        Some(ConjunctionKind::Also) => ", also • Simultaneous (Independent)",
        Some(ConjunctionKind::AlsoAfterThat) => ", also, after that, • Sequential (Independent)",
        Some(ConjunctionKind::And) => "and • Simultaneous (All Required)",
        None => "",
    }
}

/// Groups `VisualStep` transitions into conjunction-aware playback frames:
/// - `, and if you do,` (`AndIfYouDo`) and `, also` (`Also`) share a Simultaneous frame with the preceding resolution step.
/// - `, then` (`Then`), `, also, after that,` (`AlsoAfterThat`), and Cost/Target steps form Sequential frames.
pub fn build_conjunction_playback_frames(steps: &[VisualStep]) -> Vec<PlaybackFrame> {
    let mut frames: Vec<PlaybackFrame> = Vec::new();
    for (idx, step) in steps.iter().enumerate() {
        let can_merge = frames.last().is_some_and(|prev| {
            step.timing == StepTiming::Resolution
                && prev
                    .steps
                    .first()
                    .is_some_and(|s| s.timing == StepTiming::Resolution)
                && is_simultaneous_conjunction(step.conjunction)
        });
        match can_merge {
            true => {
                if let Some(prev) = frames.last_mut() {
                    prev.indices.push(idx);
                    prev.steps.push(step.clone());
                    prev.timeline_label = match step.conjunction {
                        Some(ConjunctionKind::AndIfYouDo) => {
                            "SIMULTANEOUS (, and if you do, • A Required for B)".to_string()
                        }
                        _ => "SIMULTANEOUS (, also • Independent)".to_string(),
                    };
                }
            }
            false => {
                let timeline_label = match step.conjunction {
                    Some(ConjunctionKind::Then) => {
                        "SEQUENTIAL (, then • A Required for B)".to_string()
                    }
                    Some(ConjunctionKind::AlsoAfterThat) => {
                        "SEQUENTIAL (, also, after that, • Independent)".to_string()
                    }
                    _ => format!("{} STEP", step.timing.upper_label()),
                };
                frames.push(PlaybackFrame {
                    indices: vec![idx],
                    steps: vec![step.clone()],
                    timeline_label,
                });
            }
        }
    }
    frames
}

/// A semantic mechanic transition extracted from a PSCT clause or sub-clause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualStep {
    pub timing: StepTiming,
    pub conjunction: Option<ConjunctionKind>,
    pub action: ActionKind,
    pub move_reason: Option<MoveReason>,
    pub subject_label: String,
    pub query: Option<CardQuery>,
    pub count: CountSpec,
    pub from_zones: Vec<DuelZone>,
    pub to_zone: Option<DuelZone>,
    #[serde(default)]
    pub summon_mechanic: SummonMechanic,
    #[serde(default)]
    pub targets_self: bool,
    #[serde(default)]
    pub uses_self_as_material: bool,
    #[serde(default)]
    pub uses_opponent_field_as_material: bool,
    #[serde(default)]
    pub is_face_down: bool,
    #[serde(default)]
    pub is_board_wipe: bool,
    #[serde(default)]
    pub from_controller: TargetController,
    #[serde(default)]
    pub to_controller: TargetController,
    #[serde(default)]
    pub affected_controller: TargetController,
    #[serde(default)]
    pub item_class: AffectedItemClass,
    #[serde(default)]
    pub negate_scope: NegateScope,
    #[serde(default)]
    pub negates_summon: bool,
    #[serde(default)]
    pub negates_activation: bool,
    #[serde(default)]
    pub is_any_zone_activation: bool,
    #[serde(default)]
    pub is_any_zone_activation_followup: bool,
    #[serde(default)]
    pub is_self_summon_drawback: bool,
    #[serde(default)]
    pub is_removal: bool,
    #[serde(default)]
    pub is_disjunctive: bool,
    #[serde(default)]
    pub is_subclause_sibling: bool,
    #[serde(default)]
    pub is_anaphoric: bool,
    #[serde(default)]
    pub is_plural_anaphora: bool,
    #[serde(default)]
    pub sub_detail: SubActionDetail,
    #[serde(default)]
    pub lp_amount: LpAmountSpec,
    #[serde(default)]
    pub phase_timing: PhaseTimingSpec,
    #[serde(default)]
    pub declaration_kind: DeclarationKind,
}

/// Returns true if `step` is a pre-semicolon `StepTiming::Cost` returning a non-self card to the hand.
#[inline]
pub fn is_visual_step_cost_to_hand(step: &VisualStep) -> bool {
    step.timing == StepTiming::Cost && step.to_zone == Some(DuelZone::Hand) && !step.targets_self
}

/// Derives the `DeckZoneScope` implied by a `VisualStep`'s source/destination zones and cost role.
pub fn deck_zone_scope_for_visual_step(step: &VisualStep) -> crate::query::DeckZoneScope {
    use crate::query::DeckZoneScope;

    if step.targets_self || step.move_reason == Some(MoveReason::Draw) {
        return DeckZoneScope::Any;
    }
    if step.summon_mechanic.is_extra_deck_summon()
        && (step.from_zones.is_empty() || step.from_zones.iter().all(|z| *z == DuelZone::ExtraDeck))
    {
        return DeckZoneScope::FaceDownExtraDeckOnly;
    }
    if step.summon_mechanic == SummonMechanic::Ritual {
        return DeckZoneScope::MainDeckOnly;
    }
    if step.summon_mechanic == SummonMechanic::Pendulum {
        return if !step.from_zones.is_empty()
            && step.from_zones.iter().all(|z| *z == DuelZone::ExtraDeck)
        {
            DeckZoneScope::FaceUpExtraDeckOnly
        } else if !step.from_zones.is_empty()
            && step
                .from_zones
                .iter()
                .all(|z| matches!(z, DuelZone::Deck | DuelZone::Hand))
        {
            DeckZoneScope::MainDeckOnly
        } else {
            DeckZoneScope::Any
        };
    }
    if !step.from_zones.is_empty()
        && step
            .from_zones
            .iter()
            .all(|z| matches!(z, DuelZone::Deck | DuelZone::Hand))
    {
        DeckZoneScope::MainDeckOnly
    } else if !step.from_zones.is_empty()
        && step.from_zones.iter().all(|z| *z == DuelZone::ExtraDeck)
    {
        if step.to_zone == Some(DuelZone::Hand)
            || step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp
        {
            DeckZoneScope::FaceUpExtraDeckOnly
        } else if step.is_face_down {
            DeckZoneScope::FaceDownExtraDeckOnly
        } else {
            DeckZoneScope::ExtraDeckOnly
        }
    } else if is_visual_step_cost_to_hand(step) {
        DeckZoneScope::MainDeckOnly
    } else if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp {
        DeckZoneScope::FaceUpExtraDeckOnly
    } else {
        DeckZoneScope::Any
    }
}

/// Applies `step`'s `DeckZoneScope` (including pre-semicolon cost-to-hand on `FaceUpExtraDeckOnly`) to `query`.
#[inline]
pub fn apply_visual_step_scope_to_query(
    query: CardQuery,
    step: &VisualStep,
    index: Option<&CardIndex>,
) -> CardQuery {
    crate::query::apply_zone_scope_and_dest_to_query(
        query,
        deck_zone_scope_for_visual_step(step),
        is_visual_step_cost_to_hand(step),
        index,
    )
}

/// Populates `visual_steps` across all blocks and sentences in `doc`.
pub fn populate_visual_steps(doc: &mut CardDocument, index: Option<&CardIndex>) {
    let raw_text = &doc.raw_text;
    let all_tokens = tokenize_psct(raw_text);
    populate_visual_steps_with_tokens(
        raw_text,
        &mut doc.pendulum_blocks,
        &mut doc.monster_blocks,
        &all_tokens,
        index,
    );
}

pub(crate) fn populate_visual_steps_with_tokens(
    raw_text: &str,
    pendulum_blocks: &mut [Block],
    monster_blocks: &mut [Block],
    all_tokens: &[SpannedToken<'_>],
    index: Option<&CardIndex>,
) {
    for block in pendulum_blocks.iter_mut().chain(monster_blocks.iter_mut()) {
        match block {
            Block::InherentSummon {
                span,
                visual_steps,
                summons_from_gy_or_banished,
                ..
            } => {
                *visual_steps = extract_inherent_summon_steps(
                    raw_text,
                    *span,
                    all_tokens,
                    *summons_from_gy_or_banished,
                );
            }
            Block::SummonCondition {
                span,
                has_inherent_summon_proc,
                summons_from_gy_or_banished,
                visual_steps,
                ..
            } => {
                if *has_inherent_summon_proc {
                    *visual_steps = extract_inherent_summon_steps(
                        raw_text,
                        *span,
                        all_tokens,
                        *summons_from_gy_or_banished,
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

                let mut sent_spans = Vec::with_capacity(sentences.len());
                for sent in sentences.iter_mut() {
                    sent_spans.push(populate_sentence_visual_steps(raw_text, all_tokens, sent));
                }
                let mut bullet_spans = Vec::new();
                if !is_umbrella_negator {
                    for bullet in bullets.iter_mut() {
                        for sent in bullet.all_sentences_mut() {
                            bullet_spans
                                .push(populate_sentence_visual_steps(raw_text, all_tokens, sent));
                        }
                    }
                }
                let mut trailing_spans = Vec::with_capacity(trailing_sentences.len());
                for sent in trailing_sentences.iter_mut() {
                    trailing_spans.push(populate_sentence_visual_steps(raw_text, all_tokens, sent));
                }

                let effect_summons_monster =
                    sentences.iter().chain(trailing_sentences.iter()).any(|s| {
                        s.resolution.sub_clauses.iter().any(|sub| {
                            sub.visual_steps
                                .iter()
                                .any(|st| st.move_reason == Some(MoveReason::SpecialSummon))
                        })
                    });

                let parent_cond = sentences.iter().find_map(|s| s.condition.clone());
                let mut inherited_ctx = InheritedSentenceContext::default();

                for sent in sentences.iter_mut() {
                    enrich_sentence_steps_with_context(
                        raw_text,
                        all_tokens,
                        sent,
                        None,
                        effect_summons_monster,
                        &mut inherited_ctx,
                    );
                }

                if !is_umbrella_negator {
                    let intro_has_symmetric_activator = !bullets.is_empty()
                        && sentences.iter().any(|s| {
                            let s_toks = slice_tokens_in_span(all_tokens, s.span);
                            has_symmetric_bullet_activator(s_toks)
                        });
                    for bullet in bullets.iter_mut() {
                        let bullet_summons = bullet.all_sentences().any(|s| {
                            s.resolution.sub_clauses.iter().any(|sub| {
                                sub.visual_steps
                                    .iter()
                                    .any(|st| st.move_reason == Some(MoveReason::SpecialSummon))
                            })
                        });
                        let mut bullet_ctx = inherited_ctx.clone();
                        bullet_ctx.bullet_symmetric_activator |= intro_has_symmetric_activator;
                        for sent in bullet.all_sentences_mut() {
                            enrich_sentence_steps_with_context(
                                raw_text,
                                all_tokens,
                                sent,
                                parent_cond.as_ref(),
                                effect_summons_monster || bullet_summons,
                                &mut bullet_ctx,
                            );
                        }
                    }
                }

                for sent in trailing_sentences.iter_mut() {
                    enrich_sentence_steps_with_context(
                        raw_text,
                        all_tokens,
                        sent,
                        parent_cond.as_ref(),
                        effect_summons_monster,
                        &mut inherited_ctx,
                    );
                }

                if let Some(idx) = index {
                    let bullet_intro_prefix = crate::query::select_bullet_intro_sentence(
                        raw_text,
                        sentences,
                        bullets.first().map(|b| b.span.start),
                    )
                    .to_string();
                    for (sent, spans) in sentences.iter_mut().zip(sent_spans.iter()) {
                        assign_sentence_visual_step_queries(
                            raw_text, all_tokens, sent, spans, "", idx,
                        );
                    }
                    if !is_umbrella_negator {
                        let mut b_iter = bullet_spans.iter();
                        for bullet in bullets.iter_mut() {
                            for sent in bullet.all_sentences_mut() {
                                if let Some(spans) = b_iter.next() {
                                    assign_sentence_visual_step_queries(
                                        raw_text,
                                        all_tokens,
                                        sent,
                                        spans,
                                        &bullet_intro_prefix,
                                        idx,
                                    );
                                }
                            }
                        }
                    }
                    for (sent, spans) in trailing_sentences.iter_mut().zip(trailing_spans.iter()) {
                        assign_sentence_visual_step_queries(
                            raw_text, all_tokens, sent, spans, "", idx,
                        );
                    }
                }

                let applies_def_in_damage_calc =
                    sentences.iter().chain(trailing_sentences.iter()).any(|s| {
                        let stoks = slice_tokens_in_span(all_tokens, s.span);
                        let sview = ClauseTokenView::from_tokens(stoks);
                        sview.has_word("apply")
                            && sview.has_seq(&["damage", "calculation"])
                            && stoks.iter().any(|t| matches!(t.tok, Token::StatKw(_)))
                    });
                if applies_def_in_damage_calc {
                    for sent in sentences.iter_mut().chain(trailing_sentences.iter_mut()) {
                        for sub in &mut sent.resolution.sub_clauses {
                            for st in &mut sub.visual_steps {
                                if st.sub_detail == SubActionDetail::DefensePositionAttack {
                                    st.sub_detail = SubActionDetail::DefensePositionAttackApplyDef;
                                }
                            }
                        }
                    }
                }

                let continuation_uses_opp_material =
                    sentences.iter().chain(trailing_sentences.iter()).any(|s| {
                        s.resolution
                            .sub_clauses
                            .iter()
                            .any(|sub| sub.is_tribute_removal)
                    });
                if continuation_uses_opp_material {
                    for sent in sentences.iter_mut().chain(trailing_sentences.iter_mut()) {
                        for sub in &mut sent.resolution.sub_clauses {
                            for st in &mut sub.visual_steps {
                                if st.move_reason == Some(MoveReason::SpecialSummon)
                                    && (st.summon_mechanic.is_extra_deck_summon()
                                        || st.summon_mechanic == SummonMechanic::Ritual)
                                {
                                    st.uses_opponent_field_as_material = true;
                                    st.is_removal = true;
                                }
                            }
                        }
                    }
                }

                let treated_as_mech =
                    sentences
                        .iter()
                        .chain(trailing_sentences.iter())
                        .find_map(|s| {
                            infer_treated_as_summon_mechanic(slice_tokens_in_span(
                                all_tokens, s.span,
                            ))
                        });
                if let Some(mech) = treated_as_mech {
                    apply_treated_as_mechanic_to_sentences(sentences, trailing_sentences, mech);
                }
                for bullet in bullets.iter_mut() {
                    let b_mech = bullet.all_sentences().find_map(|s| {
                        infer_treated_as_summon_mechanic(slice_tokens_in_span(all_tokens, s.span))
                    });
                    if let Some(mech) = b_mech {
                        apply_treated_as_mechanic_to_sentences(
                            std::slice::from_mut(&mut bullet.sentence),
                            &mut bullet.trailing_sentences,
                            mech,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    for blocks in [pendulum_blocks, monster_blocks] {
        propagate_reminder_summon_mechanic(blocks, all_tokens);
    }
}

fn apply_treated_as_mechanic_to_sentences(
    sentences: &mut [ParsedSentence],
    trailing_sentences: &mut [ParsedSentence],
    mech: SummonMechanic,
) -> bool {
    for sent in sentences
        .iter_mut()
        .chain(trailing_sentences.iter_mut())
        .rev()
    {
        for sub in sent.resolution.sub_clauses.iter_mut().rev() {
            for st in sub.visual_steps.iter_mut().rev() {
                if st.move_reason == Some(MoveReason::SpecialSummon) {
                    if st.summon_mechanic == mech {
                        return true;
                    }
                    if st.summon_mechanic == SummonMechanic::Standard {
                        st.summon_mechanic = mech;
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn propagate_reminder_summon_mechanic(blocks: &mut [Block], all_tokens: &[SpannedToken<'_>]) {
    for i in 1..blocks.len() {
        let Some(mech) = (match &blocks[i] {
            Block::FlavorOrReminder { span, .. } => {
                infer_treated_as_summon_mechanic(slice_tokens_in_span(all_tokens, *span))
            }
            _ => None,
        }) else {
            continue;
        };
        for prev in blocks[..i].iter_mut().rev() {
            match prev {
                Block::NumberedEffect {
                    sentences,
                    trailing_sentences,
                    ..
                } => {
                    if apply_treated_as_mechanic_to_sentences(sentences, trailing_sentences, mech) {
                        break;
                    }
                }
                Block::InherentSummon { visual_steps, .. }
                | Block::SummonCondition { visual_steps, .. } => {
                    if let Some(st) = visual_steps
                        .iter_mut()
                        .rev()
                        .find(|st| st.move_reason == Some(MoveReason::SpecialSummon))
                    {
                        if st.summon_mechanic == SummonMechanic::Standard {
                            st.summon_mechanic = mech;
                        }
                        if st.summon_mechanic == mech {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn extract_inherent_summon_steps(
    raw_text: &str,
    span: crate::types::Span,
    all_tokens: &[SpannedToken<'_>],
    summons_from_gy_or_banished: bool,
) -> Vec<VisualStep> {
    let full_tokens = slice_tokens_in_span(all_tokens, span);
    let mut steps = extract_steps_from_clause_with_tokens(
        raw_text,
        full_tokens,
        StepTiming::Resolution,
        None,
        None,
    );
    let mut paren_from_zones = Vec::new();
    let mut in_paren_from = false;
    for t in full_tokens {
        if t.in_paren {
            if t.is_word("from") {
                in_paren_from = true;
            } else if in_paren_from {
                if let Token::Zone(z) = t.tok {
                    if !paren_from_zones.contains(&z) {
                        paren_from_zones.push(z);
                    }
                }
            }
        } else {
            in_paren_from = false;
        }
    }
    if summons_from_gy_or_banished
        && !paren_from_zones.contains(&DuelZone::GY)
        && !paren_from_zones.contains(&DuelZone::Banished)
    {
        paren_from_zones.push(DuelZone::GY);
    }

    let clause_sem =
        crate::query::resolve_clause_location_semantics(full_tokens, full_tokens, true);
    let has_summon_step = steps.iter().any(|s| {
        matches!(
            s.move_reason,
            Some(MoveReason::SpecialSummon | MoveReason::NormalSummon)
        )
    });

    if has_summon_step {
        for s in &mut steps {
            if matches!(
                s.move_reason,
                Some(MoveReason::SpecialSummon | MoveReason::NormalSummon)
            ) {
                s.targets_self = true;
                s.from_controller = TargetController::SelfControl;
                if !s.to_controller.is_specified()
                    && clause_sem.explicit_to_controller.is_specified()
                {
                    s.to_controller = clause_sem.explicit_to_controller;
                }
                if !paren_from_zones.is_empty() {
                    s.from_zones = paren_from_zones.clone();
                } else if summons_from_gy_or_banished
                    && !s.from_zones.contains(&DuelZone::GY)
                    && !s.from_zones.contains(&DuelZone::Banished)
                {
                    s.from_zones.push(DuelZone::GY);
                }
                if s.from_zones.len() > 1 {
                    s.is_disjunctive = true;
                }
            } else if s.move_reason == Some(MoveReason::Tribute)
                && s.from_controller == TargetController::OpponentControl
            {
                s.affected_controller = TargetController::OpponentControl;
                s.is_removal = true;
            }
            let step_to = s.to_controller;
            crate::query::finalize_step_controllers(
                s,
                clause_sem.actor,
                step_to,
                clause_sem.dest_inherits_source_owner,
            );
        }
    } else {
        for s in &mut steps {
            if s.move_reason == Some(MoveReason::Tribute)
                && s.from_controller == TargetController::OpponentControl
            {
                s.affected_controller = TargetController::OpponentControl;
                s.is_removal = true;
            }
            let step_to = s.to_controller;
            crate::query::finalize_step_controllers(
                s,
                clause_sem.actor,
                step_to,
                clause_sem.dest_inherits_source_owner,
            );
        }
        let from_zones = if !paren_from_zones.is_empty() {
            paren_from_zones
        } else if summons_from_gy_or_banished {
            vec![DuelZone::GY]
        } else {
            vec![DuelZone::Hand]
        };
        let is_disjunctive = from_zones.len() > 1;
        let to_controller = if clause_sem.explicit_to_controller.is_specified() {
            if clause_sem.explicit_to_controller == TargetController::SelfCard {
                TargetController::SelfControl
            } else {
                clause_sem.explicit_to_controller
            }
        } else {
            TargetController::SelfControl
        };
        steps.push(VisualStep {
            timing: StepTiming::Resolution,
            conjunction: None,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::SpecialSummon),
            subject_label: "this card".to_string(),
            query: None,
            count: CountSpec::Exact(1),
            from_zones,
            to_zone: Some(DuelZone::MonsterZone),
            summon_mechanic: SummonMechanic::Standard,
            targets_self: true,
            uses_self_as_material: false,
            uses_opponent_field_as_material: false,
            is_face_down: false,
            is_board_wipe: false,
            from_controller: TargetController::SelfControl,
            to_controller,
            affected_controller: TargetController::SelfControl,
            item_class: AffectedItemClass::Monster,
            negate_scope: NegateScope::None,
            negates_summon: false,
            negates_activation: false,
            is_any_zone_activation: false,
            is_any_zone_activation_followup: false,
            is_self_summon_drawback: false,
            is_removal: false,
            is_disjunctive,
            is_subclause_sibling: false,
            is_anaphoric: false,
            is_plural_anaphora: false,
            sub_detail: SubActionDetail::None,
            lp_amount: LpAmountSpec::Unspecified,
            phase_timing: PhaseTimingSpec::default(),
            declaration_kind: DeclarationKind::Unspecified,
        });
    }
    steps
}

#[derive(Debug, Default, Clone)]
struct InheritedSentenceContext {
    targets: bool,
    target_gy_or_banished: bool,
    is_gy_self: bool,
    opp_context: bool,
    bullet_symmetric_activator: bool,
    target_zones: Vec<DuelZone>,
    target_item_class: AffectedItemClass,
    target_controller: TargetController,
    anaphoric_source_zones: Vec<DuelZone>,
    anaphoric_pool_controller: TargetController,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivationConditionScope {
    NotActivationEvent,
    Unrestricted,
    ZoneRestricted,
}

/// Returns true when `slice` is a self-card activation trigger (e.g., `"when this card is
/// activated"`, `"if this card is activated"`, `"when you activate this card"`) rather than an
/// external card/effect activation that mentions `"this card"` inside a relative clause (e.g.,
/// `"when a Spell/Trap Card that targets this card is activated"`).
fn is_self_card_activation_clause(slice: &[SpannedToken<'_>]) -> bool {
    let slice_view = ClauseTokenView::from_tokens(slice);
    let words = slice_view.words();
    let subj = match words.first().copied() {
        Some(w) if w.eq_ignore_ascii_case("when") || w.eq_ignore_ascii_case("if") => &words[1..],
        _ => words,
    };
    let passive_self = subj.len() >= 4
        && subj[0].eq_ignore_ascii_case("this")
        && subj[1].eq_ignore_ascii_case("card")
        && subj[2].eq_ignore_ascii_case("is")
        && subj[3].eq_ignore_ascii_case("activated");
    if passive_self {
        return true;
    }
    slice_view.has_any_seq(&[
        &["activate", "this", "card"],
        &["activates", "this", "card"],
    ])
}

/// Returns true if `slice` explicitly restricts the activation event to a specific zone,
/// controller-owned field, column, or link-pointer region.
fn slice_has_activation_zone_restriction(slice: &[SpannedToken<'_>]) -> bool {
    if slice
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
    {
        return true;
    }
    let event_view = ClauseTokenView::from_tokens(slice);
    event_view.has_any_seq(&[
        &["on", "the", "field"],
        &["on", "either", "field"],
        &["on", "your", "field"],
        &["on", "their", "field"],
        &["on", "your", "opponent's", "field"],
        &["from", "the", "field"],
        &["from", "either", "field"],
        &["you", "control"],
        &["opponent", "controls"],
        &["they", "control"],
        &["either", "player", "controls"],
        &["player", "controls"],
        &["points", "to"],
        &["pointed", "to"],
        &["co-linked"],
        &["this", "card's", "column"],
        &["same", "column"],
        &["this", "column"],
        &["a", "column"],
    ])
}

/// Classifies an activation condition (`ConditionClause`) by inspecting its activation-response
/// event segment(s):
/// - `NotActivationEvent`: no external card/effect activation trigger (or only self card activation
///   like `"When this card is activated:"`).
/// - `ZoneRestricted`: the activation event explicitly restricts where the activated card/effect is
///   located (e.g., `"on the field"`, `"in the GY"`, `"in the hand"`, `"banished"`,
///   `"your opponent controls"`).
/// - `Unrestricted`: responds to an activated card or effect without restricting its source zone
///   (Field, Hand, GY, or Banished).
///
/// Comma-separated preconditions/self-location clauses (e.g., `"Once while face-up on the field,
/// when a card or effect is activated"`), trailing board-state guards (`"while you control no
/// monsters"`), comparative property modifiers (`"with the same name as one in your Graveyard"`),
/// and relative effect-payload clauses (`"that targets 1 monster on the field is activated"`,
/// `"that would destroy a card(s) on the field"`) are excluded so unrestricted activation
/// omni-negates are never falsely treated as zone-restricted.
fn classify_activation_condition(
    cond: &crate::types::ConditionClause,
    cond_tokens: &[SpannedToken<'_>],
) -> ActivationConditionScope {
    if cond.is_card_activation_window {
        return ActivationConditionScope::NotActivationEvent;
    }

    let mut seg_start = 0usize;
    let len = cond_tokens.len();
    let mut saw_activation_segment = false;

    while seg_start < len {
        let mut seg_end = seg_start;
        while seg_end < len
            && !(!cond_tokens[seg_end].in_paren && cond_tokens[seg_end].tok == Token::Comma)
        {
            seg_end += 1;
        }
        let seg = &cond_tokens[seg_start..seg_end];
        seg_start = seg_end + 1;

        let act_pos = seg
            .iter()
            .position(|t| !t.in_paren && t.is_any_word(&["activated", "activates", "activate"]));

        let (pre_slice, post_slice) = if let Some(act_idx) = act_pos {
            let clause_start = seg[..act_idx]
                .iter()
                .rposition(|t| !t.in_paren && t.is_any_word(&["when", "if"]))
                .unwrap_or(0);

            // Exclude pre-verb relative effect-payload / property modifiers (`that ...`,
            // `which ...`) and comparative `with` modifiers (`with the same ...`,
            // `with ... as/than ...`) between `clause_start` and `act_idx` (e.g., passive-voice
            // `"When a Spell Card that targets 1 monster on the field is activated"`), while
            // preserving any genuine source-zone tokens before the modifier and preserving
            // demonstrative `"when that ..."` or controller/location relatives (`"that you control"`,
            // `"that is on the field"`).
            let mut pre_end = act_idx;
            for (rel_idx, tok) in seg[clause_start..act_idx].iter().enumerate() {
                if tok.in_paren {
                    continue;
                }
                let abs_idx = clause_start + rel_idx;
                let is_with_comparison = tok.is_word("with")
                    && (seg
                        .get(abs_idx + 1..abs_idx + 3)
                        .is_some_and(|w| w[0].is_word("the") && w[1].is_word("same"))
                        || seg[abs_idx + 1..act_idx]
                            .iter()
                            .any(|t| !t.in_paren && t.is_any_word(&["as", "than"])));
                let is_relative_modifier = if tok.is_any_word(&["that", "which"]) {
                    let is_demonstrative = tok.is_word("that")
                        && abs_idx == clause_start + 1
                        && seg[clause_start].is_any_word(&["when", "if"]);
                    let mut after_rel = seg[abs_idx + 1..act_idx].iter().filter(|t| !t.in_paren);
                    let next1 = after_rel.next();
                    let next2 = after_rel.next();
                    let is_controller_or_location_rel = next1.is_some_and(|t| {
                        t.is_any_word(&["you", "your", "they", "either", "neither"])
                            || (t.is_any_word(&["is", "are"])
                                && next2.is_some_and(|t2| {
                                    t2.is_any_word(&["on", "in", "from", "banished"])
                                        || matches!(t2.tok, Token::Zone(_))
                                }))
                    });
                    !is_demonstrative && !is_controller_or_location_rel
                } else {
                    false
                };
                if is_relative_modifier || is_with_comparison {
                    pre_end = abs_idx;
                    break;
                }
            }

            let mut clause_end = seg.len();
            for (rel_idx, tok) in seg[act_idx + 1..].iter().enumerate() {
                if tok.in_paren {
                    continue;
                }
                let abs_idx = act_idx + 1 + rel_idx;
                let is_with_comparison = tok.is_word("with")
                    && (seg
                        .get(abs_idx + 1..abs_idx + 3)
                        .is_some_and(|w| w[0].is_word("the") && w[1].is_word("same"))
                        || seg[abs_idx + 1..]
                            .iter()
                            .any(|t| !t.in_paren && t.is_any_word(&["as", "than"])));
                if tok.is_any_word(&["while", "except", "if", "that", "which", "and"])
                    || is_with_comparison
                {
                    clause_end = abs_idx;
                    break;
                }
            }
            let full_slice = &seg[clause_start..clause_end];
            // Ignore self-card activation clauses (`"when this card is activated"`).
            if is_self_card_activation_clause(full_slice) {
                continue;
            }
            saw_activation_segment = true;
            (&seg[clause_start..pre_end], &seg[act_idx..clause_end])
        } else if saw_activation_segment
            && seg
                .iter()
                .find(|t| !t.in_paren)
                .is_some_and(|t| t.is_any_word(&["on", "in", "from"]))
        {
            // Trailing prepositional location modifier after a parenthetical comma, e.g.
            // `"when a Spell/Trap Card, or monster effect, on the field"`.
            (seg, &[][..])
        } else {
            continue;
        };

        if slice_has_activation_zone_restriction(pre_slice)
            || slice_has_activation_zone_restriction(post_slice)
        {
            return ActivationConditionScope::ZoneRestricted;
        }
    }

    if saw_activation_segment {
        ActivationConditionScope::Unrestricted
    } else {
        ActivationConditionScope::NotActivationEvent
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NegateActivationObjectKind {
    /// Not a singular activation-response negate object (e.g. plural `"its effects"`,
    /// `"the activated effects of monsters with..."`, `"their effects"`, `"this effect"`,
    /// `"the effect of 1 monster"`, `"its attack"`).
    None,
    /// Singular activation-response negate object referring to the triggering card/effect
    /// (e.g. `"that effect"`, `"the effect"`, `"its effect"`, `"that monster's effect"`,
    /// `"that card's effect"`, `"that opponent's effect"`, `"that Spell/Trap's effect"`,
    /// `"the first effect"`, `"the second effect"`).
    SingularEffect,
    /// Explicit activation or activated-effect phrasing that unambiguously targets the
    /// triggering Chain Link even when the sentence targets an unrelated card as cost
    /// (e.g. `"the activation"`, `"that activation"`, `"that activated effect"`,
    /// `"that opponent's activated effect"`, `"the activated effect"`).
    ExplicitActivationOrActivatedEffect,
}

#[inline]
fn is_singular_possessive_owner_seq(tokens: &[&SpannedToken<'_>]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let Some(last) = tokens.last() else {
        return false;
    };
    let last_is_possessive = last.is_any_word(&[
        "opponent's",
        "monster's",
        "card's",
        "spell's",
        "trap's",
        "spell/trap's",
    ]);
    if !last_is_possessive {
        return false;
    }
    tokens[..tokens.len() - 1].iter().all(|t| {
        t.tok == Token::Slash || t.is_any_word(&["spell", "trap", "card", "opponent", "monster"])
    })
}

/// Classifies a head noun (`"activation"` or singular `"effect"`) and its preceding
/// determiner/owner tokens for both active (`"negate <NP>"`) and passive (`"<NP> is negated"`)
/// activation-negate clauses.
fn classify_negate_np(
    head: &SpannedToken<'_>,
    pre: &[&SpannedToken<'_>],
) -> NegateActivationObjectKind {
    if pre.is_empty() || head.is_plural_head() {
        return NegateActivationObjectKind::None;
    }
    let has_forbidden_ref = pre
        .iter()
        .any(|t| t.is_any_word(&["this", "target", "target's", "targeted"]));
    if has_forbidden_ref {
        return NegateActivationObjectKind::None;
    }

    if head.is_word("activation") {
        if pre[0].is_any_word(&["the", "that", "its", "their"]) {
            return NegateActivationObjectKind::ExplicitActivationOrActivatedEffect;
        }
        return NegateActivationObjectKind::None;
    }

    if pre.last().is_some_and(|t| t.is_word("activated")) {
        let before_act = &pre[..pre.len() - 1];
        let valid_before_act = (before_act.len() == 1
            && before_act[0].is_any_word(&["that", "the", "its"]))
            || (before_act.len() >= 2
                && before_act[0].is_any_word(&["that", "the"])
                && is_singular_possessive_owner_seq(&before_act[1..]));
        if valid_before_act {
            return NegateActivationObjectKind::ExplicitActivationOrActivatedEffect;
        }
        return NegateActivationObjectKind::None;
    }

    let is_singular_activation_effect = (pre.len() == 1
        && pre[0].is_any_word(&["that", "the", "its"]))
        || (pre.len() == 2 && pre[0].is_word("the") && pre[1].is_any_word(&["first", "second"]))
        || (pre.len() >= 2
            && pre[0].is_any_word(&["that", "the"])
            && is_singular_possessive_owner_seq(&pre[1..]));
    if is_singular_activation_effect {
        NegateActivationObjectKind::SingularEffect
    } else {
        NegateActivationObjectKind::None
    }
}

/// Structurally classifies the direct-object noun phrase immediately following an active
/// `ActionVerbToken::Negate` verb (`"negate <NP>"`) or the subject noun phrase immediately
/// preceding passive `"is negated"` (`"<NP> is negated"`), distinguishing explicit activation /
/// `"activated effect"` negates and singular activation-response `"effect"` negates from
/// plural/field/lingering negates (`"its effects"`, `"their effects are negated"`,
/// `"the activated effects of ..."`, `"this card's effect"`, `"the effect of 1 ..."`).
fn classify_negate_activation_object(tokens: &[SpannedToken<'_>]) -> NegateActivationObjectKind {
    let mut best = NegateActivationObjectKind::None;
    let len = tokens.len();

    for (idx, tok) in tokens.iter().enumerate() {
        if tok.in_paren {
            continue;
        }

        // Passive voice: `"<NP> is negated"` (singular `"is"`, rejecting plural `"are negated"`).
        if tok.is_word("negated") {
            let Some(is_idx) = (0..idx).rev().find(|&j| !tokens[j].in_paren) else {
                continue;
            };
            if !tokens[is_idx].is_word("is") {
                continue;
            }
            let Some(h_idx) = (0..is_idx).rev().find(|&j| !tokens[j].in_paren) else {
                continue;
            };
            let head = &tokens[h_idx];
            if !head.is_any_word(&["activation", "effect"]) || head.is_plural_head() {
                continue;
            }

            let mut pre: Vec<&SpannedToken<'_>> = Vec::new();
            let mut cur = h_idx;
            let mut boundary_tok: Option<&SpannedToken<'_>> = None;
            while cur > 0 && pre.len() <= 8 {
                cur -= 1;
                let t = &tokens[cur];
                if t.in_paren {
                    continue;
                }
                if matches!(
                    t.tok,
                    Token::Comma
                        | Token::Period
                        | Token::Semicolon
                        | Token::Colon
                        | Token::Conjunction(_)
                        | Token::Or
                        | Token::And
                        | Token::AndOr
                ) || t.is_any_word(&[
                    "effects",
                    "attack",
                    "attacks",
                    "until",
                    "during",
                    "for",
                    "of",
                    "with",
                    "on",
                    "in",
                    "from",
                    "to",
                    "by",
                    "as",
                    "than",
                    "if",
                    "while",
                    "unless",
                    "but",
                    "then",
                    "also",
                    "otherwise",
                    "or",
                    "and",
                ]) {
                    boundary_tok = Some(t);
                    break;
                }
                pre.push(t);
            }
            // Reject subject NPs nested inside a genitive/prepositional phrase (`"... of that effect is negated"`).
            if boundary_tok.is_some_and(|bt| {
                bt.is_any_word(&[
                    "of", "for", "with", "on", "in", "from", "to", "by", "as", "than",
                ])
            }) {
                continue;
            }
            pre.reverse();
            match classify_negate_np(head, &pre) {
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect => {
                    return NegateActivationObjectKind::ExplicitActivationOrActivatedEffect;
                }
                NegateActivationObjectKind::SingularEffect => {
                    best = NegateActivationObjectKind::SingularEffect;
                }
                NegateActivationObjectKind::None => {}
            }
            continue;
        }

        let is_negate_verb = tok.tok == Token::ActionVerb(ActionVerbToken::Negate)
            || tok.is_any_word(&["negate", "negates"]);
        if !is_negate_verb {
            continue;
        }

        let mut pre: Vec<&SpannedToken<'_>> = Vec::new();
        let mut head_idx: Option<usize> = None;
        let mut cur = idx + 1;
        while cur < len && pre.len() <= 8 {
            let t = &tokens[cur];
            if t.in_paren {
                cur += 1;
                continue;
            }
            if t.is_any_word(&["activation", "effect"]) {
                head_idx = Some(cur);
                break;
            }
            if matches!(
                t.tok,
                Token::Comma
                    | Token::Period
                    | Token::Semicolon
                    | Token::Colon
                    | Token::Conjunction(_)
            ) || t.is_any_word(&[
                "effects", "attack", "attacks", "until", "during", "for", "of", "with", "on", "in",
                "from", "to", "if", "while", "unless", "but", "then",
            ]) {
                break;
            }
            pre.push(t);
            cur += 1;
        }

        let Some(h_idx) = head_idx else {
            continue;
        };
        let head = &tokens[h_idx];
        // Singular `"effect"`: exclude genitive constructions like `"the effect of 1 monster"`.
        if !head.is_word("activation") {
            let next_non_paren = tokens[h_idx + 1..].iter().find(|t| !t.in_paren);
            if next_non_paren.is_some_and(|nt| nt.is_word("of")) {
                continue;
            }
        }

        match classify_negate_np(head, &pre) {
            NegateActivationObjectKind::ExplicitActivationOrActivatedEffect => {
                return NegateActivationObjectKind::ExplicitActivationOrActivatedEffect;
            }
            NegateActivationObjectKind::SingularEffect => {
                best = NegateActivationObjectKind::SingularEffect;
            }
            NegateActivationObjectKind::None => {}
        }
    }

    best
}

/// Returns true when `tokens` contains a card-referring possessive pronoun (`"its"`, or `"their"`
/// modifying a card/effect property rather than a player's zone or player-owned card noun).
fn has_card_possessive_anaphora(tokens: &[SpannedToken<'_>]) -> bool {
    tokens.windows(2).any(|w| {
        !w[0].in_paren
            && (w[0].is_word("its")
                || (w[0].is_word("their")
                    && !matches!(w[1].tok, Token::Zone(_))
                    && !w[1].is_any_word(&[
                        "field",
                        "hand",
                        "gy",
                        "graveyard",
                        "deck",
                        "extra",
                        "banished",
                        "banishment",
                        "pendulum",
                        "control",
                        "lp",
                        "side",
                        "own",
                        "turn",
                        "standby",
                        "end",
                        "main",
                        "draw",
                        "phase",
                        "monster",
                        "monsters",
                        "spell",
                        "spells",
                        "trap",
                        "traps",
                        "card",
                        "cards",
                    ])))
    }) || tokens
        .last()
        .is_some_and(|t| !t.in_paren && t.is_word("its"))
}

/// Returns `true` when the demonstrative phrase beginning at `idx` sits inside a comparative
/// property filter (e.g., `"with the same name as that card"`, `"lower ATK than that monster"`,
/// `"equal to that monster"`) rather than denoting the clause's own anaphoric object.
fn is_in_comparative_benchmark(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let mut prev_idx = idx;
    while prev_idx > 0 {
        prev_idx -= 1;
        if !tokens[prev_idx].in_paren {
            let prev = &tokens[prev_idx];
            if prev.is_any_word(&["as", "than"]) {
                return true;
            }
            if prev.is_word("to") {
                let mut eq_scan = prev_idx;
                let mut steps = 0usize;
                while eq_scan > 0 && steps < 3 {
                    eq_scan -= 1;
                    let et = &tokens[eq_scan];
                    if et.in_paren {
                        continue;
                    }
                    steps += 1;
                    if et.is_any_word(&["equal", "equals"]) {
                        return true;
                    }
                    if matches!(
                        et.tok,
                        Token::Comma | Token::Semicolon | Token::Colon | Token::ActionVerb(_)
                    ) {
                        break;
                    }
                }
            }
            break;
        }
    }
    let mut back = idx;
    let mut seen = 0usize;
    while back > 0 && seen < 6 {
        back -= 1;
        let bt = &tokens[back];
        if bt.in_paren {
            continue;
        }
        if matches!(
            bt.tok,
            Token::Comma | Token::Semicolon | Token::Colon | Token::Period | Token::ActionVerb(_)
        ) {
            break;
        }
        seen += 1;
        if bt.is_word("same") {
            return true;
        }
    }
    false
}

/// Returns `true` when `tokens` contains a demonstrative card-anaphoric phrase (`"that card"`,
/// `"that negated card"`, `"those monsters"`, etc.) outside of comparative property filters.
fn has_non_comparative_demonstrative_anaphora(tokens: &[SpannedToken<'_>]) -> bool {
    const DEM_SEQS: &[&[&str]] = &[
        &["that", "target"],
        &["that", "targeted"],
        &["that", "monster"],
        &["that", "card"],
        &["that", "negated", "card"],
        &["that", "negated", "monster"],
        &["that", "activated", "card"],
        &["those", "targets"],
        &["those", "targeted"],
        &["those", "monsters"],
        &["those", "cards"],
        &["that", "chosen"],
        &["the", "destroyed", "monster"],
        &["that", "destroyed", "monster"],
    ];

    for idx in 0..tokens.len() {
        if tokens[idx].in_paren {
            continue;
        }
        let matches_any = DEM_SEQS.iter().any(|seq| {
            let mut cur = idx;
            for &word in *seq {
                while cur < tokens.len() && tokens[cur].in_paren {
                    cur += 1;
                }
                if cur >= tokens.len() || !tokens[cur].is_word(word) {
                    return false;
                }
                cur += 1;
            }
            true
        });
        if matches_any && !is_in_comparative_benchmark(tokens, idx) {
            return true;
        }
    }
    false
}

/// Returns `true` when `tokens` contains card-anaphoric `"the rest"` (e.g., `"send the rest to the GY"`),
/// excluding temporal duration phrases like `"for the rest of this turn"` / `"for the rest of this Duel"`.
fn has_card_anaphoric_the_rest(tokens: &[SpannedToken<'_>]) -> bool {
    for idx in 0..tokens.len() {
        if tokens[idx].in_paren || !tokens[idx].is_word("the") {
            continue;
        }
        if !tokens
            .get(idx + 1)
            .is_some_and(|n| !n.in_paren && n.is_word("rest"))
        {
            continue;
        }
        let preceded_by_for = idx > 0 && tokens[idx - 1].is_word("for");
        let is_temporal_rest = preceded_by_for
            || (tokens
                .get(idx + 2)
                .is_some_and(|n2| !n2.in_paren && n2.is_word("of"))
                && tokens[idx + 3..(idx + 6).min(tokens.len())]
                    .iter()
                    .any(|nt| !nt.in_paren && nt.is_any_word(&["turn", "duel", "phase"])));
        if !is_temporal_rest {
            return true;
        }
    }
    false
}

fn enrich_sentence_steps_with_context(
    _raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    sent: &mut ParsedSentence,
    parent_cond: Option<&crate::types::ConditionClause>,
    effect_summons_monster: bool,
    inherited: &mut InheritedSentenceContext,
) {
    let mut sent_targets = inherited.targets;
    let mut target_gy_or_banished = inherited.target_gy_or_banished;
    let effective_cond = sent.condition.as_ref().or(parent_cond);
    let is_gy_self = inherited.is_gy_self
        || effective_cond.is_some_and(|c| c.is_gy_or_banished_self)
        || sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.banishes_self_from_gy);

    let cost_tokens_slice = sent
        .cost_or_target
        .as_ref()
        .map(|c| slice_tokens_in_span(all_tokens, c.span))
        .unwrap_or(&[]);
    let cost_view = ClauseTokenView::from_tokens(cost_tokens_slice);

    let cond_mentions_opp = effective_cond.is_some_and(|cond| {
        let c_toks = slice_tokens_in_span(all_tokens, cond.span);
        let c_view = ClauseTokenView::from_tokens(c_toks);
        c_view.has_any_word(&["opponent", "opponent's"])
            && !c_view.has_any_seq(&[&["both", "players"], &["each", "player"]])
    });
    let cond_symmetric_player = effective_cond.is_some_and(|cond| {
        let c_toks = slice_tokens_in_span(all_tokens, cond.span);
        let c_view = ClauseTokenView::from_tokens(c_toks);
        has_symmetric_player_antecedent(&c_view)
            && !c_view.has_any_word(&["opponent", "opponent's"])
    });
    let cost_symmetric_player = sent.cost_or_target.as_ref().is_some_and(|_| {
        has_symmetric_player_antecedent(&cost_view)
            && !cost_view.has_any_word(&["opponent", "opponent's"])
    });
    let mut sentence_symmetric_player_context =
        (cond_symmetric_player || cost_symmetric_player || inherited.bullet_symmetric_activator)
            && !cond_mentions_opp;

    let mut cost_target_zones: Vec<DuelZone> = inherited.target_zones.clone();
    let mut cost_target_item_class: AffectedItemClass = inherited.target_item_class;
    let mut cost_target_controller: TargetController = inherited.target_controller;
    let mut cost_target_count: Option<CountSpec> = None;
    let mut cost_has_plural_target_noun = false;

    if let Some(cost) = &mut sent.cost_or_target {
        if cost.targets {
            sent_targets = true;
            cost_target_zones.clear();
            cost_target_zones.extend_from_slice(&cost.target_zones);
            if cost.target_item_class != AffectedItemClass::Unspecified {
                cost_target_item_class = cost.target_item_class;
            }
            if cost.target_controller != TargetController::Any {
                cost_target_controller = cost.target_controller;
            }
            if let Some(t_step) = cost
                .visual_steps
                .iter()
                .find(|s| s.action == ActionKind::Target)
            {
                cost_target_count = Some(t_step.count);
                if cost_target_zones.is_empty() {
                    cost_target_zones.extend_from_slice(&t_step.from_zones);
                }
            }
            cost_has_plural_target_noun = cost_tokens_slice.iter().any(|t| {
                !t.in_paren && matches!(t.tok, Token::HeadCategory(_)) && t.is_plural_head()
            });
            if cost_target_zones
                .iter()
                .any(|z| matches!(z, DuelZone::GY | DuelZone::Banished))
            {
                target_gy_or_banished = true;
            }
        }

        for step in &mut cost.visual_steps {
            if step.from_zones.len() > 1
                && cost_tokens_slice
                    .iter()
                    .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr))
            {
                step.is_disjunctive = true;
            }
            if step.timing == StepTiming::Target && cost_target_controller != TargetController::Any
            {
                if step.affected_controller == TargetController::Any {
                    step.affected_controller = cost_target_controller;
                }
                if !step.from_controller.is_specified()
                    || step.from_controller == TargetController::AllOnField
                {
                    step.from_controller = cost_target_controller;
                }
            }
            if step.timing == StepTiming::Cost {
                match step.move_reason {
                    Some(MoveReason::Send) => {
                        if cost_view.has_zone(DuelZone::ExtraDeck)
                            && !step.from_zones.contains(&DuelZone::ExtraDeck)
                        {
                            step.from_zones.insert(0, DuelZone::ExtraDeck);
                        } else if cost_view.has_zone(DuelZone::Deck)
                            && cost_view.has_zone(DuelZone::GY)
                            && !step.from_zones.contains(&DuelZone::Deck)
                        {
                            step.from_zones.insert(0, DuelZone::Deck);
                        }
                    }
                    Some(MoveReason::Tribute)
                        if cost_view.has_any_seq(&[
                            &["opponent", "controls"],
                            &["they", "control"],
                            &["either", "field"],
                            &["on", "the", "field"],
                        ]) =>
                    {
                        step.affected_controller = TargetController::OpponentControl;
                        step.from_controller = TargetController::OpponentControl;
                        step.to_controller = TargetController::OpponentControl;
                        step.is_removal = true;
                    }
                    _ => {}
                }
                if step.action == ActionKind::PayLP {
                    if let Some(ctrl) = detect_pay_lp_subject(
                        cost_tokens_slice,
                        cond_mentions_opp,
                        sentence_symmetric_player_context,
                    ) {
                        step.affected_controller = ctrl;
                    } else if inherited.bullet_symmetric_activator {
                        step.affected_controller = TargetController::AllOnField;
                    }
                }
            }
            let step_to = step.to_controller;
            crate::query::finalize_step_controllers(
                step,
                crate::types::ClauseActor::You,
                step_to,
                false,
            );
        }
    }

    let res_mentions_main_deck = sent.resolution.mentions_main_deck;
    let sent_negates = sent.resolution.sub_clauses.iter().any(|sc| {
        sc.visual_steps
            .iter()
            .any(|st| st.action == ActionKind::Negate)
            || sc.passive_negate_scope != NegateScope::None
    });
    let sent_negates_summon = sent
        .resolution
        .sub_clauses
        .iter()
        .any(|sc| sc.visual_steps.iter().any(|st| st.negates_summon));

    let sent_tokens = slice_tokens_in_span(all_tokens, sent.span);
    let sent_view = ClauseTokenView::from_tokens(sent_tokens);
    let effect_summons_monster = effect_summons_monster
        || sent_view.starts_with_seq(&["if", "summoned", "this", "way"])
        || sent_view.has_any_seq(&[
            &["take", "control", "of"],
            &["takes", "control", "of"],
            &["gain", "control", "of"],
            &["gains", "control", "of"],
        ]);

    let mut anaphoric_source_zones = inherited.anaphoric_source_zones.clone();
    let mut anaphoric_pool_controller = inherited.anaphoric_pool_controller;
    if anaphoric_source_zones.is_empty()
        && sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.reveals_for_cost && c.target_zones.is_empty())
    {
        anaphoric_source_zones = vec![DuelZone::Hand];
        anaphoric_pool_controller = TargetController::SelfControl;
    }
    if anaphoric_source_zones.is_empty() && !sent_targets {
        if let Some(cond) = effective_cond {
            let cond_toks = slice_tokens_in_span(all_tokens, cond.span);
            let cond_view = ClauseTokenView::from_tokens(cond_toks);
            if cond_view.has_any_seq(&[
                &["are", "in", "your", "gy"],
                &["are", "all", "in", "your", "gy"],
                &["are", "in", "your", "graveyard"],
                &["sends", "it", "to", "the", "gy"],
                &["sends", "it", "to", "the", "graveyard"],
            ]) {
                anaphoric_source_zones = vec![DuelZone::GY];
                anaphoric_pool_controller = TargetController::SelfControl;
            }
        }
    }

    let (cond_is_opp_context, cond_is_monster_on_field) = effective_cond
        .map(|cond| {
            let c_toks = slice_tokens_in_span(all_tokens, cond.span);
            let c_view = ClauseTokenView::from_tokens(c_toks);
            let is_opp = cond.is_opponent_trigger
                || cond.trigger_kind == crate::types::TriggerKind::ActivationResponse
                || sent_negates
                || c_view.has_any_seq(&[
                    &["opponent's", "monster"],
                    &["opponent's", "monsters"],
                    &["opponent's", "card"],
                    &["opponent's", "cards"],
                    &["opponent", "controls"],
                    &["is", "activated"],
                    &["are", "activated"],
                ]);
            let is_mon_field = c_view.has_any_word(&["summons", "summoned"])
                || ((cond.context_item_class == AffectedItemClass::Monster
                    || c_view.has_any_word(&["monster", "monsters"]))
                    && !c_view.has_any_word(&["hand", "gy", "graveyard"])
                    && (c_view.has_any_word(&[
                        "controls", "field", "attack", "attacks", "battling", "battles",
                    ]) || c_view.has_seq(&["monster", "effect"])));
            (
                is_opp && (!cond.is_gy_or_banished_self || sent_negates),
                is_mon_field,
            )
        })
        .unwrap_or((sent_negates, false));
    let cond_delayed_phase = effective_cond.and_then(|cond| {
        let c_toks = slice_tokens_in_span(all_tokens, cond.span);
        let c_view = ClauseTokenView::from_tokens(c_toks);
        detect_delayed_phase_in_view(&c_view)
    });
    let mut sentence_opp_context = cond_is_opp_context || inherited.opp_context;
    let mut saw_any_zone_activation_negate = false;

    for sub in &mut sent.resolution.sub_clauses {
        let sub_tokens = slice_tokens_in_span(all_tokens, sub.body_span());
        let sub_view = ClauseTokenView::from_tokens(sub_tokens);
        if has_symmetric_player_antecedent(&sub_view)
            && !sub_view.has_any_word(&["opponent", "opponent's"])
        {
            sentence_symmetric_player_context = true;
        } else if sub_view.has_any_word(&["opponent", "opponent's"])
            && !has_symmetric_player_antecedent(&sub_view)
        {
            sentence_symmetric_player_context = false;
        }
        let lead_stripped_tokens = skip_leading_condition_clause(sub_tokens);
        let action_tokens = crate::chunker::strip_trailing_condition_clause(lead_stripped_tokens);
        let stripped_trailing_cond = action_tokens.len() < lead_stripped_tokens.len();
        let action_view = ClauseTokenView::from_tokens(action_tokens);
        let sub_refers_to_target = action_view.has_any_seq(&[
            &["that", "target"],
            &["that", "target's"],
            &["those", "targets"],
            &["those", "targets'"],
            &["the", "target"],
            &["the", "target's"],
            &["the", "targeted"],
        ]) || action_view.has_word("targeted");

        let targets_opponent = sent
            .cost_or_target
            .as_ref()
            .is_some_and(|c| c.targets && c.target_controller == TargetController::OpponentControl);
        if sub.polarity == ClausePolarity::SelfSummonDrawback
            && (!effect_summons_monster || targets_opponent)
        {
            sub.polarity = ClausePolarity::ActiveAction;
        }

        let sub_establishes_pool = sub_view.has_any_word(&[
            "reveal",
            "revealed",
            "look",
            "excavate",
            "excavated",
            "choose",
            "chooses",
        ]) || sub.visual_steps.iter().any(|s| {
            s.action == ActionKind::RevealOrLook
                || s.move_reason == Some(MoveReason::Excavate)
                || (s.move_reason == Some(MoveReason::AddToHand)
                    && sub_view.has_seq(&["from", "your", "deck"]))
        });

        if sub_establishes_pool {
            let explicit_pool_ctrl = sub.location_semantics.explicit_from_controller;
            if sub_view.has_any_seq(&[
                &["from", "your", "hand"],
                &["in", "your", "hand"],
                &["at", "your", "opponent's", "hand"],
                &["in", "your", "opponent's", "hand"],
                &["from", "your", "opponent's", "hand"],
                &["in", "their", "hand"],
                &["from", "their", "hand"],
            ]) || sub.visual_steps.iter().any(|s| {
                s.action == ActionKind::RevealOrLook && s.from_zones == vec![DuelZone::Hand]
            }) {
                anaphoric_source_zones = vec![DuelZone::Hand];
                anaphoric_pool_controller = if explicit_pool_ctrl.is_specified() {
                    explicit_pool_ctrl
                } else {
                    TargetController::SelfControl
                };
            } else if sub_view.has_any_seq(&[
                &["from", "your", "extra", "deck"],
                &["in", "your", "extra", "deck"],
                &["opponent's", "extra", "deck"],
                &["their", "extra", "deck"],
                &["either", "player's", "extra", "deck"],
            ]) || sub.visual_steps.iter().any(|s| {
                s.action == ActionKind::RevealOrLook && s.from_zones.contains(&DuelZone::ExtraDeck)
            }) {
                anaphoric_source_zones = vec![DuelZone::ExtraDeck];
                anaphoric_pool_controller = if explicit_pool_ctrl.is_specified() {
                    explicit_pool_ctrl
                } else if sub_view.has_any_seq(&[
                    &["opponent's", "extra", "deck"],
                    &["their", "extra", "deck"],
                ]) || sub.visual_steps.iter().any(|s| {
                    s.action == ActionKind::RevealOrLook
                        && s.from_controller == TargetController::OpponentControl
                }) {
                    TargetController::OpponentControl
                } else {
                    TargetController::SelfControl
                };
            } else if sub_view.has_any_seq(&[
                &["from", "your", "deck"],
                &["of", "your", "deck"],
                &["from", "their", "deck"],
                &["in", "their", "deck"],
                &["of", "your", "opponent's", "deck"],
                &["from", "your", "opponent's", "deck"],
            ]) || sub.visual_steps.iter().any(|s| {
                s.move_reason == Some(MoveReason::Excavate)
                    || (s.action == ActionKind::RevealOrLook
                        && s.from_zones.contains(&DuelZone::Deck))
            }) {
                anaphoric_source_zones = vec![DuelZone::Deck];
                anaphoric_pool_controller = if explicit_pool_ctrl.is_specified() {
                    explicit_pool_ctrl
                } else if sub_view.has_any_seq(&[
                    &["from", "their", "deck"],
                    &["in", "their", "deck"],
                    &["of", "your", "opponent's", "deck"],
                    &["from", "your", "opponent's", "deck"],
                ]) {
                    TargetController::OpponentControl
                } else {
                    TargetController::SelfControl
                };
            } else if sub_view.has_any_seq(&[
                &["from", "your", "gy"],
                &["from", "your", "graveyard"],
                &["are", "in", "your", "gy"],
                &["are", "in", "your", "graveyard"],
            ]) {
                anaphoric_source_zones = vec![DuelZone::GY];
                anaphoric_pool_controller = TargetController::SelfControl;
            }
        }

        let has_opp_board_target_in_cleanup = sub_view.has_any_seq(&[
            &["opponent", "controls"],
            &["opponent's", "field"],
            &["opponent's", "monster"],
            &["opponent's", "monsters"],
            &["opponent's", "card"],
            &["opponent's", "cards"],
            &["all", "monsters"],
            &["all", "cards"],
        ]);
        let has_end_or_battle_phase_timing = sub_view.has_any_seq(&[
            &["end", "phase"],
            &["end", "of", "the", "battle", "phase"],
            &["end", "of", "this", "turn"],
        ]);
        let has_anaphoric_cleanup_verb = sub_view.has_any_seq(&[
            &["destroy", "it"],
            &["destroy", "them"],
            &["destroy", "that", "monster"],
            &["destroy", "those", "monsters"],
            &["banish", "it"],
            &["banish", "them"],
            &["banish", "that", "monster"],
            &["banish", "those", "monsters"],
            &["send", "it", "to", "the", "gy"],
            &["send", "them", "to", "the", "gy"],
            &["send", "that", "monster", "to", "the", "gy"],
            &["return", "it", "to", "the"],
            &["return", "them", "to", "the"],
            &["return", "that", "monster", "to", "the"],
            &["shuffle", "it", "into", "the"],
            &["shuffle", "them", "into", "the"],
        ]);
        let is_self_summon_cleanup = (effect_summons_monster
            && !has_opp_board_target_in_cleanup
            && (sub_view.has_any_seq(&[
                &["when", "it", "leaves", "the", "field"],
                &["when", "they", "leave", "the", "field"],
                &["when", "this", "card", "leaves", "the", "field"],
                &["by", "this", "effect"],
                &["but", "banish", "it"],
                &["but", "banish", "them"],
                &["but", "destroy", "it"],
                &["but", "destroy", "them"],
                &["they", "are", "destroyed"],
                &["it", "is", "destroyed"],
                &["they", "are", "banished"],
                &["it", "is", "banished"],
                &["it", "is", "returned"],
                &["they", "are", "returned"],
                &["it", "returns", "to", "the"],
                &["they", "return", "to", "the"],
                &["it", "is", "sent", "to", "the", "gy"],
                &["they", "are", "sent", "to", "the", "gy"],
                &["that", "special", "summoned", "monster"],
                &[
                    "summoned", "monster", "to", "the", "gy", "during", "the", "end", "phase",
                ],
            ]) || (has_end_or_battle_phase_timing && has_anaphoric_cleanup_verb)))
            || (effect_summons_monster
                && sub_view.starts_with_seq(&["destroy", "this", "card", "during"])
                && sub_view.has_seq(&["after", "activation"]))
            || (has_end_or_battle_phase_timing
                && sub_view.has_seq(&["placed", "by", "this", "effect"])
                && has_anaphoric_cleanup_verb)
            || sub_view.starts_with_seq(&[
                "when", "this", "card", "leaves", "the", "field", ",", "destroy",
            ])
            || sub_view.starts_with_seq(&[
                "when", "this", "card", "leaves", "the", "field", ",", "banish",
            ])
            || sub_view.starts_with_seq(&[
                "when", "it", "leaves", "the", "field", ",", "destroy", "this", "card",
            ])
            || sub_view.starts_with_seq(&[
                "when", "it", "leaves", "the", "field", ",", "banish", "this", "card",
            ])
            || sub_view.starts_with_seq(&[
                "when", "that", "monster", "leaves", "the", "field", ",", "destroy", "this", "card",
            ])
            || sub_view.starts_with_seq(&[
                "when",
                "that",
                "monster",
                "is",
                "destroyed",
                ",",
                "destroy",
                "this",
                "card",
            ])
            || sub_view.starts_with_seq(&[
                "when",
                "the",
                "equipped",
                "monster",
                "is",
                "destroyed",
                ",",
                "destroy",
                "this",
                "card",
            ])
            || sub_view.starts_with_seq(&[
                "when", "the", "equipped", "monster", "leaves", "the", "field", ",", "destroy",
                "this", "card",
            ]);

        let is_pure_self_disposition = (sub_view.has_any_seq(&[
            &["destroy", "this", "card"],
            &["banish", "this", "card"],
            &["return", "this", "card"],
            &["send", "this", "card"],
            &["shuffle", "this", "card"],
            &["place", "this", "card"],
            &["destroy", "this", "monster"],
            &["banish", "this", "monster"],
            &["send", "this", "monster"],
            &["return", "this", "monster"],
            &["shuffle", "the", "rest"],
        ]) || ((sub_view.has_self_ref()
            || sub_view.starts_with_seq(&["if", "you", "cannot", ","])
            || effective_cond.is_some_and(|c| {
                let c_toks = slice_tokens_in_span(all_tokens, c.span);
                let c_view = ClauseTokenView::from_tokens(c_toks);
                c_view.has_self_ref()
                    && !c_view.has_any_word(&[
                        "opponent",
                        "opponent's",
                        "monster",
                        "monsters",
                        "target",
                        "targets",
                    ])
            }))
            && !sent_targets
            && sub_view.has_any_seq(&[
                &["banish", "it"],
                &["destroy", "it"],
                &["send", "it"],
                &["return", "it"],
                &["shuffle", "it"],
                &["place", "it"],
            ])))
            && !sub_view.has_any_word(&["opponent", "opponent's", "all"])
            && !sub_view.has_any_seq(&[
                &["and", "1"],
                &["both", "this"],
                &["also", "any"],
                &["and", "any"],
            ]);

        let is_card_anaphoric = (sub.location_semantics.is_anaphoric_object
            && !sub_view.has_self_ref())
            || sub_view.has_any_word(&["it", "them", "both", "revealed", "excavated"])
            || sub_tokens.windows(2).any(|w| {
                !w[0].in_paren && w[0].tok == Token::AllKw && matches!(w[1].tok, Token::Number(_))
            })
            || (sent_targets && sub_view.has_seq(&["your", "monster"]))
            || (!sub_view.has_self_ref() && sub_view.has_seq(&["by", "this", "effect"]))
            || has_non_comparative_demonstrative_anaphora(sub_tokens)
            || has_card_anaphoric_the_rest(sub_tokens)
            || sub_view.has_any_seq(&[
                &["the", "targeted"],
                &["the", "chosen"],
                &["all", "3"],
                &["all", "of", "them"],
                &["1", "of", "them"],
                &["1", "of", "those"],
                &["any", "number", "of", "them"],
                &["the", "remaining"],
                &["the", "other"],
                &["card", "you", "drew"],
                &["cards", "you", "drew"],
                &["drawn", "card"],
                &["excavated", "card"],
                &["excavated", "cards"],
                &["revealed", "card"],
                &["revealed", "cards"],
            ]);
        let is_anaphoric = is_card_anaphoric || sub_view.has_seq(&["the", "rest"]);
        let is_plural_anaphoric = sub_view.has_any_word(&["them", "both"])
            || (sub.location_semantics.is_anaphoric_object && sub_view.has_word("those"))
            || sub_view.has_any_seq(&[
                &["those", "targets"],
                &["those", "targeted"],
                &["those", "monsters"],
                &["those", "cards"],
            ]);

        let affects_opponent_or_generic_field = (sub_view
            .has_any_word(&["opponent", "opponent's"])
            && !sub_view.has_seq(&["from", "your", "hand"]))
            || (sub_view.has_seq(&["on", "the", "field"])
                && !sub_view.has_seq(&["this", "card's", "on", "the", "field"]))
            || sub_view.has_any_seq(&[
                &["either", "field"],
                &["from", "the", "field"],
                &["field", "and/or", "gys"],
                &["field", "or", "gy"],
                &["attacking", "monster"],
            ])
            || (sent_targets
                && (cost_view.has_any_word(&["opponent", "opponent's"])
                    || cost_view.has_seq(&["on", "the", "field"])));

        let explicit_own_hand_or_deck = action_view.has_any_seq(&[
            &["from", "your", "hand"],
            &["from", "your", "deck"],
            &["from", "your", "extra", "deck"],
        ]) && !action_view
            .has_any_seq(&[&["opponent's", "hand"], &["their", "hand"]]);

        let has_generic_on_the_field = action_view.has_seq(&["on", "the", "field"])
            && !action_view.has_any_seq(&[
                &["your", "monsters", "on", "the", "field"],
                &["this", "card's", "on", "the", "field"],
                &["while", "this", "card", "is", "on", "the", "field"],
            ]);

        let targets_field_or_opp = is_anaphoric
            && sent_targets
            && matches!(
                cost_target_controller,
                TargetController::OpponentControl
                    | TargetController::AllOnField
                    | TargetController::Either
            );

        let explicit_own_anaphoric_target = action_view.has_any_seq(&[
            &["that", "card", "you", "control"],
            &["that", "monster", "you", "control"],
            &["those", "cards", "you", "control"],
            &["those", "monsters", "you", "control"],
        ]);

        let sub_only_own_cards = explicit_own_hand_or_deck
            || explicit_own_anaphoric_target
            || (!targets_field_or_opp
                && !has_generic_on_the_field
                && action_view.has_any_seq(&[
                    &["you", "control"],
                    &["cards", "you", "control"],
                    &["in", "your", "pendulum", "zone"],
                    &["in", "your", "pendulum", "zones"],
                    &["in", "your", "spell"],
                    &["in", "your", "hand"],
                    &["of", "your", "deck"],
                    &["into", "your", "deck"],
                    &["from", "your", "gy"],
                    &["in", "your", "gy"],
                    &["from", "your", "graveyard"],
                    &["in", "your", "graveyard"],
                    &["from", "your", "monsters", "on", "the", "field"],
                    &["card", "you", "drew"],
                    &["cards", "you", "drew"],
                    &["drawn", "card"],
                ])
                && !action_view.has_any_word(&["opponent", "opponent's"]));

        let cost_only_own_cards = !targets_field_or_opp
            && !has_generic_on_the_field
            && !affects_opponent_or_generic_field
            && !action_view.has_any_word(&["opponent", "opponent's"])
            && (cost_target_controller == TargetController::SelfControl
                || cost_view.has_any_seq(&[
                    &["you", "control"],
                    &["cards", "you", "control"],
                    &["in", "your", "gy"],
                    &["in", "your", "graveyard"],
                    &["in", "your", "pendulum", "zone"],
                    &["in", "your", "pendulum", "zones"],
                ]));

        let only_own_cards = sub_only_own_cards || cost_only_own_cards;
        let explicit_sub_sources = if stripped_trailing_cond {
            infer_source_zones(action_tokens, &[])
        } else {
            infer_source_zones(sub_tokens, &[])
        };
        if stripped_trailing_cond {
            let action_chunk = crate::chunker::chunk_sub_clause(action_tokens);
            let action_sem =
                action_chunk.resolve_location_semantics(action_tokens, action_tokens, false);
            sub.location_semantics.explicit_from_controller = action_sem.explicit_from_controller;
        }
        let sub_has_negated_card_anaphoric_object = !sub_refers_to_target
            && !explicit_own_anaphoric_target
            && !explicit_own_hand_or_deck
            && explicit_sub_sources.is_empty()
            && !is_self_summon_cleanup
            && !is_pure_self_disposition
            && sub.location_semantics.explicit_from_controller != TargetController::SelfCard
            && (is_card_anaphoric || sub.location_semantics.is_anaphoric_object);
        let sub_is_any_zone_negate_followup =
            saw_any_zone_activation_negate && sub_has_negated_card_anaphoric_object;

        if (is_anaphoric
            || sub.location_semantics.is_anaphoric_object
            || sub_view.has_any_word(&["its", "their"]))
            && !is_self_summon_cleanup
            && (!sub_only_own_cards || sub_is_any_zone_negate_followup)
            && !sub
                .location_semantics
                .explicit_from_controller
                .is_specified()
        {
            if sub_is_any_zone_negate_followup {
                sub.location_semantics.explicit_from_controller = TargetController::OpponentControl;
            } else if cost_target_controller.is_specified() {
                sub.location_semantics.explicit_from_controller = cost_target_controller;
            } else if anaphoric_pool_controller.is_specified() {
                sub.location_semantics.explicit_from_controller = anaphoric_pool_controller;
            } else if sentence_opp_context {
                sub.location_semantics.explicit_from_controller = TargetController::OpponentControl;
            }
        }

        let sub_steps_len = sub.visual_steps.len();
        let sub_has_copy_effect = sub_steps_len > 1
            && sub.visual_steps.first().is_some_and(|s| {
                s.action == ActionKind::CopyOrChangeProperty
                    && s.sub_detail == SubActionDetail::CopyEffect
            });
        if sub
            .visual_steps
            .iter()
            .any(|s| s.move_reason == Some(MoveReason::AddToHand))
        {
            sub.is_deck_search = false;
            sub.is_grave_banish_recovery = false;
        }
        for (step_idx, step) in sub.visual_steps.iter_mut().enumerate() {
            if step.timing != StepTiming::Resolution {
                continue;
            }
            let is_inner_quote_step = sub_has_copy_effect && step_idx > 0;

            if !is_inner_quote_step
                && is_pure_self_disposition
                && matches!(
                    step.move_reason,
                    Some(
                        MoveReason::Destroy
                            | MoveReason::Banish
                            | MoveReason::Send
                            | MoveReason::Return
                    )
                )
            {
                step.targets_self = true;
                if step.move_reason == Some(MoveReason::Return)
                    && !is_gy_self
                    && step.from_zones == vec![DuelZone::Field, DuelZone::GY]
                {
                    step.from_zones = vec![DuelZone::Field];
                }
            }

            if !is_inner_quote_step
                && step.targets_self
                && explicit_sub_sources.is_empty()
                && step.from_zones == vec![DuelZone::Hand, DuelZone::Deck, DuelZone::GY]
            {
                let cond_slice = effective_cond
                    .map(|c| slice_tokens_in_span(all_tokens, c.span))
                    .unwrap_or(&[]);
                let lead_cond_len = sub_tokens.len().saturating_sub(lead_stripped_tokens.len());
                let lead_cond_slice = &sub_tokens[..lead_cond_len];
                let has_cond_zone = |z: DuelZone| -> bool {
                    cond_slice
                        .iter()
                        .any(|t| !t.in_paren && t.tok == Token::Zone(z))
                        || lead_cond_slice
                            .iter()
                            .any(|t| !t.in_paren && t.tok == Token::Zone(z))
                };
                if has_cond_zone(DuelZone::MonsterZone) {
                    step.from_zones = vec![DuelZone::MonsterZone];
                } else if is_gy_self || has_cond_zone(DuelZone::GY) {
                    step.from_zones = vec![DuelZone::GY];
                } else if has_cond_zone(DuelZone::ExtraDeck) {
                    step.from_zones = vec![DuelZone::ExtraDeck];
                } else if has_cond_zone(DuelZone::Banished) {
                    step.from_zones = vec![DuelZone::Banished];
                } else if has_cond_zone(DuelZone::SpellTrapZone) {
                    step.from_zones = vec![DuelZone::SpellTrapZone];
                } else {
                    step.from_zones = vec![DuelZone::Field];
                }
            }

            if is_anaphoric && step.item_class == AffectedItemClass::AnyCard {
                if cost_target_item_class != AffectedItemClass::Unspecified {
                    step.item_class = cost_target_item_class;
                } else if let Some(cond) = effective_cond {
                    let is_summon_or_st_activation = cond.context_item_class
                        == AffectedItemClass::SpellTrap
                        && (sub_view.has_seq(&["that", "card"])
                            || sub_view.has_any_word(&["it", "them"]))
                        && sent_negates_summon;
                    if cond.context_item_class != AffectedItemClass::Unspecified
                        && !is_summon_or_st_activation
                    {
                        step.item_class = cond.context_item_class;
                    }
                }
            }

            if !is_inner_quote_step
                && is_anaphoric
                && explicit_sub_sources.is_empty()
                && !step.targets_self
                && !step.summon_mechanic.is_extra_deck_summon()
                && !(step.move_reason == Some(MoveReason::Equip)
                    && sub_view.has_seq(&["with", "this", "card"]))
                && matches!(
                    step.move_reason,
                    Some(
                        MoveReason::SpecialSummon
                            | MoveReason::AddToHand
                            | MoveReason::Set
                            | MoveReason::Banish
                            | MoveReason::Destroy
                            | MoveReason::Return
                            | MoveReason::Send
                            | MoveReason::Attach
                            | MoveReason::Equip
                    )
                )
            {
                let has_explicit_deck_or_ed = explicit_sub_sources
                    .iter()
                    .any(|z| matches!(z, DuelZone::Deck | DuelZone::ExtraDeck));
                let refers_to_chosen_pool =
                    sub_view.has_any_seq(&[&["the", "chosen"], &["that", "chosen"]]);
                if !anaphoric_source_zones.is_empty()
                    && (refers_to_chosen_pool
                        || step.from_zones.is_empty()
                        || step.from_zones == vec![DuelZone::Hand, DuelZone::Field]
                        || step.from_zones == vec![DuelZone::Hand, DuelZone::Deck, DuelZone::GY]
                        || step.from_zones == vec![DuelZone::Hand]
                        || (step.summon_mechanic == SummonMechanic::Pendulum
                            && step.from_zones == vec![DuelZone::Hand, DuelZone::ExtraDeck])
                        || (step.from_zones == vec![DuelZone::Field]
                            && !sub_view.has_any_word(&["field", "controls"]))
                        || (step.from_zones == vec![DuelZone::Field, DuelZone::GY]
                            && !sub_view.has_any_word(&["field", "controls", "gy", "graveyard"])))
                {
                    step.from_zones = anaphoric_source_zones.clone();
                } else if !cost_target_zones.is_empty() && !has_explicit_deck_or_ed {
                    step.from_zones = cost_target_zones.clone();
                }
            }

            if sub_view.has_any_seq(&[
                &["card", "you", "drew"],
                &["cards", "you", "drew"],
                &["drawn", "card"],
            ]) {
                step.from_zones = vec![DuelZone::Hand];
            }

            if is_plural_anaphoric && step.count == CountSpec::Exact(1) {
                if let Some(tc) = cost_target_count {
                    if tc != CountSpec::Exact(1) {
                        step.count = tc;
                    } else if cost_has_plural_target_noun {
                        step.is_plural_anaphora = true;
                    }
                } else if cost_has_plural_target_noun {
                    step.is_plural_anaphora = true;
                }
            }

            let is_mass_wipe = step.count == CountSpec::All
                || (!matches!(step.count, CountSpec::Exact(_))
                    && sub_view.has_any_seq(&[
                        &["destroy", "all"],
                        &["banish", "all"],
                        &["send", "all"],
                        &["return", "all"],
                        &["shuffle", "all"],
                        &["as", "many"],
                        &["all", "other"],
                        &["all", "monsters", "your", "opponent", "controls"],
                        &["all", "spells", "and", "traps"],
                        &["all", "cards", "your", "opponent", "controls"],
                        &["control", "the", "same", "number", "of", "cards"],
                    ]));

            match step.action {
                ActionKind::Negate => {
                    let opponent_after_but = match sub_view
                        .words()
                        .iter()
                        .position(|w| w.eq_ignore_ascii_case("but"))
                    {
                        Some(b_idx) => sub_view.words()[b_idx + 1..].iter().any(|w| {
                            w.eq_ignore_ascii_case("opponent")
                                || w.eq_ignore_ascii_case("opponent's")
                        }),
                        None => sub_view.has_any_word(&["opponent", "opponent's"]),
                    };
                    if sub_view.has_any_seq(&[
                        &["negate", "the", "attack"],
                        &["negate", "that", "attack"],
                        &["negate", "its", "attack"],
                    ]) {
                        step.negate_scope = NegateScope::Attack;
                    } else if effect_summons_monster
                        && !targets_opponent
                        && !opponent_after_but
                        && sub_view.has_any_seq(&[
                            &["negate", "its", "effects"],
                            &["negate", "their", "effects"],
                            &["negate", "that", "monster's", "effects"],
                            &["its", "effects", "are", "negated"],
                            &["their", "effects", "are", "negated"],
                            &["that", "monster's", "effects", "are", "negated"],
                            &["those", "monsters'", "effects", "are", "negated"],
                            &["has", "its", "effects", "negated"],
                            &["have", "their", "effects", "negated"],
                            &["with", "its", "effects", "negated"],
                            &["with", "their", "effects", "negated"],
                            &["in", "your", "pendulum", "zones", "are", "negated"],
                        ])
                    {
                        step.is_self_summon_drawback = true;
                        step.negate_scope = NegateScope::MonsterEffect;
                    } else {
                        step.negate_scope = resolve_negate_scope(
                            &sub_view,
                            effective_cond,
                            sent.cost_or_target.as_ref(),
                        );
                    }
                    if !step.is_self_summon_drawback && step.from_zones == vec![DuelZone::Field] {
                        if !explicit_sub_sources.is_empty() {
                            step.from_zones = explicit_sub_sources.clone();
                        } else if (is_anaphoric || sub_view.has_any_word(&["its", "their"]))
                            && !cost_target_zones.is_empty()
                        {
                            step.from_zones = cost_target_zones.clone();
                        } else if cond_is_monster_on_field
                            && step.item_class == AffectedItemClass::Monster
                        {
                            step.from_zones = vec![DuelZone::MonsterZone];
                        }
                    }
                    if !step.is_self_summon_drawback
                        && !is_self_summon_cleanup
                        && !sub_only_own_cards
                        && (!step.from_controller.is_specified()
                            || (step.from_controller == TargetController::AllOnField
                                && !has_generic_on_the_field))
                        && (sentence_opp_context
                            || cost_target_controller == TargetController::OpponentControl
                            || anaphoric_pool_controller == TargetController::OpponentControl)
                    {
                        step.from_controller = TargetController::OpponentControl;
                    }

                    let act_cond_scope = effective_cond
                        .map(|cond| {
                            let c_toks = slice_tokens_in_span(all_tokens, cond.span);
                            classify_activation_condition(cond, c_toks)
                        })
                        .unwrap_or(ActivationConditionScope::NotActivationEvent);
                    let neg_obj_kind = classify_negate_activation_object(action_tokens);
                    let is_explicit_activation_negate = step.negates_activation
                        || neg_obj_kind
                            == NegateActivationObjectKind::ExplicitActivationOrActivatedEffect;
                    let is_activation_negate_clause = is_explicit_activation_negate
                        || neg_obj_kind == NegateActivationObjectKind::SingularEffect;
                    let sub_has_zone_restriction = !explicit_sub_sources.is_empty()
                        || action_view.has_any_seq(&[
                            &["on", "the", "field"],
                            &["on", "either", "field"],
                            &["you", "control"],
                            &["opponent", "controls"],
                            &["they", "control"],
                            &["face-up", "monster"],
                            &["face-up", "monsters"],
                            &["face-up", "card"],
                            &["face-up", "cards"],
                        ]);
                    if !is_inner_quote_step
                        && !step.is_self_summon_drawback
                        && !step.targets_self
                        && step.negate_scope != NegateScope::Attack
                        && (!sent_targets || is_explicit_activation_negate)
                        && !sub_refers_to_target
                        && act_cond_scope == ActivationConditionScope::Unrestricted
                        && is_activation_negate_clause
                        && !sub_has_zone_restriction
                    {
                        step.is_any_zone_activation = true;
                        saw_any_zone_activation_negate = true;
                    }
                }
                ActionKind::Move => {
                    let Some(reason) = step.move_reason else {
                        continue;
                    };

                    if !is_inner_quote_step
                        && reason == MoveReason::Send
                        && !matches!(
                            step.from_controller,
                            TargetController::OpponentControl | TargetController::Either
                        )
                        && !matches!(
                            anaphoric_pool_controller,
                            TargetController::OpponentControl | TargetController::Either
                        )
                        && (step.from_zones.iter().any(|z| {
                            matches!(z, DuelZone::Hand | DuelZone::Deck | DuelZone::ExtraDeck)
                        }) || sub_view.has_any_seq(&[
                            &["from", "your", "hand"],
                            &["from", "your", "deck"],
                            &["from", "your", "extra", "deck"],
                            &["you", "control"],
                        ]))
                    {
                        step.affected_controller = TargetController::SelfControl;
                    }

                    let only_gy_or_banished_source = !step.from_zones.is_empty()
                        && !step.from_zones.iter().any(|z| {
                            matches!(
                                z,
                                DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                            )
                        });
                    let is_negation_followup_destroy = sent_negates
                        && !sent_targets
                        && matches!(reason, MoveReason::Destroy | MoveReason::Banish)
                        && !sub_view.has_any_seq(&[
                            &["opponent", "controls"],
                            &["on", "the", "field"],
                            &["all", "other"],
                        ]);

                    let is_step_field_or_opp_removal = !sent.is_destruction_replacement
                        && !sub.is_floodgate
                        && !step.is_self_summon_drawback
                        && !is_self_summon_cleanup
                        && !is_pure_self_disposition
                        && !only_own_cards
                        && !only_gy_or_banished_source
                        && !is_negation_followup_destroy
                        && (affects_opponent_or_generic_field
                            || sent_targets
                            || step.from_zones.iter().any(|z| {
                                matches!(
                                    z,
                                    DuelZone::Field
                                        | DuelZone::MonsterZone
                                        | DuelZone::SpellTrapZone
                                )
                            }));

                    if sub_only_own_cards
                        && !(saw_any_zone_activation_negate
                            && !is_inner_quote_step
                            && !step.targets_self
                            && !step.is_self_summon_drawback
                            && sub_has_negated_card_anaphoric_object)
                    {
                        step.affected_controller = TargetController::SelfControl;
                    }

                    match reason {
                        MoveReason::Draw => {
                            if !is_inner_quote_step {
                                if sub.location_semantics.actor == crate::types::ClauseActor::Both
                                    || step.from_controller.is_either_or_both()
                                {
                                    step.affected_controller = TargetController::AllOnField;
                                    step.from_controller = TargetController::AllOnField;
                                    step.to_controller = TargetController::AllOnField;
                                } else if sub.location_semantics.actor
                                    == crate::types::ClauseActor::Opponent
                                    || step.from_controller == TargetController::OpponentControl
                                {
                                    step.affected_controller = TargetController::OpponentControl;
                                    step.from_controller = TargetController::OpponentControl;
                                    step.to_controller = TargetController::OpponentControl;
                                } else {
                                    step.affected_controller = TargetController::SelfControl;
                                }
                            }
                        }
                        MoveReason::AddToHand => {
                            let is_opp_add_to_hand = !is_inner_quote_step
                                && (step.to_controller == TargetController::OpponentControl
                                    || step.affected_controller
                                        == TargetController::OpponentControl
                                    || (sub.location_semantics.actor
                                        == crate::types::ClauseActor::Opponent
                                        && step.to_controller != TargetController::SelfControl
                                        && sub.location_semantics.explicit_to_controller
                                            != TargetController::SelfControl));
                            if is_opp_add_to_hand {
                                step.affected_controller = TargetController::OpponentControl;
                                if step.targets_self && is_gy_self && step.from_zones.is_empty() {
                                    step.from_zones.push(DuelZone::GY);
                                }
                                if step.from_zones.is_empty() {
                                    if !explicit_sub_sources.is_empty() {
                                        step.from_zones = explicit_sub_sources.clone();
                                    } else if !anaphoric_source_zones.is_empty()
                                        && !step.targets_self
                                    {
                                        step.from_zones = anaphoric_source_zones.clone();
                                    } else if target_gy_or_banished && !step.targets_self {
                                        step.from_zones.push(DuelZone::GY);
                                    } else {
                                        step.from_zones.push(DuelZone::Deck);
                                    }
                                }
                            } else if step.sub_detail == SubActionDetail::AddToExtraDeckFaceUp
                                || step.to_zone == Some(DuelZone::ExtraDeck)
                            {
                                step.affected_controller = TargetController::SelfControl;
                                sub.is_deck_search = false;
                            } else {
                                step.affected_controller = TargetController::SelfControl;
                                if step.targets_self && is_gy_self && step.from_zones.is_empty() {
                                    step.from_zones.push(DuelZone::GY);
                                }
                                if step.from_zones.is_empty() {
                                    let lead_cond_len =
                                        sub_tokens.len().saturating_sub(lead_stripped_tokens.len());
                                    let lead_cond_view =
                                        ClauseTokenView::from_tokens(&sub_tokens[..lead_cond_len]);
                                    let eff_cond_view = effective_cond.map(|c| {
                                        ClauseTokenView::from_tokens(slice_tokens_in_span(
                                            all_tokens, c.span,
                                        ))
                                    });
                                    if !explicit_sub_sources.is_empty() {
                                        step.from_zones = explicit_sub_sources.clone();
                                    } else if !anaphoric_source_zones.is_empty()
                                        && !step.targets_self
                                    {
                                        step.from_zones = anaphoric_source_zones.clone();
                                    } else if (target_gy_or_banished && !step.targets_self)
                                        || (is_anaphoric
                                            && (lead_cond_view.has_any_seq(&[
                                                &["in", "your", "gy"],
                                                &["in", "your", "graveyard"],
                                            ]) || eff_cond_view.as_ref().is_some_and(|cv| {
                                                cv.has_any_seq(&[
                                                    &["to", "your", "gy"],
                                                    &["to", "your", "graveyard"],
                                                    &["in", "your", "gy"],
                                                    &["in", "your", "graveyard"],
                                                ])
                                            })))
                                    {
                                        step.from_zones.push(DuelZone::GY);
                                    } else if is_anaphoric
                                        && eff_cond_view.as_ref().is_some_and(|cv| {
                                            cv.has_seq(&["to", "your", "extra", "deck"])
                                        })
                                    {
                                        step.from_zones.push(DuelZone::ExtraDeck);
                                    } else if !sub_view.has_zone(DuelZone::ExtraDeck) {
                                        step.from_zones.push(DuelZone::Deck);
                                    }
                                }
                                let has_gy_or_ban = (step.from_zones.contains(&DuelZone::GY)
                                    || step.from_zones.contains(&DuelZone::Banished))
                                    && !sub_view.has_seq(&["number", "of", "cards", "banished"]);
                                let has_ed_source = step.from_zones.contains(&DuelZone::ExtraDeck)
                                    || step.from_zones.contains(&DuelZone::XyzMaterial);
                                let has_deck = step.from_zones.contains(&DuelZone::Deck)
                                    || (res_mentions_main_deck
                                        && step.from_zones.is_empty()
                                        && !has_gy_or_ban
                                        && !target_gy_or_banished
                                        && !sub_view.has_zone(DuelZone::ExtraDeck));
                                if has_deck {
                                    sub.is_deck_search = true;
                                    if !step.from_zones.contains(&DuelZone::Deck) {
                                        step.from_zones.insert(0, DuelZone::Deck);
                                    }
                                }
                                if has_gy_or_ban
                                    || has_ed_source
                                    || (target_gy_or_banished && !has_deck && !has_ed_source)
                                {
                                    sub.is_grave_banish_recovery = true;
                                    if !has_ed_source
                                        && !step.from_zones.contains(&DuelZone::GY)
                                        && !step.from_zones.contains(&DuelZone::Banished)
                                    {
                                        step.from_zones.push(DuelZone::GY);
                                    }
                                }
                            }
                        }
                        MoveReason::SpecialSummon => {
                            let is_anaphoric_ss = sub_view.has_any_seq(&[
                                &["special", "summon", "it"],
                                &["special", "summon", "that"],
                                &["special", "summon", "them"],
                                &["special", "summon", "those"],
                                &["special", "summon", "both"],
                                &["special", "summon", "all", "of", "them"],
                                &["special", "summon", "1", "of", "them"],
                                &["special", "summon", "1", "of", "those"],
                                &["special", "summon", "any", "number", "of", "them"],
                                &["special", "summon", "the", "destroyed", "monster"],
                                &["special", "summon", "that", "destroyed", "monster"],
                                &["special", "summon", "your", "monster"],
                            ]);
                            let has_default_ss_zones = step.from_zones == vec![DuelZone::Hand]
                                || (step.summon_mechanic == SummonMechanic::Pendulum
                                    && step.from_zones
                                        == vec![DuelZone::Hand, DuelZone::ExtraDeck]);
                            if is_anaphoric_ss
                                && !cost_target_zones.is_empty()
                                && has_default_ss_zones
                            {
                                step.from_zones = cost_target_zones.clone();
                            } else if is_anaphoric_ss
                                && !anaphoric_source_zones.is_empty()
                                && has_default_ss_zones
                            {
                                step.from_zones = anaphoric_source_zones.clone();
                            } else if is_anaphoric_ss
                                && is_gy_self
                                && !sent_targets
                                && has_default_ss_zones
                            {
                                step.targets_self = true;
                                step.from_zones = vec![DuelZone::GY];
                            } else if is_anaphoric_ss
                                && !sent_targets
                                && has_default_ss_zones
                                && effective_cond.is_some_and(|c| {
                                    c.trigger_kind == crate::types::TriggerKind::GyOrBanishEvent
                                })
                            {
                                step.from_zones = vec![DuelZone::GY];
                            }

                            let is_reborn = !step.summon_mechanic.is_extra_deck_summon()
                                && step.summon_mechanic != SummonMechanic::Token
                                && (step.from_zones.contains(&DuelZone::GY)
                                    || step.from_zones.contains(&DuelZone::Banished)
                                    || (target_gy_or_banished && is_anaphoric_ss)
                                    || (is_gy_self && step.targets_self));
                            if is_reborn
                                && !step.from_zones.contains(&DuelZone::GY)
                                && !step.from_zones.contains(&DuelZone::Banished)
                            {
                                step.from_zones.push(DuelZone::GY);
                            }
                            if step.uses_opponent_field_as_material {
                                step.is_removal = true;
                                sub.is_tribute_removal = true;
                            }
                        }
                        MoveReason::Set => {
                            if sub_view.has_zone(DuelZone::Deck)
                                || step.from_zones.contains(&DuelZone::Deck)
                                || (res_mentions_main_deck
                                    && sub_view.has_seq(&["from", "your", "deck"]))
                            {
                                sub.is_direct_st_set = true;
                            }
                        }
                        MoveReason::Send => {
                            if step.to_zone == Some(DuelZone::GY)
                                && !step.targets_self
                                && sub_steps_len == 1
                            {
                                if sub_view.has_zone(DuelZone::ExtraDeck)
                                    && !step.from_zones.contains(&DuelZone::ExtraDeck)
                                {
                                    step.from_zones.insert(0, DuelZone::ExtraDeck);
                                }
                                if sub_view.has_zone(DuelZone::Deck)
                                    && !step.from_zones.contains(&DuelZone::Deck)
                                {
                                    step.from_zones.insert(0, DuelZone::Deck);
                                }
                            }
                            if is_step_field_or_opp_removal {
                                step.is_removal = true;
                            } else if is_self_summon_cleanup {
                                step.is_self_summon_drawback = true;
                            }
                        }
                        MoveReason::Destroy | MoveReason::Banish | MoveReason::Return => {
                            let has_field_source = step.from_zones.iter().any(|z| {
                                matches!(
                                    z,
                                    DuelZone::Field
                                        | DuelZone::MonsterZone
                                        | DuelZone::SpellTrapZone
                                )
                            });
                            if reason == MoveReason::Return
                                && step.to_zone == Some(DuelZone::Hand)
                                && (action_view.has_any_seq(&[
                                    &["from", "your", "gy"],
                                    &["in", "your", "gy"],
                                    &["from", "your", "graveyard"],
                                ]) || (target_gy_or_banished
                                    && cost_target_controller != TargetController::OpponentControl
                                    && !cost_view
                                        .has_any_seq(&[&["their", "gy"], &["opponent's", "gy"]])
                                    && !action_view.has_any_word(&["opponent", "opponent's"])
                                    && (!has_field_source
                                        || cost_target_controller
                                            == TargetController::SelfControl)))
                            {
                                sub.is_grave_banish_recovery = true;
                            }
                            if is_step_field_or_opp_removal {
                                step.is_removal = true;
                            } else if is_self_summon_cleanup {
                                step.is_self_summon_drawback = true;
                            }
                        }
                        MoveReason::Tribute => {
                            if !step.targets_self
                                && !only_own_cards
                                && !only_gy_or_banished_source
                                && !sent.is_destruction_replacement
                                && (sub_view.has_any_seq(&[
                                    &["on", "the", "field"],
                                    &["opponent", "controls"],
                                    &["they", "control"],
                                    &["either", "field"],
                                ]) || (sent_targets
                                    && cost_view.has_any_seq(&[
                                        &["opponent", "controls"],
                                        &["on", "the", "field"],
                                        &["either", "field"],
                                    ])))
                            {
                                step.is_removal = true;
                                sub.is_tribute_removal = true;
                            }
                        }
                        MoveReason::Attach => {
                            let attaches_from_non_field = sub_view.has_any_seq(&[
                                &["from", "your", "gy"],
                                &["from", "your", "hand"],
                                &["from", "your", "deck"],
                                &["from", "your", "extra", "deck"],
                                &["in", "your", "gy"],
                            ]);
                            let targets_opp_or_field_material = (sent_targets
                                && cost_target_zones.iter().any(|z| {
                                    matches!(
                                        z,
                                        DuelZone::Field
                                            | DuelZone::MonsterZone
                                            | DuelZone::SpellTrapZone
                                    )
                                })
                                && cost_view.has_any_seq(&[
                                    &["opponent", "controls"],
                                    &["on", "the", "field"],
                                ])
                                && !attaches_from_non_field)
                                || sub_view.has_any_seq(&[
                                    &["opponent", "controls"],
                                    &["opponent's", "field"],
                                    &["on", "the", "field"],
                                ]);
                            if !step.targets_self
                                && !only_own_cards
                                && !only_gy_or_banished_source
                                && targets_opp_or_field_material
                            {
                                step.is_removal = true;
                            }
                        }
                        MoveReason::Equip => {
                            let equips_self_or_spell = step.targets_self
                                || sub_view.has_any_seq(&[
                                    &["equip", "this", "card"],
                                    &["with", "this", "card"],
                                    &["equip", "spell"],
                                ]);
                            let has_field_source = step
                                .from_zones
                                .iter()
                                .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone));
                            let targets_opp_field_monster = sub_view.has_any_seq(&[
                                &["opponent", "controls"],
                                &["opponent's", "monster"],
                                &["on", "the", "field"],
                                &["points", "to"],
                            ]) || (sent_targets
                                && cost_target_zones
                                    .iter()
                                    .any(|z| matches!(z, DuelZone::Field | DuelZone::MonsterZone))
                                && cost_view.has_any_word(&["opponent", "opponent's"]));
                            if !equips_self_or_spell
                                && !only_own_cards
                                && !only_gy_or_banished_source
                                && !effect_summons_monster
                                && has_field_source
                                && targets_opp_field_monster
                            {
                                step.is_removal = true;
                            }
                        }
                        _ => {}
                    }
                }
                ActionKind::ChangeControl => {
                    if step.sub_detail != SubActionDetail::GiveControl {
                        step.is_removal = true;
                        step.affected_controller = TargetController::OpponentControl;
                    }
                }
                ActionKind::DamageLP => {
                    if step.sub_detail == SubActionDetail::ReflectDamage {
                        step.affected_controller = TargetController::OpponentControl;
                    } else if sub.location_semantics.actor == crate::types::ClauseActor::Both
                        || sub
                            .location_semantics
                            .explicit_to_controller
                            .is_either_or_both()
                        || step.affected_controller.is_either_or_both()
                        || sub_view.has_any_seq(&[
                            &["both", "players", "take"],
                            &["both", "players", "lose"],
                            &["each", "player", "takes"],
                            &["each", "player", "loses"],
                        ])
                    {
                        step.affected_controller = TargetController::AllOnField;
                    } else if let Some(ctrl) = detect_damage_lp_controller(
                        sub_tokens,
                        sub.location_semantics.actor,
                        cond_mentions_opp || sentence_opp_context,
                        sentence_symmetric_player_context,
                    ) {
                        step.affected_controller = ctrl;
                        if ctrl == TargetController::SelfControl
                            && sent_view.starts_with_seq(&["during", "the", "end", "phase"])
                            && sent_view.has_seq(&["by", "this", "effect"])
                        {
                            step.is_self_summon_drawback = true;
                        }
                    } else {
                        step.affected_controller = TargetController::OpponentControl;
                    }
                }
                ActionKind::RecoverLP => {
                    if !is_inner_quote_step {
                        if let Some(ctrl) = detect_recover_lp_subject(
                            sub_tokens,
                            cond_mentions_opp || sentence_opp_context,
                            sentence_symmetric_player_context,
                        ) {
                            step.affected_controller = ctrl;
                        } else {
                            step.affected_controller = match sub.location_semantics.actor {
                                crate::types::ClauseActor::Both => TargetController::AllOnField,
                                crate::types::ClauseActor::Opponent => {
                                    TargetController::OpponentControl
                                }
                                crate::types::ClauseActor::You => TargetController::SelfControl,
                            };
                        }
                    }
                }
                ActionKind::PayLP => {
                    if !is_inner_quote_step {
                        if let Some(ctrl) = detect_pay_lp_subject(
                            sub_tokens,
                            cond_mentions_opp || sentence_opp_context,
                            sentence_symmetric_player_context,
                        ) {
                            step.affected_controller = ctrl;
                        } else {
                            step.affected_controller = match sub.location_semantics.actor {
                                crate::types::ClauseActor::Both => TargetController::AllOnField,
                                crate::types::ClauseActor::Opponent => {
                                    TargetController::OpponentControl
                                }
                                crate::types::ClauseActor::You => TargetController::SelfControl,
                            };
                        }
                    }
                }
                ActionKind::BattleModifier => match step.sub_detail {
                    SubActionDetail::PreventDamage => {
                        step.affected_controller = detect_prevent_damage_controller(
                            sub_tokens,
                            cond_mentions_opp || sentence_opp_context,
                            sentence_symmetric_player_context,
                        );
                    }
                    SubActionDetail::DirectAttack => {
                        step.affected_controller = detect_direct_attack_target_controller(
                            sub_tokens,
                            &sub_view,
                            effective_cond.map(|c| slice_tokens_in_span(all_tokens, c.span)),
                        );
                    }
                    SubActionDetail::PiercingDamage => {
                        if !step.affected_controller.is_specified() {
                            step.affected_controller = TargetController::OpponentControl;
                        }
                    }
                    SubActionDetail::DoubleBattleDamage => {
                        if sub_view.has_any_seq(&[
                            &["both", "players"],
                            &["either", "player"],
                            &["a", "player"],
                        ]) {
                            step.affected_controller = TargetController::AllOnField;
                        } else if sub_view.has_any_seq(&[
                            &["to", "your", "opponent"],
                            &["opponent", "takes"],
                            &["opponent", "take"],
                            &["to", "them"],
                            &["opponent's", "life", "points"],
                            &["opponent's", "lp"],
                            &["inflict", "double", "piercing"],
                        ]) {
                            step.affected_controller = TargetController::OpponentControl;
                        } else if sub_view.has_any_seq(&[&["you", "take"], &["to", "you"]]) {
                            step.affected_controller = TargetController::SelfControl;
                        } else if cond_mentions_opp
                            || sub_view.has_any_word(&["opponent", "opponent's"])
                        {
                            step.affected_controller = TargetController::OpponentControl;
                        } else {
                            step.affected_controller = TargetController::AllOnField;
                        }
                    }
                    SubActionDetail::HalveBattleDamage => {
                        if sub_view.has_any_seq(&[
                            &["both", "players"],
                            &["either", "player"],
                            &["a", "player"],
                        ]) {
                            step.affected_controller = TargetController::AllOnField;
                        } else if sub_view.has_any_seq(&[
                            &["opponent", "takes"],
                            &["opponent", "take"],
                            &["to", "your", "opponent"],
                            &["to", "them"],
                            &["opponent's", "life", "points"],
                            &["opponent's", "lp"],
                        ]) {
                            step.is_self_summon_drawback = true;
                            step.affected_controller = TargetController::OpponentControl;
                        } else if sub_view.has_any_seq(&[&["you", "take"], &["to", "you"]]) {
                            step.affected_controller = TargetController::SelfControl;
                        } else if sent_view.has_seq(&["to", "your", "opponent"])
                            && (sub_view.has_any_seq(&[
                                &["the", "damage", "is", "halved"],
                                &["that", "damage", "is", "halved"],
                                &["damage", "is", "halved"],
                            ]) || sent_view
                                .has_seq(&["inflict", "damage", "to", "your", "opponent"]))
                        {
                            step.is_self_summon_drawback = true;
                            step.affected_controller = TargetController::OpponentControl;
                        } else if sub_view.has_any_word(&["you", "your"]) {
                            step.affected_controller = TargetController::SelfControl;
                        } else {
                            step.affected_controller = TargetController::AllOnField;
                        }
                    }
                    SubActionDetail::EndBattlePhase if step.phase_timing.target_phase.is_none() => {
                        step.phase_timing.target_phase = Some(DuelPhase::Battle);
                    }
                    _ => {}
                },
                ActionKind::DeclareOrRule => match step.sub_detail {
                    SubActionDetail::SkipPhaseOrTurn => {
                        if sub_view.has_any_seq(&[&["both", "players"], &["each", "player"]]) {
                            step.affected_controller = TargetController::AllOnField;
                        } else if sub_view.has_any_word(&["opponent", "opponent's"])
                            || (sub_view.has_any_word(&["their", "they"])
                                && (cond_mentions_opp || sentence_opp_context))
                        {
                            step.affected_controller = TargetController::OpponentControl;
                        } else {
                            step.affected_controller = TargetController::SelfControl;
                        }
                    }
                    SubActionDetail::WinDuel => {
                        if sub_view.has_any_seq(&[&["opponent", "wins"], &["opponent", "win"]]) {
                            step.affected_controller = TargetController::OpponentControl;
                        } else {
                            step.affected_controller = TargetController::SelfControl;
                        }
                    }
                    _ => {}
                },
                ActionKind::ChangeStat
                    if step.sub_detail == SubActionDetail::StatSetZero
                        && effect_summons_monster
                        && !targets_opponent
                        && !sub_view.has_any_word(&["opponent", "opponent's"])
                        && sub_view.has_any_seq(&[
                            &["make", "its"],
                            &["make", "their"],
                            &["its", "atk"],
                            &["their", "atk"],
                        ]) =>
                {
                    step.is_self_summon_drawback = true;
                }
                _ => {}
            }
            if step.phase_timing.delayed_phase.is_none() {
                step.phase_timing.delayed_phase =
                    detect_delayed_phase_in_view(&sub_view).or(cond_delayed_phase);
            }

            if is_mass_wipe
                && step.is_removal
                && (sub_view.has_any_word(&["field", "controls"])
                    || step.from_zones.iter().any(|z| {
                        matches!(
                            z,
                            DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone
                        )
                    }))
            {
                step.is_board_wipe = true;
            }
            let sub_sem = sub.location_semantics;
            let step_is_anaphoric = is_anaphoric
                || sub_sem.is_anaphoric_object
                || sub_view.has_any_word(&["its", "their"]);
            let is_self_subject_or_target =
                step.targets_self || sub_sem.explicit_from_controller == TargetController::SelfCard;
            if !is_inner_quote_step
                && step.action == ActionKind::ChangeStat
                && sub_sem.explicit_from_controller == TargetController::SelfCard
            {
                step.targets_self = true;
            }
            let has_non_player_anaphora = (sub_sem.is_anaphoric_object && !sub_view.has_self_ref())
                || has_card_possessive_anaphora(sub_tokens)
                || (is_card_anaphoric
                    && (!sub_view.has_word("both")
                        || (!sub_view.has_any_seq(&[
                            &["both", "players"],
                            &["both", "players'"],
                            &["both", "this"],
                        ]))));
            if !is_inner_quote_step && !is_self_subject_or_target && has_non_player_anaphora {
                step.is_anaphoric = true;
            }
            let step_is_any_zone_negate_followup = saw_any_zone_activation_negate
                && !is_inner_quote_step
                && !step.is_any_zone_activation
                && step.action != ActionKind::Negate
                && !step.targets_self
                && !step.is_self_summon_drawback
                && sub_has_negated_card_anaphoric_object;
            if !is_inner_quote_step
                && step_is_anaphoric
                && !step.targets_self
                && !step.is_self_summon_drawback
                && !is_self_summon_cleanup
                && (!sub_only_own_cards || step_is_any_zone_negate_followup)
                && (!step.from_controller.is_specified()
                    || step_is_any_zone_negate_followup
                    || (step.from_controller == TargetController::AllOnField
                        && !has_generic_on_the_field
                        && (matches!(
                            cost_target_controller,
                            TargetController::OpponentControl
                                | TargetController::SelfControl
                                | TargetController::Either
                        ) || sentence_opp_context)))
            {
                let prefers_pool = anaphoric_pool_controller.is_specified()
                    && (!sent_targets
                        || sub_view.has_any_seq(&[
                            &["the", "chosen"],
                            &["that", "chosen"],
                            &["from", "it"],
                            &["from", "them"],
                        ]));
                if step_is_any_zone_negate_followup {
                    step.from_controller = TargetController::OpponentControl;
                    if step.action != ActionKind::ChangeControl {
                        step.is_any_zone_activation_followup = true;
                    }
                    if step_idx > 0 && step.conjunction.is_none() {
                        step.conjunction = Some(ConjunctionKind::And);
                    }
                    if step.move_reason == Some(MoveReason::Set)
                        && !step.to_controller.is_specified()
                        && !sub_sem.explicit_to_controller.is_specified()
                    {
                        step.to_controller = TargetController::OpponentControl;
                    }
                } else if prefers_pool {
                    step.from_controller = anaphoric_pool_controller;
                } else if cost_target_controller.is_specified() {
                    step.from_controller = cost_target_controller;
                } else if anaphoric_pool_controller.is_specified() {
                    step.from_controller = anaphoric_pool_controller;
                } else if sentence_opp_context {
                    step.from_controller = TargetController::OpponentControl;
                }
                if cond_is_monster_on_field
                    && !sent_targets
                    && step.item_class == AffectedItemClass::Monster
                    && step.from_zones == vec![DuelZone::Field]
                    && matches!(
                        step.action,
                        ActionKind::Move
                            | ActionKind::ChangePosition
                            | ActionKind::ChangeStat
                            | ActionKind::Negate
                    )
                {
                    step.from_zones = vec![DuelZone::MonsterZone];
                }
            }
            if step.is_self_summon_drawback || is_self_summon_cleanup {
                step.from_controller = TargetController::SelfControl;
            }
            if !is_inner_quote_step {
                let step_explicit_to = if step.to_controller.is_specified() {
                    step.to_controller
                } else if sub_steps_len == 1 {
                    sub_sem.explicit_to_controller
                } else {
                    TargetController::Any
                };
                crate::query::finalize_step_controllers(
                    step,
                    sub_sem.actor,
                    step_explicit_to,
                    sub_sem.dest_inherits_source_owner,
                );
            }
            if !is_inner_quote_step && !step.is_any_zone_activation {
                if step_is_any_zone_negate_followup {
                    if step.to_zone.is_some() {
                        saw_any_zone_activation_negate = false;
                    }
                } else if !step.targets_self {
                    saw_any_zone_activation_negate = false;
                }
            }
            if step.from_controller == TargetController::OpponentControl
                && matches!(
                    step.action,
                    ActionKind::Move
                        | ActionKind::ChangePosition
                        | ActionKind::ChangeStat
                        | ActionKind::ChangeControl
                        | ActionKind::Negate
                )
                && step.move_reason != Some(MoveReason::Draw)
            {
                sentence_opp_context = true;
            }
            if sub_steps_len == 1
                && step.from_zones.len() > 1
                && (sub_tokens
                    .iter()
                    .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr))
                    || (is_anaphoric
                        && cost_tokens_slice
                            .iter()
                            .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr))))
            {
                step.is_disjunctive = true;
            }
        }
        if !sub.visual_steps.is_empty()
            && sub.visual_steps.iter().any(|s| !s.is_self_summon_drawback)
            && matches!(
                sub.polarity,
                ClausePolarity::Prohibition | ClausePolarity::Protection
            )
        {
            sub.polarity = ClausePolarity::ActiveAction;
        }
    }

    inherited.targets |= sent_targets;
    inherited.target_gy_or_banished |= target_gy_or_banished;
    inherited.is_gy_self |= is_gy_self;
    inherited.opp_context |= sentence_opp_context;
    if !cost_target_zones.is_empty() {
        inherited.target_zones = cost_target_zones;
    }
    if cost_target_item_class != AffectedItemClass::Unspecified {
        inherited.target_item_class = cost_target_item_class;
    }
    if cost_target_controller != TargetController::Any {
        inherited.target_controller = cost_target_controller;
    }
    if !anaphoric_source_zones.is_empty() {
        inherited.anaphoric_source_zones = anaphoric_source_zones;
    }
    if anaphoric_pool_controller.is_specified() {
        inherited.anaphoric_pool_controller = anaphoric_pool_controller;
    }
}

#[derive(Default)]
struct SentenceStepSpans {
    cost_spans: Vec<Option<Span>>,
    sub_spans: Vec<Vec<Option<Span>>>,
}

fn populate_sentence_visual_steps(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    sent: &mut ParsedSentence,
) -> SentenceStepSpans {
    let mut out_spans = SentenceStepSpans::default();
    if let Some(cond) = &mut sent.condition {
        let cond_tokens = slice_tokens_in_span(all_tokens, cond.span);
        cond.visual_steps = extract_steps_from_clause_with_tokens(
            raw_text,
            cond_tokens,
            StepTiming::Condition,
            None,
            None,
        );
    }

    if let Some(cost) = &mut sent.cost_or_target {
        let raw_tokens = slice_tokens_in_span(all_tokens, cost.span);
        let tokens = skip_leading_condition_clause(raw_tokens);
        let fallback_cost_q = cost.queries.first().cloned();
        let has_cost_verb_before = |limit_idx: usize| -> bool {
            tokens[..limit_idx].iter().enumerate().any(|(idx, t)| {
                !t.in_paren
                    && !t.slice.eq_ignore_ascii_case("discarded")
                    && !(idx > 0
                        && tokens[idx - 1].is_any_word(&[
                            "by", "after", "before", "when", "if", "while", "without",
                        ]))
                    && (matches!(
                        t.tok,
                        Token::ActionVerb(
                            ActionVerbToken::Discard
                                | ActionVerbToken::Send
                                | ActionVerbToken::Banish
                                | ActionVerbToken::Detach
                                | ActionVerbToken::Pay
                                | ActionVerbToken::Reveal
                                | ActionVerbToken::Return
                                | ActionVerbToken::Shuffle
                                | ActionVerbToken::Destroy
                                | ActionVerbToken::Place
                        )
                    ) || is_active_tribute_verb_at(tokens, idx)
                        || t.is_any_word(&["remove", "removes", "removing", "flip", "change"]))
            })
        };

        let target_pos = tokens
            .iter()
            .position(|t| !t.in_paren && t.is_any_word(&["target", "targets", "targeting"]));

        match target_pos {
            Some(t_pos) if has_cost_verb_before(t_pos) => {
                // Find the nearest conjunction/connector before `t_pos` (even when adverbial words like
                // `"for every 500 LP paid,"`, `"each player"`, or `"you must"` intervene before `"target"`).
                let mut split_before_idx = t_pos;
                let mut conj = None;
                for idx in (0..t_pos).rev() {
                    let tok = &tokens[idx];
                    if tok.in_paren {
                        continue;
                    }
                    if let Token::Conjunction(ck) = tok.tok {
                        if has_cost_verb_before(idx) {
                            split_before_idx = idx;
                            conj = Some(ck);
                            break;
                        }
                    } else if (tok.tok == Token::And || tok.is_word("to"))
                        && has_cost_verb_before(idx)
                    {
                        split_before_idx = idx;
                        break;
                    }
                }
                let cost_tokens = &tokens[..split_before_idx];
                let target_tokens = &tokens[t_pos..];
                let (mut steps, mut c_spans) = extract_steps_and_spans_from_clause_with_tokens(
                    raw_text,
                    cost_tokens,
                    StepTiming::Cost,
                    None,
                    fallback_cost_q.clone(),
                );
                let (t_steps, t_spans) = extract_steps_and_spans_from_clause_with_tokens(
                    raw_text,
                    target_tokens,
                    StepTiming::Target,
                    conj,
                    fallback_cost_q,
                );
                steps.extend(t_steps);
                c_spans.extend(t_spans);
                cost.visual_steps = steps;
                out_spans.cost_spans = c_spans;
            }
            Some(_) => {
                let (steps, spans) = extract_steps_and_spans_from_clause_with_tokens(
                    raw_text,
                    tokens,
                    StepTiming::Target,
                    None,
                    fallback_cost_q,
                );
                cost.visual_steps = steps;
                out_spans.cost_spans = spans;
            }
            None => {
                let (steps, spans) = extract_steps_and_spans_from_clause_with_tokens(
                    raw_text,
                    tokens,
                    StepTiming::Cost,
                    None,
                    fallback_cost_q,
                );
                cost.visual_steps = steps;
                out_spans.cost_spans = spans;
            }
        }
    }

    if !sent.is_activated() {
        let sent_tokens = slice_tokens_in_span(all_tokens, sent.span);
        let sent_view = ClauseTokenView::from_tokens(sent_tokens);
        if sent_view.starts_with_seq(&["to", "activate", "this", "card"])
            || (sent_view.has_word("must")
                && sent_view.has_any_seq(&[
                    &["to", "activate", "and", "to", "resolve"],
                    &["to", "activate", "and", "resolve"],
                ]))
        {
            return out_spans;
        }
    }

    out_spans.sub_spans = Vec::with_capacity(sent.resolution.sub_clauses.len());
    for sub in &mut sent.resolution.sub_clauses {
        let body_span = sub.body_span();
        let sub_tokens = slice_tokens_in_span(all_tokens, body_span);
        let conj_kind = sub.leading_conjunction.as_ref().map(|c| c.kind);
        let query = sub.queries.first().cloned();
        let (steps, spans) = extract_steps_and_spans_from_clause_with_tokens(
            raw_text,
            sub_tokens,
            StepTiming::Resolution,
            conj_kind,
            query,
        );
        sub.visual_steps = steps;
        out_spans.sub_spans.push(spans);
    }
    out_spans
}

fn assign_sentence_visual_step_queries(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    sent: &mut ParsedSentence,
    spans: &SentenceStepSpans,
    bullet_intro_prefix: &str,
    index: &CardIndex,
) {
    if let Some(cost) = &mut sent.cost_or_target {
        assign_clause_visual_step_queries(
            raw_text,
            all_tokens,
            sent.span.start,
            cost.span,
            bullet_intro_prefix,
            true,
            &cost.queries,
            &mut cost.visual_steps,
            &spans.cost_spans,
            index,
        );
    }
    for (sub, sub_spans) in sent
        .resolution
        .sub_clauses
        .iter_mut()
        .zip(spans.sub_spans.iter())
    {
        let sub_body = sub.body_span();
        assign_clause_visual_step_queries(
            raw_text,
            all_tokens,
            sent.span.start,
            sub_body,
            bullet_intro_prefix,
            false,
            &sub.queries,
            &mut sub.visual_steps,
            sub_spans,
            index,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn assign_clause_visual_step_queries(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    sent_start: usize,
    clause_span: Span,
    bullet_intro_prefix: &str,
    is_cost_clause: bool,
    clause_queries: &[CardQuery],
    visual_steps: &mut [VisualStep],
    step_spans: &[Option<Span>],
    index: &CardIndex,
) {
    use crate::query::DeckZoneScope;

    if visual_steps.is_empty() {
        return;
    }
    if clause_queries.is_empty() {
        for st in visual_steps.iter_mut() {
            st.query = None;
        }
        return;
    }

    let mut rel_tokens = Vec::new();
    let mut rel_quotes = Vec::new();
    for (st, step_span_opt) in visual_steps
        .iter_mut()
        .zip(step_spans.iter().copied().chain(std::iter::repeat(None)))
    {
        if st.targets_self
            || st.is_self_summon_drawback
            || st.move_reason == Some(MoveReason::Draw)
            || st.summon_mechanic == SummonMechanic::Token
            || matches!(
                st.action,
                ActionKind::DamageLP
                    | ActionKind::RecoverLP
                    | ActionKind::ChangeStat
                    | ActionKind::ChangePosition
                    | ActionKind::ChangeControl
                    | ActionKind::ChangeLevelRankScale
                    | ActionKind::CounterAction
                    | ActionKind::BattleModifier
                    | ActionKind::RollOrCoin
                    | ActionKind::CopyOrChangeProperty
                    | ActionKind::DeclareOrRule
            )
        {
            st.query = None;
            continue;
        }

        let step_scope = deck_zone_scope_for_visual_step(st);
        let step_cost_to_hand = is_visual_step_cost_to_hand(st);
        let accept_and_scope = |q: CardQuery| -> Option<CardQuery> {
            if crate::query::query_deck_origin_contradicts_scope(&q, step_scope, step_cost_to_hand)
            {
                return None;
            }
            let scoped = crate::query::apply_zone_scope_and_dest_to_query(
                q,
                step_scope,
                step_cost_to_hand,
                Some(index),
            );
            if crate::query::query_deck_origin_contradicts_scope(
                &scoped,
                step_scope,
                step_cost_to_hand,
            ) {
                return None;
            }
            Some(scoped)
        };

        let Some(sp) = step_span_opt.filter(|s| !s.is_empty() && s.end <= raw_text.len()) else {
            // Inner copy-effect steps (`effect becomes "..."`) keep their own query only if valid for `step_scope`
            st.query = st.query.take().and_then(accept_and_scope);
            continue;
        };

        crate::lexer::populate_relative_clause_tokens_and_quotes(
            raw_text,
            all_tokens,
            sp,
            &mut rel_tokens,
            &mut rel_quotes,
        );
        let p_end = sp.start.clamp(sent_start, raw_text.len());
        let local_prefix = &raw_text[sent_start..p_end];
        let combined_prefix: std::borrow::Cow<'_, str> = if bullet_intro_prefix.is_empty() {
            std::borrow::Cow::Borrowed(local_prefix)
        } else {
            std::borrow::Cow::Owned(format!("{bullet_intro_prefix} {local_prefix}"))
        };
        let is_pre_semi_step = is_cost_clause && st.timing == StepTiming::Cost;
        let raw_extracted = crate::query::extract_queries_from_clause_with_spans_and_scope(
            sp.slice(raw_text),
            &rel_tokens,
            &rel_quotes,
            &combined_prefix,
            is_pre_semi_step,
            index,
        );

        let is_rejected_span = |toks: &[SpannedToken<'_>], q_sp: Span| -> bool {
            crate::query::is_span_in_subordinate_adjunct_tokens(toks, q_sp)
                || (step_scope != DeckZoneScope::Any
                    && crate::query::is_requirement_span_bound_to_non_deck_or_adjunct_tokens_with_role(
                        toks,
                        q_sp,
                        is_pre_semi_step || step_cost_to_hand,
                    ))
        };

        let has_explicitly_scoped_cand = step_scope != DeckZoneScope::Any
            && raw_extracted.len() > 1
            && raw_extracted.iter().any(|(_, _, _, np_sc, q_sp)| {
                *np_sc != DeckZoneScope::Any && !is_rejected_span(&rel_tokens, *q_sp)
            });

        let mut matched: Vec<CardQuery> = Vec::new();
        for (_, q, _, np_sc, q_sp) in raw_extracted {
            if is_rejected_span(&rel_tokens, q_sp)
                || (has_explicitly_scoped_cand && np_sc == DeckZoneScope::Any)
            {
                continue;
            }
            if let Some(mut sq) = accept_and_scope(q.clone()) {
                if !matches!(sq, CardQuery::Except(..)) {
                    for cq in clause_queries {
                        if let CardQuery::Except(base, ex) = cq {
                            let base_matches = **base == q
                                || **base == sq
                                || accept_and_scope((**base).clone()).as_ref() == Some(&sq);
                            if base_matches {
                                if let Some(upgraded) = accept_and_scope(CardQuery::Except(
                                    Box::new(sq.clone()),
                                    ex.clone(),
                                )) {
                                    sq = upgraded;
                                    break;
                                }
                            }
                        }
                    }
                }
                if !matched.contains(&sq) {
                    matched.push(sq);
                }
            }
        }

        if matched.is_empty() {
            let has_own_head = rel_tokens
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)));
            if !has_own_head && sp.start > clause_span.start && sp.start <= raw_text.len() {
                let pre_step_span = Span::new(clause_span.start, sp.start);
                let mut pre_toks = Vec::new();
                let mut pre_quotes = Vec::new();
                crate::lexer::populate_relative_clause_tokens_and_quotes(
                    raw_text,
                    all_tokens,
                    pre_step_span,
                    &mut pre_toks,
                    &mut pre_quotes,
                );
                let pre_end = clause_span.start.clamp(sent_start, raw_text.len());
                let pre_local = &raw_text[sent_start..pre_end];
                let pre_combined: std::borrow::Cow<'_, str> = if bullet_intro_prefix.is_empty() {
                    std::borrow::Cow::Borrowed(pre_local)
                } else {
                    std::borrow::Cow::Owned(format!("{bullet_intro_prefix} {pre_local}"))
                };
                for (_, pq, _, _, p_sp) in
                    crate::query::extract_queries_from_clause_with_spans_and_scope(
                        pre_step_span.slice(raw_text),
                        &pre_toks,
                        &pre_quotes,
                        &pre_combined,
                        is_cost_clause && st.timing == StepTiming::Cost,
                        index,
                    )
                {
                    if is_rejected_span(&pre_toks, p_sp) {
                        continue;
                    }
                    if let Some(sq) = accept_and_scope(pq) {
                        if !matched.contains(&sq) {
                            matched.push(sq);
                        }
                    }
                }
            }
        }

        st.query = match matched.len() {
            0 => None,
            1 => matched.pop(),
            _ => Some(CardQuery::Or(matched)),
        };
    }
}

/// Maps a tokenized `ActionVerbToken` and `StepTiming` to its `(ActionKind, Option<MoveReason>)`.
pub const fn map_verb_to_action(
    verb: ActionVerbToken,
    timing: StepTiming,
) -> Option<(ActionKind, Option<MoveReason>)> {
    match (verb, timing) {
        (ActionVerbToken::Target, StepTiming::Target) => Some((ActionKind::Target, None)),
        (ActionVerbToken::Target, _) => None,
        (ActionVerbToken::Discard, _) => Some((ActionKind::Move, Some(MoveReason::Discard))),
        (ActionVerbToken::Draw, _) => Some((ActionKind::Move, Some(MoveReason::Draw))),
        (ActionVerbToken::Detach, _) => Some((ActionKind::Move, Some(MoveReason::Detach))),
        (ActionVerbToken::Tribute, _) => Some((ActionKind::Move, Some(MoveReason::Tribute))),
        (ActionVerbToken::Banish, _) => Some((ActionKind::Move, Some(MoveReason::Banish))),
        (ActionVerbToken::Send | ActionVerbToken::Place, _) => {
            Some((ActionKind::Move, Some(MoveReason::Send)))
        }
        (ActionVerbToken::Add, _) => Some((ActionKind::Move, Some(MoveReason::AddToHand))),
        (
            ActionVerbToken::SpecialSummon | ActionVerbToken::ExtraSummon,
            StepTiming::Cost | StepTiming::Resolution,
        ) => Some((ActionKind::Move, Some(MoveReason::SpecialSummon))),
        (ActionVerbToken::SpecialSummon | ActionVerbToken::ExtraSummon, _) => None,
        (ActionVerbToken::NormalSummon, StepTiming::Cost | StepTiming::Resolution) => {
            Some((ActionKind::Move, Some(MoveReason::NormalSummon)))
        }
        (ActionVerbToken::NormalSummon, _) => None,
        (ActionVerbToken::Destroy, _) => Some((ActionKind::Move, Some(MoveReason::Destroy))),
        (ActionVerbToken::Return | ActionVerbToken::Shuffle, _) => {
            Some((ActionKind::Move, Some(MoveReason::Return)))
        }
        (ActionVerbToken::Set, StepTiming::Cost | StepTiming::Resolution) => {
            Some((ActionKind::Move, Some(MoveReason::Set)))
        }
        (ActionVerbToken::Set, _) => None,
        (ActionVerbToken::Attach, StepTiming::Cost | StepTiming::Resolution) => {
            Some((ActionKind::Move, Some(MoveReason::Attach)))
        }
        (ActionVerbToken::Attach, _) => None,
        (ActionVerbToken::Negate, _) => Some((ActionKind::Negate, None)),
        (ActionVerbToken::Pay, _) => Some((ActionKind::PayLP, None)),
        (ActionVerbToken::ChangeStat, _) => Some((ActionKind::ChangeStat, None)),
        (ActionVerbToken::Inflict, _) => Some((ActionKind::DamageLP, None)),
        (ActionVerbToken::Excavate, _) => Some((ActionKind::Move, Some(MoveReason::Excavate))),
        (ActionVerbToken::Reveal, _) => Some((ActionKind::RevealOrLook, None)),
        (ActionVerbToken::Declare, _) => Some((ActionKind::DeclareOrRule, None)),
        (ActionVerbToken::TossOrRoll, _) => Some((ActionKind::RollOrCoin, None)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClauseActionSpec {
    Discard,
    Draw,
    Detach,
    Tribute,
    Banish {
        sub_detail: SubActionDetail,
    },
    SendToGy,
    PlaceOnDeck,
    PlaceInZone {
        zone: DuelZone,
        sub_detail: SubActionDetail,
    },
    AddToHand,
    AddToExtraDeckFaceUp,
    SpecialSummon {
        is_extra_summon: bool,
        sub_detail: SubActionDetail,
    },
    NormalSummon,
    Destroy,
    ReturnToHand,
    ReturnBanishedToGy,
    ReturnToField,
    ShuffleIntoDeck,
    SetCard,
    AttachMaterial,
    Equip,
    Excavate,
    Target,
    Negate,
    PayLp,
    DamageLp {
        sub_detail: SubActionDetail,
    },
    RecoverLp,
    ChangeStat {
        sub_detail: SubActionDetail,
    },
    ChangeLevelRankScale {
        sub_detail: SubActionDetail,
    },
    ChangePosition {
        sub_detail: SubActionDetail,
    },
    ChangeControl {
        sub_detail: SubActionDetail,
    },
    CounterAction {
        sub_detail: SubActionDetail,
    },
    BattleModifier {
        sub_detail: SubActionDetail,
    },
    RevealOrLook {
        sub_detail: SubActionDetail,
    },
    RollOrCoin {
        sub_detail: SubActionDetail,
    },
    CopyOrChangeProperty {
        sub_detail: SubActionDetail,
    },
    DeclareOrRule {
        sub_detail: SubActionDetail,
    },
}

impl ClauseActionSpec {
    const fn verb_token(self) -> Option<ActionVerbToken> {
        match self {
            Self::Discard => Some(ActionVerbToken::Discard),
            Self::Draw => Some(ActionVerbToken::Draw),
            Self::Detach => Some(ActionVerbToken::Detach),
            Self::Tribute => Some(ActionVerbToken::Tribute),
            Self::Banish { .. } => Some(ActionVerbToken::Banish),
            Self::SendToGy => Some(ActionVerbToken::Send),
            Self::PlaceOnDeck | Self::PlaceInZone { .. } => Some(ActionVerbToken::Place),
            Self::AddToHand | Self::AddToExtraDeckFaceUp => Some(ActionVerbToken::Add),
            Self::SpecialSummon {
                is_extra_summon: true,
                ..
            } => Some(ActionVerbToken::ExtraSummon),
            Self::SpecialSummon {
                is_extra_summon: false,
                ..
            } => Some(ActionVerbToken::SpecialSummon),
            Self::NormalSummon => Some(ActionVerbToken::NormalSummon),
            Self::Destroy => Some(ActionVerbToken::Destroy),
            Self::ReturnToHand | Self::ReturnBanishedToGy | Self::ReturnToField => {
                Some(ActionVerbToken::Return)
            }
            Self::ShuffleIntoDeck => Some(ActionVerbToken::Shuffle),
            Self::SetCard => Some(ActionVerbToken::Set),
            Self::AttachMaterial => Some(ActionVerbToken::Attach),
            Self::Excavate => Some(ActionVerbToken::Excavate),
            Self::Target => Some(ActionVerbToken::Target),
            Self::Negate => Some(ActionVerbToken::Negate),
            Self::PayLp => Some(ActionVerbToken::Pay),
            Self::DamageLp { .. } => Some(ActionVerbToken::Inflict),
            Self::ChangeStat { .. } => Some(ActionVerbToken::ChangeStat),
            Self::RevealOrLook { .. } => Some(ActionVerbToken::Reveal),
            Self::RollOrCoin { .. } => Some(ActionVerbToken::TossOrRoll),
            Self::DeclareOrRule { .. } => Some(ActionVerbToken::Declare),
            Self::Equip
            | Self::RecoverLp
            | Self::ChangeLevelRankScale { .. }
            | Self::ChangePosition { .. }
            | Self::ChangeControl { .. }
            | Self::CounterAction { .. }
            | Self::BattleModifier { .. }
            | Self::CopyOrChangeProperty { .. } => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn into_visual_step(
        self,
        full_tokens: &[SpannedToken<'_>],
        tokens: &[SpannedToken<'_>],
        pre_chunk: Option<&crate::chunker::ChunkedSubClause>,
        timing: StepTiming,
        conjunction: Option<ConjunctionKind>,
        subject_label: String,
        query: Option<CardQuery>,
        count: CountSpec,
    ) -> VisualStep {
        let effective_timing = match self {
            Self::Target => StepTiming::Target,
            _ if timing == StepTiming::Target => StepTiming::Cost,
            _ => timing,
        };
        let verb_tok = self.verb_token();
        let (action, move_reason) = match self {
            Self::Equip => (ActionKind::Move, Some(MoveReason::Equip)),
            Self::Excavate => (ActionKind::Move, Some(MoveReason::Excavate)),
            Self::DamageLp { .. } => (ActionKind::DamageLP, None),
            Self::RecoverLp => (ActionKind::RecoverLP, None),
            Self::ChangeStat { .. } => (ActionKind::ChangeStat, None),
            Self::ChangeLevelRankScale { .. } => (ActionKind::ChangeLevelRankScale, None),
            Self::ChangePosition { .. } => (ActionKind::ChangePosition, None),
            Self::ChangeControl { .. } => (ActionKind::ChangeControl, None),
            Self::CounterAction { .. } => (ActionKind::CounterAction, None),
            Self::BattleModifier { .. } => (ActionKind::BattleModifier, None),
            Self::RevealOrLook { .. } => (ActionKind::RevealOrLook, None),
            Self::RollOrCoin { .. } => (ActionKind::RollOrCoin, None),
            Self::CopyOrChangeProperty { .. } => (ActionKind::CopyOrChangeProperty, None),
            Self::DeclareOrRule { .. } => (ActionKind::DeclareOrRule, None),
            _ => verb_tok
                .and_then(|vt| map_verb_to_action(vt, effective_timing))
                .unwrap_or((ActionKind::Move, None)),
        };

        let sub_detail = match self {
            Self::Banish { sub_detail }
            | Self::SpecialSummon { sub_detail, .. }
            | Self::PlaceInZone { sub_detail, .. }
            | Self::DamageLp { sub_detail }
            | Self::ChangeStat { sub_detail }
            | Self::ChangeLevelRankScale { sub_detail }
            | Self::ChangePosition { sub_detail }
            | Self::ChangeControl { sub_detail }
            | Self::CounterAction { sub_detail }
            | Self::BattleModifier { sub_detail }
            | Self::RevealOrLook { sub_detail }
            | Self::RollOrCoin { sub_detail }
            | Self::CopyOrChangeProperty { sub_detail }
            | Self::DeclareOrRule { sub_detail } => sub_detail,
            Self::PlaceOnDeck => SubActionDetail::PlaceOnTopOrBottomOfDeck,
            Self::AddToExtraDeckFaceUp => SubActionDetail::AddToExtraDeckFaceUp,
            Self::ReturnBanishedToGy => SubActionDetail::ReturnBanishedToGy,
            Self::ReturnToField => SubActionDetail::ReturnToField,
            Self::ShuffleIntoDeck => SubActionDetail::ShuffleIntoDeck,
            _ => SubActionDetail::None,
        };

        let full_view = ClauseTokenView::from_tokens(full_tokens);
        let verb_view = ClauseTokenView::from_tokens(tokens);
        let is_disjunctive_face_up_or_down = verb_view.has_any_seq(&[
            &["face-up", "attack", "position", "or", "face-down"],
            &["face-up", "defense", "position", "or", "face-down"],
            &["face-down", "defense", "position", "or", "face-up"],
            &["to", "face-up", "or", "face-down"],
        ]);
        // Only treat `face-down` as a banish/position destination modifier when it is not
        // a pre-nominal adjective modifying a card/monster NP (e.g. `1 random face-down card`
        // or `Change 1 face-down Defense Position "Enneacraft" monster you control to face-up Defense Position`)
        // and not a disjunctive `"to face-up ... or face-down ..."` choice (`DC-E8`).
        let is_face_down = !is_disjunctive_face_up_or_down
            && tokens.iter().enumerate().any(|(idx, t)| {
                if !t.is_word("face-down") {
                    return false;
                }
                let preceded_by_to_or_into =
                    idx > 0 && tokens[idx - 1].is_any_word(&["to", "into", "flip", "flipped"]);
                if preceded_by_to_or_into {
                    return true;
                }
                let mut seen_non_paren = 0usize;
                for nt in &tokens[idx + 1..] {
                    if nt.in_paren || matches!(nt.tok, Token::LParen | Token::RParen) {
                        continue;
                    }
                    if matches!(nt.tok, Token::HeadCategory(_)) {
                        return false;
                    }
                    if matches!(
                        nt.tok,
                        Token::Comma
                            | Token::Semicolon
                            | Token::Period
                            | Token::Conjunction(_)
                            | Token::ActionVerb(_)
                    ) || nt.is_any_word(&["to", "into", "from", "in", "on", "by", "until"])
                    {
                        break;
                    }
                    seen_non_paren += 1;
                    if seen_non_paren >= 5 {
                        break;
                    }
                }
                true
            });
        let item_class = if verb_view.has_zone(DuelZone::Deck) && verb_view.has_word("top") {
            AffectedItemClass::TopOfDeck
        } else if verb_view.has_zone(DuelZone::ExtraDeck) {
            AffectedItemClass::ExtraDeckMonster
        } else if verb_view.has_any_word(&["spell", "spells", "trap", "traps"])
            || verb_view.has_any_seq(&[
                &["equip", "card"],
                &["equip", "cards"],
                &["field", "card"],
                &["field", "cards"],
            ])
        {
            AffectedItemClass::SpellTrap
        } else if verb_view.has_any_word(&["monster", "monsters"]) {
            AffectedItemClass::Monster
        } else {
            AffectedItemClass::AnyCard
        };

        let targets_self = match verb_tok {
            Some(vt) => tokens
                .iter()
                .enumerate()
                .find(|&(idx, t)| {
                    !t.in_paren
                        && match vt {
                            ActionVerbToken::Tribute => {
                                is_active_tribute_verb_at(tokens, idx)
                                    && !is_negated_token_window(tokens, idx)
                            }
                            _ => {
                                t.tok == Token::ActionVerb(vt)
                                    && !is_negated_token_window(tokens, idx)
                            }
                        }
                })
                .is_some_and(|(idx, _)| verb_targets_self(tokens, idx)),
            None => false,
        };

        let owned_chunk;
        let token_chunk: &crate::chunker::ChunkedSubClause = match pre_chunk {
            Some(c) => c,
            None => {
                owned_chunk = crate::chunker::chunk_sub_clause_in_context(tokens, full_tokens);
                &owned_chunk
            }
        };

        let (
            from_zones,
            to_zone,
            final_count,
            final_query,
            summon_mechanic,
            uses_self_as_material,
            uses_opponent_field_as_material,
            negates_summon,
            negates_activation,
        ) = match self {
            Self::Discard => (
                vec![DuelZone::Hand],
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Draw => (
                vec![DuelZone::Deck],
                Some(DuelZone::Hand),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Detach => (
                vec![DuelZone::XyzMaterial],
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Tribute => (
                vec![DuelZone::MonsterZone],
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Banish { .. } => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field]),
                Some(DuelZone::Banished),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::SendToGy => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Field]),
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::PlaceOnDeck => (
                token_chunk
                    .infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY]),
                Some(DuelZone::Deck),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::PlaceInZone { zone, .. } => (
                token_chunk
                    .infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY]),
                Some(zone),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::AddToHand => (
                token_chunk.infer_source_zones(tokens, &[]),
                Some(DuelZone::Hand),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::AddToExtraDeckFaceUp => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Deck, DuelZone::GY]),
                Some(DuelZone::ExtraDeck),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::SpecialSummon {
                is_extra_summon, ..
            } => {
                let mechanic = infer_summon_mechanic(tokens, full_tokens, is_extra_summon);
                let from_zones = if mechanic == SummonMechanic::Token {
                    Vec::new()
                } else if is_extra_summon {
                    let mat_boundary = tokens
                        .iter()
                        .enumerate()
                        .position(|(idx, t)| {
                            !t.in_paren
                                && (t.tok == Token::Using
                                    || (t.is_word("by")
                                        && tokens.get(idx + 1).is_some_and(|n| {
                                            n.is_any_word(&[
                                                "banishing",
                                                "shuffling",
                                                "returning",
                                                "sending",
                                                "tributing",
                                            ])
                                        })))
                        })
                        .unwrap_or(tokens.len());
                    if mat_boundary == tokens.len() {
                        token_chunk.infer_source_zones(tokens, &[DuelZone::ExtraDeck])
                    } else {
                        infer_source_zones(&tokens[..mat_boundary], &[DuelZone::ExtraDeck])
                    }
                } else {
                    let explicit_zones = token_chunk.infer_source_zones(tokens, &[]);
                    if !explicit_zones.is_empty() {
                        explicit_zones
                    } else if mechanic == SummonMechanic::Pendulum {
                        vec![DuelZone::Hand, DuelZone::ExtraDeck]
                    } else if is_special_summon_equipped_source(
                        Some(token_chunk),
                        tokens,
                        full_tokens,
                    ) {
                        vec![DuelZone::SpellTrapZone]
                    } else {
                        vec![DuelZone::Hand]
                    }
                };
                let (uses_self, uses_opp) = infer_summon_material_flags(full_tokens);
                (
                    from_zones,
                    Some(DuelZone::MonsterZone),
                    count,
                    query,
                    mechanic,
                    uses_self,
                    uses_opp,
                    false,
                    false,
                )
            }
            Self::NormalSummon => (
                vec![DuelZone::Hand],
                Some(DuelZone::MonsterZone),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Destroy => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field]),
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::ReturnToHand => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                Some(DuelZone::Hand),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::ReturnBanishedToGy => (
                vec![DuelZone::Banished],
                Some(DuelZone::GY),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::ReturnToField => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Banished, DuelZone::GY]),
                Some(DuelZone::MonsterZone),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::ShuffleIntoDeck => {
                let to_extra = token_chunk.has_destination_zone(DuelZone::ExtraDeck)
                    || full_view.has_any_seq(&[
                        &["to", "the", "extra", "deck"],
                        &["into", "the", "extra", "deck"],
                        &["to", "your", "extra", "deck"],
                    ]);
                (
                    token_chunk.infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                    Some(if to_extra {
                        DuelZone::ExtraDeck
                    } else {
                        DuelZone::Deck
                    }),
                    count,
                    query,
                    SummonMechanic::Standard,
                    false,
                    false,
                    false,
                    false,
                )
            }
            Self::SetCard => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Field]),
                Some(DuelZone::SpellTrapZone),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::AttachMaterial => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                Some(DuelZone::XyzMaterial),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Equip => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field]),
                Some(DuelZone::SpellTrapZone),
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Excavate => (
                vec![DuelZone::Deck],
                None,
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Target => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Field]),
                None,
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::Negate => {
                let neg_sum = verb_view.has_any_word(&["summon", "summons", "summoned"])
                    || verb_view.has_verb(ActionVerbToken::SpecialSummon)
                    || verb_view.has_verb(ActionVerbToken::NormalSummon);
                let neg_act = verb_view.has_word("activation");
                (
                    vec![DuelZone::Field],
                    None,
                    CountSpec::Exact(1),
                    query,
                    SummonMechanic::Standard,
                    false,
                    false,
                    neg_sum,
                    neg_act,
                )
            }
            Self::PayLp | Self::DamageLp { .. } | Self::RecoverLp | Self::RollOrCoin { .. } => (
                Vec::new(),
                None,
                CountSpec::Exact(1),
                None,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::DeclareOrRule { sub_detail } => {
                let zones = match sub_detail {
                    SubActionDetail::MoveMonsterZone => vec![DuelZone::MonsterZone],
                    SubActionDetail::ActivateFromHandRule => vec![DuelZone::Hand],
                    _ => Vec::new(),
                };
                (
                    zones,
                    None,
                    CountSpec::Exact(1),
                    None,
                    SummonMechanic::Standard,
                    false,
                    false,
                    false,
                    false,
                )
            }
            Self::BattleModifier { sub_detail } => {
                let zones = match sub_detail {
                    SubActionDetail::PreventDamage | SubActionDetail::EndBattlePhase => Vec::new(),
                    _ => vec![DuelZone::MonsterZone],
                };
                (
                    zones,
                    None,
                    CountSpec::Exact(1),
                    None,
                    SummonMechanic::Standard,
                    false,
                    false,
                    false,
                    false,
                )
            }
            Self::ChangeStat { .. } | Self::ChangePosition { .. } | Self::ChangeControl { .. } => (
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
                None,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::ChangeLevelRankScale { .. } | Self::CopyOrChangeProperty { .. } => (
                vec![DuelZone::MonsterZone],
                None,
                CountSpec::Exact(1),
                None,
                infer_summon_mechanic(full_tokens, full_tokens, true),
                false,
                false,
                false,
                false,
            ),
            Self::CounterAction { .. } => (
                vec![DuelZone::Field],
                None,
                count,
                None,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
            Self::RevealOrLook { .. } => (
                token_chunk.infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Deck]),
                None,
                count,
                query,
                SummonMechanic::Standard,
                false,
                false,
                false,
                false,
            ),
        };

        let is_extra_summon = matches!(
            self,
            Self::SpecialSummon {
                is_extra_summon: true,
                ..
            }
        );
        let (from_controller, to_controller, affected_controller) =
            crate::query::resolve_step_controllers_with_chunk(
                tokens,
                full_tokens,
                Some(token_chunk),
                effective_timing,
                action,
                move_reason,
                &from_zones,
                targets_self,
                is_extra_summon,
            );

        let lp_amount = extract_lp_amount_spec(tokens, full_tokens, action, sub_detail);
        let phase_timing = extract_phase_timing_spec(tokens, full_tokens, action, sub_detail);
        let declaration_kind = extract_declaration_kind(tokens, action, sub_detail);

        VisualStep {
            timing: effective_timing,
            conjunction,
            action,
            move_reason,
            subject_label,
            query: final_query,
            count: final_count,
            from_zones,
            to_zone,
            summon_mechanic,
            targets_self,
            uses_self_as_material,
            uses_opponent_field_as_material,
            is_face_down,
            is_board_wipe: false,
            from_controller,
            to_controller,
            affected_controller,
            item_class,
            negate_scope: NegateScope::None,
            negates_summon,
            negates_activation,
            is_any_zone_activation: false,
            is_any_zone_activation_followup: false,
            is_self_summon_drawback: false,
            is_removal: false,
            is_disjunctive: false,
            is_subclause_sibling: false,
            is_anaphoric: false,
            is_plural_anaphora: false,
            sub_detail,
            lp_amount,
            phase_timing,
            declaration_kind,
        }
    }
}

fn detect_phase_in_view(view: &ClauseTokenView<'_>) -> Option<DuelPhase> {
    if view.has_seq(&["main", "phase", "1"]) {
        Some(DuelPhase::Main1)
    } else if view.has_seq(&["main", "phase", "2"]) {
        Some(DuelPhase::Main2)
    } else if view.has_any_seq(&[&["main", "phase"], &["main", "phases"]]) {
        Some(DuelPhase::Main1)
    } else if view.has_any_seq(&[&["battle", "phase"], &["battle", "phases"]]) {
        Some(DuelPhase::Battle)
    } else if view.has_any_seq(&[&["standby", "phase"], &["standby", "phases"]]) {
        Some(DuelPhase::Standby)
    } else if view.has_any_seq(&[&["draw", "phase"], &["draw", "phases"]]) {
        Some(DuelPhase::Draw)
    } else if view.has_any_seq(&[&["end", "phase"], &["end", "phases"]]) {
        Some(DuelPhase::End)
    } else {
        None
    }
}

fn detect_direct_attack_target_controller(
    sub_tokens: &[SpannedToken<'_>],
    sub_view: &ClauseTokenView<'_>,
    cond_tokens: Option<&[SpannedToken<'_>]>,
) -> TargetController {
    // Explicit target "your opponent" always routes to Opponent LP.
    if sub_view.has_any_seq(&[
        &["attack", "your", "opponent", "directly"],
        &["attacks", "your", "opponent", "directly"],
        &["opponent's", "life", "points", "directly"],
        &["opponent's", "lp", "directly"],
    ]) {
        return TargetController::OpponentControl;
    }

    // Explicit target "you" or explicit opponent attacker ("your opponent's attack a direct attack",
    // "opponent's monster(s) can attack directly") routes to Player LP (`SelfControl`).
    if sub_view.has_any_seq(&[
        &["attack", "you", "directly"],
        &["attacks", "you", "directly"],
        &["attacking", "you", "directly"],
        &["opponent's", "attack", "a", "direct", "attack"],
        &["opponent's", "monster", "can", "attack", "directly"],
        &["opponent's", "monsters", "can", "attack", "directly"],
        &["opponent", "can", "attack", "directly"],
        &["opponent", "can", "make", "a", "direct", "attack"],
    ]) {
        return TargetController::SelfControl;
    }

    // Anaphoric attack-redirect clauses ("make the attack a direct attack instead" on Astral Barrier /
    // Toon Defense) route to Player LP when the triggering condition specifies an opponent's attack.
    if sub_view.has_any_seq(&[
        &["make", "the", "attack", "a", "direct", "attack"],
        &["change", "the", "attack", "to", "a", "direct", "attack"],
    ]) {
        if let Some(ctoks) = cond_tokens {
            let cview = ClauseTokenView::from_tokens(ctoks);
            if cview.has_any_seq(&[
                &["opponent's", "monster", "declares", "an", "attack"],
                &["opponent's", "monster", "attacks"],
                &["opponent", "declares", "an", "attack"],
            ]) {
                return TargetController::SelfControl;
            }
        }
    }

    // Check the immediate grammatical attacker subject before `attack[s] ... directly`:
    // e.g. "monsters your opponent controls can attack directly" -> Player LP (`SelfControl`).
    for (idx, t) in sub_tokens.iter().enumerate() {
        if t.in_paren || !t.is_any_word(&["attack", "attacks"]) {
            continue;
        }
        let next_end = (idx + 4).min(sub_tokens.len());
        let has_directly_after = sub_tokens[idx + 1..next_end]
            .iter()
            .any(|nt| !nt.in_paren && nt.is_word("directly"));
        if !has_directly_after {
            continue;
        }
        let subj = slice_immediate_subject(sub_tokens, idx);
        let subj_view = ClauseTokenView::from_tokens(subj);
        if subj_view.has_any_word(&["opponent", "opponent's"]) {
            return TargetController::SelfControl;
        }
    }

    TargetController::OpponentControl
}

fn detect_delayed_phase_in_view(view: &ClauseTokenView<'_>) -> Option<DuelPhase> {
    // Bounded grammatical pattern:
    // ("during" | "until" | "at") + 1..=5 determiner/possessor/quantifier/ordinal tokens
    // + ("end" | "standby") + ("phase" | "phases").
    // Covers Modern PSCT delayed triggers and durations such as:
    // - "during your 1st/2nd Standby Phase", "during your next End Phase"
    // - "during your opponent's next End Phase", "during each of your End Phases"
    // - "until the End Phase", "at the End Phase", "at the start of the End Phase"
    // - "until the Standby Phase of your next turn", "until your next Standby Phase"
    // - "until your next End Phase", "until your opponent's next End Phase"
    const DETERMINERS: &[&str] = &[
        "the",
        "each",
        "of",
        "your",
        "their",
        "opponent's",
        "next",
        "either",
        "both",
        "turn",
        "that",
        "player's",
        "players'",
        "1st",
        "2nd",
        "3rd",
        "4th",
        "5th",
        "start",
    ];

    let words = view.words();
    let mut found_standby = false;
    for (i, &w) in words.iter().enumerate() {
        if !w.eq_ignore_ascii_case("during")
            && !w.eq_ignore_ascii_case("until")
            && !w.eq_ignore_ascii_case("at")
        {
            continue;
        }
        let mut j = i + 1;
        let max_det = (i + 6).min(words.len());
        while j < max_det && DETERMINERS.iter().any(|d| words[j].eq_ignore_ascii_case(d)) {
            j += 1;
        }
        if j == i + 1 || j + 1 >= words.len() {
            continue;
        }
        let phase_word = words[j];
        let phase_noun = words[j + 1];
        if !phase_noun.eq_ignore_ascii_case("phase") && !phase_noun.eq_ignore_ascii_case("phases") {
            continue;
        }
        if phase_word.eq_ignore_ascii_case("end") {
            return Some(DuelPhase::End);
        }
        if phase_word.eq_ignore_ascii_case("standby") {
            found_standby = true;
        }
    }

    if found_standby {
        Some(DuelPhase::Standby)
    } else {
        None
    }
}

/// Slices the immediate subject window preceding a verb token (`verb_pos`), stopping at
/// structural punctuation or subordinating/coordinating clause boundaries.
fn slice_immediate_subject<'a>(
    tokens: &'a [SpannedToken<'a>],
    verb_pos: usize,
) -> &'a [SpannedToken<'a>] {
    let mut start = verb_pos;
    let limit = verb_pos.saturating_sub(5);
    while start > limit {
        let prev = &tokens[start - 1];
        let is_demonstrative_that_player = prev.is_word("that")
            && tokens
                .get(start)
                .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["player", "player's"]));
        if prev.in_paren
            || matches!(
                prev.tok,
                Token::Comma | Token::Semicolon | Token::Colon | Token::Period
            )
            || (!is_demonstrative_that_player
                && prev.is_any_word(&[
                    "and", "then", "also", "but", "if", "when", "while", "unless", "or", "that",
                    "which", "do", "make", "makes",
                ]))
        {
            break;
        }
        start -= 1;
    }
    &tokens[start..verb_pos]
}

/// Returns `true` when the `"damage"` token at `damage_idx` is part of a battle timing
/// phrase (`"damage calculation"` or `"damage step"`) rather than an LP damage event.
#[inline]
fn is_damage_timing_phrase(tokens: &[SpannedToken<'_>], damage_idx: usize) -> bool {
    tokens
        .get(damage_idx + 1)
        .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["calculation", "step"]))
}

/// Returns `true` when `tokens` contains a non-parenthetical `"damage"` token that is NOT
/// part of `"damage calculation"` or `"damage step"`.
fn has_non_timing_damage_token(tokens: &[SpannedToken<'_>]) -> bool {
    tokens
        .iter()
        .enumerate()
        .any(|(i, t)| !t.in_paren && t.is_word("damage") && !is_damage_timing_phrase(tokens, i))
}

/// Structured token-window check for damage-negation clauses (`PreventDamage`):
/// - `no [further|more|any|battle|effect|piercing|additional]* damage` (e.g., `Eco`, `Waboku`)
/// - `0 [battle|effect]* damage`
/// - `neither player [can] take[s] [any|further|more|all|battle|effect]* damage` (e.g., `One Day of Peace`)
/// - `do/does not take` / `don't/doesn't take` `[any|further|more|battle|effect|piercing|additional]* damage`
///   (e.g., `Clock Tower Prison`, `Synchro Barrier`)
/// - `<damage> ... becomes/become 0` or `reduce[s] ... <damage> ... to 0`
fn is_damage_negated_clause(tokens: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        // Pattern 1: `"neither player [can] take[s] ... damage"`
        if t.is_word("neither")
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| !nt.in_paren && nt.is_word("player"))
        {
            let take_end = (idx + 5).min(tokens.len());
            if let Some(take_rel) = tokens[idx + 2..take_end]
                .iter()
                .position(|nt| !nt.in_paren && nt.is_any_word(&["take", "takes"]))
            {
                let take_idx = idx + 2 + take_rel;
                let dmg_end = (take_idx + 6).min(tokens.len());
                for (d_rel, dt) in tokens[take_idx + 1..dmg_end].iter().enumerate() {
                    if dt.in_paren {
                        continue;
                    }
                    if matches!(
                        dt.tok,
                        Token::Period
                            | Token::Semicolon
                            | Token::Colon
                            | Token::Comma
                            | Token::Conjunction(_)
                            | Token::StatKw(_)
                    ) {
                        break;
                    }
                    let d_idx = take_idx + 1 + d_rel;
                    if dt.is_word("damage") && !is_damage_timing_phrase(tokens, d_idx) {
                        return true;
                    }
                }
            }
        }

        // Pattern 1b: `"do/does not take"` or `"don't/doesn't take"` followed by optional damage
        // modifiers and a non-timing `"damage"` token within the same clause.
        let neg_take_after = if t.is_any_word(&["do", "does"])
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| !nt.in_paren && nt.is_word("not"))
            && tokens
                .get(idx + 2)
                .is_some_and(|nt| !nt.in_paren && nt.is_word("take"))
        {
            Some(idx + 3)
        } else if t.is_any_word(&["don't", "doesn't"])
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| !nt.in_paren && nt.is_word("take"))
        {
            Some(idx + 2)
        } else {
            None
        };
        if let Some(after_take) = neg_take_after {
            for (d_rel, dt) in tokens[after_take..].iter().enumerate() {
                if dt.in_paren {
                    continue;
                }
                if matches!(
                    dt.tok,
                    Token::Period
                        | Token::Semicolon
                        | Token::Colon
                        | Token::Comma
                        | Token::Conjunction(_)
                        | Token::And
                        | Token::StatKw(_)
                ) {
                    break;
                }
                let d_idx = after_take + d_rel;
                if dt.is_word("damage") && !is_damage_timing_phrase(tokens, d_idx) {
                    return true;
                }
                if !dt.is_any_word(&[
                    "any",
                    "further",
                    "more",
                    "battle",
                    "effect",
                    "piercing",
                    "additional",
                ]) {
                    break;
                }
            }
        }

        if !t.is_word("damage") || is_damage_timing_phrase(tokens, idx) {
            continue;
        }

        // Pattern 2: `no|0 [further|more|any|battle|effect|piercing|additional]* damage`
        let back_start = idx.saturating_sub(4);
        for b_idx in (back_start..idx).rev() {
            let bt = &tokens[b_idx];
            if bt.in_paren {
                break;
            }
            if bt.is_word("no") || matches!(bt.tok, Token::Number(0)) {
                return true;
            }
            if !bt.is_any_word(&[
                "further",
                "more",
                "other",
                "any",
                "battle",
                "effect",
                "piercing",
                "additional",
            ]) {
                break;
            }
        }

        // Pattern 3: `<damage> ... becomes/become 0`, `reduce <damage> ... to 0`,
        // or `make[s]/making <damage> ... 0` (scanning up to the next clause boundary).
        let mut has_make_before = false;
        for m_idx in (idx.saturating_sub(6)..idx).rev() {
            let mt = &tokens[m_idx];
            if mt.in_paren {
                continue;
            }
            if matches!(
                mt.tok,
                Token::Period
                    | Token::Semicolon
                    | Token::Colon
                    | Token::Comma
                    | Token::Conjunction(_)
                    | Token::And
                    | Token::StatKw(_)
            ) {
                break;
            }
            if mt.is_any_word(&["make", "makes", "making"])
                && !is_negated_token_window(tokens, m_idx)
            {
                has_make_before = true;
                break;
            }
        }
        for f_idx in idx + 1..tokens.len() {
            let ft = &tokens[f_idx];
            if ft.in_paren {
                continue;
            }
            if matches!(
                ft.tok,
                Token::Period
                    | Token::Semicolon
                    | Token::Colon
                    | Token::Comma
                    | Token::Conjunction(_)
                    | Token::And
                    | Token::StatKw(_)
            ) {
                break;
            }
            if ft.is_any_word(&["becomes", "become"])
                && tokens
                    .get(f_idx + 1)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::Number(0)))
                && !tokens
                    .get(f_idx + 2)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)))
            {
                return true;
            }
            if ft.is_word("to")
                && tokens
                    .get(f_idx + 1)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::Number(0)))
                && !tokens
                    .get(f_idx + 2)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)))
            {
                let has_reduce = tokens[idx.saturating_sub(5)..f_idx].iter().any(|rt| {
                    !rt.in_paren && rt.is_any_word(&["reduce", "reduces", "reduced", "change"])
                });
                if has_reduce {
                    return true;
                }
            }
            if has_make_before
                && matches!(ft.tok, Token::Number(0))
                && !tokens
                    .get(f_idx + 1)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)))
            {
                let is_clause_final = tokens.get(f_idx + 1).is_none_or(|nt| {
                    matches!(
                        nt.tok,
                        Token::Period
                            | Token::Semicolon
                            | Token::Colon
                            | Token::Comma
                            | Token::Conjunction(_)
                            | Token::And
                            | Token::Or
                    ) || nt.is_any_word(&["instead", "this", "during", "until", "for", "also"])
                });
                if is_clause_final {
                    return true;
                }
            }
        }
    }
    false
}

/// Structured token-window detector for active and passive damage halving/doubling modifiers
/// (`HalveBattleDamage` / `DoubleBattleDamage`), ensuring `"halve/double"` governs damage
/// rather than `Token::StatKw` (e.g., `Battlewasp - Halberd the Charge` `"halve the ATK ... during that damage calculation only"`).
fn detect_damage_scale_modifier(tokens: &[SpannedToken<'_>]) -> Option<SubActionDetail> {
    if !has_non_timing_damage_token(tokens) {
        return None;
    }

    // 1. Active voice: `halve[s] / double[s] [all|any|the|that|battle|effect]* damage`
    // (stops immediately at `Token::StatKw`, `lp`/`life`, or clause boundaries).
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren || is_negated_token_window(tokens, idx) {
            continue;
        }
        let scale_kind = if t.is_any_word(&["halve", "halves"]) {
            Some(SubActionDetail::HalveBattleDamage)
        } else if t.is_any_word(&["double", "doubles"]) {
            Some(SubActionDetail::DoubleBattleDamage)
        } else {
            None
        };
        if let Some(detail) = scale_kind {
            // Skip `"equal to double that amount"` / `"equal to half ..."` burn formulas.
            let preceded_by_equal = tokens[idx.saturating_sub(2)..idx]
                .iter()
                .any(|pt| !pt.in_paren && pt.is_word("equal"));
            if preceded_by_equal {
                continue;
            }
            let obj_end = (idx + 7).min(tokens.len());
            for j in idx + 1..obj_end {
                let nt = &tokens[j];
                if nt.in_paren {
                    continue;
                }
                if matches!(
                    nt.tok,
                    Token::Period
                        | Token::Semicolon
                        | Token::Colon
                        | Token::Comma
                        | Token::Conjunction(_)
                        | Token::And
                        | Token::StatKw(_)
                ) || nt.is_any_word(&["lp", "life"])
                {
                    break;
                }
                if nt.is_word("damage") && !is_damage_timing_phrase(tokens, j) {
                    return Some(detail);
                }
            }
        }
    }

    // 2. Passive / predicate voice anchored on a real `"damage"` token:
    // - `"half [the|of|as much] [battle|effect] damage"` (not preceded by `"equal"`)
    // - `"<damage> ... is/are/becomes/become halved/half/doubled/double"`
    for (d_idx, dt) in tokens.iter().enumerate() {
        if dt.in_paren || !dt.is_word("damage") || is_damage_timing_phrase(tokens, d_idx) {
            continue;
        }

        // 2a. Pre-nominal `"half ... damage"` (e.g., `"you take half the battle damage"`).
        let back_start = d_idx.saturating_sub(4);
        for b_idx in (back_start..d_idx).rev() {
            let bt = &tokens[b_idx];
            if bt.in_paren {
                break;
            }
            if bt.is_word("half") && !is_negated_token_window(tokens, b_idx) {
                let preceded_by_equal = tokens[b_idx.saturating_sub(2)..b_idx]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_word("equal"));
                if !preceded_by_equal {
                    return Some(SubActionDetail::HalveBattleDamage);
                }
                break;
            }
            if !bt.is_any_word(&["the", "of", "all", "any", "as", "much", "battle", "effect"]) {
                break;
            }
        }

        // 2b. Post-nominal predicate: `"<damage> ... is/are/becomes/become [also] halved/doubled"`.
        for f_idx in d_idx + 1..tokens.len() {
            let ft = &tokens[f_idx];
            if ft.in_paren {
                continue;
            }
            if matches!(
                ft.tok,
                Token::Period
                    | Token::Semicolon
                    | Token::Colon
                    | Token::Conjunction(_)
                    | Token::StatKw(_)
            ) || ft.is_word("equal")
            {
                break;
            }
            if ft.is_any_word(&["lp", "life"]) {
                // Allow `"lp"` / `"life"` inside a prepositional/participial recipient phrase
                // modifying the damage subject (e.g., Susa Soldier `"to your opponent's Life
                // Points"`, Piranha Army `"by attacking your opponent's Life Points directly"`),
                // while still stopping if a fresh LP subject begins.
                let mut back = f_idx;
                let back_limit = f_idx.saturating_sub(6).max(d_idx + 1);
                let mut in_recipient_phrase = false;
                while back > back_limit {
                    let prev = &tokens[back - 1];
                    if prev.in_paren {
                        back -= 1;
                        continue;
                    }
                    if prev.is_any_word(&["to", "attacking"]) {
                        in_recipient_phrase = true;
                        break;
                    }
                    if !prev.is_any_word(&[
                        "your",
                        "opponent's",
                        "opponent",
                        "their",
                        "both",
                        "either",
                        "each",
                        "a",
                        "the",
                        "player's",
                        "players'",
                        "its",
                        "owner's",
                        "controller's",
                    ]) {
                        break;
                    }
                    back -= 1;
                }
                if in_recipient_phrase {
                    continue;
                }
                break;
            }
            if ft.is_any_word(&["is", "are", "becomes", "become"])
                && !is_negated_token_window(tokens, f_idx)
            {
                let mut k = f_idx + 1;
                while k < tokens.len()
                    && (tokens[k].in_paren || tokens[k].is_any_word(&["also", "instead"]))
                {
                    k += 1;
                }
                if let Some(pt) = tokens.get(k) {
                    if pt.is_any_word(&["halved", "half"]) {
                        return Some(SubActionDetail::HalveBattleDamage);
                    }
                    if pt.is_any_word(&["doubled", "double"]) {
                        return Some(SubActionDetail::DoubleBattleDamage);
                    }
                }
            }
        }
    }

    None
}

/// Structured token-window check for damage reflection clauses (`ReflectDamage`), covering
/// `Dimension Wall`, `Ohime the Manifested Mikanko`, `Barrel Behind the Door`, `Spell of Pain`,
/// and multiplied reflection clauses such as `Crimson Fire`.
fn is_damage_reflection_clause(tokens: &[SpannedToken<'_>], view: &ClauseTokenView<'_>) -> bool {
    if is_damage_negated_clause(tokens) {
        return false;
    }
    if view.has_seq(&["inflicted", "to", "your", "opponent", "instead"]) {
        return true;
    }
    let has_scale_mod = detect_damage_scale_modifier(tokens).is_some();
    let has_reflect_confirmation = view.has_word("instead")
        || view.has_any_seq(&[
            &["you", "would", "have", "taken"],
            &["you", "would", "take"],
        ]);
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren || !t.is_word("opponent") {
            continue;
        }
        let mut cursor = idx + 1;
        if tokens
            .get(cursor)
            .is_some_and(|at| !at.in_paren && at.is_word("also"))
        {
            cursor += 1;
        }
        let Some(verb_tok) = tokens.get(cursor) else {
            continue;
        };
        if verb_tok.in_paren || !verb_tok.is_word("takes") {
            continue;
        }
        cursor += 1;
        let has_leading_mult = tokens
            .get(cursor)
            .is_some_and(|mt| !mt.in_paren && mt.is_any_word(&["twice", "double", "half"]));
        if has_leading_mult {
            cursor += 1;
        }
        let Some(det_tok) = tokens.get(cursor) else {
            continue;
        };
        if det_tok.in_paren || !det_tok.is_any_word(&["any", "all", "the", "that"]) {
            continue;
        }
        let mut d_idx = cursor + 1;
        if tokens
            .get(d_idx)
            .is_some_and(|mt| !mt.in_paren && mt.is_any_word(&["battle", "effect"]))
        {
            d_idx += 1;
        }
        let hits_damage = tokens.get(d_idx).is_some_and(|dt| {
            !dt.in_paren && dt.is_word("damage") && !is_damage_timing_phrase(tokens, d_idx)
        });
        if hits_damage {
            if !has_leading_mult && !has_scale_mod && det_tok.is_any_word(&["any", "all"]) {
                return true;
            }
            // `"opponent [also] takes [twice|double|half] the/that/any/all [battle|effect] damage ... instead / you would [have] take[n]"`
            if has_reflect_confirmation {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when `view` introduces a symmetric player antecedent (`"a player"`,
/// `"a player's"`, `"either player"`, `"each player"`, `"both players"`, `"turn player"`,
/// `"summoning player"`, and possessives).
#[inline]
fn has_symmetric_player_antecedent(view: &ClauseTokenView<'_>) -> bool {
    view.has_any_seq(&[
        &["a", "player"],
        &["a", "player's"],
        &["either", "player"],
        &["either", "player's"],
        &["each", "player"],
        &["each", "player's"],
        &["both", "players"],
        &["both", "players'"],
        &["turn", "player"],
        &["turn", "player's"],
        &["summoning", "player"],
        &["summoning", "player's"],
    ])
}

/// Returns `true` when a bullet intro sentence affirmatively grants bullet activation/effects
/// to a symmetric player (e.g. `"The turn player can activate these effect(s)."` on
/// Mausoleum of the Emperor, or `"Each player receives effects..."` on Clear World),
/// excluding negated prohibitions like `"Neither player can activate cards..."`.
fn has_symmetric_bullet_activator(tokens: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&[
            "activate",
            "activates",
            "apply",
            "applies",
            "receive",
            "receives",
        ]) {
            let subj = slice_immediate_subject(tokens, idx);
            if subj.is_empty() {
                continue;
            }
            let subj_view = ClauseTokenView::from_tokens(subj);
            if subj_view.has_any_word(&["cannot", "can't", "neither", "not"]) {
                continue;
            }
            if has_symmetric_player_antecedent(&subj_view) {
                return true;
            }
        }
    }
    false
}

/// Verb-anchored controller resolution for `SubActionDetail::PreventDamage`, inspecting
/// the clause subject around `take`/`takes`/`receive`/`receives` (including negated
/// auxiliaries like `"opponent doesn't take"` / `"opponent does not take"` and relativized
/// objects like `"damage your opponent takes becomes 0"`) or the prepositional recipient
/// after `"damage"` (`"damage to <player> becomes 0"`).
fn detect_prevent_damage_controller(
    tokens: &[SpannedToken<'_>],
    opp_ctx: bool,
    sym_player_ctx: bool,
) -> TargetController {
    let classify_player_phrase = |view: &ClauseTokenView<'_>,
                                  before_slice: &[SpannedToken<'_>]|
     -> Option<TargetController> {
        if has_symmetric_player_antecedent(view)
            || view.has_any_seq(&[
                &["neither", "player"],
                &["1", "player"],
                &["the", "player", "with"],
                &["the", "player", "who"],
                &["the", "player", "whose"],
            ])
        {
            return Some(TargetController::AllOnField);
        }
        if view.has_any_seq(&[
            &["this", "card's", "controller"],
            &["controller", "of", "this", "card"],
        ]) {
            return Some(TargetController::SelfControl);
        }
        if view.has_any_word(&["opponent", "opponent's"]) {
            return Some(TargetController::OpponentControl);
        }
        if view.has_word("they") || view.has_seq(&["that", "player"]) {
            let before_view = ClauseTokenView::from_tokens(before_slice);
            let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
            let before_has_sym = has_symmetric_player_antecedent(&before_view);
            if before_has_opp && !before_has_sym {
                return Some(TargetController::OpponentControl);
            }
            if before_has_sym || sym_player_ctx {
                return Some(TargetController::AllOnField);
            }
            if opp_ctx {
                return Some(TargetController::OpponentControl);
            }
            return Some(TargetController::SelfControl);
        }
        if view.has_any_word(&["you", "your"]) {
            return Some(TargetController::SelfControl);
        }
        None
    };

    // 1. Anchor on a damage-taking verb (`take`/`takes`/`receive`/`receives`), skipping any
    //    intervening negated auxiliaries (`doesn't`, `does not`, `do not`, `don't`, `cannot`, etc.)
    //    and scanning the subject phrase up to the nearest clause boundary or relativized `damage`.
    let verb_pos = tokens.iter().enumerate().position(|(idx, t)| {
        if t.in_paren || !t.is_any_word(&["take", "takes", "receive", "receives"]) {
            return false;
        }
        let after_has_damage = tokens[idx + 1..(idx + 8).min(tokens.len())]
            .iter()
            .enumerate()
            .any(|(off, nt)| {
                !nt.in_paren
                    && nt.is_word("damage")
                    && !is_damage_timing_phrase(tokens, idx + 1 + off)
            });
        let before_has_damage =
            tokens[idx.saturating_sub(6)..idx]
                .iter()
                .enumerate()
                .any(|(off, pt)| {
                    let abs = idx.saturating_sub(6) + off;
                    !pt.in_paren && pt.is_word("damage") && !is_damage_timing_phrase(tokens, abs)
                });
        after_has_damage || before_has_damage
    });

    if let Some(vpos) = verb_pos {
        let mut subj_end = vpos;
        while subj_end > 0 {
            let prev = &tokens[subj_end - 1];
            if prev.in_paren {
                subj_end -= 1;
                continue;
            }
            if prev.is_any_word(&[
                "not", "do", "does", "don't", "doesn't", "cannot", "can't", "will", "won't",
                "would", "wouldn't", "never", "also", "still", "can", "may", "must",
            ]) {
                subj_end -= 1;
            } else {
                break;
            }
        }
        let tight = slice_immediate_subject(tokens, subj_end);
        let tight_no_damage = !tight.iter().any(|t| !t.in_paren && t.is_word("damage"));
        if tight_no_damage && !tight.is_empty() {
            let tight_view = ClauseTokenView::from_tokens(tight);
            let tight_start = subj_end.saturating_sub(tight.len());
            if let Some(ctrl) = classify_player_phrase(&tight_view, &tokens[..tight_start]) {
                return ctrl;
            }
        }
        let mut subj_start = subj_end;
        let limit = subj_end.saturating_sub(10);
        while subj_start > limit {
            let prev = &tokens[subj_start - 1];
            let is_demonstrative_that_player = prev.is_word("that")
                && tokens
                    .get(subj_start)
                    .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["player", "player's"]));
            if prev.in_paren
                || matches!(
                    prev.tok,
                    Token::Comma | Token::Semicolon | Token::Colon | Token::Period
                )
                || (prev.is_word("damage") && !is_damage_timing_phrase(tokens, subj_start - 1))
                || (!is_demonstrative_that_player
                    && prev.is_any_word(&[
                        "and", "then", "also", "but", "if", "when", "while", "unless", "or",
                        "that", "which", "make", "makes",
                    ]))
            {
                break;
            }
            subj_start -= 1;
        }
        if subj_start < subj_end {
            let wide = &tokens[subj_start..subj_end];
            let wide_view = ClauseTokenView::from_tokens(wide);
            if let Some(ctrl) = classify_player_phrase(&wide_view, &tokens[..subj_start]) {
                return ctrl;
            }
        }
    }

    // 2. Prepositional recipient after a non-timing `"damage"` token (e.g., `"Any battle damage
    //    to your opponent becomes 0"`, `"Battle damage to either player ... becomes 0"`).
    for (idx, t) in tokens.iter().enumerate() {
        if !t.in_paren
            && t.is_word("damage")
            && !is_damage_timing_phrase(tokens, idx)
            && tokens
                .get(idx + 1)
                .is_some_and(|nt| !nt.in_paren && nt.is_word("to"))
        {
            let mut end = (idx + 2).min(tokens.len());
            let max_end = (idx + 8).min(tokens.len());
            while end < max_end {
                let et = &tokens[end];
                if !et.in_paren
                    && (matches!(
                        et.tok,
                        Token::Comma | Token::Semicolon | Token::Colon | Token::Period
                    ) || et.is_any_word(&["from", "becomes", "become", "is", "are", "reduced"]))
                {
                    break;
                }
                end += 1;
            }
            let recip_view = ClauseTokenView::from_tokens(&tokens[idx + 2..end]);
            if let Some(ctrl) = classify_player_phrase(&recip_view, &tokens[..idx]) {
                return ctrl;
            }
        }
    }

    // 3. Clause-level fallback for explicit symmetric antecedents without a `take` verb.
    let sub_view = ClauseTokenView::from_tokens(tokens);
    if has_symmetric_player_antecedent(&sub_view) || sub_view.has_seq(&["neither", "player"]) {
        return TargetController::AllOnField;
    }

    TargetController::SelfControl
}

/// Verb-anchored controller resolution for `ActionKind::DamageLP`, avoiding unanchored
/// `"your opponent"` matches when a self-damage clause merely references opponent cards.
fn detect_damage_lp_controller(
    tokens: &[SpannedToken<'_>],
    actor: crate::types::ClauseActor,
    opp_ctx: bool,
    sym_player_ctx: bool,
) -> Option<TargetController> {
    if let Some(inflict_pos) = tokens
        .iter()
        .position(|t| !t.in_paren && t.is_any_word(&["inflict", "inflicts", "inflicting"]))
    {
        let after_view = ClauseTokenView::from_tokens(&tokens[inflict_pos + 1..]);
        if after_view.has_any_seq(&[&["both", "players"], &["each", "player"]]) {
            return Some(TargetController::AllOnField);
        }
        let hits_opp = after_view.has_any_seq(&[
            &["to", "your", "opponent"],
            &["to", "your", "opponent's"],
            &["to", "them"],
            &["to", "their", "opponent"],
        ]);
        let hits_self = after_view.has_any_seq(&[
            &["to", "you"],
            &["to", "yourself"],
            &["to", "your", "lp"],
            &["to", "your", "life"],
        ]);
        if hits_opp && hits_self {
            return Some(TargetController::AllOnField);
        }
        if hits_opp {
            return Some(TargetController::OpponentControl);
        }
        if hits_self {
            return Some(TargetController::SelfControl);
        }
        return Some(TargetController::OpponentControl);
    }

    let find_take_lose = |require_lp_tail: bool| -> Option<usize> {
        tokens.iter().enumerate().position(|(idx, t)| {
            if t.in_paren || !t.is_any_word(&["take", "takes", "lose", "loses"]) {
                return false;
            }
            if !require_lp_tail {
                return true;
            }
            let tail_end = (idx + 6).min(tokens.len());
            tokens[idx + 1..tail_end].iter().any(|nt| {
                !nt.in_paren && nt.is_any_word(&["damage", "lp", "life", "battle", "effect"])
            })
        })
    };

    if let Some(verb_pos) = find_take_lose(true).or_else(|| find_take_lose(false)) {
        let subj = slice_immediate_subject(tokens, verb_pos);
        let subj_view = ClauseTokenView::from_tokens(subj);
        if subj_view.has_any_seq(&[
            &["both", "players"],
            &["each", "player"],
            &["either", "player"],
            &["a", "player"],
            &["1", "player"],
            &["turn", "player"],
            &["summoning", "player"],
        ]) {
            return Some(TargetController::AllOnField);
        }
        if subj_view.has_any_seq(&[
            &["this", "card's", "controller"],
            &["controller", "of", "this", "card"],
        ]) {
            return Some(TargetController::SelfControl);
        }
        if subj_view.has_any_word(&["opponent", "opponent's"]) {
            return Some(TargetController::OpponentControl);
        }
        if subj_view.has_word("you") {
            return Some(TargetController::SelfControl);
        }
        if subj_view.has_word("they") || subj_view.has_seq(&["that", "player"]) {
            let before_view = ClauseTokenView::from_tokens(&tokens[..verb_pos]);
            let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
            let before_has_sym = has_symmetric_player_antecedent(&before_view);
            if before_has_opp && !before_has_sym {
                return Some(TargetController::OpponentControl);
            }
            if before_has_sym || sym_player_ctx {
                return Some(TargetController::AllOnField);
            }
            if opp_ctx {
                return Some(TargetController::OpponentControl);
            }
        }
        // When the tight 5-token subject window does not identify a player, expand back to the
        // nearest clause boundary (up to 10 tokens, matching `detect_prevent_damage_controller`)
        // to handle longer role-possessor subjects such as `"the controller of that Equip Spell
        // Card takes 1000 points of damage"` (Morale Boost #93671934).
        let mut wide_start = verb_pos;
        let wide_limit = verb_pos.saturating_sub(10);
        while wide_start > wide_limit {
            let prev = &tokens[wide_start - 1];
            let is_demonstrative_that = prev.is_word("that")
                && (tokens
                    .get(wide_start)
                    .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["player", "player's"]))
                    || (wide_start >= 2
                        && !tokens[wide_start - 2].in_paren
                        && tokens[wide_start - 2]
                            .is_any_word(&["of", "by", "from", "in", "on", "to", "with", "for"])));
            if prev.in_paren
                || matches!(
                    prev.tok,
                    Token::Comma | Token::Semicolon | Token::Colon | Token::Period
                )
                || (!is_demonstrative_that
                    && prev.is_any_word(&[
                        "and", "then", "also", "but", "if", "when", "while", "unless", "or",
                        "that", "which", "do", "make", "makes",
                    ]))
            {
                break;
            }
            wide_start -= 1;
        }
        let wide_subj = &tokens[wide_start..verb_pos];
        if wide_subj.len() > subj.len() {
            let wide_view = ClauseTokenView::from_tokens(wide_subj);
            if wide_view.has_any_seq(&[
                &["both", "players"],
                &["each", "player"],
                &["either", "player"],
                &["a", "player"],
                &["1", "player"],
                &["turn", "player"],
                &["summoning", "player"],
            ]) {
                return Some(TargetController::AllOnField);
            }
            if wide_view.has_any_seq(&[
                &["this", "card's", "controller"],
                &["controller", "of", "this", "card"],
                &["this", "card's", "owner"],
                &["owner", "of", "this", "card"],
            ]) {
                return Some(TargetController::SelfControl);
            }
            if wide_view.has_any_word(&["opponent", "opponent's"]) {
                return Some(TargetController::OpponentControl);
            }
            if wide_view.has_any_seq(&[&["the", "controller", "of"], &["the", "owner", "of"]]) {
                if wide_view.has_any_word(&["you", "your"]) {
                    return Some(TargetController::SelfControl);
                }
                let before_view = ClauseTokenView::from_tokens(&tokens[..wide_start]);
                let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
                let before_has_sym = has_symmetric_player_antecedent(&before_view);
                if before_has_opp && !before_has_sym {
                    return Some(TargetController::OpponentControl);
                }
                if before_has_sym || sym_player_ctx {
                    return Some(TargetController::AllOnField);
                }
                if opp_ctx {
                    return Some(TargetController::OpponentControl);
                }
                if before_view.has_any_word(&["you", "your"]) {
                    return Some(TargetController::SelfControl);
                }
                return Some(TargetController::AllOnField);
            }
        }
        if tokens[verb_pos].is_any_word(&["take", "lose"]) {
            // Base/imperative `take`/`lose` with no third-person subject defaults to You
            // unless the clause actor is explicitly Opponent with a non-empty subject.
            if actor == crate::types::ClauseActor::Opponent && !subj.is_empty() {
                return Some(TargetController::OpponentControl);
            }
            return Some(TargetController::SelfControl);
        }
        return Some(TargetController::OpponentControl);
    }

    if let Some(ctrl) = detect_active_halve_lp_controller(tokens, opp_ctx, sym_player_ctx) {
        return Some(ctrl);
    }

    if actor == crate::types::ClauseActor::Opponent {
        return Some(TargetController::OpponentControl);
    }
    None
}

/// Object-possessor controller resolution for active LP halving (`"halve <possessor>'s LP"`),
/// shared between `ActionKind::PayLP` and `ActionKind::DamageLP` (`StatHalve`).
fn detect_active_halve_lp_controller(
    tokens: &[SpannedToken<'_>],
    opp_ctx: bool,
    sym_player_ctx: bool,
) -> Option<TargetController> {
    for (idx, t) in tokens.iter().enumerate() {
        if !t.in_paren && t.is_any_word(&["halve", "halves"]) {
            let mut obj_end = idx + 1;
            let mut found_lp = false;
            while obj_end < tokens.len() {
                let nt = &tokens[obj_end];
                if !nt.in_paren {
                    if nt.is_any_word(&["lp", "life"]) {
                        found_lp = true;
                        break;
                    }
                    if matches!(
                        nt.tok,
                        Token::Period
                            | Token::Semicolon
                            | Token::Colon
                            | Token::Comma
                            | Token::Conjunction(_)
                    ) {
                        break;
                    }
                }
                obj_end += 1;
            }
            if found_lp {
                let obj_view = ClauseTokenView::from_tokens(&tokens[idx + 1..obj_end]);
                if has_symmetric_player_antecedent(&obj_view)
                    || obj_view.has_any_seq(&[
                        &["its", "owner's"],
                        &["their", "owner's"],
                        &["its", "controller's"],
                        &["their", "controller's"],
                    ])
                {
                    return Some(TargetController::AllOnField);
                }
                if obj_view.has_any_seq(&[
                    &["this", "card's", "controller"],
                    &["this", "card's", "controller's"],
                    &["controller", "of", "this", "card"],
                ]) {
                    return Some(TargetController::SelfControl);
                }
                if obj_view.has_any_word(&["opponent", "opponent's"]) {
                    return Some(TargetController::OpponentControl);
                }
                if obj_view.has_word("their")
                    || obj_view.has_any_seq(&[&["that", "player's"], &["that", "player"]])
                {
                    let before_view = ClauseTokenView::from_tokens(&tokens[..idx]);
                    let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
                    let before_has_sym = has_symmetric_player_antecedent(&before_view);
                    if before_has_opp && !before_has_sym {
                        return Some(TargetController::OpponentControl);
                    }
                    if before_has_sym || sym_player_ctx {
                        return Some(TargetController::AllOnField);
                    }
                    if opp_ctx {
                        return Some(TargetController::OpponentControl);
                    }
                    return Some(TargetController::SelfControl);
                }
                if obj_view.has_word("your") {
                    return Some(TargetController::SelfControl);
                }
            }
        }
    }
    None
}

/// Verb-anchored subject resolution for `ActionKind::PayLP`, inspecting the immediate subject
/// preceding `pay`/`pays`/`paying` (or `LP are/is halved`) before falling back to outer clause actor.
fn detect_pay_lp_subject(
    tokens: &[SpannedToken<'_>],
    opp_ctx: bool,
    sym_player_ctx: bool,
) -> Option<TargetController> {
    if let Some(pay_pos) = tokens
        .iter()
        .position(|t| !t.in_paren && t.is_any_word(&["pay", "pays", "paying"]))
    {
        let subj = slice_immediate_subject(tokens, pay_pos);
        if !subj.is_empty() {
            let subj_view = ClauseTokenView::from_tokens(subj);
            if subj_view.has_any_seq(&[
                &["both", "players"],
                &["each", "player"],
                &["either", "player"],
                &["a", "player"],
                &["1", "player"],
                &["turn", "player"],
                &["summoning", "player"],
            ]) {
                return Some(TargetController::AllOnField);
            }
            if subj_view.has_any_seq(&[
                &["this", "card's", "controller"],
                &["controller", "of", "this", "card"],
            ]) {
                return Some(TargetController::SelfControl);
            }
            if subj_view.has_any_word(&["opponent", "opponent's"]) {
                return Some(TargetController::OpponentControl);
            }
            if subj_view.has_word("they") || subj_view.has_seq(&["that", "player"]) {
                let before_view = ClauseTokenView::from_tokens(&tokens[..pay_pos]);
                let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
                let before_has_sym = has_symmetric_player_antecedent(&before_view);
                if before_has_opp && !before_has_sym {
                    return Some(TargetController::OpponentControl);
                }
                if before_has_sym || sym_player_ctx {
                    return Some(TargetController::AllOnField);
                }
                if opp_ctx {
                    return Some(TargetController::OpponentControl);
                }
            }
            if subj_view.has_any_word(&["you", "your"]) {
                return Some(TargetController::SelfControl);
            }
        }
    }

    // Handle active LP halving (e.g., `"halve its owner's LP"`, `"halve both players' LP"`,
    // `"halve your opponent's LP"`, `"halve your LP"`).
    if let Some(ctrl) = detect_active_halve_lp_controller(tokens, opp_ctx, sym_player_ctx) {
        return Some(ctrl);
    }

    // Handle passive LP halving (e.g., `"your LP are halved"`, `"your opponent's LP is halved"`)
    for (idx, t) in tokens.iter().enumerate() {
        if !t.in_paren && t.is_any_word(&["lp", "life"]) {
            let tail_end = (idx + 4).min(tokens.len());
            let tail_view = ClauseTokenView::from_tokens(&tokens[idx + 1..tail_end]);
            if tail_view.has_any_word(&["halved", "half"]) {
                let subj = slice_immediate_subject(tokens, idx);
                let subj_view = ClauseTokenView::from_tokens(subj);
                if subj_view.has_any_seq(&[&["both", "players'"], &["each", "player's"]]) {
                    return Some(TargetController::AllOnField);
                }
                if subj_view.has_any_word(&["opponent", "opponent's"]) {
                    return Some(TargetController::OpponentControl);
                }
                if subj_view.has_word("their") && sym_player_ctx {
                    return Some(TargetController::AllOnField);
                }
                if subj_view.has_word("your") {
                    return Some(TargetController::SelfControl);
                }
            }
        }
    }

    None
}

/// Verb-anchored subject resolution for `ActionKind::RecoverLP`, inspecting the immediate subject
/// preceding `gain`/`recover`/`increase`/`restore` before falling back to the outer clause actor.
fn detect_recover_lp_subject(
    tokens: &[SpannedToken<'_>],
    opp_ctx: bool,
    sym_player_ctx: bool,
) -> Option<TargetController> {
    let find_recover_verb = |require_lp_tail: bool| -> Option<usize> {
        tokens.iter().enumerate().position(|(idx, t)| {
            if t.in_paren {
                return false;
            }
            if t.is_any_word(&["recover", "recovers", "recovering", "restore", "restores"]) {
                return true;
            }
            if t.is_any_word(&[
                "gain",
                "gains",
                "gaining",
                "increase",
                "increases",
                "increasing",
            ]) {
                if !require_lp_tail {
                    return true;
                }
                let tail_end = (idx + 6).min(tokens.len());
                return tokens[idx + 1..tail_end]
                    .iter()
                    .any(|nt| !nt.in_paren && nt.is_any_word(&["lp", "life"]));
            }
            false
        })
    };

    let verb_pos = find_recover_verb(true).or_else(|| find_recover_verb(false))?;

    // Transitive `"increase <possessor>'s LP / Life Points"` (e.g. Burning Algae, Prime Material
    // Dragon): resolve the possessor in the structured object slice up to `"lp"` / `"life"`.
    if tokens[verb_pos].is_any_word(&["increase", "increases", "increasing"]) {
        let mut obj_end = verb_pos + 1;
        let mut found_lp = false;
        while obj_end < tokens.len() {
            let t = &tokens[obj_end];
            if !t.in_paren {
                if t.is_any_word(&["lp", "life"]) {
                    found_lp = true;
                    break;
                }
                if matches!(
                    t.tok,
                    Token::Period | Token::Semicolon | Token::Colon | Token::Comma
                ) {
                    break;
                }
            }
            obj_end += 1;
        }
        if found_lp {
            let obj_view = ClauseTokenView::from_tokens(&tokens[verb_pos + 1..obj_end]);
            if has_symmetric_player_antecedent(&obj_view) {
                return Some(TargetController::AllOnField);
            }
            if obj_view.has_any_seq(&[
                &["this", "card's", "controller"],
                &["this", "card's", "controller's"],
                &["controller", "of", "this", "card"],
            ]) {
                return Some(TargetController::SelfControl);
            }
            if obj_view.has_any_word(&["opponent", "opponent's"]) {
                return Some(TargetController::OpponentControl);
            }
            if obj_view.has_word("their")
                || obj_view.has_any_seq(&[&["that", "player's"], &["that", "player"]])
            {
                let before_view = ClauseTokenView::from_tokens(&tokens[..verb_pos]);
                let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
                let before_has_sym = has_symmetric_player_antecedent(&before_view);
                if before_has_opp && !before_has_sym {
                    return Some(TargetController::OpponentControl);
                }
                if before_has_sym || sym_player_ctx {
                    return Some(TargetController::AllOnField);
                }
                if opp_ctx {
                    return Some(TargetController::OpponentControl);
                }
                return Some(TargetController::SelfControl);
            }
            if obj_view.has_word("your") {
                return Some(TargetController::SelfControl);
            }

            // Post-nominal prepositional possessor immediately following `"LP"` / `"Life Points"`
            // when introduced by `"of"` (e.g., Rain of Mercy `"increase the Life Points of both
            // players by 1000 points"`, Morale Boost `"increase the Life Points of the controller
            // of that Equip Spell Card by 1000 points"`).
            let mut post_start = obj_end + 1;
            if tokens[obj_end].is_word("life")
                && tokens
                    .get(post_start)
                    .is_some_and(|t| !t.in_paren && t.is_any_word(&["point", "points"]))
            {
                post_start += 1;
            }
            if tokens
                .get(post_start)
                .is_some_and(|t| !t.in_paren && t.is_word("of"))
            {
                let mut post_end = post_start + 1;
                while post_end < tokens.len() {
                    let t = &tokens[post_end];
                    if !t.in_paren
                        && (t.is_word("by")
                            || matches!(
                                t.tok,
                                Token::Period
                                    | Token::Semicolon
                                    | Token::Colon
                                    | Token::Comma
                                    | Token::Conjunction(_)
                            ))
                    {
                        break;
                    }
                    post_end += 1;
                }
                let post_view = ClauseTokenView::from_tokens(&tokens[post_start + 1..post_end]);
                if has_symmetric_player_antecedent(&post_view) {
                    return Some(TargetController::AllOnField);
                }
                if post_view.has_any_seq(&[
                    &["this", "card's", "controller"],
                    &["controller", "of", "this", "card"],
                ]) {
                    return Some(TargetController::SelfControl);
                }
                if post_view.has_any_word(&["opponent", "opponent's"]) {
                    return Some(TargetController::OpponentControl);
                }
                if post_view.has_any_seq(&[
                    &["the", "controller", "of"],
                    &["the", "owner", "of"],
                    &["that", "player"],
                    &["that", "player's"],
                ]) || post_view.has_any_word(&["their", "them"])
                {
                    let before_view = ClauseTokenView::from_tokens(&tokens[..verb_pos]);
                    let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
                    let before_has_sym = has_symmetric_player_antecedent(&before_view);
                    if before_has_opp && !before_has_sym {
                        return Some(TargetController::OpponentControl);
                    }
                    if before_has_sym || sym_player_ctx {
                        return Some(TargetController::AllOnField);
                    }
                    if opp_ctx {
                        return Some(TargetController::OpponentControl);
                    }
                    return Some(TargetController::SelfControl);
                }
                if post_view.has_any_word(&["you", "your"]) {
                    return Some(TargetController::SelfControl);
                }
            }
        }
    }

    let subj = slice_immediate_subject(tokens, verb_pos);
    if subj.is_empty() {
        return None;
    }
    let subj_view = ClauseTokenView::from_tokens(subj);
    if subj_view.has_any_seq(&[
        &["both", "players"],
        &["each", "player"],
        &["either", "player"],
        &["a", "player"],
        &["1", "player"],
        &["turn", "player"],
        &["summoning", "player"],
    ]) {
        return Some(TargetController::AllOnField);
    }
    if subj_view.has_any_seq(&[
        &["this", "card's", "controller"],
        &["controller", "of", "this", "card"],
    ]) {
        return Some(TargetController::SelfControl);
    }
    if subj_view.has_any_word(&["opponent", "opponent's"]) {
        return Some(TargetController::OpponentControl);
    }
    if subj_view.has_word("they") || subj_view.has_seq(&["that", "player"]) {
        let before_view = ClauseTokenView::from_tokens(&tokens[..verb_pos]);
        let before_has_opp = before_view.has_any_word(&["opponent", "opponent's"]);
        let before_has_sym = has_symmetric_player_antecedent(&before_view);
        if before_has_opp && !before_has_sym {
            return Some(TargetController::OpponentControl);
        }
        if before_has_sym || sym_player_ctx {
            return Some(TargetController::AllOnField);
        }
        if opp_ctx {
            return Some(TargetController::OpponentControl);
        }
        return Some(TargetController::SelfControl);
    }
    if subj_view.has_word("you")
        && !tokens[verb_pos].is_any_word(&["increase", "increases", "increasing"])
    {
        return Some(TargetController::SelfControl);
    }

    None
}

/// Isolates the local token span anchored at the LP verb for `action` so stat filters or
/// separate stat-gain clauses (e.g., `"monster with lower ATK can pay 500 LP for that monster
/// to gain 500 ATK"`) never hijack LP amount extraction.
fn slice_lp_verb_span<'a>(
    toks: &'a [SpannedToken<'a>],
    action: ActionKind,
) -> &'a [SpannedToken<'a>] {
    let start_opt = match action {
        ActionKind::PayLP => toks.iter().position(|t| {
            !t.in_paren
                && t.is_any_word(&[
                    "pay", "pays", "paying", "halve", "halves", "halved", "lose", "loses", "losing",
                ])
        }),
        ActionKind::DamageLP => toks.iter().position(|t| {
            !t.in_paren
                && t.is_any_word(&[
                    "inflict",
                    "inflicts",
                    "inflicting",
                    "take",
                    "takes",
                    "taking",
                    "lose",
                    "loses",
                    "losing",
                    "damage",
                ])
        }),
        ActionKind::RecoverLP => toks.iter().enumerate().position(|(idx, t)| {
            if t.in_paren {
                return false;
            }
            if t.is_any_word(&["recover", "recovers", "recovering", "restore", "restores"]) {
                return true;
            }
            if t.is_any_word(&[
                "gain",
                "gains",
                "gaining",
                "increase",
                "increases",
                "increasing",
            ]) {
                let tail_end = (idx + 5).min(toks.len());
                return toks[idx + 1..tail_end]
                    .iter()
                    .any(|nt| !nt.in_paren && nt.is_any_word(&["lp", "life"]));
            }
            false
        }),
        _ => None,
    };

    let start = start_opt.unwrap_or(0);
    let mut end = toks.len();
    for i in (start + 1)..toks.len() {
        let t = &toks[i];
        if t.in_paren {
            continue;
        }
        if matches!(t.tok, Token::Period | Token::Semicolon) {
            end = i;
            break;
        }
        // Stop before a subsequent stat-change clause (e.g., `"to gain 500 ATK"` after `"pay 500 LP"`)
        if t.is_any_word(&["gain", "gains", "lose", "loses"]) {
            let look_end = (i + 5).min(toks.len());
            let has_stat_obj = toks[i + 1..look_end]
                .iter()
                .any(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)));
            let has_lp_obj = toks[i + 1..look_end]
                .iter()
                .any(|nt| !nt.in_paren && nt.is_any_word(&["lp", "life", "damage"]));
            if has_stat_obj && !has_lp_obj {
                end = i;
                break;
            }
        }
    }
    &toks[start..end]
}

fn extract_lp_amount_spec(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    action: ActionKind,
    sub_detail: SubActionDetail,
) -> LpAmountSpec {
    if !matches!(
        action,
        ActionKind::DamageLP | ActionKind::RecoverLP | ActionKind::PayLP
    ) {
        return LpAmountSpec::Unspecified;
    }
    if sub_detail == SubActionDetail::ReflectDamage {
        return LpAmountSpec::Variable;
    }
    let scan = |toks: &[SpannedToken<'_>]| -> LpAmountSpec {
        let view = ClauseTokenView::from_tokens(toks);
        let has_active_halve_lp = toks.iter().enumerate().any(|(idx, t)| {
            if t.in_paren || !t.is_any_word(&["halve", "halves", "half"]) {
                return false;
            }
            let limit = (idx + 7).min(toks.len());
            for nt in &toks[idx + 1..limit] {
                if nt.in_paren {
                    continue;
                }
                if matches!(
                    nt.tok,
                    Token::StatKw(_)
                        | Token::Period
                        | Token::Semicolon
                        | Token::Colon
                        | Token::Comma
                        | Token::Conjunction(_)
                ) || nt.is_any_word(&[
                    "damage", "battle", "effect", "less", "more", "than", "greater", "lower",
                    "higher",
                ]) {
                    return false;
                }
                if nt.is_any_word(&["lp", "life"]) {
                    return true;
                }
            }
            false
        });
        if sub_detail == SubActionDetail::StatHalve
            || has_active_halve_lp
            || view.has_any_seq(&[
                &["lp", "is", "halved"],
                &["lp", "are", "halved"],
                &["lp", "becomes", "half"],
                &["lp", "become", "half"],
                &["lp", "becomes", "halved"],
                &["lp", "become", "halved"],
                &["life", "points", "are", "halved"],
                &["life", "points", "become", "half"],
                &["life", "points", "becomes", "halved"],
                &["life", "points", "become", "halved"],
            ])
        {
            return LpAmountSpec::HalfLp;
        }

        let lp_toks = slice_lp_verb_span(toks, action);
        let lp_view = ClauseTokenView::from_tokens(lp_toks);

        // 1. Explicit LP numbers & `x N` / `× N` multipliers anchored to the LP verb span
        // (must run BEFORE `EqualAtk`/`EqualDef`/`EqualStat` so `"with lower ATK can pay 500 LP"` yields `Exact(500)`).
        let mut explicit_nums: Vec<(usize, u32)> = Vec::new();
        for (idx, t) in lp_toks.iter().enumerate() {
            if t.in_paren {
                continue;
            }
            if let Token::Number(n) = t.tok {
                if n < 50 {
                    continue;
                }
                let next_is_stat = lp_toks
                    .get(idx + 1)
                    .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)));
                if next_is_stat {
                    continue;
                }
                let prev_is_mult = idx > 0
                    && !lp_toks[idx - 1].in_paren
                    && lp_toks[idx - 1].is_any_word(&["x", "×"]);
                let next_is_mult = lp_toks
                    .get(idx + 1)
                    .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["x", "×"]));
                let prev_is_in_multiples_of = idx >= 3
                    && !lp_toks[idx - 3].in_paren
                    && !lp_toks[idx - 2].in_paren
                    && !lp_toks[idx - 1].in_paren
                    && lp_toks[idx - 3].is_word("in")
                    && lp_toks[idx - 2].is_word("multiples")
                    && lp_toks[idx - 1].is_word("of");
                if prev_is_mult || next_is_mult || prev_is_in_multiples_of {
                    return LpAmountSpec::PerItem(n);
                }
                let next_is_lp_or_dmg = lp_toks.get(idx + 1).is_some_and(|nt| {
                    !nt.in_paren
                        && nt.is_any_word(&["lp", "life", "damage", "effect", "battle", "points"])
                });
                let prev_is_by_or_verb = idx > 0
                    && !lp_toks[idx - 1].in_paren
                    && lp_toks[idx - 1].is_any_word(&[
                        "by", "pay", "paying", "pays", "gain", "gains", "recover", "recovers",
                        "inflict", "inflicts", "take", "takes", "lose", "loses",
                    ]);
                if next_is_lp_or_dmg || prev_is_by_or_verb {
                    explicit_nums.push((idx, n));
                }
            }
        }

        if let Some(&(first_idx, first_n)) = explicit_nums.first() {
            // Check for asymmetric dual-recipient single-clause LP amounts
            // (e.g., Tremendous Fire: `"Inflict 1000 points of damage to your opponent's Life Points and 500 points of damage to your Life Points."`).
            if action == ActionKind::DamageLP && explicit_nums.len() >= 2 {
                let mut opp_lp: Option<u32> = None;
                let mut self_lp: Option<u32> = None;
                for (k, &(n_idx, val)) in explicit_nums.iter().enumerate() {
                    let span_end = explicit_nums
                        .get(k + 1)
                        .map_or(lp_toks.len(), |&(next_idx, _)| next_idx);
                    let mut seg_end = span_end;
                    for (rel, st) in lp_toks[n_idx + 1..span_end].iter().enumerate() {
                        if !st.in_paren
                            && matches!(
                                st.tok,
                                Token::Period | Token::Semicolon | Token::Conjunction(_)
                            )
                        {
                            seg_end = n_idx + 1 + rel;
                            break;
                        }
                    }
                    let seg_view = ClauseTokenView::from_tokens(&lp_toks[n_idx + 1..seg_end]);
                    let hits_opp = seg_view.has_any_seq(&[
                        &["to", "your", "opponent"],
                        &["to", "your", "opponent's"],
                        &["to", "them"],
                        &["to", "their", "opponent"],
                    ]);
                    let hits_self = seg_view.has_any_seq(&[
                        &["to", "you"],
                        &["to", "yourself"],
                        &["to", "your", "lp"],
                        &["to", "your", "life"],
                    ]);
                    if hits_opp && !hits_self && opp_lp.is_none() {
                        opp_lp = Some(val);
                    } else if hits_self && !hits_opp && self_lp.is_none() {
                        self_lp = Some(val);
                    }
                }
                if let (Some(s_val), Some(o_val)) = (self_lp, opp_lp) {
                    if s_val != o_val {
                        return LpAmountSpec::Split {
                            self_lp: s_val,
                            opp_lp: o_val,
                        };
                    }
                }
            }

            let per_window_end = (first_idx + 8).min(lp_toks.len());
            let has_per_countable = (first_idx + 1..per_window_end).any(|p_idx| {
                let pt = &lp_toks[p_idx];
                if pt.in_paren || !pt.is_word("per") {
                    return false;
                }
                // Exclude timing/frequency phrases like `"once per turn"` / `"per duel"`.
                let prev_is_freq = p_idx > 0
                    && !lp_toks[p_idx - 1].in_paren
                    && lp_toks[p_idx - 1].is_any_word(&["once", "twice", "thrice"]);
                if prev_is_freq {
                    return false;
                }
                lp_toks.get(p_idx + 1).is_some_and(|nt| {
                    !nt.in_paren
                        && !matches!(
                            nt.tok,
                            Token::Period | Token::Semicolon | Token::Colon | Token::Comma
                        )
                        && !nt.is_any_word(&["turn", "turns", "duel", "chain", "battle", "phase"])
                })
            });
            let is_per_item = has_per_countable
                || lp_view.has_any_seq(&[
                    &["for", "each"],
                    &["each", "card"],
                    &["each", "monster"],
                    &["times", "the"],
                ]);
            return if is_per_item {
                LpAmountSpec::PerItem(first_n)
            } else {
                LpAmountSpec::Exact(first_n)
            };
        }

        // 2. Stat-derived LP amount (`EqualAtk` / `EqualDef` / `EqualStat`) ONLY when ATK/DEF is
        // grammatically attached after `"equal"` or `"half"` inside the LP verb's object span.
        for (idx, t) in lp_toks.iter().enumerate() {
            if !t.in_paren && t.is_any_word(&["equal", "half"]) {
                let obj_end = (idx + 13).min(lp_toks.len());
                let mut saw_atk = false;
                let mut saw_def = false;
                for nt in &lp_toks[idx + 1..obj_end] {
                    if nt.in_paren {
                        continue;
                    }
                    if matches!(
                        nt.tok,
                        Token::Period | Token::Semicolon | Token::Conjunction(_)
                    ) || (matches!(nt.tok, Token::Comma) && (saw_atk || saw_def))
                    {
                        break;
                    }
                    if let Token::StatKw(kind) = nt.tok {
                        match kind {
                            crate::query::StatKind::Atk => saw_atk = true,
                            crate::query::StatKind::Def => saw_def = true,
                        }
                    }
                }
                match (saw_atk, saw_def) {
                    (true, true) => return LpAmountSpec::EqualStat,
                    (true, false) => return LpAmountSpec::EqualAtk,
                    (false, true) => return LpAmountSpec::EqualDef,
                    (false, false) => {}
                }
            }
        }

        if lp_view.has_any_word(&["equal", "difference", "same"]) {
            LpAmountSpec::Variable
        } else {
            LpAmountSpec::Unspecified
        }
    };

    let primary = scan(tokens);
    if primary != LpAmountSpec::Unspecified {
        primary
    } else {
        scan(full_tokens)
    }
}

fn extract_phase_timing_spec(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    _action: ActionKind,
    sub_detail: SubActionDetail,
) -> PhaseTimingSpec {
    let view = ClauseTokenView::from_tokens(tokens);
    let full_view = ClauseTokenView::from_tokens(full_tokens);

    let mut target_phase = None;
    let mut skips_whole_turn = false;
    let mut turn_countdown = None;

    match sub_detail {
        SubActionDetail::EndBattlePhase => {
            target_phase = Some(DuelPhase::Battle);
        }
        SubActionDetail::SkipPhaseOrTurn => {
            fn find_skip_slice<'a, 'b>(
                toks: &'a [SpannedToken<'b>],
            ) -> Option<&'a [SpannedToken<'b>]> {
                toks.iter()
                    .position(|t| !t.in_paren && t.is_any_word(&["skip", "skips", "skipping"]))
                    .map(|pos| {
                        let tail = &toks[pos..];
                        let end = tail
                            .iter()
                            .enumerate()
                            .skip(1)
                            .find_map(|(i, t)| {
                                (!t.in_paren
                                    && (matches!(
                                        t.tok,
                                        Token::Period | Token::Semicolon | Token::Colon
                                    ) || t.is_word("during")))
                                .then_some(i)
                            })
                            .unwrap_or(tail.len());
                        &tail[..end]
                    })
            }
            let skip_slice = find_skip_slice(tokens)
                .or_else(|| find_skip_slice(full_tokens))
                .unwrap_or(tokens);
            let skip_view = ClauseTokenView::from_tokens(skip_slice);
            target_phase = detect_phase_in_view(&skip_view).or_else(|| {
                find_skip_slice(full_tokens)
                    .map(ClauseTokenView::from_tokens)
                    .and_then(|fv| detect_phase_in_view(&fv))
            });
            if target_phase.is_none()
                && (skip_view.has_any_word(&["turn", "turns"])
                    || find_skip_slice(full_tokens).is_some_and(|fs| {
                        ClauseTokenView::from_tokens(fs).has_any_word(&["turn", "turns"])
                    }))
            {
                skips_whole_turn = true;
            }
        }
        SubActionDetail::WinDuel => {
            for (idx, t) in full_tokens.iter().enumerate() {
                if let Token::Number(n) = t.tok {
                    if full_tokens
                        .get(idx + 1)
                        .is_some_and(|nt| !nt.in_paren && nt.is_any_word(&["turn", "turns"]))
                    {
                        turn_countdown = u8::try_from(n).ok();
                        break;
                    }
                }
            }
        }
        _ => {}
    }

    let delayed_phase = if sub_detail == SubActionDetail::TemporaryBanishUntilEndPhase {
        Some(DuelPhase::End)
    } else {
        detect_delayed_phase_in_view(&view).or_else(|| detect_delayed_phase_in_view(&full_view))
    };

    PhaseTimingSpec {
        target_phase,
        skips_whole_turn,
        delayed_phase,
        turn_countdown,
    }
}

fn extract_declaration_kind(
    tokens: &[SpannedToken<'_>],
    action: ActionKind,
    sub_detail: SubActionDetail,
) -> DeclarationKind {
    if action != ActionKind::DeclareOrRule || sub_detail != SubActionDetail::DeclareCardOrType {
        return DeclarationKind::Unspecified;
    }
    let start = find_active_verb_in_tokens(tokens, ActionVerbToken::Declare)
        .map(|p| p + 1)
        .unwrap_or(0);
    let max_end = tokens.len().min(start + 8);
    let mut end = start;
    while end < max_end {
        let t = &tokens[end];
        if !t.in_paren
            && matches!(
                t.tok,
                Token::Period
                    | Token::Semicolon
                    | Token::Colon
                    | Token::Comma
                    | Token::Conjunction(_)
            )
        {
            break;
        }
        end += 1;
    }
    let tail = &tokens[start..end];
    let tail_view = ClauseTokenView::from_tokens(tail);
    let has_spell = tail_view.has_any_word(&["spell", "spells"]);
    let has_trap = tail_view.has_any_word(&["trap", "traps"]);
    let has_monster = tail_view.has_any_word(&["monster", "monsters"]);
    if tail_view.has_any_word(&["name", "names"]) {
        DeclarationKind::CardName
    } else if tail_view.has_any_word(&["attribute", "attributes"]) {
        DeclarationKind::Attribute
    } else if tail_view.has_any_word(&[
        "level", "levels", "rank", "ranks", "number", "numbers", "scale", "scales",
    ]) {
        DeclarationKind::LevelOrNumber
    } else if tail_view.has_any_seq(&[
        &["card", "type"],
        &["card", "types"],
        &["type", "of", "card"],
        &["types", "of", "card"],
        &["types", "of", "cards"],
    ]) || (has_spell && has_trap)
        || (has_monster && (has_spell || has_trap))
    {
        DeclarationKind::CardCategory
    } else if tail_view.has_any_word(&["type", "types"]) {
        DeclarationKind::MonsterType
    } else {
        DeclarationKind::Unspecified
    }
}

fn is_special_summon_equipped_source(
    pre_chunk: Option<&crate::chunker::ChunkedSubClause>,
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
) -> bool {
    let has_equipped_to_modifier =
        |mods: &[crate::chunker::ModifierChunk], base: &[SpannedToken<'_>]| -> bool {
            mods.iter().any(|m| {
                let mod_slice = m.span.slice(base);
                match m.kind {
                    crate::chunker::ModifierKind::ParticipialPassive => {
                        let start = usize::from(
                            mod_slice
                                .first()
                                .is_some_and(|t0| !t0.in_paren && t0.is_word("currently")),
                        );
                        mod_slice
                            .get(start)
                            .is_some_and(|t0| !t0.in_paren && t0.is_word("equipped"))
                            && mod_slice
                                .get(start + 1)
                                .is_some_and(|t1| !t1.in_paren && t1.is_word("to"))
                    }
                    crate::chunker::ModifierKind::RelativeClause => {
                        if !mod_slice
                            .first()
                            .is_some_and(|t0| !t0.in_paren && t0.is_any_word(&["that", "which"]))
                        {
                            return false;
                        }
                        if !mod_slice.get(1).is_some_and(|t1| {
                            !t1.in_paren && t1.is_any_word(&["is", "are", "was", "were"])
                        }) {
                            return false;
                        }
                        let eq_idx = 2 + usize::from(
                            mod_slice
                                .get(2)
                                .is_some_and(|t2| !t2.in_paren && t2.is_word("currently")),
                        );
                        mod_slice
                            .get(eq_idx)
                            .is_some_and(|te| !te.in_paren && te.is_word("equipped"))
                            && mod_slice
                                .get(eq_idx + 1)
                                .is_some_and(|tt| !tt.in_paren && tt.is_word("to"))
                    }
                    _ => false,
                }
            })
        };

    let owned_chunk;
    let token_chunk = match pre_chunk {
        Some(c) => c,
        None => {
            owned_chunk = crate::chunker::chunk_sub_clause_in_context(tokens, full_tokens);
            &owned_chunk
        }
    };
    if token_chunk.predicates.iter().any(|f| {
        f.object
            .as_ref()
            .is_some_and(|obj| has_equipped_to_modifier(&obj.modifiers, tokens))
    }) {
        return true;
    }

    let Some(ss_tok) = tokens
        .iter()
        .find(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::SpecialSummon))
    else {
        return false;
    };
    let Some(ss_idx) = full_tokens.iter().position(|t| t.span == ss_tok.span) else {
        return false;
    };
    let chunk = crate::chunker::chunk_sub_clause(full_tokens);
    let target_frame = chunk
        .predicates
        .iter()
        .find(|f| f.verb.span.contains(ss_idx))
        .or_else(|| {
            chunk
                .predicates
                .iter()
                .find(|f| f.frame_span.contains(ss_idx))
        });
    target_frame
        .and_then(|f| f.object.as_ref())
        .is_some_and(|obj| has_equipped_to_modifier(&obj.modifiers, full_tokens))
}

fn infer_summon_mechanic(
    tokens: &[SpannedToken<'_>],
    full_tokens: &[SpannedToken<'_>],
    is_extra_summon: bool,
) -> SummonMechanic {
    if is_extra_summon {
        if let Some(tok) = tokens
            .iter()
            .find(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon))
        {
            let s = tok.slice;
            if s.len() >= 6 && s[..6].eq_ignore_ascii_case("fusion") {
                return SummonMechanic::Fusion;
            }
            if s.len() >= 7 && s[..7].eq_ignore_ascii_case("synchro") {
                return SummonMechanic::Synchro;
            }
            if s.len() >= 3 && s[..3].eq_ignore_ascii_case("xyz") {
                return SummonMechanic::Xyz;
            }
            if s.len() >= 4 && s[..4].eq_ignore_ascii_case("link") {
                return SummonMechanic::Link;
            }
        }
    }
    if let Some((idx, tok)) = tokens
        .iter()
        .enumerate()
        .find(|(_, t)| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::SpecialSummon))
    {
        let s = tok.slice;
        if s.len() >= 6 && s[..6].eq_ignore_ascii_case("ritual") {
            return SummonMechanic::Ritual;
        }
        if s.len() >= 8 && s[..8].eq_ignore_ascii_case("pendulum") {
            return SummonMechanic::Pendulum;
        }
        let summons_token = tokens[idx + 1..].iter().take(20).any(|t| {
            t.is_any_word(&["token", "tokens"])
                || (t.tok == Token::Quoted
                    && (t.unquoted_inner().ends_with("Token")
                        || t.unquoted_inner().ends_with("Tokens")))
        });
        if summons_token {
            return SummonMechanic::Token;
        }
    }
    infer_treated_as_summon_mechanic(tokens)
        .or_else(|| infer_treated_as_summon_mechanic(full_tokens))
        .unwrap_or(SummonMechanic::Standard)
}

fn infer_treated_as_summon_mechanic(tokens: &[SpannedToken<'_>]) -> Option<SummonMechanic> {
    for (idx, t) in tokens.iter().enumerate() {
        if !t.is_word("treated") || !tokens.get(idx + 1).is_some_and(|n| n.is_word("as")) {
            continue;
        }
        for cand in tokens.iter().skip(idx + 2).take(4) {
            if let Token::ActionVerb(
                ActionVerbToken::ExtraSummon | ActionVerbToken::SpecialSummon,
            ) = cand.tok
            {
                let s = cand.slice;
                if s.len() >= 6 && s[..6].eq_ignore_ascii_case("fusion") {
                    return Some(SummonMechanic::Fusion);
                }
                if s.len() >= 7 && s[..7].eq_ignore_ascii_case("synchro") {
                    return Some(SummonMechanic::Synchro);
                }
                if s.len() >= 3 && s[..3].eq_ignore_ascii_case("xyz") {
                    return Some(SummonMechanic::Xyz);
                }
                if s.len() >= 4 && s[..4].eq_ignore_ascii_case("link") {
                    return Some(SummonMechanic::Link);
                }
                if s.len() >= 6 && s[..6].eq_ignore_ascii_case("ritual") {
                    return Some(SummonMechanic::Ritual);
                }
                if s.len() >= 8 && s[..8].eq_ignore_ascii_case("pendulum") {
                    return Some(SummonMechanic::Pendulum);
                }
            }
        }
    }
    None
}

fn infer_summon_material_flags(full_tokens: &[SpannedToken<'_>]) -> (bool, bool) {
    let cannot_pos = full_tokens
        .iter()
        .position(|t| t.is_word("cannot"))
        .unwrap_or(full_tokens.len());
    let active_slice = &full_tokens[..cannot_pos];

    let uses_self = active_slice.iter().enumerate().any(|(idx, t)| {
        (matches!(t.tok, Token::Using | Token::Including) || t.is_word("tributing"))
            && has_self_ref(&active_slice[idx + 1..])
    });

    let mat_pos = active_slice.iter().position(|t| {
        matches!(t.tok, Token::Using | Token::Including)
            || t.is_any_word(&["tributing", "material", "materials"])
    });
    let uses_opp = match mat_pos {
        Some(pos) => {
            let view = ClauseTokenView::from_tokens(&active_slice[pos..]);
            view.has_any_seq(&[
                &["either", "field"],
                &["either", "side"],
                &["opponent", "controls"],
                &["they", "control"],
                &["opponent's", "field"],
            ])
        }
        None => false,
    };

    (uses_self, uses_opp)
}

pub(crate) fn is_negated_token_window(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let start = idx.saturating_sub(20);
    for (dist, pos) in (start..idx).rev().enumerate() {
        let t = &tokens[pos];
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Period | Token::Semicolon | Token::Colon | Token::Conjunction(_)
        ) || t.is_any_word(&["then", "but", "also"])
        {
            break;
        }
        if t.tok == Token::And {
            // Break across `and` when it introduces a new independent clause subject:
            // - player subject (`"cannot be destroyed by battle and your opponent takes any battle damage..."`)
            // - damage nominal subject (`"cannot be destroyed and the battle damage you take is halved"`)
            // - LP nominal subject (`"cannot be destroyed and your LP is halved"`)
            let next1 = tokens.get(pos + 1);
            let next2 = tokens.get(pos + 2);
            let introduces_player_subject = next1.is_some_and(|n1| {
                !n1.in_paren
                    && (n1.is_word("you")
                        || (n1.is_word("your")
                            && next2.is_some_and(|n2| !n2.in_paren && n2.is_word("opponent")))
                        || (n1.is_word("both")
                            && next2.is_some_and(|n2| !n2.in_paren && n2.is_word("players")))
                        || (n1.is_word("each")
                            && next2.is_some_and(|n2| !n2.in_paren && n2.is_word("player")))
                        || (n1.is_word("neither")
                            && next2.is_some_and(|n2| !n2.in_paren && n2.is_word("player"))))
            });
            let introduces_damage_subject = next1.is_some_and(|n1| {
                !n1.in_paren && n1.is_any_word(&["the", "any", "all", "that", "battle", "effect"])
            }) && {
                let mut k = pos + 1;
                let limit = (pos + 6).min(tokens.len());
                let mut saw_damage = false;
                while k < limit {
                    let kt = &tokens[k];
                    if kt.in_paren {
                        k += 1;
                        continue;
                    }
                    if kt.is_word("damage") && !is_damage_timing_phrase(tokens, k) {
                        saw_damage = true;
                        break;
                    }
                    if !kt.is_any_word(&[
                        "the",
                        "any",
                        "all",
                        "that",
                        "further",
                        "more",
                        "battle",
                        "effect",
                        "piercing",
                        "additional",
                    ]) {
                        break;
                    }
                    k += 1;
                }
                saw_damage
            };
            let introduces_lp_subject = {
                let mut k = pos + 1;
                let limit = (pos + 5).min(tokens.len());
                let mut saw_possessor = false;
                let mut saw_lp = false;
                while k < limit {
                    let kt = &tokens[k];
                    if kt.in_paren {
                        k += 1;
                        continue;
                    }
                    if saw_possessor && kt.is_any_word(&["lp", "life"]) {
                        saw_lp = true;
                        break;
                    }
                    if kt.is_any_word(&[
                        "your",
                        "their",
                        "opponent's",
                        "both",
                        "each",
                        "either",
                        "neither",
                        "player's",
                        "players'",
                    ]) {
                        saw_possessor = true;
                        k += 1;
                        continue;
                    }
                    break;
                }
                saw_lp
            };
            if introduces_player_subject || introduces_damage_subject || introduces_lp_subject {
                break;
            }
        }
        if t.tok == Token::Comma {
            // Only continue across a comma when `idx` is part of a `cannot X, Y, or Z` coordination
            let is_coord_list = tokens
                .get(idx.wrapping_sub(1))
                .is_some_and(|p| p.tok == Token::Or || p.is_word("nor"))
                || tokens
                    .get(idx + 1)
                    .is_some_and(|n| matches!(n.tok, Token::Comma | Token::Or));
            if !is_coord_list {
                break;
            }
        }
        if t.tok == Token::YouCanOnly
            || t.slice.eq_ignore_ascii_case("cannot")
            || t.slice.eq_ignore_ascii_case("can't")
            || t.slice.eq_ignore_ascii_case("not")
            || t.slice.eq_ignore_ascii_case("neither")
            || t.slice.eq_ignore_ascii_case("never")
            || (t.slice.eq_ignore_ascii_case("without")
                && (!tokens.get(pos + 1).is_some_and(|n| n.is_word("tributing")) || pos + 1 == idx))
            || (t.slice.eq_ignore_ascii_case("instead")
                && tokens.get(pos + 1).is_some_and(|n| n.is_word("of")))
        {
            return true;
        }
        if dist <= 3 && t.slice.eq_ignore_ascii_case("would") {
            return true;
        }
    }
    false
}

pub(crate) fn is_passive_summon_noun(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let verb_slice = tokens[idx].slice;
    if crate::query::contains_ignore_ascii_case(verb_slice, "summoned")
        || crate::query::contains_ignore_ascii_case(verb_slice, "summoning")
        || crate::query::contains_ignore_ascii_case(verb_slice, "setting")
    {
        return true;
    }
    if tokens.get(idx + 1).is_some_and(|next| {
        next.slice.eq_ignore_ascii_case("ed") || next.slice.eq_ignore_ascii_case("ing")
    }) {
        return true;
    }
    // 3rd-person singular `Special Summons`, `Fusion Summons`, etc.
    if (verb_slice.ends_with('s') || verb_slice.ends_with('S'))
        && !verb_slice.ends_with("Set")
        && !verb_slice.ends_with("set")
    {
        if idx == 0 {
            return true;
        }
        let prev = &tokens[idx - 1];
        if matches!(prev.tok, Token::Number(_) | Token::CountPlus(_))
            || prev.is_any_word(&[
                "no",
                "any",
                "all",
                "both",
                "more",
                "fewer",
                "additional",
                "extra",
                "other",
                "their",
                "your",
                "its",
                "these",
                "those",
                "the",
                "of",
                "for",
                "by",
                "with",
                "to",
                "from",
                "into",
            ])
        {
            return true;
        }
        let clause_start = tokens[..idx]
            .iter()
            .rposition(|pt| !pt.in_paren && pt.tok == Token::Comma)
            .map(|p| p + 1)
            .unwrap_or(0);
        if (clause_start..idx).any(|p| {
            let pt = &tokens[p];
            !pt.in_paren
                && ((pt.tok == Token::That
                    && !tokens.get(p + 1).is_some_and(|n| {
                        matches!(n.tok, Token::HeadCategory(_))
                            || n.is_any_word(&[
                                "player",
                                "player's",
                                "controller",
                                "owner",
                                "target",
                                "monster's",
                                "card's",
                            ])
                    }))
                    || pt.is_any_word(&[
                        "if", "when", "while", "time", "whenever", "unless", "until", "before",
                        "after", "which", "whether",
                    ]))
        }) {
            return true;
        }
        return false;
    }
    if idx == 0 {
        return false;
    }
    if tokens
        .get(idx + 1)
        .is_some_and(|n| n.is_any_word(&["cannot", "can't", "is", "was"]))
        && tokens.get(idx + 2).is_some_and(|n2| n2.is_word("be"))
    {
        return true;
    }
    let prev_tok = &tokens[idx - 1];
    if prev_tok.is_any_word(&["can", "must", "may"])
        || (prev_tok.is_word("also")
            && idx >= 2
            && tokens[idx - 2].is_any_word(&["can", "must", "may"]))
    {
        return false;
    }
    if prev_tok.is_any_word(&["you", "they"]) && idx >= 2 {
        let before_subj = &tokens[idx - 2];
        if matches!(
            before_subj.tok,
            Token::HeadCategory(_) | Token::Quoted | Token::That
        ) || before_subj.is_any_word(&["which", "what", "whom", "where"])
        {
            return true;
        }
        let last_clause_start = tokens[..idx - 1]
            .iter()
            .rposition(|pt| !pt.in_paren && matches!(pt.tok, Token::Comma | Token::Conjunction(_)))
            .map(|p| p + 1)
            .unwrap_or(0);
        if tokens[last_clause_start..idx - 1].iter().any(|pt| {
            !pt.in_paren
                && pt.is_any_word(&["whose", "equal", "equals", "exceed", "exceeds", "than"])
        }) {
            return true;
        }
    }
    if prev_tok.slice.ends_with("'s")
        || prev_tok.slice.ends_with("s'")
        || prev_tok.is_any_word(&[
            "a", "an", "the", "this", "that", "its", "your", "their", "each", "every", "no", "any",
        ])
    {
        return true;
    }
    if idx >= 2 && tokens[idx - 2].is_word("material") && tokens[idx - 1].is_word("to") {
        return true;
    }
    let lookback_start = idx.saturating_sub(12);
    for pos in (lookback_start..idx).rev() {
        let p = &tokens[pos];
        if p.in_paren {
            continue;
        }
        let is_summon_subtype = |tok: Token| -> bool {
            matches!(
                tok,
                Token::SubType(
                    SubTypeToken::Fusion
                        | SubTypeToken::Synchro
                        | SubTypeToken::Xyz
                        | SubTypeToken::Link
                        | SubTypeToken::Ritual
                        | SubTypeToken::Pendulum
                        | SubTypeToken::Normal
                        | SubTypeToken::Flip
                )
            )
        };
        if is_summon_subtype(p.tok)
            || (p.tok == Token::Comma
                && tokens
                    .get(pos.wrapping_sub(1))
                    .is_some_and(|prev| is_summon_subtype(prev.tok)))
            || (p.is_any_word(&["or", "and"])
                && tokens
                    .get(pos.wrapping_sub(1))
                    .is_some_and(|prev| is_summon_subtype(prev.tok) || prev.tok == Token::Comma))
        {
            continue;
        }
        if matches!(
            p.tok,
            Token::Comma | Token::LParen | Token::RParen | Token::HeadCategory(_)
        ) || p.is_any_word(&["can", "must", "to", "and", "or", "then", "also"])
        {
            break;
        }
        if p.is_any_word(&[
            "for", "of", "during", "after", "before", "unless", "when", "if", "while", "time",
            "until", "by", "a", "an", "the",
        ]) {
            return true;
        }
    }
    false
}

/// Skips a leading comma-delimited trigger or state condition (`"If ..., "`, `"When ..., "`,
/// `"While ..., "`, `"Each time ..., "`, `"Whenever ..., "`, `"As long as ..., "`) so verbs
/// inside the leading condition are never extracted as active resolution steps (`DC-B4`).
#[inline]
pub(crate) fn skip_leading_condition_clause<'a>(
    tokens: &'a [SpannedToken<'a>],
) -> &'a [SpannedToken<'a>] {
    crate::chunker::skip_leading_condition_clause(tokens)
}

fn verb_modifies_lp(tokens: &[SpannedToken<'_>], verb_idx: usize) -> bool {
    let after_end = (verb_idx + 8).min(tokens.len());
    for t in &tokens[verb_idx + 1..after_end] {
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::Comma | Token::StatKw(_) | Token::LevelRankLinkKw(_)
        ) || t.is_any_word(&[
            "equal", "for", "until", "effect", "effects", "level", "rank",
        ]) {
            break;
        }
        if t.is_any_word(&["lp", "life"]) {
            return true;
        }
    }
    if tokens[verb_idx].is_any_word(&["halved", "halve", "halves"]) && verb_idx >= 2 {
        let before_start = verb_idx.saturating_sub(4);
        if tokens[before_start..verb_idx]
            .iter()
            .any(|t| !t.in_paren && t.is_any_word(&["lp", "points"]))
        {
            return true;
        }
    }
    false
}

fn find_passive_main_verb(
    tokens: &[SpannedToken<'_>],
    body_tokens: &[SpannedToken<'_>],
    participle: &str,
) -> Option<usize> {
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren || !t.is_word(participle) || is_negated_token_window(tokens, idx) {
            continue;
        }
        let prev_is_aux = (idx >= 1 && tokens[idx - 1].is_any_word(&["is", "are"]))
            || (idx >= 2
                && tokens[idx - 2].is_any_word(&["is", "are"])
                && tokens[idx - 1].is_word("also"));
        if !prev_is_aux {
            continue;
        }
        if tokens.get(idx + 1).is_some_and(|n| n.is_word("instead")) {
            let pre_body = body_tokens
                .iter()
                .take_while(|bt| bt.span.start < t.span.start);
            let is_gy_replacement_floodgate = participle == "banished"
                && pre_body.clone().any(|pt| pt.is_word("sent"))
                && pre_body
                    .clone()
                    .any(|pt| pt.tok == Token::Zone(DuelZone::GY))
                && !pre_body
                    .clone()
                    .any(|pt| pt.is_any_word(&["material", "materials"]));
            if !is_gy_replacement_floodgate {
                continue;
            }
        }
        let is_rel_that = |pos: usize| -> bool {
            tokens[pos].tok == Token::That
                && tokens.get(pos + 1).is_some_and(|n| {
                    n.is_any_word(&["is", "are", "was", "were", "has", "have", "had"])
                })
        };
        let clause_start = tokens[..idx]
            .iter()
            .rposition(|pt| !pt.in_paren && pt.tok == Token::Comma)
            .filter(|&c_pos| {
                !(0..c_pos).any(|p| {
                    !tokens[p].in_paren
                        && (is_rel_that(p) || tokens[p].is_any_word(&["which", "who"]))
                })
            })
            .map(|p| p + 1)
            .unwrap_or(0);
        let in_subordinate = (clause_start..idx).any(|p| {
            let pt = &tokens[p];
            !pt.in_paren
                && (is_rel_that(p)
                    || pt.is_any_word(&[
                        "if", "when", "while", "unless", "whether", "until", "before", "after",
                        "time", "where", "whose", "which", "who",
                    ]))
        });
        if !in_subordinate {
            return Some(idx);
        }
    }
    None
}

/// Extracts one or more `VisualStep` transitions from a clause snippet using `logos` tokens.
fn is_active_verb_at_token(
    tokens: &[SpannedToken<'_>],
    idx: usize,
    target: ActionVerbToken,
) -> bool {
    let t = &tokens[idx];
    if t.in_paren || is_negated_token_window(tokens, idx) {
        return false;
    }
    match target {
        ActionVerbToken::Tribute => is_active_tribute_verb_at(tokens, idx),
        ActionVerbToken::Discard => {
            t.tok == Token::ActionVerb(ActionVerbToken::Discard)
                && !t.slice.eq_ignore_ascii_case("discarded")
        }
        ActionVerbToken::Draw => {
            t.tok == Token::ActionVerb(ActionVerbToken::Draw)
                && !t.slice.eq_ignore_ascii_case("drew")
                && !tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.is_any_word(&["phase", "phases"]))
                && !tokens
                    .get(idx.wrapping_sub(1))
                    .is_some_and(|p| p.is_any_word(&["normal", "your", "their", "its", "a", "the"]))
                && !(idx >= 2
                    && tokens[idx - 1].is_any_word(&["you", "they", "opponent", "player", "owner"])
                    && tokens[idx.saturating_sub(4)..idx - 1].iter().any(|pt| {
                        !pt.in_paren && pt.is_any_word(&["card", "cards", "what", "which"])
                    }))
        }
        ActionVerbToken::Banish => {
            if t.tok != Token::ActionVerb(ActionVerbToken::Banish) {
                return false;
            }
            if t.slice
                .get(..7)
                .is_some_and(|p| p.eq_ignore_ascii_case("removed"))
            {
                let prev_is_aux = idx >= 1 && tokens[idx - 1].is_any_word(&["is", "are"]);
                let has_rel_or_cond = (0..idx).any(|p| {
                    let pt = &tokens[p];
                    !pt.in_paren
                        && ((pt.tok == Token::That
                            && tokens
                                .get(p + 1)
                                .is_some_and(|n| n.is_any_word(&["is", "are", "was", "were"])))
                            || pt.is_any_word(&["if", "when", "while", "which", "who"]))
                });
                return prev_is_aux && !has_rel_or_cond;
            }
            true
        }
        _ => t.tok == Token::ActionVerb(target),
    }
}

#[inline]
fn find_active_verb_in_tokens(
    tokens: &[SpannedToken<'_>],
    target: ActionVerbToken,
) -> Option<usize> {
    (0..tokens.len()).find(|&idx| is_active_verb_at_token(tokens, idx, target))
}

#[inline]
fn has_active_verb_in_tokens(tokens: &[SpannedToken<'_>], target: ActionVerbToken) -> bool {
    find_active_verb_in_tokens(tokens, target).is_some()
}

pub fn extract_steps_from_clause(
    clause_text: &str,
    timing: StepTiming,
    conjunction: Option<ConjunctionKind>,
    attached_query: Option<CardQuery>,
) -> Vec<VisualStep> {
    let trimmed = clause_text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let full_tokens = tokenize_psct(trimmed);
    let mut steps = extract_steps_from_clause_with_tokens(
        trimmed,
        &full_tokens,
        timing,
        conjunction,
        attached_query,
    );
    for st in &mut steps {
        if st.move_reason == Some(MoveReason::AddToHand) && st.from_zones.is_empty() {
            st.from_zones.push(DuelZone::Deck);
        }
    }
    steps
}

pub(crate) fn extract_steps_from_clause_with_tokens(
    source_text: &str,
    full_tokens: &[SpannedToken<'_>],
    timing: StepTiming,
    conjunction: Option<ConjunctionKind>,
    attached_query: Option<CardQuery>,
) -> Vec<VisualStep> {
    extract_steps_and_spans_from_clause_with_tokens(
        source_text,
        full_tokens,
        timing,
        conjunction,
        attached_query,
    )
    .0
}

fn extract_steps_and_spans_from_clause_with_tokens(
    source_text: &str,
    full_tokens: &[SpannedToken<'_>],
    timing: StepTiming,
    conjunction: Option<ConjunctionKind>,
    attached_query: Option<CardQuery>,
) -> (Vec<VisualStep>, Vec<Option<Span>>) {
    if full_tokens.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // DC-04: Trigger conditions before `:` do not execute board transitions, except pre-PSCT
    // imperative coin/die clauses after a comma (e.g. `"When this card is Summoned, toss a coin:"`).
    if timing == StepTiming::Condition {
        let gamble_slice = if let Some(comma_idx) = full_tokens
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::Comma)
        {
            Some(&full_tokens[comma_idx + 1..])
        } else if full_tokens
            .first()
            .is_some_and(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::TossOrRoll))
        {
            Some(full_tokens)
        } else {
            None
        };
        if let Some(slice) = gamble_slice {
            let slice_view = ClauseTokenView::from_tokens(slice);
            if slice.first().is_some_and(|t| {
                !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::TossOrRoll)
            }) || slice_view
                .has_any_seq(&[&["toss", "a", "coin"], &["roll", "a", "six-sided", "die"]])
            {
                let sub_detail = if slice
                    .iter()
                    .any(|t| crate::query::contains_ignore_ascii_case(t.slice, "coin"))
                {
                    SubActionDetail::CoinToss
                } else {
                    SubActionDetail::DiceRoll
                };
                return (
                    vec![
                        ClauseActionSpec::RollOrCoin { sub_detail }.into_visual_step(
                            slice,
                            slice,
                            None,
                            StepTiming::Resolution,
                            None,
                            extract_subject_label(source_text, full_tokens),
                            None,
                            CountSpec::Exact(1),
                        ),
                    ],
                    vec![None],
                );
            }
        }
        return (Vec::new(), Vec::new());
    }

    let body_tokens = if timing == StepTiming::Resolution {
        skip_leading_condition_clause(full_tokens)
    } else {
        full_tokens
    };
    let body_chunk = crate::chunker::chunk_sub_clause_in_context(body_tokens, full_tokens);
    let tokens_cow = body_chunk.top_level_action_tokens(body_tokens);
    let tokens: &[SpannedToken<'_>] = &tokens_cow;
    let view = ClauseTokenView::from_tokens(tokens);
    let full_view = ClauseTokenView::from_tokens(body_tokens);
    let subject = extract_subject_label(source_text, body_tokens);

    if timing == StepTiming::Resolution && full_view.has_any_word(&["effect", "effects"]) {
        if let Some(become_idx) = body_tokens.iter().enumerate().position(|(idx, t)| {
            !t.in_paren
                && t.is_any_word(&["becomes", "become"])
                && body_tokens[..idx]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_any_word(&["effect", "effects"]))
                && body_tokens
                    .get(idx + 1)
                    .is_some_and(|nt| nt.tok == Token::Quoted)
        }) {
            let first_q = &body_tokens[become_idx + 1];
            if let Some(last_q) = body_tokens[become_idx + 1..]
                .iter()
                .rfind(|t| t.tok == Token::Quoted)
            {
                let start_b = first_q.span.start.saturating_add(1);
                let end_b = last_q.span.end.saturating_sub(1);
                if start_b < end_b && end_b <= source_text.len() {
                    let inner_str = source_text[start_b..end_b].trim();
                    if inner_str.contains(' ') {
                        let inner_tokens = tokenize_psct(inner_str);
                        let mut inner_steps = extract_steps_from_clause_with_tokens(
                            inner_str,
                            &inner_tokens,
                            StepTiming::Resolution,
                            None,
                            attached_query.clone(),
                        );
                        if !inner_steps.is_empty() {
                            let inner_sem = crate::query::resolve_clause_location_semantics(
                                &inner_tokens,
                                &inner_tokens,
                                true,
                            );
                            for ist in &mut inner_steps {
                                if ist.move_reason == Some(MoveReason::AddToHand) {
                                    ist.affected_controller = TargetController::SelfControl;
                                    ist.from_controller = TargetController::SelfControl;
                                    ist.to_controller = TargetController::SelfControl;
                                    if ist.from_zones.is_empty() {
                                        if inner_tokens
                                            .iter()
                                            .any(|t| t.tok == Token::Zone(DuelZone::GY))
                                        {
                                            ist.from_zones.push(DuelZone::GY);
                                        } else if inner_tokens
                                            .iter()
                                            .any(|t| t.tok == Token::Zone(DuelZone::Banished))
                                        {
                                            ist.from_zones.push(DuelZone::Banished);
                                        } else if inner_tokens
                                            .iter()
                                            .any(|t| t.tok == Token::Zone(DuelZone::Deck))
                                        {
                                            ist.from_zones.push(DuelZone::Deck);
                                        }
                                    }
                                } else {
                                    let ist_to = if ist.to_controller.is_specified() {
                                        ist.to_controller
                                    } else {
                                        inner_sem.explicit_to_controller
                                    };
                                    crate::query::finalize_step_controllers(
                                        ist,
                                        inner_sem.actor,
                                        ist_to,
                                        inner_sem.dest_inherits_source_owner,
                                    );
                                }
                            }
                            let mut out = Vec::with_capacity(1 + inner_steps.len());
                            let mut out_spans = vec![None; 1 + inner_steps.len()];
                            out.push(
                                ClauseActionSpec::CopyOrChangeProperty {
                                    sub_detail: SubActionDetail::CopyEffect,
                                }
                                .into_visual_step(
                                    body_tokens,
                                    body_tokens,
                                    Some(&body_chunk),
                                    timing,
                                    conjunction,
                                    subject,
                                    attached_query,
                                    CountSpec::Exact(1),
                                ),
                            );
                            out.extend(inner_steps);
                            out_spans.truncate(out.len());
                            return (out, out_spans);
                        }
                    }
                }
            }
        }
    }

    let is_active_verb_at = |idx: usize, target: ActionVerbToken| -> bool {
        is_active_verb_at_token(tokens, idx, target)
    };

    let find_active_verb =
        |target: ActionVerbToken| -> Option<usize> { find_active_verb_in_tokens(tokens, target) };

    let find_active_verbs = |target: ActionVerbToken| -> Vec<usize> {
        let mut out = Vec::new();
        for idx in 0..tokens.len() {
            if is_active_verb_at(idx, target) {
                if let Some(&prev_idx) = out.last() {
                    let between = &tokens[prev_idx + 1..idx];
                    let has_coord = between.iter().any(|t| {
                        !t.in_paren && matches!(t.tok, Token::Or | Token::And | Token::AndOr)
                    });
                    let has_or = between.iter().any(|t| !t.in_paren && t.tok == Token::Or);
                    let has_subord = between.iter().any(|t| {
                        !t.in_paren
                            && t.is_any_word(&["when", "while", "until", "unless", "by", "before"])
                    });
                    if !has_coord || (has_subord && !has_or) {
                        continue;
                    }
                }
                out.push(idx);
            }
        }
        out
    };

    let has_active_verb =
        |target: ActionVerbToken| -> bool { has_active_verb_in_tokens(tokens, target) };

    let has_zone = |zone: DuelZone| -> bool {
        tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::Zone(zone))
            || body_tokens
                .iter()
                .any(|t| !t.in_paren && t.tok == Token::Zone(zone))
    };

    let is_counter_clause = view.has_counter_noun() && !view.has_seq(&["counter", "trap"]);
    let has_by_banishing_materials = full_view.has_any_seq(&[
        &["by", "banishing", "fusion", "materials"],
        &["by", "banishing", "synchro", "materials"],
    ]);
    let has_by_shuffling_materials =
        full_view.has_any_seq(&[&["by", "shuffling", "fusion", "materials"]]);

    let mut specs: Vec<(usize, ClauseActionSpec)> = Vec::new();

    for pos in find_active_verbs(ActionVerbToken::Discard) {
        specs.push((pos, ClauseActionSpec::Discard));
    }
    for pos in find_active_verbs(ActionVerbToken::Draw) {
        specs.push((pos, ClauseActionSpec::Draw));
    }
    for pos in find_active_verbs(ActionVerbToken::Detach) {
        specs.push((pos, ClauseActionSpec::Detach));
    }
    for pos in find_active_verbs(ActionVerbToken::Tribute) {
        specs.push((pos, ClauseActionSpec::Tribute));
    }
    let banish_positions = {
        let mut v = find_active_verbs(ActionVerbToken::Banish);
        if v.is_empty() && timing == StepTiming::Resolution {
            if let Some(p_pos) = find_passive_main_verb(tokens, body_tokens, "banished") {
                v.push(p_pos);
            }
        }
        v
    };
    for pos in banish_positions {
        let is_banish_as_material = full_view.has_any_seq(&[
            &["as", "fusion", "material"],
            &["as", "synchro", "material"],
        ]) && full_view.has_seq(&["if", "summoning"]);
        if !has_by_banishing_materials && !is_banish_as_material {
            let sub_detail = if full_view.has_any_seq(&[
                &["until", "the", "end", "phase"],
                &["until", "the", "end", "of", "this", "turn"],
                &["until", "your", "next"],
            ]) {
                SubActionDetail::TemporaryBanishUntilEndPhase
            } else {
                SubActionDetail::None
            };
            specs.push((pos, ClauseActionSpec::Banish { sub_detail }));
        }
    }
    let send_positions = {
        let mut v = find_active_verbs(ActionVerbToken::Send);
        if v.is_empty() && timing == StepTiming::Resolution {
            if let Some(p_pos) = find_passive_main_verb(tokens, body_tokens, "sent") {
                v.push(p_pos);
            }
        }
        v
    };
    for pos in send_positions {
        if has_zone(DuelZone::GY) || view.has_any_seq(&[&["top", "card"], &["top", "cards"]]) {
            specs.push((pos, ClauseActionSpec::SendToGy));
        }
    }
    let mut place_or_activate_positions = find_active_verbs(ActionVerbToken::Place);
    if place_or_activate_positions.is_empty()
        && !is_counter_clause
        && (has_zone(DuelZone::Deck) || has_zone(DuelZone::GY) || view.has_word("directly"))
        && !view.has_any_seq(&[
            &["1", "of", "these", "effects"],
            &["1", "of", "the", "following", "effects"],
            &["appropriate", "effect"],
            &["following", "effect"],
            &["activate", "this", "card"],
            &["activate", "this", "effect"],
        ])
    {
        if let Some(act_pos) = tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren
                && t.is_any_word(&["activate", "activates"])
                && !is_negated_token_window(tokens, idx))
            .then_some(idx)
        }) {
            place_or_activate_positions.push(act_pos);
        }
    }
    for pos in place_or_activate_positions {
        if !is_counter_clause {
            let is_activate_verb = tokens[pos].is_any_word(&["activate", "activates"]);
            if !is_activate_verb
                && has_zone(DuelZone::Deck)
                && tokens.iter().any(|t| {
                    t.slice.eq_ignore_ascii_case("top") || t.slice.eq_ignore_ascii_case("bottom")
                })
            {
                specs.push((pos, ClauseActionSpec::PlaceOnDeck));
            } else if has_zone(DuelZone::Field) || view.has_seq(&["field", "spell"]) {
                specs.push((
                    pos,
                    ClauseActionSpec::PlaceInZone {
                        zone: DuelZone::Field,
                        sub_detail: SubActionDetail::PlaceInFieldZone,
                    },
                ));
            } else if has_zone(DuelZone::SpellTrapZone)
                || view.has_any_seq(&[
                    &["face-up", "on", "your", "field"],
                    &["face-up", "on", "either", "field"],
                    &["face-up", "on", "the", "field"],
                    &["face-up", "in", "your", "field"],
                    &["continuous", "spell"],
                    &["continuous", "trap"],
                ])
                || (is_activate_verb && view.has_word("directly"))
            {
                let is_pend = body_tokens.iter().any(|t| {
                    t.slice
                        .as_bytes()
                        .windows(8)
                        .any(|w| w.eq_ignore_ascii_case(b"pendulum"))
                });
                specs.push((
                    pos,
                    ClauseActionSpec::PlaceInZone {
                        zone: DuelZone::SpellTrapZone,
                        sub_detail: if is_pend {
                            SubActionDetail::PlaceInPendulumZone
                        } else {
                            SubActionDetail::PlaceInSpellTrapZone
                        },
                    },
                ));
            }
        }
    }
    for pos in (0..tokens.len()).filter(|&idx| is_active_verb_at(idx, ActionVerbToken::Add)) {
        let adds_to_extra_deck = view.has_any_seq(&[
            &["to", "your", "extra", "deck"],
            &["to", "the", "extra", "deck"],
            &["extra", "deck", "face-up"],
        ]) && !view.has_any_seq(&[
            &["to", "your", "hand"],
            &["to", "their", "hand"],
            &["to", "the", "hand"],
        ]);
        if adds_to_extra_deck {
            specs.push((pos, ClauseActionSpec::AddToExtraDeckFaceUp));
        } else if has_zone(DuelZone::Hand) {
            specs.push((pos, ClauseActionSpec::AddToHand));
        } else if has_zone(DuelZone::ExtraDeck) {
            specs.push((pos, ClauseActionSpec::AddToExtraDeckFaceUp));
        }
    }
    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let mut summon_positions: Vec<(usize, bool)> = Vec::new();
        for (idx, t) in tokens.iter().enumerate() {
            if t.in_paren
                || is_negated_token_window(tokens, idx)
                || is_passive_summon_noun(tokens, idx)
            {
                continue;
            }
            let is_extra = match t.tok {
                Token::ActionVerb(ActionVerbToken::ExtraSummon) => true,
                Token::ActionVerb(ActionVerbToken::SpecialSummon) => false,
                _ => continue,
            };
            if let Some(&(prev_idx, _)) = summon_positions.last() {
                let between = &tokens[prev_idx + 1..idx];
                let has_coord = between.iter().any(|bt| {
                    !bt.in_paren && matches!(bt.tok, Token::Or | Token::And | Token::AndOr)
                });
                let has_or = between.iter().any(|bt| !bt.in_paren && bt.tok == Token::Or);
                let has_subord = between.iter().any(|bt| {
                    !bt.in_paren
                        && bt.is_any_word(&["when", "while", "until", "unless", "by", "before"])
                });
                if !has_coord || (has_subord && !has_or) {
                    continue;
                }
            }
            summon_positions.push((idx, is_extra));
        }
        if !summon_positions.is_empty() {
            let sub_detail = if has_by_banishing_materials {
                SubActionDetail::ByBanishingMaterials
            } else if has_by_shuffling_materials {
                SubActionDetail::ByShufflingMaterials
            } else {
                SubActionDetail::None
            };
            for (pos, is_extra_summon) in summon_positions {
                specs.push((
                    pos,
                    ClauseActionSpec::SpecialSummon {
                        is_extra_summon,
                        sub_detail,
                    },
                ));
            }
        } else if let Some(pos) = tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren
                && t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
                && !is_negated_token_window(tokens, idx)
                && !is_passive_summon_noun(tokens, idx))
            .then_some(idx)
        }) {
            specs.push((pos, ClauseActionSpec::NormalSummon));
        }
    }
    let destroy_positions = {
        let mut v = find_active_verbs(ActionVerbToken::Destroy);
        if v.is_empty() && timing == StepTiming::Resolution {
            if let Some(p_pos) = find_passive_main_verb(tokens, body_tokens, "destroyed") {
                v.push(p_pos);
            }
        }
        v
    };
    for pos in destroy_positions {
        specs.push((pos, ClauseActionSpec::Destroy));
    }
    let return_positions = {
        let mut v = find_active_verbs(ActionVerbToken::Return);
        if v.is_empty() && timing == StepTiming::Resolution {
            if let Some(p_pos) = find_passive_main_verb(tokens, body_tokens, "returned") {
                v.push(p_pos);
            }
        }
        v
    };
    for pos in return_positions {
        if has_zone(DuelZone::Hand) {
            specs.push((pos, ClauseActionSpec::ReturnToHand));
        } else if has_zone(DuelZone::Deck) || has_zone(DuelZone::ExtraDeck) {
            specs.push((pos, ClauseActionSpec::ShuffleIntoDeck));
        } else if has_zone(DuelZone::GY)
            && tokens[pos + 1..]
                .iter()
                .any(|t| !t.in_paren && t.is_word("to"))
        {
            specs.push((pos, ClauseActionSpec::ReturnBanishedToGy));
        } else if view.has_any_seq(&[
            &["to", "the", "field"],
            &["to", "your", "field"],
            &["to", "their", "field"],
            &["to", "the", "monster", "zone"],
        ]) {
            specs.push((pos, ClauseActionSpec::ReturnToField));
        }
    }
    let shuffle_positions = {
        let mut v = find_active_verbs(ActionVerbToken::Shuffle);
        if v.is_empty() && timing == StepTiming::Resolution {
            if let Some(p_pos) = find_passive_main_verb(tokens, body_tokens, "shuffled") {
                v.push(p_pos);
            }
        }
        v
    };
    for pos in shuffle_positions {
        if !has_by_shuffling_materials
            && (has_zone(DuelZone::Deck) || has_zone(DuelZone::ExtraDeck))
            && !specs
                .iter()
                .any(|(_, s)| matches!(s, ClauseActionSpec::ShuffleIntoDeck))
        {
            specs.push((pos, ClauseActionSpec::ShuffleIntoDeck));
        }
    }
    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let set_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
            if t.in_paren
                || t.tok != Token::ActionVerb(ActionVerbToken::Set)
                || t.slice.eq_ignore_ascii_case("sets")
                || is_negated_token_window(tokens, idx)
            {
                return None;
            }
            if idx > 0 {
                let prev = &tokens[idx - 1];
                if matches!(prev.tok, Token::That | Token::Number(_) | Token::AllKw)
                    || prev.is_any_word(&[
                        "the", "a", "an", "this", "these", "those", "your", "their", "its", "each",
                        "any", "other", "both", "many", "was", "were", "is", "are", "be", "been",
                        "must",
                    ])
                {
                    return None;
                }
            }
            if tokens
                .get(idx + 1)
                .is_some_and(|next| matches!(next.tok, Token::HeadCategory(_)))
            {
                return None;
            }
            let preceded_by_to = idx > 0 && tokens[idx - 1].is_word("to");
            tokens
                .get(idx + 1)
                .is_some_and(|next| {
                    matches!(
                        next.tok,
                        Token::Number(_)
                            | Token::CountPlus(_)
                            | Token::UpToKw
                            | Token::AllKw
                            | Token::Quoted
                            | Token::That
                            | Token::HeadCategory(_)
                            | Token::SubType(_)
                            | Token::NonSubType(_)
                            | Token::Attribute(_)
                            | Token::NonAttribute(_)
                            | Token::Race(_)
                            | Token::NonRace(_)
                    ) || next.is_any_word(&[
                        "it", "them", "this", "those", "a", "an", "any", "both", "directly",
                    ]) || (preceded_by_to && next.is_any_word(&["on", "in", "to", "from"]))
                })
                .then_some(idx)
        });
        if let Some(pos) = set_pos {
            specs.push((pos, ClauseActionSpec::SetCard));
        }
        let attach_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren
                && t.tok == Token::ActionVerb(ActionVerbToken::Attach)
                && !is_negated_token_window(tokens, idx)
                && tokens[idx + 1..].iter().any(|w| {
                    w.slice.eq_ignore_ascii_case("to") || w.slice.eq_ignore_ascii_case("material")
                }))
            .then_some(idx)
        });
        if let Some(pos) = attach_pos {
            specs.push((pos, ClauseActionSpec::AttachMaterial));
        }
        let equip_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
            if t.in_paren || is_negated_token_window(tokens, idx) {
                return None;
            }
            if t.is_any_word(&["equips", "equipping", "unequip"]) {
                return Some(idx);
            }
            if t.tok == Token::SubType(SubTypeToken::Equip) {
                let next_is_st_head = tokens.get(idx + 1).is_some_and(|n| {
                    matches!(
                        n.tok,
                        Token::HeadCategory(
                            HeadCategory::Spell
                                | HeadCategory::Card
                                | HeadCategory::SpellOrTrap
                                | HeadCategory::Monster
                        )
                    )
                });
                if !next_is_st_head {
                    return Some(idx);
                }
            }
            None
        });
        if let Some(pos) = equip_pos {
            specs.push((pos, ClauseActionSpec::Equip));
        }
    }
    if let Some(pos) = find_active_verb(ActionVerbToken::Excavate) {
        specs.push((pos, ClauseActionSpec::Excavate));
    }
    if timing == StepTiming::Target {
        if let Some(pos) = find_active_verb(ActionVerbToken::Target) {
            specs.push((pos, ClauseActionSpec::Target));
        }
    }
    if !view.has_any_seq(&[
        &["negate", "this", "effect"],
        &["negate", "this", "card's", "effect"],
        &["this", "effect", "is", "negated"],
        &["this", "card's", "effect", "is", "negated"],
    ]) {
        if let Some(pos) = find_active_verb(ActionVerbToken::Negate) {
            specs.push((pos, ClauseActionSpec::Negate));
        } else if timing == StepTiming::Resolution
            && crate::parser::has_predicate_passive_negated(tokens, &view)
        {
            let p_pos =
                find_passive_main_verb(tokens, body_tokens, "negated").unwrap_or_else(|| {
                    tokens
                        .iter()
                        .rposition(|t| !t.in_paren && t.is_word("negated"))
                        .unwrap_or(0)
                });
            specs.push((p_pos, ClauseActionSpec::Negate));
        }
    }

    let mentions_lp = view.has_word("lp") || view.has_seq(&["life", "points"]);
    let recover_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
        (!t.in_paren
            && t.is_any_word(&["gain", "gains", "recover", "recovers", "increase"])
            && !is_negated_token_window(tokens, idx)
            && verb_modifies_lp(tokens, idx))
        .then_some(idx)
    });
    let is_recover_lp = !matches!(timing, StepTiming::Target | StepTiming::Condition)
        && mentions_lp
        && recover_pos.is_some();

    let damage_scale_mod = detect_damage_scale_modifier(tokens);

    if let (true, Some(pos)) = (is_recover_lp, recover_pos) {
        specs.push((pos, ClauseActionSpec::RecoverLp));
    } else if mentions_lp {
        if let Some(pos) = find_active_verb(ActionVerbToken::Pay) {
            specs.push((pos, ClauseActionSpec::PayLp));
        } else if timing == StepTiming::Resolution {
            if let Some((pos, is_halve)) = tokens.iter().enumerate().find_map(|(idx, t)| {
                let is_halve_word = t.is_any_word(&["halve", "halves", "halved"]);
                (!t.in_paren
                    && (t.is_any_word(&["lose", "loses"])
                        || (is_halve_word && damage_scale_mod.is_none()))
                    && !is_negated_token_window(tokens, idx)
                    && verb_modifies_lp(tokens, idx))
                .then_some((idx, is_halve_word))
            }) {
                let modifies_opp_lp = view.has_any_seq(&[
                    &["opponent's", "lp"],
                    &["opponent's", "life", "points"],
                    &["opponent", "loses"],
                    &["their", "lp"],
                    &["both", "players'"],
                ]) && !view.has_any_seq(&[&["your", "lp"], &["you", "lose"]]);
                if modifies_opp_lp {
                    specs.push((
                        pos,
                        ClauseActionSpec::DamageLp {
                            sub_detail: if is_halve {
                                SubActionDetail::StatHalve
                            } else {
                                SubActionDetail::None
                            },
                        },
                    ));
                } else {
                    specs.push((pos, ClauseActionSpec::PayLp));
                }
            }
        }
    }

    let dmg_verb_pos = find_active_verb(ActionVerbToken::Inflict).or_else(|| {
        tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren
                && t.is_any_word(&["take", "takes"])
                && !is_negated_token_window(tokens, idx))
            .then_some(idx)
        })
    });
    let dmg_eq_pos = tokens
        .iter()
        .position(|t| !t.in_paren && t.is_word("equal"))
        .unwrap_or(tokens.len());
    let pre_eq_dmg_view = ClauseTokenView::from_tokens(&tokens[..dmg_eq_pos]);
    let is_damage_reflection = is_damage_reflection_clause(tokens, &view);
    let is_damage_negated = is_damage_negated_clause(tokens);
    // True when `inflict` is the main burn verb preceding its object `"damage"` (e.g., Volcanic Emission:
    // `"inflict damage to your opponent equal to ..., or if ..., the damage is halved"`), rather than
    // a relative clause inside a damage-modifier subject (`"any battle damage this card inflicts ... is halved"`).
    let active_inflict_is_main_burn =
        find_active_verb(ActionVerbToken::Inflict).is_some_and(|inf_idx| {
            !tokens[..inf_idx].iter().enumerate().any(|(i, t)| {
                !t.in_paren && t.is_word("damage") && !is_damage_timing_phrase(tokens, i)
            }) && tokens[inf_idx + 1..]
                .iter()
                .take(4)
                .enumerate()
                .any(|(rel, t)| {
                    !t.in_paren
                        && t.is_word("damage")
                        && !is_damage_timing_phrase(tokens, inf_idx + 1 + rel)
                })
        });
    if !matches!(timing, StepTiming::Target | StepTiming::Condition)
        && dmg_verb_pos.is_some()
        && has_non_timing_damage_token(tokens)
        && !view.has_word("piercing")
        && (!pre_eq_dmg_view.has_seq(&["battle", "damage"]) || is_damage_reflection)
        && !is_damage_negated
        && (damage_scale_mod.is_none() || active_inflict_is_main_burn || is_damage_reflection)
        && !view.has_seq(&["reduce", "the", "battle", "damage"])
        && (has_active_verb(ActionVerbToken::Inflict)
            || view.has_any_seq(&[
                &["take"],
                &["takes"],
                &["you", "take"],
                &["opponent", "takes"],
                &["players", "take"],
                &["player", "takes"],
                &["controller", "takes"],
            ]))
    {
        specs.push((
            dmg_verb_pos.unwrap_or(0),
            ClauseActionSpec::DamageLp {
                sub_detail: if is_damage_reflection {
                    SubActionDetail::ReflectDamage
                } else {
                    SubActionDetail::None
                },
            },
        ));
    }

    let summons_token_in_clause = specs
        .iter()
        .any(|(_, s)| matches!(s, ClauseActionSpec::SpecialSummon { .. }))
        && body_tokens.iter().any(|t| {
            t.is_any_word(&["token", "tokens"])
                || (t.tok == Token::Quoted
                    && (t.unquoted_inner().ends_with("Token")
                        || t.unquoted_inner().ends_with("Tokens")))
        });
    let is_token_stat_def = summons_token_in_clause;

    let has_stat_kw = tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::StatKw(_)));
    if has_stat_kw
        && !is_token_stat_def
        && !matches!(timing, StepTiming::Target | StepTiming::Condition)
    {
        let eq_pos = tokens
            .iter()
            .enumerate()
            .position(|(idx, t)| {
                !t.in_paren
                    && (t.is_word("equal")
                        || (t.is_word("so")
                            && tokens.get(idx + 1).is_some_and(|n| n.is_word("that"))))
            })
            .unwrap_or(tokens.len());
        let stat_before_eq = tokens[..eq_pos]
            .iter()
            .any(|t| !t.in_paren && matches!(t.tok, Token::StatKw(_)));
        let active_stat_verbs: Vec<usize> = (0..eq_pos)
            .filter(|&idx| {
                if !is_active_verb_at(idx, ActionVerbToken::ChangeStat)
                    || verb_modifies_lp(tokens, idx)
                {
                    return false;
                }
                let win_start = idx.saturating_sub(3);
                let win_end = (idx + 7).min(tokens.len());
                let win = &tokens[win_start..win_end];
                let has_lvl_nearby = win.iter().any(|nt| {
                    !nt.in_paren
                        && (matches!(nt.tok, Token::LevelRankLinkKw(_))
                            || nt.is_any_word(&[
                                "level", "levels", "rank", "ranks", "scale", "scales",
                            ]))
                });
                let has_stat_nearby = win
                    .iter()
                    .any(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)));
                !(has_lvl_nearby && !has_stat_nearby)
            })
            .collect();
        let has_stat_mod_verb = !active_stat_verbs.is_empty()
            || tokens[..eq_pos].iter().enumerate().any(|(idx, t)| {
                if t.in_paren || is_negated_token_window(tokens, idx) {
                    return false;
                }
                if t.is_any_word(&["make", "makes"]) {
                    !tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.is_any_word(&["your", "each", "both"]))
                        && tokens[idx + 1..eq_pos]
                            .iter()
                            .any(|nt| !nt.in_paren && matches!(nt.tok, Token::StatKw(_)))
                } else {
                    t.is_any_word(&[
                        "change",
                        "changes",
                        "switch",
                        "switches",
                        "switched",
                        "swap",
                        "swaps",
                        "swapped",
                        "exchange",
                        "exchanges",
                        "become",
                        "becomes",
                        "give",
                        "gives",
                    ])
                }
            });
        let pre_eq_view = ClauseTokenView::from_tokens(&tokens[..eq_pos]);
        if has_stat_mod_verb && (stat_before_eq || (!is_recover_lp && !view.has_word("damage"))) {
            let classify_stat_detail = |sv: &ClauseTokenView<'_>| -> SubActionDetail {
                if sv.has_any_word(&["double", "doubles", "doubled"]) {
                    SubActionDetail::StatDouble
                } else if sv.has_any_word(&["halve", "halves", "halved", "half"]) {
                    SubActionDetail::StatHalve
                } else if sv.has_any_word(&[
                    "switch",
                    "switches",
                    "switched",
                    "swap",
                    "swaps",
                    "swapped",
                    "exchange",
                    "exchanges",
                ]) {
                    SubActionDetail::StatSwitch
                } else if sv.has_any_seq(&[&["becomes", "0"], &["become", "0"], &["to", "0"]])
                    || (sv.has_word("0")
                        && sv.has_any_word(&[
                            "make", "makes", "become", "becomes", "change", "changes", "set",
                        ])
                        && !sv.has_any_seq(&[&["with", "0"], &["has", "0"], &["have", "0"]]))
                {
                    SubActionDetail::StatSetZero
                } else if sv.has_any_word(&[
                    "lose",
                    "loses",
                    "decrease",
                    "decreases",
                    "decreased",
                    "reduce",
                    "reduces",
                    "reduced",
                ]) {
                    SubActionDetail::StatLose
                } else if sv.has_any_word(&[
                    "gain",
                    "gains",
                    "increase",
                    "increases",
                    "increased",
                    "give",
                    "gives",
                ]) {
                    SubActionDetail::StatGain
                } else {
                    SubActionDetail::StatBecome
                }
            };

            if active_stat_verbs.len() >= 2 {
                for (vi, &vpos) in active_stat_verbs.iter().enumerate() {
                    let vend = active_stat_verbs.get(vi + 1).copied().unwrap_or(eq_pos);
                    let seg_view = ClauseTokenView::from_tokens(&tokens[vpos..vend]);
                    let sub_detail = classify_stat_detail(&seg_view);
                    specs.push((vpos, ClauseActionSpec::ChangeStat { sub_detail }));
                }
            } else {
                let sub_detail = classify_stat_detail(&pre_eq_view);
                let pos = active_stat_verbs
                    .first()
                    .copied()
                    .or_else(|| {
                        tokens
                            .iter()
                            .position(|t| !t.in_paren && matches!(t.tok, Token::StatKw(_)))
                    })
                    .unwrap_or(0);
                specs.push((pos, ClauseActionSpec::ChangeStat { sub_detail }));
            }
        }
    }

    if !is_token_stat_def && !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let lv_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
            if t.in_paren
                || !t.is_any_word(&["level", "levels", "rank", "ranks", "scale", "scales"])
                || is_negated_token_window(tokens, idx)
            {
                return None;
            }
            if tokens
                .get(idx + 1)
                .is_some_and(|n| !n.in_paren && matches!(n.tok, Token::Number(_)))
            {
                let allowed_pred_num = (idx > 0
                    && tokens[idx - 1].is_any_word(&["as", "to", "become", "becomes", "into"]))
                    || (idx >= 2
                        && tokens[idx - 2]
                            .is_any_word(&["as", "make", "makes", "become", "becomes"]))
                    || (idx >= 3 && tokens[idx - 3].is_any_word(&["make", "makes"]));
                if !allowed_pred_num {
                    return None;
                }
            }
            let win_start = idx.saturating_sub(12);
            let win_end = (idx + 9).min(tokens.len());
            let has_mod_nearby = tokens[win_start..win_end]
                .iter()
                .enumerate()
                .any(|(rel, nt)| {
                    let abs_v = win_start + rel;
                    if nt.in_paren || is_negated_token_window(tokens, abs_v) {
                        return false;
                    }
                    let is_lv_verb = if abs_v > idx {
                        nt.is_any_word(&[
                            "increase",
                            "increases",
                            "increased",
                            "decrease",
                            "decreases",
                            "decreased",
                            "reduce",
                            "reduces",
                            "reduced",
                            "becomes",
                            "become",
                            "double",
                            "doubles",
                            "doubled",
                            "halve",
                            "halves",
                            "halved",
                        ])
                    } else {
                        nt.is_any_word(&[
                            "increase",
                            "increases",
                            "increased",
                            "decrease",
                            "decreases",
                            "decreased",
                            "reduce",
                            "reduces",
                            "reduced",
                            "becomes",
                            "become",
                            "change",
                            "changes",
                            "make",
                            "makes",
                            "gain",
                            "gains",
                            "lose",
                            "loses",
                            "double",
                            "doubles",
                            "doubled",
                            "halve",
                            "halves",
                            "halved",
                            "treat",
                            "treated",
                        ])
                    };
                    if !is_lv_verb {
                        return false;
                    }
                    if abs_v < idx {
                        let between = &tokens[abs_v + 1..idx];
                        if between.iter().enumerate().any(|(b_rel, bt)| {
                            let b_abs = abs_v + 1 + b_rel;
                            !bt.in_paren
                                && (matches!(bt.tok, Token::StatKw(_))
                                    || bt.is_any_word(&[
                                        "lp", "life", "damage", "effect", "effects", "attack",
                                        "attacks", "whose", "based", "than", "times",
                                    ])
                                    || (bt.is_word("control")
                                        && tokens.get(b_abs.wrapping_sub(1)).is_some_and(|p| {
                                            p.is_any_word(&[
                                                "gain", "gains", "take", "takes", "switch",
                                                "switches", "give", "gives",
                                            ])
                                        }))
                                    || (bt.is_word("for")
                                        && tokens
                                            .get(b_abs + 1)
                                            .is_some_and(|n| n.is_word("each"))))
                        }) {
                            return false;
                        }
                        if tokens[abs_v.saturating_sub(2)..abs_v]
                            .iter()
                            .any(|pt| !pt.in_paren && matches!(pt.tok, Token::StatKw(_)))
                            && !tokens[..abs_v].iter().any(|pt| {
                                !pt.in_paren
                                    && pt.is_any_word(&[
                                        "level", "levels", "rank", "ranks", "scale", "scales",
                                    ])
                            })
                            && !between.iter().any(|bt| {
                                !bt.in_paren
                                    && (matches!(bt.tok, Token::And | Token::Conjunction(_))
                                        || bt.is_any_word(&["also", "then"]))
                            })
                        {
                            return false;
                        }
                    } else if abs_v > idx {
                        let between = &tokens[idx + 1..abs_v];
                        let is_level_of_subj =
                            tokens.get(idx + 1).is_some_and(|nt| nt.is_word("of"));
                        let is_coord_stat_list = tokens
                            .get(idx + 1)
                            .is_some_and(|nt| nt.tok == Token::Comma || nt.tok == Token::And)
                            && between
                                .iter()
                                .any(|bt| !bt.in_paren && bt.tok == Token::And)
                            && !between.iter().any(|bt| {
                                !bt.in_paren && bt.is_any_word(&["its", "their", "your", "that"])
                            });
                        if between.iter().any(|bt| {
                            !bt.in_paren
                                && (matches!(bt.tok, Token::Conjunction(_))
                                    || (!is_level_of_subj
                                        && !is_coord_stat_list
                                        && matches!(bt.tok, Token::StatKw(_)))
                                    || (!is_level_of_subj
                                        && matches!(bt.tok, Token::HeadCategory(_)))
                                    || bt.is_any_word(&[
                                        "lp", "life", "damage", "effect", "effects", "control",
                                        "attack", "attacks", "whose",
                                    ]))
                        }) {
                            return false;
                        }
                    }
                    true
                });
            has_mod_nearby.then_some(idx)
        });
        if let Some(pos) = lv_pos {
            let win_start = pos.saturating_sub(8);
            let win_end = (pos + 8).min(tokens.len());
            let lv_win_view = ClauseTokenView::from_tokens(&tokens[win_start..win_end]);
            let has_inc = lv_win_view.has_any_word(&["increase", "increases", "increased"]);
            let has_dec = lv_win_view.has_any_word(&[
                "decrease",
                "decreases",
                "decreased",
                "reduce",
                "reduces",
                "reduced",
            ]);
            let sub_detail = if has_inc && !has_dec {
                SubActionDetail::IncreaseLevel
            } else if has_dec && !has_inc {
                SubActionDetail::DecreaseLevel
            } else {
                SubActionDetail::None
            };
            specs.push((pos, ClauseActionSpec::ChangeLevelRankScale { sub_detail }));
        }
    }

    append_secondary_clause_action_specs(
        tokens,
        body_tokens,
        &view,
        timing,
        is_counter_clause,
        &mut specs,
    );

    materialize_clause_action_steps(
        source_text,
        specs,
        full_tokens,
        body_tokens,
        &body_chunk,
        tokens,
        timing,
        conjunction,
        subject,
        attached_query,
    )
}

fn append_secondary_clause_action_specs(
    tokens: &[SpannedToken<'_>],
    body_tokens: &[SpannedToken<'_>],
    view: &ClauseTokenView<'_>,
    timing: StepTiming,
    is_counter_clause: bool,
    specs: &mut Vec<(usize, ClauseActionSpec)>,
) {
    let find_active_verb =
        |target: ActionVerbToken| -> Option<usize> { find_active_verb_in_tokens(tokens, target) };
    let has_active_verb =
        |target: ActionVerbToken| -> bool { has_active_verb_in_tokens(tokens, target) };

    let is_active_flip_verb_at = |idx: usize| -> bool {
        let t = &tokens[idx];
        if t.in_paren || is_negated_token_window(tokens, idx) {
            return false;
        }
        if t.is_word("flips") {
            return true;
        }
        if t.is_word("flipped") {
            return find_passive_main_verb(tokens, body_tokens, "flipped") == Some(idx);
        }
        if !t.is_word("flip") {
            return false;
        }
        if idx > 0
            && (matches!(tokens[idx - 1].tok, Token::Number(_) | Token::Except)
                || tokens[idx - 1].is_any_word(&[
                    "a", "an", "any", "all", "other", "that", "those", "this", "your", "their",
                ]))
        {
            return false;
        }
        let Some(next) = tokens.get(idx + 1) else {
            return false;
        };
        if matches!(next.tok, Token::HeadCategory(_))
            || next.is_any_word(&[
                "monster", "monsters", "effect", "effects", "summon", "summons", "summoned",
            ])
        {
            return false;
        }
        next.is_any_word(&[
            "face-up",
            "face-down",
            "it",
            "them",
            "this",
            "that",
            "those",
            "all",
            "1",
            "2",
            "3",
            "up",
        ]) || matches!(next.tok, Token::AllKw | Token::UpToKw | Token::Number(_))
    };

    let is_passive_changed_verb_at = |idx: usize| -> bool {
        let t = &tokens[idx];
        if t.in_paren || !t.is_word("changed") || is_negated_token_window(tokens, idx) {
            return false;
        }
        if find_passive_main_verb(tokens, body_tokens, "changed") == Some(idx) {
            return true;
        }
        let win_start = idx.saturating_sub(6);
        let has_have_aux = tokens[win_start..idx]
            .iter()
            .any(|pt| !pt.in_paren && pt.is_any_word(&["has", "have", "be"]));
        let in_subord = tokens[..idx].iter().any(|pt| {
            !pt.in_paren
                && (pt.tok == Token::That
                    || pt.is_any_word(&[
                        "if", "when", "while", "unless", "until", "before", "after", "which", "who",
                    ]))
        });
        has_have_aux && !in_subord
    };

    let pos_verb_idx = tokens.iter().enumerate().find_map(|(idx, t)| {
        (!t.in_paren
            && (t.is_any_word(&["change", "changes", "switch", "switches"])
                || is_passive_changed_verb_at(idx)
                || is_active_flip_verb_at(idx))
            && !is_negated_token_window(tokens, idx))
        .then_some(idx)
    });
    let has_position_target = tokens.iter().enumerate().any(|(idx, t)| {
        if t.in_paren {
            return false;
        }
        if t.is_any_word(&["position", "positions"]) {
            let next_is_monster = tokens
                .get(idx + 1)
                .is_some_and(|n| n.tok == Token::HeadCategory(HeadCategory::Monster));
            let prev_is_to_or_battle = idx > 0
                && (tokens[idx - 1].is_any_word(&["battle", "to", "into"])
                    || (idx >= 2
                        && tokens[idx - 2].is_any_word(&["to", "into"])
                        && tokens[idx - 1].is_any_word(&["attack", "defense"]))
                    || (idx >= 3
                        && tokens[idx - 3].is_any_word(&["to", "into"])
                        && tokens[idx - 2].is_any_word(&["face-up", "face-down"])
                        && tokens[idx - 1].is_any_word(&["attack", "defense"])));
            !next_is_monster && prev_is_to_or_battle
        } else {
            false
        }
    }) || view.has_any_seq(&[
        &["to", "face-down"],
        &["to", "face-up"],
        &["into", "face-down"],
        &["into", "face-up"],
    ]) || ((0..tokens.len()).any(is_active_flip_verb_at)
        && view.has_any_word(&["face-down", "face-up"]));

    let pos_verb_modifies_stat = pos_verb_idx.is_some_and(|p_idx| {
        tokens[p_idx + 1..tokens.len().min(p_idx + 7)]
            .iter()
            .any(|t| !t.in_paren && matches!(t.tok, Token::StatKw(_)))
    });

    if !matches!(timing, StepTiming::Target | StepTiming::Condition)
        && pos_verb_idx.is_some()
        && has_position_target
        && !pos_verb_modifies_stat
        && !specs.iter().any(|(_, s)| {
            matches!(
                s,
                ClauseActionSpec::NormalSummon
                    | ClauseActionSpec::SetCard
                    | ClauseActionSpec::Banish { .. }
            )
        })
    {
        let is_disjunctive_face_up_or_down = view.has_any_seq(&[
            &["face-up", "attack", "position", "or", "face-down"],
            &["face-up", "defense", "position", "or", "face-down"],
            &["face-down", "defense", "position", "or", "face-up"],
            &["to", "face-up", "or", "face-down"],
        ]);
        let is_flip_source_face_up = !is_disjunctive_face_up_or_down
            && view.has_word("face-down")
            && view.has_any_seq(&[&["to", "face-up"], &["into", "face-up"]]);
        let sub_detail = if is_disjunctive_face_up_or_down {
            SubActionDetail::SwitchBattlePosition
        } else if !is_flip_source_face_up
            && (view.has_any_seq(&[
                &["to", "face-down"],
                &["into", "face-down"],
                &["flip", "it", "face-down"],
                &["flip", "them", "face-down"],
                &["flipped", "face-down"],
            ]) || (view.has_word("face-down")
                && !view.has_word("face-up")
                && (0..tokens.len()).any(is_active_flip_verb_at)))
        {
            SubActionDetail::FlipFaceDown
        } else if is_flip_source_face_up
            || (view.has_word("face-up") && !view.has_any_word(&["attack", "defense"]))
        {
            SubActionDetail::FlipFaceUp
        } else if view.has_any_seq(&[
            &["to", "defense", "position"],
            &["to", "face-up", "defense", "position"],
            &["into", "defense", "position"],
        ]) {
            SubActionDetail::ToDefensePosition
        } else if view.has_any_seq(&[
            &["to", "attack", "position"],
            &["to", "face-up", "attack", "position"],
            &["into", "attack", "position"],
        ]) {
            SubActionDetail::ToAttackPosition
        } else {
            SubActionDetail::SwitchBattlePosition
        };
        specs.push((
            pos_verb_idx.unwrap_or(0),
            ClauseActionSpec::ChangePosition { sub_detail },
        ));
    }

    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        if let Some(ctrl_pos) = tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren && t.is_word("control") && !is_negated_token_window(tokens, idx))
                .then_some(idx)
        }) {
            if view.has_any_seq(&[
                &["take", "control"],
                &["takes", "control"],
                &["gains", "control", "of"],
                &["gain", "control", "of"],
            ]) {
                specs.push((
                    ctrl_pos,
                    ClauseActionSpec::ChangeControl {
                        sub_detail: SubActionDetail::TakeControl,
                    },
                ));
            } else if view.has_any_seq(&[
                &["switch", "control"],
                &["switches", "control"],
                &["exchange", "control"],
                &["exchanges", "control"],
                &["shift", "control"],
                &["shifts", "control"],
                &["change", "control"],
                &["changes", "control"],
            ]) {
                specs.push((
                    ctrl_pos,
                    ClauseActionSpec::ChangeControl {
                        sub_detail: SubActionDetail::SwitchControl,
                    },
                ));
            } else if view.has_any_seq(&[
                &["give", "control"],
                &["gives", "control"],
                &["give", "your", "opponent", "control"],
                &["gives", "your", "opponent", "control"],
                &["return", "control"],
                &["returns", "control"],
            ]) {
                specs.push((
                    ctrl_pos,
                    ClauseActionSpec::ChangeControl {
                        sub_detail: SubActionDetail::GiveControl,
                    },
                ));
            }
        }
    }

    if is_counter_clause {
        if let Some(c_pos) = tokens.iter().enumerate().find_map(|(idx, t)| {
            if t.in_paren || is_negated_token_window(tokens, idx) {
                return None;
            }
            if t.is_any_word(&[
                "remove",
                "removes",
                "removing",
                "distribute",
                "distributes",
                "distributing",
                "transfer",
                "transfers",
                "transferring",
                "place",
                "places",
                "placing",
                "put",
                "puts",
                "putting",
            ]) {
                return Some(idx);
            }
            if t.is_word("placed") {
                let win_start = idx.saturating_sub(6);
                let has_aux = tokens[win_start..idx]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_any_word(&["has", "have", "is", "are"]));
                let has_cond_or_rel = tokens[..idx].iter().any(|pt| {
                    !pt.in_paren
                        && (pt.tok == Token::That
                            || pt.tok == Token::With
                            || pt.is_any_word(&["if", "when", "while", "time"]))
                });
                if has_aux && !has_cond_or_rel {
                    return Some(idx);
                }
            }
            None
        }) {
            if view.has_any_word(&["remove", "removes", "removing"]) {
                specs.push((
                    c_pos,
                    ClauseActionSpec::CounterAction {
                        sub_detail: SubActionDetail::RemoveCounter,
                    },
                ));
            } else if view.has_any_word(&[
                "distribute",
                "distributes",
                "distributing",
                "transfer",
                "transfers",
                "transferring",
            ]) {
                specs.push((
                    c_pos,
                    ClauseActionSpec::CounterAction {
                        sub_detail: SubActionDetail::DistributeCounters,
                    },
                ));
            } else if has_active_verb(ActionVerbToken::Place)
                || view.has_any_word(&[
                    "place", "places", "placing", "placed", "put", "puts", "putting",
                ])
            {
                specs.push((
                    c_pos,
                    ClauseActionSpec::CounterAction {
                        sub_detail: SubActionDetail::PlaceCounter,
                    },
                ));
            }
        }
    }

    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let b_pos = tokens.len().saturating_sub(1);
        let direct_atk_pos = tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren && t.is_any_word(&["directly", "direct"])).then_some(idx)
        });
        let mut emitted_battle_mod = false;
        let mut prevent_or_end_bp = false;
        if !view.has_seq(&["cannot", "inflict", "piercing"])
            && (view.has_word("piercing")
                || view.has_seq(&["inflict", "the", "difference", "as", "battle", "damage"]))
        {
            specs.push((
                b_pos,
                ClauseActionSpec::BattleModifier {
                    sub_detail: SubActionDetail::PiercingDamage,
                },
            ));
            emitted_battle_mod = true;
        } else if direct_atk_pos.is_some_and(|idx| !is_negated_token_window(tokens, idx))
            && !view.has_seq(&["by", "attacking"])
            && view.has_any_seq(&[
                &["attack", "directly"],
                &["attacks", "directly"],
                &["attack", "your", "opponent", "directly"],
                &["attack", "you", "directly"],
                &["attacks", "you", "directly"],
                &["opponent's", "life", "points", "directly"],
                &["opponent's", "lp", "directly"],
                &["direct", "attack"],
                &["direct", "attacks"],
            ])
        {
            specs.push((
                b_pos,
                ClauseActionSpec::BattleModifier {
                    sub_detail: SubActionDetail::DirectAttack,
                },
            ));
            emitted_battle_mod = true;
        } else if !view.has_any_seq(&[
            &["cannot", "make", "a", "second", "attack"],
            &["cannot", "attack", "twice"],
        ]) && (view.has_any_seq(&[
            &["second", "attack"],
            &["second", "and", "third", "attack"],
            &["another", "attack"],
            &["attacks", "on", "monsters"],
            &["attacks", "on", "your", "opponent's", "monsters"],
            &["attacks", "on", "opponent's", "monsters"],
            &["attack", "all", "monsters"],
            &["up", "to", "2", "attacks"],
            &["up", "to", "3", "attacks"],
            &["attack", "twice"],
            &["attack", "again"],
            &["attack", "once", "again"],
            &["again", "in", "a", "row"],
            &["attack", "an", "opponent's", "monster", "again"],
            &["attack", "up", "to", "that", "many", "times"],
            &["attacks", "up", "to", "that", "many", "times"],
            &["additional", "attack"],
            &["additional", "attacks"],
            &["additional", "time"],
            &["additional", "times"],
            &["number", "of", "times", "each", "battle", "phase"],
            &["monsters", "a", "number", "of", "times"],
            &["attacks", "during", "each", "battle", "phase"],
            &["maximum", "number", "of", "attacks"],
            &["number", "of", "attacks", "per", "battle", "phase"],
            &["once", "each"],
        ]) || (view.has_any_word(&["attack", "attacks"])
            && view.has_seq(&["once", "again"])))
        {
            specs.push((
                b_pos,
                ClauseActionSpec::BattleModifier {
                    sub_detail: SubActionDetail::MultiAttack,
                },
            ));
            emitted_battle_mod = true;
        } else if is_damage_negated_clause(tokens) {
            specs.push((
                b_pos,
                ClauseActionSpec::BattleModifier {
                    sub_detail: SubActionDetail::PreventDamage,
                },
            ));
            emitted_battle_mod = true;
            prevent_or_end_bp = true;
        } else if view.has_any_seq(&[
            &["end", "the", "battle", "phase"],
            &["end", "this", "battle", "phase"],
        ]) {
            specs.push((
                b_pos,
                ClauseActionSpec::BattleModifier {
                    sub_detail: SubActionDetail::EndBattlePhase,
                },
            ));
            emitted_battle_mod = true;
            prevent_or_end_bp = true;
        }

        // Decoupled from PiercingDamage/DirectAttack/MultiAttack so clauses combining
        // e.g. DirectAttack + HalveBattleDamage (Crystal Beast Amethyst Cat, Dragunity Pilum)
        // or PiercingDamage + DoubleBattleDamage (Blue-Eyes Chaos MAX Dragon, Metalfoes Orichalc)
        // emit both modifiers instead of dropping the damage-scale modifier.
        if !prevent_or_end_bp && !is_damage_reflection_clause(tokens, view) {
            if let Some(scale_detail) = detect_damage_scale_modifier(tokens) {
                specs.push((
                    b_pos,
                    ClauseActionSpec::BattleModifier {
                        sub_detail: scale_detail,
                    },
                ));
                emitted_battle_mod = true;
            }
        }

        if !emitted_battle_mod {
            if !view.has_word("cannot")
                && view.has_any_word(&["attack", "attacks"])
                && view.has_any_seq(&[
                    &["while", "in", "face-up", "defense", "position"],
                    &["while", "in", "defense", "position"],
                ])
            {
                let applies_def = view.has_word("apply")
                    && view.has_seq(&["damage", "calculation"])
                    && tokens.iter().any(|t| matches!(t.tok, Token::StatKw(_)));
                specs.push((
                    b_pos,
                    ClauseActionSpec::BattleModifier {
                        sub_detail: if applies_def {
                            SubActionDetail::DefensePositionAttackApplyDef
                        } else {
                            SubActionDetail::DefensePositionAttack
                        },
                    },
                ));
            } else if (!view.has_word("cannot")
                && (view.has_any_seq(&[
                    &["change", "the", "attack", "target"],
                    &["must", "attack"],
                    &["attacks", "instead"],
                    &["proceed", "to", "damage", "calculation"],
                    &["perform", "damage", "calculation"],
                    &["conduct", "damage", "calculation"],
                ]) || (view.has_seq(&["can", "only", "attack"])
                    && !view.has_seq(&["you", "can", "only", "attack"]))))
                || (!view.has_self_ref()
                    && view.has_any_seq(&[
                        &["cannot", "attack"],
                        &["cannot", "declare", "an", "attack"],
                    ])
                    && view.has_any_word(&["opponent", "opponent's", "that", "those", "target"]))
            {
                specs.push((
                    b_pos,
                    ClauseActionSpec::BattleModifier {
                        sub_detail: SubActionDetail::RedirectOrForceAttack,
                    },
                ));
            }
        }
    }

    if let Some(pos) = find_active_verb(ActionVerbToken::Reveal) {
        specs.push((
            pos,
            ClauseActionSpec::RevealOrLook {
                sub_detail: SubActionDetail::RevealHandOrDeck,
            },
        ));
    } else if view.has_any_seq(&[&["look", "at"], &["looks", "at"]]) {
        let pos = tokens
            .iter()
            .position(|t| t.is_any_word(&["look", "looks"]))
            .unwrap_or(0);
        if !is_negated_token_window(tokens, pos) {
            specs.push((
                pos,
                ClauseActionSpec::RevealOrLook {
                    sub_detail: SubActionDetail::LookAtDeckOrHand,
                },
            ));
        }
    }

    let gamble_pos = find_active_verb(ActionVerbToken::TossOrRoll).or_else(|| {
        tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren
                && t.is_any_word(&["toss", "tosses", "roll", "rolls"])
                && tokens[idx + 1..tokens.len().min(idx + 5)]
                    .iter()
                    .any(|nt| nt.is_any_word(&["coin", "coins", "die", "dice"])))
            .then_some(idx)
        })
    });
    if let Some(pos) = gamble_pos {
        let pre_win = &tokens[pos.saturating_sub(4)..pos];
        let in_nominal_or_rel = pre_win.iter().enumerate().any(|(wi, pt)| {
            !pt.in_paren
                && (pt.tok == Token::That
                    || pt.is_any_word(&["which", "who", "requires", "require", "when", "whenever"])
                    || (pt.is_word("each")
                        && pre_win.get(wi + 1).is_some_and(|nt| nt.is_word("time"))))
        });
        if !in_nominal_or_rel
            && !is_negated_token_window(tokens, pos)
            && !view.has_seq(&["same", "coin", "toss", "result"])
        {
            let sub_detail = if crate::query::contains_ignore_ascii_case(tokens[pos].slice, "coin")
                || view.has_any_word(&["coin", "coins"])
            {
                SubActionDetail::CoinToss
            } else {
                SubActionDetail::DiceRoll
            };
            specs.push((pos, ClauseActionSpec::RollOrCoin { sub_detail }));
        }
    }

    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let is_copy_effect = view.has_any_seq(&[
            &["effect", "becomes"],
            &["effect", "become"],
            &["effects", "become"],
            &["replace", "this", "effect"],
            &["gains", "that", "monster's", "effects"],
            &["gains", "that", "card's", "effects"],
            &["gains", "that", "effect"],
            &["gains", "its", "effects"],
            &["gains", "their", "effects"],
            &["gains", "the", "effects"],
            &["gain", "its", "effects"],
            &["gains", "this", "effect"],
            &["gain", "this", "effect"],
            &["gains", "these", "effects"],
            &["gain", "these", "effects"],
            &["gains", "the", "following", "effect"],
            &["gains", "the", "following", "effects"],
            &["gain", "the", "following", "effect"],
            &["gain", "the", "following", "effects"],
            &["copy", "the", "effect"],
            &["becomes", "that", "card's", "effect"],
            &["becomes", "that", "spell's", "effect"],
            &["becomes", "that", "trap's", "effect"],
            &["apply", "that", "target's", "effect"],
            &["apply", "that", "card's", "effect"],
            &["apply", "that", "spell's", "effect"],
            &["apply", "that", "trap's", "effect"],
            &["apply", "that", "monster's", "effect"],
            &["apply", "its", "effect"],
            &["apply", "their", "effects"],
        ]) || (view.has_word("apply")
            && view.has_any_word(&["effect", "effects"])
            && !view.has_any_seq(&[
                &["apply", "this", "effect"],
                &["apply", "these", "effects"],
                &["apply", "the", "following"],
                &["apply", "the", "appropriate"],
                &["apply", "1", "of"],
                &["apply", "up", "to"],
            ])
            && !view.has_any_word(&[
                "choose",
                "chooses",
                "following",
                "these",
                "appropriate",
                "sequence",
            ])
            && view.has_any_word(&[
                "spell",
                "trap",
                "monster",
                "card",
                "card's",
                "spell's",
                "trap's",
                "monster's",
                "target's",
            ]));

        if is_copy_effect {
            let copy_pos = tokens
                .iter()
                .position(|t| {
                    !t.in_paren
                        && t.is_any_word(&[
                            "apply", "becomes", "become", "gains", "gain", "replace", "copy",
                        ])
                })
                .unwrap_or(0);
            specs.push((
                copy_pos,
                ClauseActionSpec::CopyOrChangeProperty {
                    sub_detail: SubActionDetail::CopyEffect,
                },
            ));
        } else if specs.is_empty() {
            if view.has_any_seq(&[
                &["name", "becomes"],
                &["treated", "as", "\""],
                &["treated", "as", "a", "\""],
                &["treated", "as", "an", "\""],
            ]) {
                specs.push((
                    0,
                    ClauseActionSpec::CopyOrChangeProperty {
                        sub_detail: SubActionDetail::BecomeName,
                    },
                ));
            } else if !view.has_any_word(&["cannot", "can't"])
                && !view.starts_with_seq(&["if", "you", "use"])
                && !view.starts_with_seq(&["if", "you", "used"])
                && view.has_any_seq(&[
                    &["used", "as", "material"],
                    &["used", "as", "synchro", "material"],
                    &["as", "material", "to", "link", "summon"],
                    &["use", "monsters", "from", "your"],
                    &["use", "monsters", "in", "your"],
                    &["use", "1", "monster", "your", "opponent", "controls"],
                    &["also", "banish", "monsters", "from"],
                    &["substitute", "for", "any", "1", "fusion"],
                    &["substitute", "this", "card", "for", "any", "1"],
                    &["substitute", "it", "for", "any", "1"],
                    &["entire", "requirement"],
                    &["entire", "tribute"],
                    &["treated", "as", "2", "tributes"],
                ])
            {
                specs.push((
                    0,
                    ClauseActionSpec::CopyOrChangeProperty {
                        sub_detail: SubActionDetail::MaterialExtension,
                    },
                ));
            } else if (view.has_any_word(&["treat", "treated"])
                && view.has_any_seq(&[&["as", "a", "tuner"], &["as", "a", "non-tuner"]]))
                || view.has_any_seq(&[
                    &["treated", "as", "a", "tuner"],
                    &["treat", "it", "as", "a", "tuner"],
                    &["treated", "as", "a", "non-tuner"],
                ])
            {
                specs.push((
                    0,
                    ClauseActionSpec::CopyOrChangeProperty {
                        sub_detail: SubActionDetail::TreatAsTuner,
                    },
                ));
            } else if view.has_any_seq(&[
                &["attribute", "becomes"],
                &["attribute", "become"],
                &["type", "becomes"],
                &["type", "become"],
                &["becomes", "that", "attribute"],
                &["become", "that", "attribute"],
                &["becomes", "that", "type"],
                &["become", "that", "type"],
                &["becomes", "the", "declared"],
                &["become", "the", "declared"],
                &["to", "any", "attribute"],
                &["become", "any", "attribute"],
                &["becomes", "any", "attribute"],
                &["becomes", "a", "normal", "monster"],
                &["treated", "as", "a", "normal", "monster"],
            ]) || ((view.has_any_word(&["becomes", "become"])
                || view.has_any_seq(&[
                    &["is", "also"],
                    &["are", "also"],
                    &["also", "treated", "as"],
                ]))
                && body_tokens
                    .iter()
                    .any(|t| !t.in_paren && matches!(t.tok, Token::Attribute(_) | Token::Race(_))))
            {
                specs.push((
                    0,
                    ClauseActionSpec::CopyOrChangeProperty {
                        sub_detail: SubActionDetail::ChangeAttributeOrRace,
                    },
                ));
            }
        }
    }

    if let Some(pos) = find_active_verb(ActionVerbToken::Declare) {
        let tail = &tokens[pos + 1..tokens.len().min(pos + 7)];
        let is_attack_decl = tail
            .iter()
            .any(|t| t.is_any_word(&["attack", "attacks", "direct"]));
        let is_card_or_prop_decl = tail.iter().any(|t| {
            matches!(
                t.tok,
                Token::HeadCategory(_) | Token::LevelRankLinkKw(_) | Token::Number(_)
            ) || t.is_any_word(&[
                "card",
                "cards",
                "name",
                "names",
                "type",
                "types",
                "attribute",
                "attributes",
                "level",
                "levels",
                "rank",
                "ranks",
                "number",
                "numbers",
            ])
        });
        if !is_attack_decl && is_card_or_prop_decl {
            specs.push((
                pos,
                ClauseActionSpec::DeclareOrRule {
                    sub_detail: SubActionDetail::DeclareCardOrType,
                },
            ));
        }
    } else if timing == StepTiming::Resolution {
        if !view.has_word("cannot")
            && ((view.has_any_word(&["move", "moves"])
                && view.has_any_word(&["zone", "zones", "column"]))
                || view.has_seq(&["switch", "the", "locations", "of"]))
        {
            specs.push((
                0,
                ClauseActionSpec::DeclareOrRule {
                    sub_detail: SubActionDetail::MoveMonsterZone,
                },
            ));
        } else if !view.has_word("cannot")
            && view.has_any_seq(&[&["win", "the", "duel"], &["wins", "the", "duel"]])
        {
            let win_pos = tokens
                .iter()
                .position(|t| !t.in_paren && t.is_any_word(&["win", "wins"]))
                .unwrap_or(0);
            specs.push((
                win_pos,
                ClauseActionSpec::DeclareOrRule {
                    sub_detail: SubActionDetail::WinDuel,
                },
            ));
        } else if !view.has_word("cannot")
            && view.has_any_word(&["skip", "skips"])
            && view.has_any_word(&[
                "phase", "phases", "turn", "draw", "standby", "main", "battle",
            ])
        {
            let skip_pos = tokens
                .iter()
                .position(|t| !t.in_paren && t.is_any_word(&["skip", "skips"]))
                .unwrap_or(0);
            specs.push((
                skip_pos,
                ClauseActionSpec::DeclareOrRule {
                    sub_detail: SubActionDetail::SkipPhaseOrTurn,
                },
            ));
        } else if specs.is_empty()
            && !view.has_word("cannot")
            && view.has_any_word(&["activate", "activates", "activated"])
            && view.has_seq(&["from", "your", "hand"])
            && view.has_any_word(&["spell", "spells", "trap", "traps", "spell/trap"])
        {
            specs.push((
                0,
                ClauseActionSpec::DeclareOrRule {
                    sub_detail: SubActionDetail::ActivateFromHandRule,
                },
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn materialize_clause_action_steps(
    source_text: &str,
    mut specs: Vec<(usize, ClauseActionSpec)>,
    full_tokens: &[SpannedToken<'_>],
    body_tokens: &[SpannedToken<'_>],
    body_chunk: &crate::chunker::ChunkedSubClause,
    tokens: &[SpannedToken<'_>],
    timing: StepTiming,
    conjunction: Option<ConjunctionKind>,
    subject: String,
    attached_query: Option<CardQuery>,
) -> (Vec<VisualStep>, Vec<Option<Span>>) {
    specs.sort_by_key(|&(pos, _)| pos);

    let specs_len = specs.len();
    let (shared_prefix_zones, shared_prefix_controller) = if specs_len > 1 {
        let first_pos = specs[0].0;
        let pre_chunk = crate::chunker::chunk_sub_clause_in_context(&tokens[..first_pos], tokens);
        let pre_zones = pre_chunk.infer_source_zones(&tokens[..first_pos], &[]);
        if !pre_zones.is_empty() {
            let pre_sem = pre_chunk.resolve_location_semantics(&tokens[..first_pos], tokens, true);
            (pre_zones, pre_sem.explicit_from_controller)
        } else if matches!(
            specs[0].1,
            ClauseActionSpec::RevealOrLook { .. } | ClauseActionSpec::Excavate
        ) {
            let second_pos = crate::query::bound_verb_arg_end(tokens, first_pos, specs[1].0);
            let sec_chunk =
                crate::chunker::chunk_sub_clause_in_context(&tokens[..second_pos], tokens);
            let pre_sem = sec_chunk.resolve_location_semantics(&tokens[..second_pos], tokens, true);
            (
                sec_chunk.infer_source_zones(&tokens[..second_pos], &[]),
                pre_sem.explicit_from_controller,
            )
        } else {
            (Vec::new(), TargetController::Any)
        }
    } else {
        (Vec::new(), TargetController::Any)
    };

    let mut out_steps: Vec<VisualStep> = Vec::with_capacity(specs_len);
    let mut out_spans: Vec<Option<Span>> = Vec::with_capacity(specs_len);
    let mut had_explicit_source: Vec<bool> = Vec::with_capacity(specs_len);
    let except_byte_spans: Vec<Span> = body_chunk
        .predicates
        .iter()
        .flat_map(|f| {
            f.object
                .iter()
                .flat_map(|o| o.modifiers.iter())
                .chain(f.inline_subject.iter().flat_map(|s| s.modifiers.iter()))
        })
        .chain(body_chunk.subject.modifiers.iter())
        .filter(|m| m.kind == crate::chunker::ModifierKind::ExclusionExcept)
        .filter_map(|m| {
            let s = m.span.start as usize;
            let e = m.span.end as usize;
            if s < e && e <= body_tokens.len() {
                Some(Span::new(
                    body_tokens[s].span.start,
                    body_tokens[e - 1].span.end,
                ))
            } else {
                None
            }
        })
        .collect();
    for (i, &(pos, spec)) in specs.iter().enumerate() {
        let next_pos = specs.get(i + 1).map(|&(np, _)| np).unwrap_or(tokens.len());
        let next_step_byte = tokens
            .get(next_pos)
            .map(|t| t.span.start)
            .unwrap_or_else(|| {
                body_tokens
                    .last()
                    .map(|t| t.span.end)
                    .unwrap_or(source_text.len())
            });
        let seg_start = if i == 0 { 0 } else { pos };
        let ctrl_end = if specs_len > 1 {
            crate::query::bound_verb_arg_end(tokens, pos, next_pos)
        } else {
            next_pos
        };
        let mut query_end = crate::query::bound_verb_arg_end(tokens, pos, next_pos);
        if matches!(
            spec,
            ClauseActionSpec::SpecialSummon {
                is_extra_summon: true,
                ..
            }
        ) && pos < query_end
        {
            let sub_slice = &tokens[pos..query_end];
            let mat_rel = sub_slice
                .iter()
                .enumerate()
                .position(|(idx, t)| {
                    !t.in_paren
                        && (t.tok == Token::Using
                            || (t.is_word("by")
                                && sub_slice.get(idx + 1).is_some_and(|n| {
                                    n.is_any_word(&[
                                        "banishing",
                                        "shuffling",
                                        "returning",
                                        "sending",
                                        "tributing",
                                        "placing",
                                    ])
                                })))
                })
                .unwrap_or(sub_slice.len());
            query_end = pos + mat_rel;
        }
        let mut step_span = if seg_start < query_end {
            Some(Span::new(
                tokens[seg_start].span.start,
                tokens[query_end - 1].span.end,
            ))
        } else if seg_start < next_pos {
            Some(Span::new(
                tokens[seg_start].span.start,
                tokens[next_pos - 1].span.end,
            ))
        } else {
            None
        };
        if let Some(ref mut sp) = step_span {
            for ex_sp in &except_byte_spans {
                if ex_sp.start >= sp.start && ex_sp.end > sp.end && ex_sp.end <= next_step_byte {
                    sp.end = ex_sp.end;
                }
            }
        }
        let step_subject = if matches!(
            spec,
            ClauseActionSpec::SpecialSummon {
                is_extra_summon: true,
                ..
            }
        ) && query_end < tokens.len()
            && seg_start < query_end
        {
            extract_subject_label(source_text, &tokens[seg_start..query_end])
        } else if specs_len > 1 && seg_start < query_end {
            let step_slice = &tokens[seg_start..query_end];
            let has_own_quote = step_slice.iter().any(|t| {
                t.tok == Token::Quoted
                    && !crate::db::is_negative_or_excluded_card_reference(source_text, t.span)
                    && !crate::db::is_restriction_self_reference(source_text, t.span)
                    && !crate::query::is_span_in_subordinate_adjunct_tokens(step_slice, t.span)
            });
            let has_own_head = step_slice
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)));
            if has_own_quote {
                extract_subject_label(source_text, step_slice)
            } else if has_own_head && pos < query_end {
                extract_subject_label(source_text, &tokens[pos..query_end])
            } else {
                subject.clone()
            }
        } else {
            subject.clone()
        };
        let verb_tokens = if specs_len > 1 && seg_start < ctrl_end {
            &tokens[seg_start..ctrl_end]
        } else if specs_len > 1 && seg_start < next_pos {
            &tokens[seg_start..next_pos]
        } else {
            tokens
        };
        let step_count = match spec {
            ClauseActionSpec::Target => parse_target_count_spec_tokens(&tokens[pos..next_pos]),
            _ => parse_count_spec_tokens_in_range(tokens, pos, next_pos),
        };
        let is_disjunctive = i > 0 && {
            let prev_pos = specs[i - 1].0;
            let preceded_by_by = pos > 0 && tokens[pos - 1].is_word("by");
            !preceded_by_by
                && ((tokens.len() == body_tokens.len()
                    && body_chunk
                        .predicates
                        .iter()
                        .any(|f| f.is_disjunctive && f.verb.span.contains(pos)))
                    || tokens[pos.saturating_sub(4).max(prev_pos)..pos]
                        .iter()
                        .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr))
                    || (prev_pos + 1 < pos
                        && tokens[prev_pos..pos].windows(2).any(|w| {
                            !w[0].in_paren
                                && w[0].tok == Token::Comma
                                && matches!(w[1].tok, Token::Or | Token::AndOr)
                        }))
                    || (tokens[prev_pos..pos]
                        .iter()
                        .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr))
                        && tokens[..pos]
                            .iter()
                            .any(|t| !t.in_paren && t.is_word("either"))))
        };
        let step_pre_chunk = if verb_tokens.len() == body_tokens.len() {
            Some(body_chunk)
        } else {
            None
        };
        let mut st = spec.into_visual_step(
            full_tokens,
            verb_tokens,
            step_pre_chunk,
            timing,
            conjunction,
            step_subject,
            attached_query.clone(),
            step_count,
        );
        if matches!(
            spec,
            ClauseActionSpec::ChangeLevelRankScale { .. }
                | ClauseActionSpec::CopyOrChangeProperty { .. }
        ) && st.summon_mechanic == SummonMechanic::Standard
        {
            st.summon_mechanic = infer_summon_mechanic(full_tokens, full_tokens, true);
        }
        let explicit_verb_source = !infer_source_zones(verb_tokens, &[]).is_empty()
            || (matches!(
                spec,
                ClauseActionSpec::SpecialSummon {
                    is_extra_summon: false,
                    ..
                }
            ) && is_special_summon_equipped_source(step_pre_chunk, verb_tokens, full_tokens));
        if i > 0
            && matches!(
                spec,
                ClauseActionSpec::AddToHand
                    | ClauseActionSpec::AddToExtraDeckFaceUp
                    | ClauseActionSpec::SendToGy
                    | ClauseActionSpec::SpecialSummon { .. }
                    | ClauseActionSpec::SetCard
                    | ClauseActionSpec::PlaceInZone { .. }
                    | ClauseActionSpec::PlaceOnDeck
                    | ClauseActionSpec::Equip
                    | ClauseActionSpec::Banish { .. }
                    | ClauseActionSpec::ShuffleIntoDeck
                    | ClauseActionSpec::ReturnToHand
                    | ClauseActionSpec::Destroy
            )
            && !explicit_verb_source
        {
            if !shared_prefix_zones.is_empty() {
                st.from_zones = shared_prefix_zones.clone();
                if !st.from_controller.is_specified() && shared_prefix_controller.is_specified() {
                    st.from_controller = shared_prefix_controller;
                }
            } else if is_disjunctive {
                let bound_end = crate::query::bound_verb_arg_end(tokens, specs[0].0, pos);
                let mut prior_zones = infer_source_zones(&tokens[..bound_end], &[]);
                if prior_zones.is_empty() && bound_end < pos {
                    prior_zones = infer_source_zones(&tokens[..pos], &[]);
                }
                if !prior_zones.is_empty() {
                    st.from_zones = prior_zones;
                    if !st.from_controller.is_specified() {
                        if let Some(first_st) = out_steps.first() {
                            if first_st.from_controller.is_specified() {
                                st.from_controller = first_st.from_controller;
                            }
                        }
                    }
                }
            }
        }
        let has_disjunctive_sources = specs_len == 1
            && st.from_zones.len() > 1
            && body_tokens
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::Or | Token::AndOr));
        st.is_disjunctive = is_disjunctive || has_disjunctive_sources;
        st.is_subclause_sibling = i > 0;
        had_explicit_source.push(explicit_verb_source);
        out_steps.push(st);
        out_spans.push(step_span);
    }

    if specs_len > 1 {
        for i in 0..(specs_len - 1) {
            if had_explicit_source[i]
                || out_steps[i].targets_self
                || !matches!(
                    specs[i].1,
                    ClauseActionSpec::AddToHand
                        | ClauseActionSpec::AddToExtraDeckFaceUp
                        | ClauseActionSpec::SendToGy
                        | ClauseActionSpec::SpecialSummon {
                            is_extra_summon: false,
                            ..
                        }
                        | ClauseActionSpec::SetCard
                        | ClauseActionSpec::PlaceInZone { .. }
                        | ClauseActionSpec::PlaceOnDeck
                )
            {
                continue;
            }
            let pos_i = specs[i].0;
            let next_i = specs[i + 1].0;
            let seg_i = &tokens[pos_i..next_i.min(tokens.len())];
            let seg_i_has_anaphoric_obj = seg_i
                .iter()
                .skip(1)
                .any(|t| !t.in_paren && t.is_any_word(&["it", "them", "that", "those", "both"]));
            if seg_i_has_anaphoric_obj {
                continue;
            }
            let seg_i_has_head = seg_i
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::HeadCategory(_)));
            for j in (i + 1)..specs_len {
                if !had_explicit_source[j] || out_steps[j].from_zones.is_empty() {
                    continue;
                }
                let pos_j = specs[j].0;
                let end_j = specs.get(j + 1).map(|&(np, _)| np).unwrap_or(tokens.len());
                let seg_j = &tokens[pos_j..end_j.min(tokens.len())];
                let has_comma_detached_from = seg_j.windows(2).any(|w| {
                    !w[0].in_paren
                        && !w[1].in_paren
                        && w[0].tok == Token::Comma
                        && w[1].is_any_word(&["from", "in"])
                });
                let all_disjunctive_between = ((i + 1)..=j).all(|k| out_steps[k].is_disjunctive);
                if has_comma_detached_from || all_disjunctive_between || !seg_i_has_head {
                    out_steps[i].from_zones = out_steps[j].from_zones.clone();
                    if !out_steps[i].from_controller.is_specified()
                        && out_steps[j].from_controller.is_specified()
                    {
                        out_steps[i].from_controller = out_steps[j].from_controller;
                    }
                    break;
                }
            }
        }
    }

    if timing == StepTiming::Resolution && !out_steps.is_empty() {
        if let Some(but_idx) = (0..body_tokens.len()).find(|&idx| {
            if !body_tokens[idx].is_word("but") {
                return false;
            }
            if crate::chunker::is_subordinate_modifier_start(body_tokens, idx) {
                return true;
            }
            body_tokens[idx].in_paren && {
                let pv = ClauseTokenView::from_tokens_with_parens(&body_tokens[idx + 1..]);
                pv.has_any_seq(&[
                    &["when", "it", "leaves", "the", "field"],
                    &["when", "they", "leave", "the", "field"],
                    &["when", "this", "card", "leaves", "the", "field"],
                    &["during", "the", "end", "phase"],
                    &["negate", "its", "effects"],
                    &["negate", "their", "effects"],
                ])
            }
        }) {
            let but_tail = &body_tokens[but_idx + 1..];
            let tail_view = ClauseTokenView::from_tokens_with_parens(but_tail);
            if !tail_view.has_any_word(&["cannot", "can't", "never"]) {
                let primary_item_class = out_steps.first().map(|s| s.item_class);
                if tail_view.has_any_seq(&[
                    &["negate", "its", "effects"],
                    &["negate", "their", "effects"],
                ]) {
                    let mut neg_step = ClauseActionSpec::Negate.into_visual_step(
                        but_tail,
                        but_tail,
                        None,
                        timing,
                        conjunction,
                        subject.clone(),
                        None,
                        CountSpec::Exact(1),
                    );
                    neg_step.is_self_summon_drawback = true;
                    neg_step.is_subclause_sibling = true;
                    out_steps.push(neg_step);
                    out_spans.push(None);
                }
                let tail_spec = if tail_view.has_any_word(&["banish", "banished"]) {
                    Some(ClauseActionSpec::Banish {
                        sub_detail: SubActionDetail::None,
                    })
                } else if tail_view.has_any_word(&["destroy", "destroyed"]) {
                    Some(ClauseActionSpec::Destroy)
                } else if tail_view.has_any_word(&["return", "returned"])
                    && tail_view.has_word("hand")
                {
                    Some(ClauseActionSpec::ReturnToHand)
                } else if tail_view.has_any_word(&["return", "returned", "shuffle", "shuffled"])
                    && tail_view.has_word("deck")
                {
                    Some(ClauseActionSpec::ShuffleIntoDeck)
                } else if tail_view.has_any_word(&["send", "sent"])
                    && tail_view.has_any_word(&["gy", "graveyard"])
                {
                    Some(ClauseActionSpec::SendToGy)
                } else {
                    None
                };
                if let Some(spec) = tail_spec {
                    let mut cleanup_step = spec.into_visual_step(
                        but_tail,
                        but_tail,
                        None,
                        timing,
                        conjunction,
                        subject,
                        None,
                        CountSpec::Exact(1),
                    );
                    if let Some(ic) = primary_item_class {
                        if ic != AffectedItemClass::Unspecified {
                            cleanup_step.item_class = ic;
                        }
                    }
                    cleanup_step.from_zones = vec![DuelZone::Field];
                    cleanup_step.is_self_summon_drawback = true;
                    cleanup_step.is_subclause_sibling = true;
                    out_steps.push(cleanup_step);
                    out_spans.push(None);
                }
            }
        }
    }

    (out_steps, out_spans)
}

fn is_valid_card_count_at(tokens: &[SpannedToken<'_>], num_idx: usize) -> bool {
    let Some(tok) = tokens.get(num_idx) else {
        return false;
    };
    if tok.in_paren {
        return false;
    }
    if num_idx > 0 {
        let prev = &tokens[num_idx - 1];
        if matches!(prev.tok, Token::LevelRankLinkKw(_) | Token::Plus)
            || prev.is_any_word(&[
                "scale", "scales", "phase", "turn", "turns", "chain", "link", "column", "columns",
                "than", "least", "most", "equals", "equal", "exactly", "is", "are", "was", "were",
                "have", "has", "had", "all", "becomes", "become", "lv", "rk",
            ])
        {
            return false;
        }
        if num_idx >= 2
            && matches!(
                prev.tok,
                Token::Or | Token::And | Token::Comma | Token::Slash
            )
            && matches!(tokens[num_idx - 2].tok, Token::Number(_))
            && !is_valid_card_count_at(tokens, num_idx - 2)
        {
            return false;
        }
        if num_idx >= 3
            && matches!(prev.tok, Token::Or | Token::And)
            && tokens[num_idx - 2].tok == Token::Comma
            && matches!(tokens[num_idx - 3].tok, Token::Number(_))
            && !is_valid_card_count_at(tokens, num_idx - 3)
        {
            return false;
        }
    }
    if let Some(next) = tokens.get(num_idx + 1) {
        if matches!(next.tok, Token::StatKw(_) | Token::CmpOp(_))
            || next.is_any_word(&[
                "lp", "life", "damage", "points", "times", "attacks", "turns", "counter",
                "counters",
            ])
            || tokens
                .get(num_idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["counter", "counters"]))
        {
            return false;
        }
        if next.tok == Token::Or
            && tokens
                .get(num_idx + 2)
                .is_some_and(|n2| n2.is_any_word(&["more", "less", "higher", "lower", "fewer"]))
        {
            return false;
        }
    }
    true
}

fn parse_target_count_spec_tokens(tokens: &[SpannedToken<'_>]) -> CountSpec {
    for idx in 0..tokens.len().saturating_sub(1) {
        if !tokens[idx].in_paren && tokens[idx].tok == Token::UpToKw {
            if let Token::Number(n) = tokens[idx + 1].tok {
                if (1..=255).contains(&n) && is_valid_card_count_at(tokens, idx + 1) {
                    return CountSpec::UpTo(n as u8);
                }
            }
        }
    }
    // Check for `target 1 ... on each player's field / in each GY`
    let has_each_player_multiplier = tokens.windows(2).any(|w| {
        !w[0].in_paren
            && w[0].is_word("each")
            && w[1].is_any_word(&["player's", "gy", "graveyard", "field"])
    });
    // Check for compound targets like `target 1 ... and 1 ...`
    let mut sum_ones = 0u8;
    let mut seen_and = false;
    for idx in 0..tokens.len() {
        if !tokens[idx].in_paren && tokens[idx].tok == Token::And {
            seen_and = true;
        }
        if let Token::Number(n) = tokens[idx].tok {
            if (1..=10).contains(&n) && is_valid_card_count_at(tokens, idx) {
                if n == 1 && has_each_player_multiplier {
                    return CountSpec::Exact(2);
                }
                if n >= 2 {
                    return CountSpec::Exact(n as u8);
                }
                if sum_ones == 0 || seen_and {
                    sum_ones = sum_ones.saturating_add(n as u8);
                    seen_and = false;
                }
            }
        }
    }
    if sum_ones >= 2 {
        return CountSpec::Exact(sum_ones);
    }
    CountSpec::Exact(1)
}

fn parse_count_spec_tokens_in_range(
    tokens: &[SpannedToken<'_>],
    start_idx: usize,
    end_idx: usize,
) -> CountSpec {
    let raw_end = end_idx.min(tokens.len());
    let start = start_idx.min(raw_end);
    // Bound direct-object count scanning before subordinate/comparison boundaries
    let sub_bound = tokens[start..raw_end]
        .iter()
        .enumerate()
        .position(|(rel, t)| {
            !t.in_paren
                && rel > 0
                && (matches!(t.tok, Token::Using)
                    || t.is_any_word(&[
                        "whose", "where", "until", "unless", "so", "equal", "equals", "by",
                    ]))
        })
        .map(|rel| start + rel)
        .unwrap_or(raw_end);
    let end = sub_bound.min(raw_end);
    let slice = &tokens[start..end];

    if (0..slice.len().saturating_sub(1)).any(|idx| {
        matches!(
            slice[idx].tok,
            Token::ActionVerb(
                ActionVerbToken::Destroy
                    | ActionVerbToken::Banish
                    | ActionVerbToken::Send
                    | ActionVerbToken::Return
                    | ActionVerbToken::Shuffle
                    | ActionVerbToken::Tribute
                    | ActionVerbToken::Detach
                    | ActionVerbToken::SpecialSummon
                    | ActionVerbToken::Discard
            )
        ) && slice[idx + 1].tok == Token::AllKw
            && !slice.get(idx + 2).is_some_and(|n| {
                matches!(n.tok, Token::Number(_)) || n.is_any_word(&["excavated", "revealed"])
            })
    }) || (slice
        .get(1)
        .is_some_and(|w1| w1.is_any_word(&["them", "it"]))
        && slice.get(2).is_some_and(|w2| w2.tok == Token::AllKw))
        || (slice.first().is_some_and(|v| {
            v.is_any_word(&["destroyed", "banished", "sent", "returned", "shuffled"])
        }) && tokens[..start]
            .iter()
            .any(|pt| !pt.in_paren && pt.tok == Token::AllKw))
        || (slice
            .windows(2)
            .any(|w| w[0].is_word("as") && w[1].is_word("many"))
            && tokens[start..raw_end]
                .windows(2)
                .any(|w| w[0].is_word("as") && w[1].is_word("possible")))
    {
        return CountSpec::All;
    }

    for (rel_idx, tok) in slice.iter().enumerate() {
        if !tok.in_paren
            && tok.is_word("both")
            && !slice.get(rel_idx + 1).is_some_and(|n| n.is_word("players"))
        {
            return CountSpec::Exact(2);
        }
    }

    for rel_idx in 0..slice.len().saturating_sub(1) {
        let abs_idx = start + rel_idx;
        if !tokens[abs_idx].in_paren && tokens[abs_idx].tok == Token::UpToKw {
            if let Token::Number(n) = tokens[abs_idx + 1].tok {
                if (1..=255).contains(&n) && is_valid_card_count_at(tokens, abs_idx + 1) {
                    return CountSpec::UpTo(n as u8);
                }
            }
        }
    }

    if slice
        .first()
        .is_some_and(|v| v.is_any_word(&["tribute", "tributes", "tributing"]))
    {
        let mut sum_ones = 0u8;
        let mut seen_and = false;
        let mut seen_or = false;
        for rel_idx in 0..slice.len() {
            let abs_idx = start + rel_idx;
            let tok = &tokens[abs_idx];
            if !tok.in_paren && tok.tok == Token::And {
                seen_and = true;
            } else if !tok.in_paren && tok.tok == Token::Or {
                seen_or = true;
            }
            if let Token::Number(1) = tok.tok {
                if is_valid_card_count_at(tokens, abs_idx)
                    && !seen_or
                    && (sum_ones == 0 || seen_and)
                {
                    sum_ones = sum_ones.saturating_add(1);
                    seen_and = false;
                }
            }
        }
        if sum_ones >= 2 {
            return CountSpec::Exact(sum_ones);
        }
    }

    for rel_idx in 0..slice.len() {
        let abs_idx = start + rel_idx;
        if let Token::Number(n) = tokens[abs_idx].tok {
            if (1..=10).contains(&n) && is_valid_card_count_at(tokens, abs_idx) {
                if abs_idx > start
                    && tokens[abs_idx - 1].is_word("plus")
                    && tokens[start..abs_idx]
                        .windows(2)
                        .any(|w| w[0].is_word("this") && w[1].is_word("card"))
                {
                    return CountSpec::Exact((n as u8).saturating_add(1));
                }
                return CountSpec::Exact(n as u8);
            }
        }
    }

    if tokens[start..raw_end].iter().enumerate().any(|(r, t)| {
        let a = start + r;
        !t.in_paren
            && ((t.tok == Token::UpToKw
                && tokens.get(a + 1).is_some_and(|n1| {
                    (n1.is_word("that") && tokens.get(a + 2).is_some_and(|n2| n2.is_word("many")))
                        || (n1.is_word("the")
                            && tokens.get(a + 2).is_some_and(|n2| n2.is_word("number")))
                }))
                || (t.is_word("same")
                    && tokens.get(a + 1).is_some_and(|n1| n1.is_word("number"))
                    && tokens.get(a + 2).is_some_and(|n2| n2.is_word("of"))
                    && tokens.get(a + 3).is_some_and(|n3| n3.is_word("cards"))))
    }) {
        return CountSpec::Variable;
    }

    CountSpec::Exact(1)
}

#[inline]
pub(crate) fn infer_source_zones(
    tokens: &[SpannedToken<'_>],
    default_zones: &[DuelZone],
) -> Vec<DuelZone> {
    let chunk = crate::chunker::chunk_sub_clause(tokens);
    chunk.infer_source_zones(tokens, default_zones)
}

fn extract_subject_label(clause_text: &str, tokens: &[SpannedToken<'_>]) -> String {
    let has_deck_or_ed_token = tokens.iter().any(|t| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::Zone(DuelZone::Deck | DuelZone::Hand | DuelZone::ExtraDeck)
            )
    });
    if let Some(quoted_tok) = tokens.iter().find(|t| {
        t.tok == Token::Quoted
            && !crate::db::is_negative_or_excluded_card_reference(clause_text, t.span)
            && !crate::db::is_restriction_self_reference(clause_text, t.span)
            && !crate::query::is_span_in_subordinate_adjunct_tokens(tokens, t.span)
            && !(has_deck_or_ed_token
                && crate::query::is_requirement_span_bound_to_non_deck_or_adjunct_tokens(
                    tokens, t.span,
                ))
    }) {
        return quoted_tok.slice.to_string();
    }
    let clause_slice = match (tokens.first(), tokens.last()) {
        (Some(first), Some(last)) if last.span.end <= clause_text.len() => {
            &clause_text[first.span.start..last.span.end]
        }
        _ => clause_text,
    };
    clause_slice.trim().trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_card_text;
    use crate::types::{Block, CardType};

    #[test]
    fn test_quaking_mirror_force_preserves_opponent_control_and_suppresses_bogus_self_flip() {
        let text = "When an opponent's monster declares an attack: Change all your opponent's Attack Position monsters to face-down Defense Position. Monsters changed to face-down Defense Position by this effect cannot change their battle positions.";
        let doc = compile_card_text(text, Some(CardType::TRAP), None);
        let steps = doc.all_visual_steps();

        let res_steps: Vec<&VisualStep> = steps
            .iter()
            .copied()
            .filter(|s| s.timing == StepTiming::Resolution)
            .collect();
        assert_eq!(
            res_steps.len(),
            1,
            "Quaking Mirror Force should produce exactly 1 active resolution step, got: {res_steps:?}"
        );

        let step1 = res_steps[0];
        assert_eq!(step1.action, ActionKind::ChangePosition);
        assert_eq!(step1.sub_detail, SubActionDetail::FlipFaceDown);
        assert_eq!(step1.from_zones, vec![DuelZone::MonsterZone]);
        assert_eq!(step1.from_controller, TargetController::OpponentControl);
        assert_eq!(step1.affected_controller, TargetController::OpponentControl);

        assert!(
            steps.iter().all(|s| {
                s.from_controller != TargetController::SelfControl
                    && s.affected_controller != TargetController::SelfControl
            }),
            "No step on Quaking Mirror Force should target SelfControl: {steps:?}"
        );

        let Block::NumberedEffect { sentences, .. } = &doc.monster_blocks[0] else {
            panic!("Expected NumberedEffect block");
        };
        assert_eq!(sentences.len(), 2);
        let sent2_sub = &sentences[1].resolution.sub_clauses[0];
        assert_eq!(sent2_sub.polarity, ClausePolarity::Prohibition);
        assert!(sent2_sub.is_floodgate);
        assert!(sent2_sub.visual_steps.is_empty());
        assert_eq!(
            sent2_sub.location_semantics.explicit_from_controller,
            TargetController::OpponentControl
        );
    }

    #[test]
    fn test_cross_sentence_by_this_effect_inherits_opponent_controller() {
        let text = "When an opponent's monster declares an attack: Change all your opponent's Attack Position monsters to Defense Position. Monsters changed to Defense Position by this effect are destroyed during the End Phase.";
        let doc = compile_card_text(text, Some(CardType::TRAP), None);
        let res_steps: Vec<&VisualStep> = doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.timing == StepTiming::Resolution)
            .collect();
        assert_eq!(res_steps.len(), 2);
        assert_eq!(
            res_steps[0].from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(res_steps[1].move_reason, Some(MoveReason::Destroy));
        assert_eq!(
            res_steps[1].from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            res_steps[1].affected_controller,
            TargetController::OpponentControl
        );
    }

    #[test]
    fn test_snake_eye_place_in_zone_and_triple_tactics_thrust_source_zones() {
        // Sinful Spoils of Subversion - Snake-Eye (#24081957):
        // Step 2 (PlaceInZone) must inherit [DuelZone::Field] from Target 1 face-up monster on the field,
        // never retaining the 3-zone default fallback [Hand, Deck, GY].
        let snake_eye = compile_card_text(
            "Target 1 face-up monster on the field; place it face-up in its owner's Spell & Trap Zone as a Continuous Spell. You can only activate 1 \"Sinful Spoils of Subversion - Snake-Eye\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let se_steps = snake_eye.all_visual_steps();
        assert_eq!(se_steps.len(), 2);
        assert_eq!(se_steps[0].from_zones, vec![DuelZone::Field]);
        assert_eq!(se_steps[1].from_zones, vec![DuelZone::Field]);
        assert_eq!(se_steps[1].to_zone, Some(DuelZone::SpellTrapZone));

        // Triple Tactics Thrust (#35269904):
        // Inline conditional "or if your opponent controls a monster" must not inject DuelZone::Field
        // or DuelZone::MonsterZone into Step 1 (Set) or Step 2 (AddToHand).
        let thrust = compile_card_text(
            "If your opponent has activated a monster effect during this turn: Set 1 Normal Spell/Trap directly from your Deck, except \"Triple Tactics Thrust\", or if your opponent controls a monster, you can add it to your hand instead. That Set card cannot be activated during this turn. You can only activate 1 \"Triple Tactics Thrust\" per turn.",
            Some(CardType::SPELL),
            None,
        );
        let thrust_steps = thrust.all_visual_steps();
        assert_eq!(thrust_steps.len(), 2);
        assert_eq!(thrust_steps[0].from_zones, vec![DuelZone::Deck]);
        assert_eq!(thrust_steps[0].to_zone, Some(DuelZone::SpellTrapZone));
        assert_eq!(thrust_steps[1].from_zones, vec![DuelZone::Deck]);
        assert_eq!(thrust_steps[1].to_zone, Some(DuelZone::Hand));
    }

    #[test]
    fn test_same_card_anaphora_flag_invariants() {
        // 1. Red-Eyes Dark Dragoon (#37818794) Effect ④:
        // Cost Discard (false) -> Negate activation (false) -> Destroy that card (true) -> Self ATK gain (false)
        let dragoon_text = "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.";
        let dragoon_doc = compile_card_text(
            dragoon_text,
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let dragoon_steps = dragoon_doc.all_visual_steps();
        let discard_step = dragoon_steps
            .iter()
            .copied()
            .find(|s| s.timing == StepTiming::Cost && s.move_reason == Some(MoveReason::Discard))
            .expect("Dragoon Effect 4 cost discard step");
        let negate_step = dragoon_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Dragoon Effect 4 negate step");
        let destroy_that_card_step = dragoon_steps
            .iter()
            .copied()
            .rfind(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Dragoon Effect 4 destroy that card step");
        let atk_gain_step = dragoon_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::ChangeStat)
            .expect("Dragoon Effect 4 self ATK gain step");

        assert!(
            !discard_step.is_anaphoric,
            "Cost discard must not be anaphoric"
        );
        assert!(
            !negate_step.is_anaphoric,
            "Negate activation must not be anaphoric"
        );
        assert!(
            destroy_that_card_step.is_anaphoric,
            "'destroy that card' must be marked is_anaphoric == true"
        );
        assert!(
            !atk_gain_step.is_anaphoric,
            "Self ATK gain ('this card gains 1000 ATK') must not be anaphoric"
        );
        assert_eq!(atk_gain_step.from_controller, TargetController::SelfControl);

        // Self stat gain referencing another card's stat ("this card gains ATK equal to its original ATK")
        // must remain non-anaphoric because the stat change applies to this card itself.
        let self_gain_cmp_doc = compile_card_text(
            "Target 1 monster your opponent controls; destroy it, and if you do, this card gains ATK equal to its original ATK.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let self_gain_cmp_steps = self_gain_cmp_doc.all_visual_steps();
        let cmp_destroy = self_gain_cmp_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("destroy it step");
        let cmp_gain = self_gain_cmp_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::ChangeStat)
            .expect("this card gains ATK step");
        assert!(cmp_destroy.is_anaphoric);
        assert!(
            !cmp_gain.is_anaphoric,
            "'this card gains ATK equal to its original ATK' must not be anaphoric"
        );

        // 2. Chained Target -> Negate its effects -> Destroy it
        let chain_doc = compile_card_text(
            "Target 1 face-up monster your opponent controls; negate its effects, and if you do, destroy it.",
            Some(CardType::TRAP),
            None,
        );
        let chain_steps = chain_doc.all_visual_steps();
        assert_eq!(chain_steps.len(), 3);
        assert_eq!(chain_steps[0].action, ActionKind::Target);
        assert!(!chain_steps[0].is_anaphoric);
        assert_eq!(chain_steps[1].action, ActionKind::Negate);
        assert!(
            chain_steps[1].is_anaphoric,
            "'negate its effects' must be anaphoric"
        );
        assert_eq!(chain_steps[2].move_reason, Some(MoveReason::Destroy));
        assert!(
            chain_steps[2].is_anaphoric,
            "'destroy it' must be anaphoric"
        );

        // 3. Chained Negate -> Banish it
        let neg_banish_doc = compile_card_text(
            "When a Spell/Trap Card is activated: Negate the activation, and if you do, banish it.",
            Some(CardType::TRAP),
            None,
        );
        let neg_banish_steps = neg_banish_doc.all_visual_steps();
        assert_eq!(neg_banish_steps.len(), 2);
        assert!(!neg_banish_steps[0].is_anaphoric);
        assert!(neg_banish_steps[1].is_anaphoric);

        // 4. Chained Target -> Destroy that target
        let mst_doc = compile_card_text(
            "Target 1 Spell/Trap on the field; destroy that target.",
            Some(CardType::SPELL),
            None,
        );
        let mst_steps = mst_doc.all_visual_steps();
        assert_eq!(mst_steps.len(), 2);
        assert!(!mst_steps[0].is_anaphoric);
        assert!(mst_steps[1].is_anaphoric);

        // 5. Independent multi-action clauses & player-possessive "their" / "both players" must NOT be anaphoric
        let indep_doc = compile_card_text(
            "Destroy 1 monster your opponent controls, then banish 1 monster your opponent controls.",
            Some(CardType::SPELL),
            None,
        );
        let indep_steps = indep_doc.all_visual_steps();
        assert_eq!(indep_steps.len(), 2);
        assert!(!indep_steps[0].is_anaphoric);
        assert!(!indep_steps[1].is_anaphoric);

        let player_their_doc = compile_card_text(
            "Destroy 1 card your opponent controls, then your opponent sends 1 monster they control to their GY.",
            Some(CardType::SPELL),
            None,
        );
        let player_their_steps = player_their_doc.all_visual_steps();
        assert_eq!(player_their_steps.len(), 2);
        assert!(!player_their_steps[0].is_anaphoric);
        assert!(
            !player_their_steps[1].is_anaphoric,
            "Player-possessive 'their GY' must not be treated as same-card anaphora"
        );

        let both_players_doc = compile_card_text(
            "Destroy 1 card in your hand, then both players discard 1 card.",
            Some(CardType::SPELL),
            None,
        );
        let both_players_steps = both_players_doc.all_visual_steps();
        assert_eq!(both_players_steps.len(), 2);
        assert!(!both_players_steps[0].is_anaphoric);
        assert!(
            !both_players_steps[1].is_anaphoric,
            "'both players' must not be treated as same-card anaphora"
        );

        // 6. Self-disposition ("banish this card") stays targets_self == true, is_anaphoric == false
        let self_disp_doc = compile_card_text(
            "Special Summon this card from your hand, and if you do, banish this card when it leaves the field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        for s in self_disp_doc.all_visual_steps() {
            assert!(
                !s.is_anaphoric,
                "Self-referencing step {s:?} must not be marked is_anaphoric"
            );
        }
    }

    #[test]
    fn test_any_zone_activation_negate_invariants() {
        // 1. Red-Eyes Dark Dragoon (#37818794) Effect ④:
        // Omni-negate sets is_any_zone_activation == true, chained destroy has is_anaphoric + AndIfYouDo,
        // and self ATK gain has targets_self + AndIfYouDo.
        let dragoon_doc = compile_card_text(
            "\"Dark Magician\" + \"Red-Eyes Black Dragon\" or 1 Dragon Effect Monster\nCannot be destroyed by card effects. Neither player can target this card with card effects. During your Main Phase: You can destroy 1 monster your opponent controls, and if you do, inflict damage to your opponent equal to that monster's original ATK. You can use this effect a number of times per turn up to the number of Normal Monsters used as Fusion Material for this card. Once per turn, when a card or effect is activated (Quick Effect): You can discard 1 card; negate the activation, and if you do, destroy that card, and if you do, this card gains 1000 ATK.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let dragoon_steps = dragoon_doc.all_visual_steps();
        let dragoon_neg = dragoon_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Dragoon negate step");
        let dragoon_destroy = dragoon_steps
            .iter()
            .copied()
            .rfind(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Dragoon destroy that card step");
        let dragoon_atk = dragoon_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::ChangeStat)
            .expect("Dragoon ATK gain step");
        assert!(dragoon_neg.is_any_zone_activation);
        assert!(dragoon_destroy.is_anaphoric);
        assert_eq!(
            dragoon_destroy.conjunction,
            Some(ConjunctionKind::AndIfYouDo)
        );
        assert!(dragoon_atk.targets_self);
        assert_eq!(dragoon_atk.conjunction, Some(ConjunctionKind::AndIfYouDo));
        assert_eq!(dragoon_atk.sub_detail, SubActionDetail::StatGain);

        // 2. Baronne de Fleur (#84815190) — self-location precondition "Once while face-up on the field,"
        // must NOT falsely restrict the activated card's zone.
        let baronne_doc = compile_card_text(
            "1 Tuner + 1+ non-Tuner monsters\nOnce per turn: You can target 1 card on the field; destroy it. Once while face-up on the field, when a card or effect is activated (Quick Effect): You can negate the activation, and if you do, destroy that card. You can only use the previous effect of \"Baronne de Fleur\" once per turn.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let baronne_steps = baronne_doc.all_visual_steps();
        let baronne_neg = baronne_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Baronne negate step");
        let baronne_destroy = baronne_steps
            .iter()
            .copied()
            .rfind(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Baronne chained destroy step");
        assert!(
            baronne_neg.is_any_zone_activation,
            "Baronne omni-negate must be is_any_zone_activation == true despite self-location precondition"
        );
        assert!(baronne_destroy.is_anaphoric);
        assert_eq!(
            baronne_destroy.conjunction,
            Some(ConjunctionKind::AndIfYouDo)
        );

        // 3. Other unrestricted activation negates: Borreload Savage, Herald of Ultimateness,
        // Solemn Judgment, Solemn Strike, Apollousa, Ash Blossom, PSY-Framegear Gamma, Stardust Dragon.
        let unrestricted_cases = [
            (
                "Borreload Savage Dragon",
                "When your opponent activates a card or effect (Quick Effect): You can remove 1 Borrel Counter from this card; negate the activation.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Herald of Ultimateness",
                "When your opponent would Special Summon a monster(s), OR activates a Spell/Trap Card, or a monster effect (Quick Effect): You can send 1 Fairy monster from your hand to the GY; negate the Special Summon or activation, and if you do, destroy that card.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            ),
            (
                "Solemn Judgment",
                "When a monster(s) would be Summoned, OR a Spell/Trap Card is activated: Pay half your LP; negate the Summon or activation, and if you do, destroy that card.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Solemn Strike",
                "When a monster(s) would be Special Summoned, OR a monster effect is activated: Pay 1500 LP; negate the Summon or activation, and if you do, destroy that card.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Apollousa",
                "Once per Chain, when your opponent activates a monster effect (Quick Effect): You can make this card lose exactly 800 ATK, and if you do, negate the activation.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
            (
                "Ash Blossom",
                "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card from the Deck to the hand.\n● Special Summon from the Deck.\n● Send a card from the Deck to the GY.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "PSY-Framegear Gamma",
                "When your opponent activates a monster effect while you control no monsters (Quick Effect): You can Special Summon both this card from your hand and 1 \"PSY-Frame Driver\" from your hand, Deck, or GY, and if you do, negate that activation, and if you do, destroy that monster.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Stardust Dragon",
                "When a card or effect is activated that would destroy a card(s) on the field (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Witchcrafter Distortion",
                "When a Spell/Trap Card, or monster effect, is activated and you control a Level 5 or higher \"Witchcrafter\" monster: Negate the activation, and if you do, destroy that card.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Mist Valley Apex Avian",
                "Once per Chain, when a card or effect is activated (Quick Effect): You can target 1 \"Mist Valley\" card you control; return that target to the hand, and if you do, negate the activation, and if you do that, destroy it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Subterror Fiendess",
                "When your opponent activates a card or effect (Quick Effect): You can send this card from your hand or field to the GY, then target 1 \"Subterror\" monster you control; negate the activation, then change the targeted monster to face-down Defense Position.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "White Night Dragon",
                "During either player's turn, when a Spell/Trap Card that targets this card is activated: Negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Arcana Force EX - The Light Ruler",
                "During either player's turn, when a Spell/Trap Card, or monster effect, that targets this card is activated: This card loses exactly 1000 ATK and you negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Retort",
                "When your opponent activates a Spell/Trap Card with the same name as one in your Graveyard: Negate the activation, and if you do, destroy that card. Then you can add 1 card with that name from your Graveyard to your hand.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Magikey Mechmortar - Garesglasser",
                "When your opponent activates an effect of a monster with the same Attribute as a monster in your GY (Quick Effect): You can negate the activation, and if you do, destroy that card.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            ),
            (
                "Mannadium Reframing",
                "When a Spell/Trap Card, or monster effect, is activated while you control a Synchro Monster: Negate the activation, then if you have \"Visas Starfrost\", or a monster with 1500 ATK/2100 DEF, on your field or in your GY, you can destroy that negated card.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Time Thief Retrograde",
                "When a Spell/Trap Card is activated while you control a \"Time Thief\" Xyz Monster: Negate the activation, and if you do, attach that card to a \"Time Thief\" Xyz Monster you control as material.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Riryoku Field",
                "When a Spell Card that targets exactly 1 monster on the field (and no other cards) is activated: Negate the activation, and if you do, destroy it.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Graydle Combat",
                "When a Spell/Trap Card, or monster effect, that targets exactly 1 \"Graydle\" monster you control (and no other cards) is activated: Activate 1 of these effects;\n● The activated effect becomes \"Destroy that monster\".\n● Negate the activation, and if you do, destroy that card.",
                CardType::TRAP | CardType::COUNTER,
            ),
        ];
        for (name, text, card_type) in unrestricted_cases {
            let doc = compile_card_text(text, Some(card_type), None);
            let neg = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} must emit a Negate step"));
            assert!(
                neg.is_any_zone_activation,
                "{name} must be is_any_zone_activation == true (got step: {neg:?})"
            );
        }

        // 4. Zone-restricted, targeted, attack, and self-summon-drawback negates MUST be false.
        let restricted_cases = [
            (
                "Infinite Impermanence",
                "Target 1 face-up monster your opponent controls; negate its effects (until the end of this turn), then, if this card was Set before activation and is on the field at resolution, for the rest of this turn all other Spell/Trap effects in this column are negated.",
                CardType::TRAP,
            ),
            (
                "Effect Veiler",
                "During your opponent's Main Phase (Quick Effect): You can send this card from your hand to the GY, then target 1 Effect Monster your opponent controls; negate the effects of that face-up monster your opponent controls, until the end of this turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Field-Targeted Negate+Destroy",
                "Target 1 face-up monster your opponent controls; negate its effects, and if you do, destroy it.",
                CardType::TRAP,
            ),
            (
                "Clear Wing Synchro Dragon",
                "Once per turn, when another Level 5 or higher monster activates its effect on the field (Quick Effect): You can negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Number 38 Hope Harbinger",
                "Once per turn, when a Spell Card or effect is activated on the field (Quick Effect): You can negate that effect, and if you do, attach that card to this card as material.",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Skull Meister",
                "When a card effect is activated in your opponent's GY (Quick Effect): You can send this card from your hand to the GY; negate that effect.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Debunk",
                "When a monster effect is activated in the hand or GY: Negate the activation, and if you do, banish it.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Attack Negate",
                "When an opponent's monster declares an attack: You can detach 1 material from this card; negate the attack.",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Self Summon Drawback",
                "Target 1 Level 4 or lower monster in your GY; Special Summon it, but negate its effects.",
                CardType::SPELL,
            ),
            (
                "Gouki Heel Ogre",
                "2 \"Gouki\" monsters\nOnce per turn, when a monster this card points to activates its effect (Quick Effect): You can negate the activation, and if you do, destroy it, then, you can Special Summon 1 \"Gouki\" monster from your GY, except \"Gouki Heel Ogre\".",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
            (
                "Broken Line",
                "When a Spell/Trap Card, or monster effect, is activated in this card's column, while this card is Set: Negate the activation, and if you do, destroy that card.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Pre-if Zone-Restricted Activation",
                "Once per turn if a monster effect is activated on the field: Negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "World Legacy - \"World Crown\"",
                "When a monster on the field that was Special Summoned from the Extra Deck activates its effect (Quick Effect): You can Tribute this card; negate the activation, and if you do, destroy it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Ryu-Ge Realm - Dino Domains",
                "Once per turn, when an effect of a monster on the field with less ATK than this card is activated (Quick Effect): You can place 1 \"Ryu-Ge\" Continuous Spell you control on the bottom of the Deck; negate the activation.",
                CardType::SPELL | CardType::CONTINUOUS,
            ),
            (
                "Blackbird Close",
                "When a monster your opponent controls activates its effect: You can send 1 face-up \"Blackwing\" monster you control to the GY; negate the activation, and if you do, destroy it, then, you can Special Summon 1 \"Black-Winged Dragon\" from your Extra Deck.",
                CardType::TRAP | CardType::COUNTER,
            ),
            (
                "Traptrix Trap Hole Nightmare",
                "When a monster that was Special Summoned this turn activates its effect on your opponent's field: Negate that effect, and if you do, destroy that card.",
                CardType::TRAP,
            ),
        ];
        for (name, text, card_type) in restricted_cases {
            let doc = compile_card_text(text, Some(card_type), None);
            for neg in doc
                .all_visual_steps()
                .into_iter()
                .filter(|s| s.action == ActionKind::Negate)
            {
                assert!(
                    !neg.is_any_zone_activation,
                    "{name} must NOT be is_any_zone_activation (got step: {neg:?})"
                );
            }
        }

        // 5. Mist Valley Apex Avian (#29587993) chained `destroy it` after `negate the activation`
        // must destroy the negated card (OpponentControl), NOT the player's returned Mist Valley card.
        let apex_doc = compile_card_text(
            "Once per Chain, when a card or effect is activated (Quick Effect): You can target 1 \"Mist Valley\" card you control; return that target to the hand, and if you do, negate the activation, and if you do that, destroy it.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let apex_steps = apex_doc.all_visual_steps();
        let apex_destroy = apex_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Mist Valley Apex Avian destroy step");
        assert_eq!(
            apex_destroy.from_controller,
            TargetController::OpponentControl,
            "Chained `destroy it` after omni-negate must target OpponentControl, not the returned friendly card"
        );
        assert_eq!(
            apex_destroy.to_controller,
            TargetController::OpponentControl
        );

        // 6. Subterror Fiendess (#74762582) chained `change the targeted monster` explicitly refers
        // to the targeted friendly monster (SelfControl), NOT the negated Chain Link.
        let fiendess_doc = compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): You can send this card from your hand or field to the GY, then target 1 \"Subterror\" monster you control; negate the activation, then change the targeted monster to face-down Defense Position.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let fiendess_steps = fiendess_doc.all_visual_steps();
        let fiendess_flip = fiendess_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::ChangePosition)
            .expect("Subterror Fiendess ChangePosition step");
        assert_eq!(
            fiendess_flip.from_controller,
            TargetController::SelfControl,
            "Explicit `the targeted monster` follow-up must remain SelfControl"
        );

        // 7. Mannadium Reframing (#18158393): multi-comma leading `if ..., or ..., on your field or in your GY,`
        // guard and `"that negated card"` demonstrative must resolve as anaphoric OpponentControl -> OpponentControl.
        let reframing_doc = compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a Synchro Monster: Negate the activation, then if you have \"Visas Starfrost\", or a monster with 1500 ATK/2100 DEF, on your field or in your GY, you can destroy that negated card.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let reframing_steps = reframing_doc.all_visual_steps();
        let reframing_neg = reframing_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Mannadium Reframing negate step");
        let reframing_destroy = reframing_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Mannadium Reframing destroy step");
        assert!(reframing_neg.is_any_zone_activation);
        assert!(
            reframing_destroy.is_anaphoric,
            "Mannadium Reframing `destroy that negated card` must be anaphoric"
        );
        assert_eq!(reframing_destroy.conjunction, Some(ConjunctionKind::Then));
        assert_eq!(
            reframing_destroy.from_controller,
            TargetController::OpponentControl,
            "Mannadium Reframing `destroy that negated card` must resolve from OpponentControl"
        );
        assert_eq!(
            reframing_destroy.to_controller,
            TargetController::OpponentControl,
            "Mannadium Reframing `destroy that negated card` must route to OpponentControl GY"
        );

        // 8. Time Thief Retrograde (#76587747): destination-scoped `"to a 'Time Thief' Xyz Monster you control"`
        // must NOT turn `"attach that card"` into SelfControl source, while preserving SelfControl destination.
        let retrograde_doc = compile_card_text(
            "When a Spell/Trap Card is activated while you control a \"Time Thief\" Xyz Monster: Negate the activation, and if you do, attach that card to a \"Time Thief\" Xyz Monster you control as material.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let retrograde_steps = retrograde_doc.all_visual_steps();
        let retrograde_neg = retrograde_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Time Thief Retrograde negate step");
        let retrograde_attach = retrograde_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Attach))
            .expect("Time Thief Retrograde attach step");
        assert!(retrograde_neg.is_any_zone_activation);
        assert!(retrograde_attach.is_anaphoric);
        assert_eq!(
            retrograde_attach.conjunction,
            Some(ConjunctionKind::AndIfYouDo)
        );
        assert_eq!(
            retrograde_attach.from_controller,
            TargetController::OpponentControl,
            "Time Thief Retrograde `attach that card` must originate from OpponentControl"
        );
        assert_eq!(
            retrograde_attach.to_controller,
            TargetController::SelfControl,
            "Time Thief Retrograde `attach that card to a 'Time Thief' Xyz Monster you control` must attach to SelfControl"
        );

        // 9. Retort (#22747316): name-comparison `"with the same name as one in your Graveyard"` must NOT
        // restrict activation scope; chained destroy targets OpponentControl while Sentence 2 GY add stays SelfControl.
        let retort_doc = compile_card_text(
            "When your opponent activates a Spell/Trap Card with the same name as one in your Graveyard: Negate the activation, and if you do, destroy that card. Then you can add 1 card with that name from your Graveyard to your hand.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let retort_steps = retort_doc.all_visual_steps();
        let retort_neg = retort_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Retort negate step");
        let retort_destroy = retort_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Retort destroy step");
        let retort_add = retort_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::AddToHand))
            .expect("Retort add-to-hand step");
        assert!(retort_neg.is_any_zone_activation);
        assert!(retort_destroy.is_anaphoric);
        assert_eq!(
            retort_destroy.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(retort_add.from_controller, TargetController::SelfControl);

        // 10. Post-move reset: once an anaphoric chained step moves the negated card to a concrete destination
        // (`to_zone.is_some()`), a later unrelated anaphoric clause in the same sentence must NOT inherit
        // `saw_any_zone_activation_negate`.
        let post_move_doc = compile_card_text(
            "When a Spell/Trap Card is activated: Negate the activation, and if you do, destroy that card, then reveal 1 monster in your hand, and if you do, discard it.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let post_move_steps = post_move_doc.all_visual_steps();
        let post_move_discard = post_move_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Discard))
            .expect("Post-move Discard step");
        assert_eq!(
            post_move_discard.from_controller,
            TargetController::SelfControl,
            "Anaphoric Discard of a revealed card from your hand after negated card already moved to GY must stay SelfControl"
        );

        // 11. Unqualified anaphoric `Set that card` follow-ups after an unrestricted activation negate
        // (Red Reboot #23002292, Centaur Mina #33129626) must route to OpponentControl (Opponent's S&T),
        // while explicit steals (`Set it to your field`, e.g., Toadally Awesome #90809975) stay SelfControl.
        let red_reboot_doc = compile_card_text(
            "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card face-down, then they can Set 1 other Trap directly from their Deck. For the rest of this turn after this card resolves, your opponent cannot activate Trap Cards. You can activate this card from your hand by paying half your LP.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let red_reboot_steps = red_reboot_doc.all_visual_steps();
        let red_reboot_neg = red_reboot_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Red Reboot negate step");
        let red_reboot_set = red_reboot_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Set) && s.is_anaphoric)
            .expect("Red Reboot Set that card step");
        assert!(red_reboot_neg.is_any_zone_activation);
        assert_eq!(
            red_reboot_set.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            red_reboot_set.to_controller,
            TargetController::OpponentControl,
            "Red Reboot `Set that card face-down` must route back to Opponent's Spell/Trap Zone"
        );

        let centaur_mina_doc = compile_card_text(
            "1 LIGHT Warrior monster + 1 Beast monster\nOnce per turn, during your turn, when your opponent activates a Trap Card (Quick Effect): You can negate the activation, and if you do, Set that card.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let centaur_mina_steps = centaur_mina_doc.all_visual_steps();
        let centaur_mina_neg = centaur_mina_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Centaur Mina negate step");
        let centaur_mina_set = centaur_mina_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Centaur Mina Set that card step");
        assert!(centaur_mina_neg.is_any_zone_activation);
        assert!(centaur_mina_set.is_anaphoric);
        assert_eq!(
            centaur_mina_set.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            centaur_mina_set.to_controller,
            TargetController::OpponentControl,
            "Centaur Mina `Set that card` must route back to Opponent's Spell/Trap Zone"
        );

        let toad_steal_doc = compile_card_text(
            "Once per turn, when your opponent activates a Spell/Trap Card, or monster effect (Quick Effect): You can send 1 Aqua monster from your hand or face-up field to the GY; negate the activation, and if you do, destroy that card, then you can Set it to your field.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let toad_steal_set = toad_steal_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Toadally Awesome Set it to your field step");
        assert_eq!(
            toad_steal_set.to_controller,
            TargetController::SelfControl,
            "Explicit `Set it to your field` steal must remain SelfControl"
        );

        let direct_steal_doc = compile_card_text(
            "When your opponent activates a Trap Card: Negate the activation, and if you do, Set that card to your field.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let direct_steal_set = direct_steal_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Set))
            .expect("Direct `Set that card to your field` step");
        assert_eq!(
            direct_steal_set.to_controller,
            TargetController::SelfControl,
            "Explicit `Set that card to your field` chained directly after omni-negate must remain SelfControl"
        );

        // 12. Comparative name-matching modifiers + explicit physical source zones after unrestricted
        // activation negates must NOT be flagged as anaphoric references to the negated card:
        // - Emergeroid Call (#70628672): `then send all cards with the same name as that card from the
        //   activating player's Deck and Extra Deck to the GY`
        // - Dark Magic Talisman (#71440209): `and if you do, for the rest of this turn, negate the
        //   activated effects of monsters with that same original name`
        let emergeroid_doc = compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a \"roid\" Fusion Monster: Negate the activation, then send all cards with the same name as that card from the activating player's Deck and Extra Deck to the GY. You can banish this card from the GY, then target 1 \"roid\" monster in your GY; add it to your hand. You can only use this effect of \"Emergeroid Call\" once per turn.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let emergeroid_steps = emergeroid_doc.all_visual_steps();
        let emergeroid_neg = emergeroid_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Emergeroid Call Negate step");
        let emergeroid_send = emergeroid_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Send))
            .expect("Emergeroid Call Send step");
        assert!(
            emergeroid_neg.is_any_zone_activation,
            "Emergeroid Call activation negate must be unrestricted any-zone"
        );
        assert!(
            !emergeroid_send.is_anaphoric,
            "Emergeroid Call comparative `with the same name as that card` Send must NOT be anaphoric"
        );
        assert_eq!(
            emergeroid_send.from_zones,
            vec![DuelZone::Deck, DuelZone::ExtraDeck],
            "Emergeroid Call Send must preserve Deck and ExtraDeck source zones"
        );
        assert_eq!(emergeroid_send.to_zone, Some(DuelZone::GY));
        assert_eq!(
            emergeroid_send.from_controller,
            TargetController::OpponentControl,
            "Emergeroid Call `from the activating player's Deck and Extra Deck` must route from OpponentControl"
        );
        assert_eq!(
            emergeroid_send.to_controller,
            TargetController::OpponentControl,
            "Emergeroid Call Send destination GY must route to OpponentControl"
        );

        let talisman_doc = compile_card_text(
            "You can activate this card the turn it was Set, by revealing 1 Spellcaster monster in your hand. When a monster effect is activated in response to the card or effect activation of a card that mentions \"Dark Magician\": Negate that effect, and if you do, for the rest of this turn, negate the activated effects of monsters with that same original name. If you Special Summon \"Dark Magician\" while this card is in your GY (except during the Damage Step): You can pay 2500 LP; Set this card.",
            Some(CardType::TRAP),
            None,
        );
        let talisman_negates: Vec<&VisualStep> = talisman_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::Negate)
            .collect();
        assert_eq!(
            talisman_negates.len(),
            2,
            "Dark Magic Talisman must emit 2 Negate steps (initial activation negate + lingering name-matched negate)"
        );
        assert!(
            talisman_negates[0].is_any_zone_activation,
            "Dark Magic Talisman initial `Negate that effect` must be unrestricted any-zone"
        );
        assert!(
            !talisman_negates[1].is_any_zone_activation,
            "Dark Magic Talisman lingering `negate the activated effects of monsters with that same original name` must NOT be is_any_zone_activation"
        );
        assert!(
            !talisman_negates[1].is_anaphoric,
            "Dark Magic Talisman `for the rest of this turn ... with that same original name` must NOT be flagged is_anaphoric"
        );

        // 13. Broadened structured activation-negate phrasings (singular `that monster's effect`,
        // `that card's effect`, `that opponent's [activated] effect`, `that activated effect`,
        // `the first/second effect`), including cards whose cost targets an unrelated card
        // (Bystial Dis Pater, Libromancer Intervention, Branded Befallen, Mitsu the Insect Ninja).
        let expanded_unrestricted_cases = [
            (
                "Number 90: Galaxy-Eyes Photon Lord",
                "2 Level 8 monsters\nIf this card has a \"Photon\" card as material, it cannot be destroyed by card effects. You can only use each of the following effects of \"Number 90: Galaxy-Eyes Photon Lord\" once per turn.\n● When an opponent's monster activates its effect (Quick Effect): You can detach 1 material from this card; negate that monster's effect, and if the detached material was a \"Galaxy\" card, destroy that card.\n● During your opponent's turn (Quick Effect): You can take 1 \"Photon\" or \"Galaxy\" card from your Deck, and either add it to your hand or attach it to this card as material.",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Illusion of Chaos",
                "You can Ritual Summon this card with \"Chaos Form\". You can reveal this card in your hand; add 1 \"Dark Magician\", or 1 non-Ritual Monster that mentions it, from your Deck to your hand, then place 1 card from your hand on top of the Deck. When your opponent activates a monster effect (Quick Effect): You can return this card to the hand, and if you do, Special Summon 1 \"Dark Magician\" from your GY, and if you do that, negate that activated effect. You can only use each effect of \"Illusion of Chaos\" once per turn.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            ),
            (
                "Linguriboh",
                "1 Level 4 or lower Cyberse monster\nWhen your opponent activates a Trap Card (Quick Effect): You can Tribute this card; negate that card's effect, and if you do, banish it. If this card is in your GY (Quick Effect): You can Tribute 1 \"@Ignister\" monster that was Summoned from the Extra Deck; Special Summon this card. You can only use each effect of \"Linguriboh\" once per turn.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
            ),
            (
                "Bystial Dis Pater",
                "1 Tuner + 1+ non-Tuner Dragon monsters\nYou can target 1 banished LIGHT or DARK monster; Special Summon it to your field. When your opponent activates a monster effect (Quick Effect): You can target 1 banished card; shuffle it into the Deck, then if you shuffled it into your Deck, destroy that monster, or if you shuffled it into your opponent's Deck, negate that activated effect. You can only use each effect of \"Bystial Dis Pater\" once per turn.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Libromancer Intervention",
                "When your opponent activates a card or effect: Target 1 \"Libromancer\" Ritual Monster you control; return it to the hand, and if you do, negate that activated effect, then you can Special Summon 1 \"Libromancer\" monster from your hand or GY. You can only activate 1 \"Libromancer Intervention\" per turn.",
                CardType::TRAP,
            ),
            (
                "Magicians' Combination",
                "Once per turn, when a card or effect is activated (except during the Damage Step): You can Tribute 1 \"Dark Magician\" or 1 \"Dark Magician Girl\"; Special Summon 1 \"Dark Magician\" or 1 \"Dark Magician Girl\" from your hand or GY, with a different name from the Tributed monster, and if you do, negate that activated effect. If this face-up card is sent from the Spell & Trap Zone to the GY: You can destroy 1 card on the field.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Chain Hole",
                "When your opponent activates a monster effect in response to a card or effect activation: Negate that opponent's effect, then, your opponent can banish 1 card from their hand or Deck with the same original name as that negated card. If they did not, you can banish 1 random card from their hand.",
                CardType::TRAP,
            ),
            (
                "Springans Interluder",
                "When your opponent activates a card or effect: You can return 1 \"Springans\" Xyz Monster you control to the Extra Deck, then apply 1 of these effects.\n● Negate that activated effect.\n● Special Summon 1 Level 8 monster from your GY.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Branded Befallen",
                "Once per turn, when your opponent activates a card or effect that targets 1 \"Bystial\" monster you control (and no other cards), or when your opponent activates a card or effect in response to the activation of your \"Bystial\" monster effect: You can target 1 LIGHT or DARK monster in either GY; banish it, and if you do, negate that activated effect.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Mitsu the Insect Ninja",
                "If you control a \"Ninja\" card or a face-down Defense Position monster: You can Special Summon this card from your hand. When your opponent activates a monster effect (Quick Effect): You can target 1 face-down Defense Position monster you control; change it to face-up Defense Position, and if you do, change this card to face-down Defense Position, then, if the targeted monster was a \"Ninja\" monster, except \"Mitsu the Insect Ninja\", negate that opponent's activated effect. You can only use each effect of \"Mitsu the Insect Ninja\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Icy Breeze Refrain",
                "Activate 1 of the following effects.\n● Target 1 \"Windwitch\" monster in your GY; Special Summon it in Defense Position.\n● When your opponent activates a card or effect in response to your \"Windwitch\" monster's effect activation: Negate that opponent's effect.\nYou can only activate 1 \"Icy Breeze Refrain\" per turn.",
                CardType::TRAP,
            ),
            (
                "Virakam, the Divine Spirit of Artifice",
                "When your opponent activates a card or effect in response to your Fusion Monster's effect activation (Quick Effect): You can banish this card you control, and if you do, negate that opponent's effect, and if you do that, banish it.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Stardust Dragon - Victim Sanctuary",
                "1 Tuner + 1+ non-Tuner monsters\nWhen your opponent activates a card or effect in response to your card or effect activation (Quick Effect): You can Tribute this card; negate that opponent's effect, and if you do, destroy that card.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
            ),
            (
                "Live☆Twin Lil-la Sweet",
                "When your opponent activates a card or effect in response to your \"Live☆Twin\" card or effect activation (Quick Effect): You can discard this card; negate that opponent's effect.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ];
        for (name, text, card_type) in expanded_unrestricted_cases {
            let doc = compile_card_text(text, Some(card_type), None);
            let neg = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::Negate)
                .unwrap_or_else(|| panic!("{name} must emit a Negate step"));
            assert!(
                neg.is_any_zone_activation,
                "{name} must be is_any_zone_activation == true (got step: {neg:?})"
            );
        }

        // Zalen the Shackled Dragon (#4891376): both `Negate the first effect` and `Negate the second effect`
        let zalen_doc = compile_card_text(
            "1 Tuner + 1+ Synchro Monsters\nIf this card you control would be used as Synchro Material, you can treat it as a non-Tuner. When a card or effect is activated in response to another card or effect activation (Quick Effect): You can activate 1 of these effects;\n● Negate the first effect, and if you do, destroy that card.\n● Negate the second effect, and if you do, destroy that card.\nYou can only use this effect of \"Zalen the Shackled Dragon\" once per turn.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let zalen_negates: Vec<&VisualStep> = zalen_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::Negate)
            .collect();
        assert_eq!(zalen_negates.len(), 2);
        assert!(
            zalen_negates.iter().all(|n| n.is_any_zone_activation),
            "Zalen's `Negate the first/second effect` bullets must both be is_any_zone_activation == true"
        );

        // Sinful Spoils of Betrayal - Silvera (#38511382): Effect 1 targeted `negate its effects`
        // must stay false, while Effect 2 `negate that opponent's effect` must be true.
        let silvera_doc = compile_card_text(
            "Send 1 \"Diabellstar\" monster from your hand or face-up field to the GY, then target 1 face-up card on the field; negate its effects. When your opponent activates a card or effect in response to your \"Diabellstar\" monster effect or your \"Sinful Spoils\" Spell/Trap Card or effect activation: You can banish this card from your GY; negate that opponent's effect. You can only use 1 \"Sinful Spoils of Betrayal - Silvera\" effect per turn, and only once that turn.",
            Some(CardType::TRAP),
            None,
        );
        let silvera_negates: Vec<&VisualStep> = silvera_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::Negate)
            .collect();
        assert_eq!(silvera_negates.len(), 2);
        assert!(
            !silvera_negates[0].is_any_zone_activation,
            "Silvera Effect 1 targeted `negate its effects` must NOT be is_any_zone_activation"
        );
        assert!(
            silvera_negates[1].is_any_zone_activation,
            "Silvera Effect 2 `negate that opponent's effect` must be is_any_zone_activation == true"
        );

        // Number 90 (#8165596) follow-up `destroy that card` and Linguriboh (#24842059) follow-up `banish it`
        let n90_doc = compile_card_text(
            "2 Level 8 monsters\n● When an opponent's monster activates its effect (Quick Effect): You can detach 1 material from this card; negate that monster's effect, and if the detached material was a \"Galaxy\" card, destroy that card.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let n90_destroy = n90_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Number 90 destroy step");
        assert!(n90_destroy.is_anaphoric);
        assert_eq!(
            n90_destroy.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(n90_destroy.to_controller, TargetController::OpponentControl);
        assert_eq!(n90_destroy.to_zone, Some(DuelZone::GY));

        let linguri_doc = compile_card_text(
            "1 Level 4 or lower Cyberse monster\nWhen your opponent activates a Trap Card (Quick Effect): You can Tribute this card; negate that card's effect, and if you do, banish it.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let linguri_banish = linguri_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Linguriboh banish step");
        assert!(linguri_banish.is_anaphoric);
        assert_eq!(
            linguri_banish.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            linguri_banish.to_controller,
            TargetController::OpponentControl
        );
        assert_eq!(linguri_banish.to_zone, Some(DuelZone::Banished));

        // 14. Chef's Special Recipe (#87955518): trailing subordinate `if you control a monster...`
        // guard must NOT leak SelfControl or physical MonsterZone source onto `destroy that card`.
        let recipe_doc = compile_card_text(
            "When a Spell/Trap Card, or monster effect, is activated while you control a \"Nouvelles\" Ritual Monster: Negate the activation, then you can destroy that card if you control a monster that was Special Summoned by the effect of a \"Nouvelles\" monster. If you Special Summon \"Hungry Burger\": You can banish this card from your GY; Tribute as many monsters your opponent controls as possible. You can only use each effect of \"Chef's Special Recipe\" once per turn.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let recipe_steps = recipe_doc.all_visual_steps();
        let recipe_neg = recipe_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Chef's Special Recipe negate step");
        let recipe_destroy = recipe_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Chef's Special Recipe destroy step");
        assert!(
            recipe_neg.is_any_zone_activation,
            "Chef's Special Recipe Negate step must be is_any_zone_activation == true"
        );
        assert!(
            recipe_destroy.is_anaphoric,
            "Chef's Special Recipe `destroy that card if you control...` must remain is_anaphoric == true"
        );
        assert_eq!(recipe_destroy.conjunction, Some(ConjunctionKind::Then));
        assert_eq!(
            recipe_destroy.from_controller,
            TargetController::OpponentControl,
            "Trailing `if you control a monster...` must NOT force SelfControl onto `destroy that card`"
        );
        assert_eq!(
            recipe_destroy.to_controller,
            TargetController::OpponentControl,
            "Chef's Special Recipe `destroy that card` must send to Opponent's GY"
        );
        assert_eq!(recipe_destroy.to_zone, Some(DuelZone::GY));

        // 15. Passive-voice unrestricted activation omni-negate:
        // Ame no Murakumo no Mitsurugi (#19899073): `"your opponent can discard 1 card, or that effect is negated."`
        let murakumo_doc = compile_card_text(
            "You can Ritual Summon this card with \"Mitsurugi Ritual\". If this card is Special Summoned: You can destroy all monsters your opponent controls. When your opponent activates a card or effect (Quick Effect): You can activate this effect; your opponent can discard 1 card, or that effect is negated. If this card is Tributed: You can add 1 \"Mitsurugi\" card from your Deck to your hand, except \"Ame no Murakumo no Mitsurugi\", then you can Special Summon this card. You can only use each effect of \"Ame no Murakumo no Mitsurugi\" once per turn.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let murakumo_neg = murakumo_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Ame no Murakumo no Mitsurugi negate step");
        assert!(
            murakumo_neg.is_any_zone_activation,
            "Ame no Murakumo no Mitsurugi passive `that effect is negated` must set is_any_zone_activation == true"
        );

        // Passive-voice helper classification invariants (explicit, singular, and rejected forms)
        for (clause, expected) in [
            (
                "the activation is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "that activation is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "its activation is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "that activated effect is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "that opponent's activated effect is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "the monster's activated effect is negated.",
                NegateActivationObjectKind::ExplicitActivationOrActivatedEffect,
            ),
            (
                "your opponent can discard 1 card, or that effect is negated.",
                NegateActivationObjectKind::SingularEffect,
            ),
            (
                "the effect is negated.",
                NegateActivationObjectKind::SingularEffect,
            ),
            (
                "its effect is negated.",
                NegateActivationObjectKind::SingularEffect,
            ),
            (
                "that card's effect is negated.",
                NegateActivationObjectKind::SingularEffect,
            ),
            // Must reject plural, `(s)`, self, target, and genitive passive forms
            (
                "their effects are negated.",
                NegateActivationObjectKind::None,
            ),
            (
                "that Effect Monster's effects are negated.",
                NegateActivationObjectKind::None,
            ),
            (
                "its effect(s) is negated.",
                NegateActivationObjectKind::None,
            ),
            ("this effect is negated.", NegateActivationObjectKind::None),
            (
                "that target's effect is negated.",
                NegateActivationObjectKind::None,
            ),
            (
                "the effect of 1 monster is negated.",
                NegateActivationObjectKind::None,
            ),
        ] {
            let toks = crate::lexer::tokenize_psct(clause);
            assert_eq!(
                classify_negate_activation_object(&toks),
                expected,
                "Passive negate classification mismatch for `{clause}`"
            );
        }

        // Passive plural/field negates must remain is_any_zone_activation == false:
        // Number 106: Giant Hand (#63746411) and Vampire Voivode (#4918855) Effect 1
        let giant_hand_doc = compile_card_text(
            "2 Level 4 monsters\nWhen a monster effect is activated on your opponent's field (Quick Effect): You can detach 2 materials from this card, then target 1 Effect Monster your opponent controls; while this monster is face-up on the field, that Effect Monster's effects are negated, also it cannot change its battle position.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let giant_hand_neg = giant_hand_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Number 106: Giant Hand negate step");
        assert!(
            !giant_hand_neg.is_any_zone_activation,
            "Number 106: Giant Hand passive plural field negate must stay is_any_zone_activation == false"
        );

        let voivode_doc = compile_card_text(
            "If this card is Normal Summoned: You can target up to 2 monsters in your opponent's GY; Special Summon those monsters to your field in Defense Position, but their effects are negated. When a monster's effect is activated, while a monster(s) with its same name is in the GY(s) (Quick Effect): You can negate the activation.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let voivode_neg_steps: Vec<_> = voivode_doc
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::Negate)
            .collect();
        assert_eq!(voivode_neg_steps.len(), 2);
        assert!(
            !voivode_neg_steps[0].is_any_zone_activation,
            "Vampire Voivode Effect 1 `but their effects are negated` must stay is_any_zone_activation == false"
        );
        assert!(
            voivode_neg_steps[1].is_any_zone_activation,
            "Vampire Voivode Effect 2 `negate the activation` must be is_any_zone_activation == true"
        );

        // 16. Trailing condition guard stripping must not corrupt leading condition slice calculation:
        // When a self-targeting `PlaceInZone` has no leading condition, mentions a destination zone
        // in its main action (`in your Spell & Trap Zone`), and has a long trailing `if ...` guard,
        // `lead_cond_slice` must stay empty instead of slicing tokens from the main action clause.
        let trailing_self_doc = compile_card_text(
            "During your Main Phase: You can place this card face-up in your Spell & Trap Zone if you control a monster and your opponent controls a monster.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let trailing_self_step = trailing_self_doc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.to_zone == Some(DuelZone::SpellTrapZone))
            .expect("trailing-condition self PlaceInZone step");
        assert!(trailing_self_step.targets_self);
        assert_eq!(
            trailing_self_step.from_zones,
            vec![DuelZone::Field],
            "Main-action destination zone must not leak into lead_cond_slice when a trailing `if` guard is stripped"
        );

        // 17. Authoritative Chain Link follow-up persistence (`is_any_zone_activation_followup`):
        // - True omni-negate follow-ups (`destroy that card` on Dragoon) persist `true`.
        // - Follow-ups referring to an unrelated cost target (`banish that target` / `destroy that target`)
        //   or naming an explicit opponent source zone (`from their GY`) must persist `false`.
        assert!(
            dragoon_destroy.is_any_zone_activation_followup,
            "Dragoon `destroy that card` must persist is_any_zone_activation_followup == true"
        );
        assert!(
            !dragoon_neg.is_any_zone_activation_followup,
            "Dragoon negate step itself must keep is_any_zone_activation_followup == false"
        );
        assert!(
            !dragoon_atk.is_any_zone_activation_followup,
            "Dragoon self ATK gain must keep is_any_zone_activation_followup == false"
        );

        let unrelated_gy_target_doc = compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): Target 1 monster in your opponent's GY; negate the activation, and if you do, banish that target.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let unrelated_gy_steps = unrelated_gy_target_doc.all_visual_steps();
        let unrelated_gy_neg = unrelated_gy_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Unrelated GY target negate step");
        let unrelated_gy_ban = unrelated_gy_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Unrelated GY target banish step");
        assert!(
            unrelated_gy_neg.is_any_zone_activation,
            "Step 2 (`negate the activation`) must be is_any_zone_activation == true"
        );
        assert!(
            !unrelated_gy_ban.is_any_zone_activation_followup,
            "Step 3 (`banish that target`) refers to the cost target in GY and must set is_any_zone_activation_followup == false"
        );
        assert_eq!(unrelated_gy_ban.from_zones, vec![DuelZone::GY]);
        assert_eq!(unrelated_gy_ban.to_zone, Some(DuelZone::Banished));
        assert_eq!(
            unrelated_gy_ban.from_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            unrelated_gy_ban.to_controller,
            TargetController::OpponentControl
        );

        let unrelated_field_target_doc = compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): Target 1 face-up monster your opponent controls; negate the activation, and if you do, destroy that target.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let unrelated_field_steps = unrelated_field_target_doc.all_visual_steps();
        let unrelated_field_neg = unrelated_field_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Unrelated field target negate step");
        let unrelated_field_des = unrelated_field_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Destroy))
            .expect("Unrelated field target destroy step");
        assert!(unrelated_field_neg.is_any_zone_activation);
        assert!(
            !unrelated_field_des.is_any_zone_activation_followup,
            "`destroy that target` must set is_any_zone_activation_followup == false"
        );
        assert_eq!(unrelated_field_des.from_zones, vec![DuelZone::MonsterZone]);
        assert_eq!(unrelated_field_des.to_zone, Some(DuelZone::GY));

        let explicit_gy_followup_doc = compile_card_text(
            "When your opponent activates a card or effect (Quick Effect): Negate the activation, and if you do, banish that card from their GY.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let explicit_gy_steps = explicit_gy_followup_doc.all_visual_steps();
        let explicit_gy_neg = explicit_gy_steps
            .iter()
            .copied()
            .find(|s| s.action == ActionKind::Negate)
            .expect("Explicit GY follow-up negate step");
        let explicit_gy_ban = explicit_gy_steps
            .iter()
            .copied()
            .find(|s| s.move_reason == Some(MoveReason::Banish))
            .expect("Explicit GY follow-up banish step");
        assert!(explicit_gy_neg.is_any_zone_activation);
        assert!(
            !explicit_gy_ban.is_any_zone_activation_followup,
            "Anaphoric follow-up naming explicit opponent GY source must set is_any_zone_activation_followup == false"
        );
        assert_eq!(explicit_gy_ban.from_zones, vec![DuelZone::GY]);
    }

    #[test]
    fn test_player_hud_lp_rng_phase_declare_and_win_invariants() {
        use crate::compile_card_text;
        use crate::types::CardType;

        // 1. Opponent burn: Ceasefire, Trickstar Lycoris, Mound of the Bound Creator, Magic Cylinder
        // Must target OpponentControl and NOT fall back to DuelZone::Field.
        let ceasefire = compile_card_text(
            "If a face-down Defense Position monster or an Effect Monster is on the field: Change all face-down Defense Position monsters on the field to face-up Defense Position (Flip monsters' effects are not activated at this time), also inflict 500 damage to your opponent for each Effect Monster on the field.",
            Some(CardType::TRAP),
            None,
        );
        let cf_burn = ceasefire
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Ceasefire DamageLP step");
        assert_eq!(
            cf_burn.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(cf_burn.from_controller, TargetController::OpponentControl);
        assert!(cf_burn.from_zones.is_empty());
        assert_eq!(cf_burn.lp_amount, LpAmountSpec::PerItem(500));

        let lycoris = compile_card_text(
            "(Quick Effect): You can reveal this card in your hand, then target 1 \"Trickstar\" monster you control, except \"Trickstar Lycoris\"; Special Summon this card, and if you do, return that monster to the hand. Each time a card(s) is added to your opponent's hand, inflict 200 damage to them for each.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let lyc_burn = lycoris
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Trickstar Lycoris DamageLP step");
        assert_eq!(
            lyc_burn.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(lyc_burn.from_controller, TargetController::OpponentControl);
        assert!(lyc_burn.from_zones.is_empty());
        assert_eq!(lyc_burn.lp_amount, LpAmountSpec::PerItem(200));

        let mound = compile_card_text(
            "Level 10 or higher monsters on the field cannot be targeted or destroyed by card effects. If a Level 10 or higher monster destroys a monster by battle and sends it to the GY: The player who controlled the destroyed monster takes 1000 damage.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let mound_burn = mound
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Mound of the Bound Creator DamageLP step");
        assert_eq!(
            mound_burn.affected_controller,
            TargetController::OpponentControl
        );
        assert!(mound_burn.from_zones.is_empty());
        assert_eq!(mound_burn.lp_amount, LpAmountSpec::Exact(1000));

        let cylinder = compile_card_text(
            "When an opponent's monster declares an attack: Target the attacking monster; negate the attack, and if you do, inflict damage to your opponent equal to its ATK.",
            Some(CardType::TRAP),
            None,
        );
        let cyl_burn = cylinder
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Magic Cylinder DamageLP step");
        assert_eq!(
            cyl_burn.affected_controller,
            TargetController::OpponentControl
        );
        assert!(cyl_burn.from_zones.is_empty());
        assert_eq!(cyl_burn.lp_amount, LpAmountSpec::EqualAtk);

        // 2. Self burn vs opponent burn in sequence (Ring of Destruction) & both-players burn
        let ring = compile_card_text(
            "During your opponent's turn: Target 1 face-up monster your opponent controls whose ATK is less than or equal to their LP; destroy that face-up monster, and if you do, take damage equal to its original ATK, then inflict damage to your opponent, equal to the damage you took.",
            Some(CardType::TRAP),
            None,
        );
        let ring_burns: Vec<_> = ring
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::DamageLP)
            .collect();
        assert_eq!(ring_burns.len(), 2);
        assert_eq!(
            ring_burns[0].affected_controller,
            TargetController::SelfControl
        );
        assert_eq!(
            ring_burns[1].affected_controller,
            TargetController::OpponentControl
        );

        let both_burn = compile_card_text(
            "Both players take 1000 damage.",
            Some(CardType::SPELL),
            None,
        );
        let bb_step = both_burn
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Both-players DamageLP step");
        assert_eq!(bb_step.affected_controller, TargetController::AllOnField);
        assert_eq!(bb_step.lp_amount, LpAmountSpec::Exact(1000));

        // 2b. Classic burn spells & dual-player single-clause burn (Sparks, Ookazi, Hinotama,
        // Tremendous Fire, Dark Strike Fighter, Chain Strike, Poison of the Old Man, Wave-Motion Cannon)
        for (card_name, text, card_type, expected_ctrl, expected_amt) in [
            (
                "Sparks",
                "Inflict 200 points of damage to your opponent's Life Points.",
                CardType::SPELL,
                TargetController::OpponentControl,
                LpAmountSpec::Exact(200),
            ),
            (
                "Ookazi",
                "Inflict 800 points of damage to your opponent's Life Points.",
                CardType::SPELL,
                TargetController::OpponentControl,
                LpAmountSpec::Exact(800),
            ),
            (
                "Hinotama",
                "Inflict 500 damage to your opponent.",
                CardType::SPELL,
                TargetController::OpponentControl,
                LpAmountSpec::Exact(500),
            ),
            (
                "Tremendous Fire",
                "Inflict 1000 points of damage to your opponent's Life Points and 500 points of damage to your Life Points.",
                CardType::SPELL,
                TargetController::AllOnField,
                LpAmountSpec::Split {
                    self_lp: 500,
                    opp_lp: 1000,
                },
            ),
            (
                "Dark Strike Fighter",
                "During your Main Phase 1: You can Tribute 1 monster; inflict damage to your opponent equal to the Tributed monster's Level on the field x 200.",
                CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT,
                TargetController::OpponentControl,
                LpAmountSpec::PerItem(200),
            ),
            (
                "Chain Strike",
                "Activate only as Chain Link 2 or higher; inflict 400 damage to your opponent times the Chain Link number of this card.",
                CardType::SPELL | CardType::QUICKPLAY,
                TargetController::OpponentControl,
                LpAmountSpec::PerItem(400),
            ),
            (
                "Poison of the Old Man",
                "Activate 1 of these effects;\n● Gain 1200 LP.\n● Inflict 800 damage to your opponent.",
                CardType::SPELL | CardType::QUICKPLAY,
                TargetController::OpponentControl,
                LpAmountSpec::Exact(800),
            ),
            (
                "Wave-Motion Cannon",
                "During your Main Phase: You can send this face-up card to the GY; inflict 1000 damage to your opponent for each of your Standby Phases that have passed since this card was activated.",
                CardType::SPELL | CardType::CONTINUOUS,
                TargetController::OpponentControl,
                LpAmountSpec::PerItem(1000),
            ),
        ] {
            let doc = compile_card_text(text, Some(card_type), None);
            let burn = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::DamageLP)
                .unwrap_or_else(|| panic!("{card_name} must extract ActionKind::DamageLP"));
            assert_eq!(
                burn.affected_controller, expected_ctrl,
                "{card_name} affected_controller mismatch"
            );
            assert!(
                burn.from_zones.is_empty(),
                "{card_name} burn step must not carry bogus board source zones"
            );
            assert_eq!(
                burn.lp_amount, expected_amt,
                "{card_name} lp_amount mismatch"
            );
        }

        // 3. Damage Reflection: Dimension Wall & Ohime the Manifested Mikanko
        let dim_wall = compile_card_text(
            "Activate only when an opponent's monster declares an attack. Instead of you, your opponent takes the Battle Damage you would have taken from this battle.",
            Some(CardType::TRAP),
            None,
        );
        let dw_step = dim_wall
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Dimension Wall DamageLP step");
        assert_eq!(dw_step.sub_detail, SubActionDetail::ReflectDamage);
        assert_eq!(
            dw_step.affected_controller,
            TargetController::OpponentControl
        );
        assert!(dw_step.from_zones.is_empty());

        let ohime = compile_card_text(
            "You can Ritual Summon this card with \"Mikanko Kagura\". Cannot be destroyed by battle, also your opponent takes any battle damage you would have taken from battles involving this card.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let ohime_step = ohime
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Ohime reflect step");
        assert_eq!(ohime_step.sub_detail, SubActionDetail::ReflectDamage);
        assert_eq!(
            ohime_step.affected_controller,
            TargetController::OpponentControl
        );

        for (refl_name, refl_text, refl_ct) in [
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
            let doc = compile_card_text(refl_text, Some(refl_ct), None);
            let step = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::DamageLP)
                .unwrap_or_else(|| panic!("{refl_name} must emit DamageLP ReflectDamage"));
            assert_eq!(
                step.sub_detail,
                SubActionDetail::ReflectDamage,
                "{refl_name} must classify as SubActionDetail::ReflectDamage"
            );
            assert_eq!(
                step.affected_controller,
                TargetController::OpponentControl,
                "{refl_name} must target OpponentControl"
            );
        }

        // 3b. DEF-based burn (Cyber Angel Benten, Barrier Wave, Earthbound Immortal Chacu Challhua)
        for (def_name, def_text, def_ct) in [
            (
                "Cyber Angel Benten",
                "You can Ritual Summon this card with \"Machine Angel Ritual\". If this card destroys a monster by battle and sends it to the GY: Inflict damage to your opponent equal to that monster's original DEF in the GY. If this card is Tributed: You can add 1 LIGHT Fairy monster from your Deck to your hand.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
            ),
            (
                "Barrier Wave",
                "Activate by Tributing 1 Synchro Monster when an opponent's monster declares an attack. Change all Attack Position monsters your opponent controls to Defense Position. Then, inflict damage to your opponent equal to the attacking monster's DEF.",
                CardType::TRAP,
            ),
            (
                "Earthbound Immortal Chacu Challhua",
                "Once per turn: You can inflict damage to your opponent equal to half this card's DEF on the field.",
                CardType::MONSTER | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(def_text, Some(def_ct), None);
            let burn = doc
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::DamageLP)
                .unwrap_or_else(|| panic!("{def_name} must emit DamageLP"));
            assert_eq!(
                burn.lp_amount,
                LpAmountSpec::EqualDef,
                "{def_name} must extract LpAmountSpec::EqualDef"
            );
            assert_eq!(burn.affected_controller, TargetController::OpponentControl);
        }

        // 3c. Damage halving, damage prevention, and ATK-halving during damage calculation must NOT emit bogus DamageLP or HalveBattleDamage
        for (hd_name, hd_text, hd_ct) in [
            (
                "Damage Diet",
                "Halve all damage you take this turn. You can banish this card from your Graveyard; halve all effect damage you take this turn. (You cannot halve the same damage twice with this effect.)",
                CardType::TRAP,
            ),
            (
                "Damage Translation",
                "Halve all effect damage you take this turn. During the End Phase this turn, Special Summon 1 \"Ghost Token\" (Fiend-Type/DARK/Level 1/ATK 0/DEF 0) in Defense Position for each time you took effect damage this turn.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(hd_text, Some(hd_ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().all(|s| s.action != ActionKind::DamageLP),
                "{hd_name} must NOT emit spurious DamageLP, got {:?}",
                steps
            );
            let halve_steps: Vec<_> = steps
                .iter()
                .filter(|s| s.sub_detail == SubActionDetail::HalveBattleDamage)
                .collect();
            assert!(
                !halve_steps.is_empty(),
                "{hd_name} must emit BattleModifier::HalveBattleDamage"
            );
            assert!(halve_steps
                .iter()
                .all(|s| s.affected_controller == TargetController::SelfControl));
        }

        let eco = compile_card_text(
            "When you take damage from an opponent's card effect: You can Special Summon this card from your hand, and if you do, inflict damage to your opponent equal to the damage you took, also both players take no further effect damage this turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let eco_steps = eco.all_visual_steps();
        let eco_burns: Vec<_> = eco_steps
            .iter()
            .filter(|s| s.action == ActionKind::DamageLP)
            .collect();
        assert_eq!(
            eco_burns.len(),
            1,
            "Eco must emit exactly 1 DamageLP (inflict damage to opponent), not a second burn for 'no further effect damage'"
        );
        assert_eq!(
            eco_burns[0].affected_controller,
            TargetController::OpponentControl
        );
        let eco_prevent = eco_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::PreventDamage)
            .expect("Eco must emit BattleModifier::PreventDamage for 'both players take no further effect damage'");
        assert_eq!(
            eco_prevent.affected_controller,
            TargetController::AllOnField
        );

        let one_day = compile_card_text(
            "Each player draws 1 card, and neither player takes damage until the end of the opponent's next turn.",
            Some(CardType::SPELL),
            None,
        );
        let one_day_steps = one_day.all_visual_steps();
        assert!(
            one_day_steps
                .iter()
                .all(|s| s.action != ActionKind::DamageLP),
            "One Day of Peace must NOT emit DamageLP"
        );
        let one_day_prevent = one_day_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::PreventDamage)
            .expect("One Day of Peace must emit BattleModifier::PreventDamage");
        assert_eq!(
            one_day_prevent.affected_controller,
            TargetController::AllOnField
        );

        let halberd = compile_card_text(
            "1 Insect Tuner + 1+ non-Tuner monsters\nOnce per battle, during damage calculation, if this card attacks an opponent's monster with equal or higher ATK (Quick Effect): You can halve the ATK of that opponent's monster, during that damage calculation only. When this card inflicts battle damage to your opponent: You can inflict 200 damage to your opponent for each \"Battlewasp\" monster you control. You can only use this effect of \"Battlewasp - Halberd the Charge\" once per turn.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let halberd_steps = halberd.all_visual_steps();
        assert!(
            halberd_steps
                .iter()
                .all(|s| s.sub_detail != SubActionDetail::HalveBattleDamage),
            "Battlewasp - Halberd the Charge must NOT emit HalveBattleDamage for ATK-halving during damage calculation"
        );
        assert!(
            halberd_steps
                .iter()
                .any(|s| s.action == ActionKind::ChangeStat
                    && s.sub_detail == SubActionDetail::StatHalve),
            "Battlewasp - Halberd the Charge must classify ATK-halving as ChangeStat::StatHalve"
        );

        // 3d. Per-card PayLP multiplier (Chain Energy)
        let chain_energy = compile_card_text(
            "Each player must pay 500 Life Points per card to Normal Summon, Special Summon, Set or activate cards from his/her respective hand.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let ce_pay = chain_energy
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Chain Energy PayLP step");
        assert_eq!(ce_pay.lp_amount, LpAmountSpec::PerItem(500));
        assert_eq!(ce_pay.affected_controller, TargetController::AllOnField);

        // 4. LP Recovery: Self (Dian Keto) vs Opponent + Delayed Standby Phase (Snatch Steal)
        let dian_keto = compile_card_text(
            "Increase your Life Points by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let dk_heal = dian_keto
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Dian Keto RecoverLP step");
        assert_eq!(dk_heal.affected_controller, TargetController::SelfControl);
        assert!(dk_heal.from_zones.is_empty());
        assert_eq!(dk_heal.lp_amount, LpAmountSpec::Exact(1000));

        let snatch = compile_card_text(
            "Equip only to a monster your opponent controls. Take control of the equipped monster. During each of your opponent's Standby Phases: They gain 1000 Life Points.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let snatch_heal = snatch
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Snatch Steal RecoverLP step");
        assert_eq!(
            snatch_heal.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(
            snatch_heal.from_controller,
            TargetController::OpponentControl
        );
        assert!(snatch_heal.from_zones.is_empty());
        assert_eq!(snatch_heal.lp_amount, LpAmountSpec::Exact(1000));
        assert_eq!(
            snatch_heal.phase_timing.delayed_phase,
            Some(DuelPhase::Standby)
        );

        // 5. Pay LP Cost vs Resolution: Solemn Judgment (half LP) & Skill Drain (1000 LP)
        let solemn = compile_card_text(
            "When a monster(s) would be Summoned, OR a Spell/Trap Card is activated: Pay half your LP; negate the Summon or activation, and if you do, destroy that card.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let solemn_pay = solemn
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Solemn Judgment PayLP step");
        assert_eq!(solemn_pay.timing, StepTiming::Cost);
        assert_eq!(
            solemn_pay.affected_controller,
            TargetController::SelfControl
        );
        assert!(solemn_pay.from_zones.is_empty());
        assert_eq!(solemn_pay.lp_amount, LpAmountSpec::HalfLp);

        let skill_drain = compile_card_text(
            "Activate this card by paying 1000 LP. Negate the effects of all face-up monsters while they are face-up on the field.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let sd_pay = skill_drain
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Skill Drain PayLP step");
        assert_eq!(sd_pay.affected_controller, TargetController::SelfControl);
        assert!(sd_pay.from_zones.is_empty());
        assert_eq!(sd_pay.lp_amount, LpAmountSpec::Exact(1000));

        // 6. Combat-to-LP: DirectAttack, PiercingDamage, PreventDamage
        let inaba = compile_card_text(
            "This monster attacks your opponent's Life Points directly.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let direct = inaba
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DirectAttack)
            .expect("Inaba White Rabbit DirectAttack step");
        assert_eq!(
            direct.affected_controller,
            TargetController::OpponentControl
        );

        let fairy_crush = compile_card_text(
            "If the equipped monster attacks a Defense Position monster, inflict piercing battle damage to your opponent.",
            Some(CardType::SPELL | CardType::EQUIP),
            None,
        );
        let pierce = fairy_crush
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::PiercingDamage)
            .expect("Fairy Meteor Crush PiercingDamage step");
        assert_eq!(
            pierce.affected_controller,
            TargetController::OpponentControl
        );

        let waboku = compile_card_text(
            "You take no battle damage this turn. Your monsters cannot be destroyed by battle this turn.",
            Some(CardType::TRAP),
            None,
        );
        let prevent = waboku
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::PreventDamage)
            .expect("Waboku PreventDamage step");
        assert_eq!(prevent.affected_controller, TargetController::SelfControl);
        assert!(prevent.from_zones.is_empty());

        // 7. RNG: CoinToss (Time Wizard) & DiceRoll (Snipe Hunter)
        let time_wizard = compile_card_text(
            "Once per turn: You can toss a coin and call it. If you call it right, destroy all monsters your opponent controls.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let coin = time_wizard
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RollOrCoin)
            .expect("Time Wizard CoinToss step");
        assert_eq!(coin.sub_detail, SubActionDetail::CoinToss);
        assert!(coin.from_zones.is_empty());

        let snipe = compile_card_text(
            "You can discard 1 card, then target 1 card on the field; roll a six-sided die, and destroy that target unless you roll a 1 or 6.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let die = snipe
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RollOrCoin)
            .expect("Snipe Hunter DiceRoll step");
        assert_eq!(die.sub_detail, SubActionDetail::DiceRoll);
        assert!(die.from_zones.is_empty());

        // 8. Declarations: Prohibition & Crossout Designator
        let prohibition = compile_card_text(
            "Activate this card by declaring 1 card name.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let proh_decl = prohibition
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DeclareCardOrType)
            .expect("Prohibition DeclareCardOrType step");
        assert!(proh_decl.from_zones.is_empty());
        assert_eq!(proh_decl.declaration_kind, DeclarationKind::CardName);

        let crossout = compile_card_text(
            "Declare 1 card name; banish 1 of that declared card from your Main Deck, and if you do, negate its effects.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let co_decl = crossout
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DeclareCardOrType)
            .expect("Crossout Designator DeclareCardOrType step");
        assert!(co_decl.from_zones.is_empty());
        assert_eq!(co_decl.declaration_kind, DeclarationKind::CardName);

        // 9. Win Conditions: Exodia, Final Countdown (20 turns), Destiny Board
        let exodia = compile_card_text(
            "If you have \"Right Leg of the Forbidden One\", \"Left Leg of the Forbidden One\", \"Right Arm of the Forbidden One\" and \"Left Arm of the Forbidden One\" in addition to this card in your hand, you win the Duel.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let exodia_win = exodia
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::WinDuel)
            .expect("Exodia WinDuel step");
        assert!(exodia_win.from_zones.is_empty());

        let final_cd = compile_card_text(
            "Pay 2000 Life Points. After 20 turns have passed after you activate this card (counting the turn you activate this card as the 1st turn), you win the Duel.",
            Some(CardType::SPELL),
            None,
        );
        let fc_pay = final_cd
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Final Countdown PayLP step");
        assert_eq!(fc_pay.lp_amount, LpAmountSpec::Exact(2000));
        let fc_win = final_cd
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::WinDuel)
            .expect("Final Countdown WinDuel step");
        assert_eq!(fc_win.phase_timing.turn_countdown, Some(20));

        let destiny_board = compile_card_text(
            "When this card and all 4 \"Spirit Message\" cards with different names are placed on your field, you win the Duel. Once per turn, during your opponent's End Phase: Place 1 \"Spirit Message\" card from your hand or Deck face-up in your Spell & Trap Zone.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        assert!(
            destiny_board
                .all_visual_steps()
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::WinDuel),
            "Destiny Board must emit WinDuel step"
        );
        assert!(
            destiny_board
                .all_visual_steps()
                .iter()
                .any(|s| s.phase_timing.delayed_phase == Some(DuelPhase::End)),
            "Destiny Board End Phase step must carry delayed_phase = Some(End)"
        );

        // 10. Phase/Turn Skips: Amorphactor Pain (Skip MP1) & Battle Fader (End Battle Phase)
        let amorphactor = compile_card_text(
            "If this card is Ritual Summoned, skip the Main Phase 1 of your opponent's next turn.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let am_skip = amorphactor
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .expect("Amorphactor Pain SkipPhaseOrTurn step");
        assert!(am_skip.from_zones.is_empty());
        assert_eq!(
            am_skip.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(am_skip.phase_timing.target_phase, Some(DuelPhase::Main1));

        let battle_fader = compile_card_text(
            "When an opponent's monster declares a direct attack: You can Special Summon this card from your hand, then end the Battle Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let bf_end = battle_fader
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::EndBattlePhase)
            .expect("Battle Fader EndBattlePhase step");
        assert!(bf_end.from_zones.is_empty());
        assert_eq!(bf_end.phase_timing.target_phase, Some(DuelPhase::Battle));

        // 11. DoubleBattleDamage controller routing: Opponent vs Self vs Both/Either
        let odd_eyes = compile_card_text(
            "If this card battles an opponent's monster, any battle damage this card inflicts to your opponent is doubled.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let oe_dbl = odd_eyes
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DoubleBattleDamage)
            .expect("Odd-Eyes DoubleBattleDamage step");
        assert_eq!(
            oe_dbl.affected_controller,
            TargetController::OpponentControl
        );

        let garura = compile_card_text(
            "Any battle damage your opponent takes from battles involving this card is doubled.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let garura_dbl = garura
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DoubleBattleDamage)
            .expect("Garura DoubleBattleDamage step");
        assert_eq!(
            garura_dbl.affected_controller,
            TargetController::OpponentControl
        );

        let smile_action = compile_card_text(
            "You can randomly add 1 of your banished cards to your hand, then you can discard it and negate that attack, but if you do not discard that added card, any battle damage you take this turn is doubled.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let smile_dbl = smile_action
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DoubleBattleDamage)
            .expect("Smile Action DoubleBattleDamage step");
        assert_eq!(smile_dbl.affected_controller, TargetController::SelfControl);

        // 12. SkipPhaseOrTurn: Arcana Force XXI - The World (whole turn, NOT End Phase),
        // Yata-Garasu (anaphoric "their" -> OpponentControl), Terminal World (both players -> AllOnField)
        let the_world = compile_card_text(
            "When this card is Summoned, toss a coin:\n● Heads: During your End Phase, you can send 2 monsters you control to the Graveyard to skip your opponent's next turn.\n● Tails: During your opponent's Draw Phase, add the top card of their Graveyard to their hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let world_skip = the_world
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .expect("Arcana Force XXI - The World SkipPhaseOrTurn step");
        assert_eq!(
            world_skip.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(world_skip.phase_timing.target_phase, None);
        assert!(world_skip.phase_timing.skips_whole_turn);
        assert_eq!(world_skip.phase_timing.delayed_phase, Some(DuelPhase::End));

        let yata = compile_card_text(
            "If this card inflicts battle damage to your opponent: Skip the Draw Phase of their next turn.",
            Some(CardType::MONSTER | CardType::SPIRIT | CardType::EFFECT),
            None,
        );
        let yata_skip = yata
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .expect("Yata-Garasu SkipPhaseOrTurn step");
        assert_eq!(
            yata_skip.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(yata_skip.phase_timing.target_phase, Some(DuelPhase::Draw));
        assert!(!yata_skip.phase_timing.skips_whole_turn);

        let terminal_world = compile_card_text(
            "Activate only during Main Phase 1. While this card is on the field, both players skip their Main Phase 2.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let tw_skip = terminal_world
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .expect("Terminal World SkipPhaseOrTurn step");
        assert_eq!(tw_skip.affected_controller, TargetController::AllOnField);
        assert_eq!(tw_skip.phase_timing.target_phase, Some(DuelPhase::Main2));
        assert!(!tw_skip.phase_timing.skips_whole_turn);

        // 13. LpAmountSpec: Clashing Souls (Exact(500), NOT EqualStat), `x N` multipliers
        // (Dark Strike Fighter, Parallel Teleport, Fairy Wind, Sunvine Healer, Dice Jar),
        // and plural PSCT `"LP are halved"` (Ghost Sister & Spooky Dogwood).
        let clashing = compile_card_text(
            "During damage calculation, if your Attack Position monster battles an opponent's Attack Position monster with higher ATK: The controller of the battling monster with lower ATK can pay 500 LP for that monster to gain 500 ATK during damage calculation only.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let clash_pay = clashing
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Clashing Souls PayLP step");
        assert_eq!(clash_pay.lp_amount, LpAmountSpec::Exact(500));

        let dark_strike = compile_card_text(
            "During your Main Phase 1: You can Tribute 1 monster; inflict damage to your opponent equal to the Tributed monster's Level on the field x 200.",
            Some(CardType::MONSTER | CardType::SYNCHRO | CardType::EFFECT),
            None,
        );
        let dsf_burn = dark_strike
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Dark Strike Fighter DamageLP step");
        assert_eq!(dsf_burn.lp_amount, LpAmountSpec::PerItem(200));

        let parallel_tp = compile_card_text(
            "Tribute 1 Psychic monster with a Level; Special Summon 1 Level 7 or lower Psychic monster from your Deck or Extra Deck, then if the original Level of the Tributed monster is different from that of the Special Summoned monster on the field, you lose LP equal to the difference x 1000.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let ptp_burn = parallel_tp
            .all_visual_steps()
            .into_iter()
            .find(|s| matches!(s.action, ActionKind::PayLP | ActionKind::DamageLP))
            .expect("Parallel Teleport LP-loss step");
        assert_eq!(ptp_burn.lp_amount, LpAmountSpec::PerItem(1000));
        assert_eq!(ptp_burn.affected_controller, TargetController::SelfControl);

        let sunvine = compile_card_text(
            "If this card is Special Summoned: You can target 1 \"Sunavalon\" Link Monster on the field; gain LP equal to its Link Rating x 300.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let sun_heal = sunvine
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Sunvine Healer RecoverLP step");
        assert_eq!(sun_heal.lp_amount, LpAmountSpec::PerItem(300));

        let ghost_sister = compile_card_text(
            "Each time your opponent Special Summons an Effect Monster(s) during the Main Phase or Battle Phase, you gain LP equal to that monster's ATK. If you did not gain LP by this effect, your LP are halved during the End Phase.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let gs_heal = ghost_sister
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Ghost Sister RecoverLP step");
        assert_eq!(gs_heal.lp_amount, LpAmountSpec::EqualAtk);
        let gs_half = ghost_sister
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                matches!(s.action, ActionKind::PayLP | ActionKind::DamageLP)
                    && s.lp_amount == LpAmountSpec::HalfLp
            })
            .expect("Ghost Sister LP-are-halved step must extract HalfLp");
        assert_eq!(gs_half.affected_controller, TargetController::SelfControl);

        // 14. Verb-anchored DamageLP & PayLP controller routing:
        // Self-damage referencing opponent cards stays SelfControl; opponent-pay sub-clause
        // (Number 44: Sky Pegasus) resolves to OpponentControl.
        let self_burn_opp_ref = compile_card_text(
            "Destroy all monsters on the field, and if you do, take 500 damage for each monster your opponent controlled.",
            Some(CardType::TRAP),
            None,
        );
        let sb_step = self_burn_opp_ref
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Self-burn referencing opponent cards DamageLP step");
        assert_eq!(sb_step.affected_controller, TargetController::SelfControl);

        let aiza = compile_card_text(
            "After this card was flipped face-up, while it is in the Monster Zone, each time your opponent adds a card(s) to their hand by their card effect, they take 900 damage for each card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let aiza_burn = aiza
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Enneacraft - Aiza.LEON DamageLP step");
        assert_eq!(
            aiza_burn.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(aiza_burn.lp_amount, LpAmountSpec::PerItem(900));

        let sky_pegasus = compile_card_text(
            "Once per turn: You can detach 1 Xyz Material from this card, then target 1 face-up monster your opponent controls; destroy it, unless your opponent pays 1000 LP to negate this effect.",
            Some(CardType::MONSTER | CardType::XYZ | CardType::EFFECT),
            None,
        );
        let pegasus_pay = sky_pegasus
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Number 44: Sky Pegasus PayLP step");
        assert_eq!(
            pegasus_pay.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(pegasus_pay.lp_amount, LpAmountSpec::Exact(1000));

        // 15. Damage prevention: `make ... <damage> ... 0` & long `reduce <damage> ... to 0`
        // (Cyber Kirin, Ring of Defense, Hero Spirit, Defense Draw, Spirit Force, Bubble Blaster,
        // Odd-Eyes Pendulum Dragon). None of these may emit bogus DamageLP.
        for (prev_name, prev_text, prev_ct) in [
            (
                "Cyber Kirin",
                "You can Tribute this card to make any effect damage you take this turn 0.",
                CardType::MONSTER | CardType::EFFECT,
            ),
            (
                "Ring of Defense",
                "When a Trap effect that inflicts damage is activated: Make that effect damage 0.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
            (
                "Hero Spirit",
                "During the Battle Phase, if an \"Elemental HERO\" monster you controlled was destroyed by battle this turn: Make the Battle Damage from 1 of your opponent's monsters 0.",
                CardType::TRAP,
            ),
            (
                "Defense Draw",
                "During your opponent's turn, at damage calculation: Make the battle damage you take from this battle 0, and if you do, draw 1 card.",
                CardType::TRAP,
            ),
            (
                "Spirit Force",
                "During your opponent's turn, at damage calculation: Make the battle damage you take from this battle 0, then you can add 1 Warrior-Type Tuner monster with 1500 or less DEF from your Graveyard to your hand.",
                CardType::TRAP,
            ),
            (
                "Bubble Blaster",
                "You can only equip this card to \"Elemental HERO Bubbleman\". Increase the ATK of the equipped monster by 800 points. If the equipped monster would be destroyed as a result of battle, destroy this card instead, and make the Battle Damage to the controller of the equipped monster 0.",
                CardType::SPELL | CardType::EQUIP,
            ),
            (
                "Odd-Eyes Pendulum Dragon (Pendulum)",
                "[ Pendulum Effect ]\nYou can reduce the battle damage you take from an attack involving a Pendulum Monster you control to 0. During your End Phase: You can destroy this card, and if you do, add 1 Pendulum Monster with 1500 or less ATK from your Deck to your hand. You can only use each Pendulum Effect of \"Odd-Eyes Pendulum Dragon\" once per turn.\n----------------------------------------\n[ Monster Effect ]\nIf this card battles an opponent's monster, any battle damage this card inflicts to your opponent is doubled.",
                CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT,
            ),
        ] {
            let doc = compile_card_text(prev_text, Some(prev_ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().all(|s| s.action != ActionKind::DamageLP),
                "{prev_name} must NOT emit bogus DamageLP, got {:?}",
                steps
            );
            assert!(
                steps
                    .iter()
                    .any(|s| s.action == ActionKind::BattleModifier
                        && s.sub_detail == SubActionDetail::PreventDamage),
                "{prev_name} must emit BattleModifier::PreventDamage, got {:?}",
                steps
            );
        }

        // 16. HalveBattleDamage opponent-controller routing:
        // Galaxy-Eyes Antimatter Dragon, Arsenal Audit, Majespecter Sonics, Volcanic Emission.
        for (opp_halve_name, opp_halve_text, opp_halve_ct) in [
            (
                "Galaxy-Eyes Antimatter Dragon",
                "2 Level 9 monsters\nOnce per turn, you can also Xyz Summon \"Galaxy-Eyes Antimatter Dragon\" by using an Xyz Monster you control with 3 or more materials (transfer its materials). Any battle damage this card with material inflicts to your opponent is halved. You can detach 1 material from this card; this card gains the ability this turn to make up to 2 attacks on monsters during each Battle Phase, then if the detached material was a monster, you can send 1 monster with its same Type from your Deck to the GY.",
                CardType::MONSTER | CardType::XYZ | CardType::EFFECT,
            ),
            (
                "Arsenal Audit",
                "Send up to 2 Equip Spells with different names from your Deck to the GY. You can banish this card from your GY, then target 1 face-up monster you control; equip it with up to 2 Equip Spells with different names from your hand and/or GY that can equip to it, but any battle damage it inflicts to your opponent is halved while equipped with a card by this effect. You can only use 1 \"Arsenal Audit\" effect per turn, and only once that turn.",
                CardType::TRAP,
            ),
            (
                "Majespecter Sonics",
                "Target 1 \"Majespecter\" monster you control; until the end of this turn, its ATK/DEF become double its current ATK/DEF, and if they do, any battle damage it inflicts to your opponent is halved.",
                CardType::SPELL | CardType::QUICKPLAY,
            ),
        ] {
            let doc = compile_card_text(opp_halve_text, Some(opp_halve_ct), None);
            let steps = doc.all_visual_steps();
            let halve = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::HalveBattleDamage)
                .unwrap_or_else(|| panic!("{opp_halve_name} must emit HalveBattleDamage"));
            assert_eq!(
                halve.affected_controller,
                TargetController::OpponentControl,
                "{opp_halve_name} HalveBattleDamage must target OpponentControl"
            );
            assert!(
                steps.iter().all(|s| s.action != ActionKind::DamageLP),
                "{opp_halve_name} must NOT emit bogus DamageLP"
            );
        }

        let volcanic_emission = compile_card_text(
            "Activate 1 of these effects (but you can only use each effect of \"Volcanic Emission\" once per turn);\n● Take 1 \"Volcanic\" monster from your Deck, and either add it to your hand or Special Summon it, ignoring its Summoning conditions, but return it to the hand during the End Phase.\n● Target 1 Pyro monster on the field; inflict damage to your opponent equal to that monster's original ATK, or if you targeted a monster you control, the damage is halved.",
            Some(CardType::TRAP),
            None,
        );
        let ve_steps = volcanic_emission.all_visual_steps();
        let ve_burn = ve_steps
            .iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Volcanic Emission must preserve main DamageLP burn step");
        assert_eq!(
            ve_burn.affected_controller,
            TargetController::OpponentControl
        );
        let ve_halve = ve_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::HalveBattleDamage)
            .expect("Volcanic Emission must emit HalveBattleDamage for conditional halving tail");
        assert_eq!(
            ve_halve.affected_controller,
            TargetController::OpponentControl,
            "Volcanic Emission HalveBattleDamage must inherit OpponentControl"
        );

        // 17. Damage reflection across `cannot ... and your opponent takes ...` (Mikanko)
        // and `takes that damage instead` (Curse Reflection Doll).
        let hu_li = compile_card_text(
            "If this card is not equipped with an Equip Card, you take no damage from battles involving this card. If this card is equipped with an Equip Card, it cannot be destroyed by battle and your opponent takes any battle damage you would have taken from battles involving this card. While you control an Equip Card, your opponent cannot target \"Mikanko\" cards you control with card effects. If either player equips an Equip Card(s) to this card: You can add 1 \"Mikanko\" Trap from your Deck to your hand. You can only use this effect of \"Hu-Li the Jewel Mikanko\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let hu_li_steps = hu_li.all_visual_steps();
        assert!(
            hu_li_steps
                .iter()
                .any(|s| s.sub_detail == SubActionDetail::PreventDamage
                    && s.affected_controller == TargetController::SelfControl),
            "Hu-Li the Jewel Mikanko must emit SelfControl PreventDamage"
        );
        let hu_li_reflect = hu_li_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ReflectDamage)
            .expect("Hu-Li the Jewel Mikanko must emit ReflectDamage");
        assert_eq!(hu_li_reflect.action, ActionKind::DamageLP);
        assert_eq!(
            hu_li_reflect.affected_controller,
            TargetController::OpponentControl
        );

        let curse_reflection = compile_card_text(
            "When a monster effect is activated that would inflict damage to you: Your opponent takes that damage instead. When you take battle damage, while this card is in your GY: You can Set this card. You can only use this effect of \"Curse Reflection Doll\" once per turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let cr_steps = curse_reflection.all_visual_steps();
        let cr_reflect = cr_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ReflectDamage)
            .expect("Curse Reflection Doll must emit ReflectDamage");
        assert_eq!(cr_reflect.action, ActionKind::DamageLP);
        assert_eq!(
            cr_reflect.affected_controller,
            TargetController::OpponentControl
        );
        assert!(
            cr_steps
                .iter()
                .all(|s| !(s.action == ActionKind::DamageLP
                    && s.sub_detail == SubActionDetail::None)),
            "Curse Reflection Doll must NOT emit plain Burn DamageLP"
        );

        // 18. Plural `Draw Phases` in SkipPhaseOrTurn must NOT emit a duplicate Draw step
        // and must preserve target_phase == Some(DuelPhase::Draw) (Reckless Greed).
        let reckless_greed = compile_card_text(
            "Draw 2 cards and skip your next 2 Draw Phases.",
            Some(CardType::TRAP),
            None,
        );
        let rg_steps = reckless_greed.all_visual_steps();
        assert_eq!(
            rg_steps.len(),
            2,
            "Reckless Greed must emit exactly 2 steps (Draw + SkipPhaseOrTurn), got {:?}",
            rg_steps
        );
        assert_eq!(
            rg_steps[0].action,
            ActionKind::Move,
            "Reckless Greed step 0 must be Move (Draw)"
        );
        assert_eq!(
            rg_steps[0].move_reason,
            Some(MoveReason::Draw),
            "Reckless Greed step 0 move_reason must be Draw"
        );
        assert_eq!(rg_steps[1].action, ActionKind::DeclareOrRule);
        assert_eq!(rg_steps[1].sub_detail, SubActionDetail::SkipPhaseOrTurn);
        assert_eq!(rg_steps[1].phase_timing.target_phase, Some(DuelPhase::Draw));
        assert_eq!(
            rg_steps[1].affected_controller,
            TargetController::SelfControl
        );

        // 19. "declare 1 type of card (Monster, Spell, or Trap)" -> DeclarationKind::CardCategory
        // (Vendread Battlelord #3909436), not MonsterType.
        let vendread_battlelord = compile_card_text(
            "You can Ritual Summon this card with any \"Vendread\" Ritual Spell. You can banish 1 \"Vendread\" card from your GY and declare 1 type of card (Monster, Spell, or Trap); for the rest of this turn, your opponent cannot activate cards or effects of that type. If this Ritual Summoned card is sent to the GY: You can add 1 Ritual Monster from your Deck to your hand, and if you do, send 1 \"Vendread\" monster from your Deck to the GY. You can only use each effect of \"Vendread Battlelord\" once per turn.",
            Some(CardType::MONSTER | CardType::RITUAL | CardType::EFFECT),
            None,
        );
        let vb_decl = vendread_battlelord
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DeclareCardOrType)
            .expect("Vendread Battlelord must emit DeclareCardOrType");
        assert_eq!(
            vb_decl.declaration_kind,
            DeclarationKind::CardCategory,
            "Vendread Battlelord 'declare 1 type of card' must classify as CardCategory"
        );

        // 20. Auxiliary negation "do/does not take [any] [battle|effect] damage"
        // (Clock Tower Prison #75041269, Synchro Barrier #21879581) must emit PreventDamage
        // and must NOT emit bogus DamageLP.
        for (aux_name, aux_text, aux_ct) in [
            (
                "Clock Tower Prison",
                "Once per turn, during your opponent's Standby Phase: Place 1 Clock Counter on this card. While there are 4 or more Clock Counters on this card, you do not take any battle damage. If this card with 4 or more Clock Counters is destroyed and sent to the GY: Special Summon 1 \"Destiny HERO - Dreadmaster\" from your hand or Deck.",
                CardType::SPELL | CardType::FIELD,
            ),
            (
                "Synchro Barrier",
                "Tribute 1 Synchro Monster you control. You do not take any damage until the End Phase of the next turn.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(aux_text, Some(aux_ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().all(|s| s.action != ActionKind::DamageLP),
                "{aux_name} must NOT emit bogus DamageLP, got {:?}",
                steps
            );
            let prev = steps
                .iter()
                .find(|s| {
                    s.action == ActionKind::BattleModifier
                        && s.sub_detail == SubActionDetail::PreventDamage
                })
                .unwrap_or_else(|| {
                    panic!("{aux_name} must emit BattleModifier::PreventDamage, got {:?}", steps)
                });
            assert_eq!(
                prev.affected_controller,
                TargetController::SelfControl,
                "{aux_name} PreventDamage must target SelfControl"
            );
        }
        assert!(is_damage_negated_clause(&crate::lexer::tokenize_psct(
            "You don't take any further effect damage this turn."
        )));
        assert!(is_damage_negated_clause(&crate::lexer::tokenize_psct(
            "Your opponent doesn't take battle damage this turn."
        )));
        assert!(!is_damage_negated_clause(&crate::lexer::tokenize_psct(
            "You do not take control of that monster, and your opponent takes 500 damage."
        )));
        assert!(!is_damage_negated_clause(&crate::lexer::tokenize_psct(
            "You do not take cards from your Deck during damage calculation."
        )));

        // 21. Symmetric / unspecified-player damage-halving and damage-prevention clauses
        // must route to Both Players (TargetController::AllOnField):
        // Garden of Talistones (#10307853), Giant Starfall (#43986064), Cocoon Veil (#56641453).
        for (sym_halve_name, sym_halve_text, sym_halve_ct) in [
            (
                "Garden of Talistones",
                "While you control 5 cards in your Spell & Trap Zone, any battle damage a player takes is halved, also once per turn, you can activate 1 Continuous Trap Card the turn it was Set. During the Standby Phase: You can reveal 5 Continuous Traps from your Deck with different names, your opponent randomly picks 1 for you to Set, and shuffle the rest into the Deck. You can only use this effect of \"Garden of Talistones\" once per turn.",
                CardType::TRAP | CardType::CONTINUOUS,
            ),
            (
                "Giant Starfall",
                "Neither player can activate the effects of monsters without a Level in response to this card's activation. Target 1 face-up monster without a Level on the field; for the rest of this turn, any battle damage from battles involving that target is halved, it cannot activate its effects or be destroyed by battle, also its ATK becomes 0.",
                CardType::TRAP,
            ),
        ] {
            let doc = compile_card_text(sym_halve_text, Some(sym_halve_ct), None);
            let steps = doc.all_visual_steps();
            assert!(
                steps.iter().all(|s| s.action != ActionKind::DamageLP),
                "{sym_halve_name} must NOT emit bogus DamageLP, got {:?}",
                steps
            );
            let halve = steps
                .iter()
                .find(|s| s.sub_detail == SubActionDetail::HalveBattleDamage)
                .unwrap_or_else(|| {
                    panic!(
                        "{sym_halve_name} must emit BattleModifier::HalveBattleDamage, got {:?}",
                        steps
                    )
                });
            assert_eq!(
                halve.affected_controller,
                TargetController::AllOnField,
                "{sym_halve_name} HalveBattleDamage must route to AllOnField (both players)"
            );
        }

        let cocoon_veil = compile_card_text(
            "Activate by Tributing 1 face-up \"Chrysalis\" monster. This turn, any damage to a player caused by an effect becomes 0. Special Summon 1 \"Neo-Spacian\" monster written on the \"Chrysalis\" monster you Tributed from your hand, Deck or from either player's Graveyard.",
            Some(CardType::TRAP),
            None,
        );
        let cv_steps = cocoon_veil.all_visual_steps();
        assert!(
            cv_steps.iter().all(|s| s.action != ActionKind::DamageLP),
            "Cocoon Veil must NOT emit bogus DamageLP, got {:?}",
            cv_steps
        );
        let cv_prev = cv_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::PreventDamage
            })
            .expect("Cocoon Veil must emit BattleModifier::PreventDamage");
        assert_eq!(
            cv_prev.affected_controller,
            TargetController::AllOnField,
            "Cocoon Veil 'damage to a player ... becomes 0' must route to AllOnField (both players)"
        );

        // 22. Symmetric anaphoric 'a player / a player's ... they take/gain' LP clauses
        // must route to Both Players (TargetController::AllOnField):
        // Chain Burst (#48276469), Greed (#89405199), The Paths of Destiny (#50470982),
        // Muscle Medic (#4848423).
        let chain_burst = compile_card_text(
            "Each time a player activates a Trap Card, they take 1000 damage immediately after it resolves.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let cb_burn = chain_burst
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Chain Burst must emit DamageLP");
        assert_eq!(
            cb_burn.affected_controller,
            TargetController::AllOnField,
            "Chain Burst 'a player ... they take 1000 damage' must route to AllOnField"
        );
        assert_eq!(cb_burn.lp_amount, LpAmountSpec::Exact(1000));

        let greed = compile_card_text(
            "Each time a player draws cards because of a card effect, they take 500 damage during the End Phase for each card drawn by the card effect.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let greed_burn = greed
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Greed must emit DamageLP");
        assert_eq!(
            greed_burn.affected_controller,
            TargetController::AllOnField,
            "Greed 'a player ... they take 500 damage' must route to AllOnField"
        );
        assert_eq!(greed_burn.lp_amount, LpAmountSpec::PerItem(500));

        let paths_of_destiny = compile_card_text(
            "Both players toss a coin once. If a player's result is Heads, they gain 2000 Life Points, and if their result is Tails, they take 2000 damage.",
            Some(CardType::TRAP),
            None,
        );
        let pod_steps = paths_of_destiny.all_visual_steps();
        let pod_heal = pod_steps
            .iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("The Paths of Destiny must emit RecoverLP");
        assert_eq!(
            pod_heal.affected_controller,
            TargetController::AllOnField,
            "The Paths of Destiny 'a player's result is Heads, they gain 2000 LP' must route to AllOnField"
        );
        assert_eq!(pod_heal.lp_amount, LpAmountSpec::Exact(2000));
        let pod_burn = pod_steps
            .iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("The Paths of Destiny must emit DamageLP");
        assert_eq!(
            pod_burn.affected_controller,
            TargetController::AllOnField,
            "The Paths of Destiny 'and if their result is Tails, they take 2000 damage' must route to AllOnField"
        );
        assert_eq!(pod_burn.lp_amount, LpAmountSpec::Exact(2000));

        let muscle_medic = compile_card_text(
            "If a player would take damage from a battle involving this card, they gain that much LP, instead.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let mm_steps = muscle_medic.all_visual_steps();
        let mm_heal = mm_steps
            .iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Muscle Medic must emit RecoverLP");
        assert_eq!(
            mm_heal.affected_controller,
            TargetController::AllOnField,
            "Muscle Medic 'If a player would take damage ..., they gain that much LP' must route to AllOnField"
        );

        // Guard: opponent-only anaphora must still route to OpponentControl (never AllOnField).
        let opp_anaphora = compile_card_text(
            "If your opponent activates a Spell Card: They take 500 damage.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let opp_anaphora_burn = opp_anaphora
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Opponent anaphora must emit DamageLP");
        assert_eq!(
            opp_anaphora_burn.affected_controller,
            TargetController::OpponentControl,
            "Opponent-only 'your opponent ... They take 500 damage' must stay OpponentControl"
        );

        // 23. Long passive '<damage> ... is doubled' clause without 14-token truncation
        // (Trickstar Band Sweet Guitar #91272072).
        let sweet_guitar = compile_card_text(
            "1 \"Trickstar\" Link Monster + 1 \"Trickstar\" monster\nEffect damage inflicted to your opponent by your \"Trickstar\" Link Monster linked to this card is doubled. Each time your opponent takes damage by a \"Trickstar\" monster's effect: This card gains ATK equal to the damage they took. Once per turn, during the End Phase, if this card attacked this turn: The ATK gained from this effect returns to 0, then you can add 1 \"Trickstar\" monster from your GY to your hand.",
            Some(CardType::MONSTER | CardType::FUSION | CardType::EFFECT),
            None,
        );
        let sg_double = sweet_guitar
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::DoubleBattleDamage
            })
            .expect("Trickstar Band Sweet Guitar must emit BattleModifier::DoubleBattleDamage");
        assert_eq!(
            sg_double.affected_controller,
            TargetController::OpponentControl,
            "Trickstar Band Sweet Guitar DoubleBattleDamage must target OpponentControl"
        );

        // Parity guard: symmetric 'a player' DoubleBattleDamage routes to AllOnField.
        let sym_double = compile_card_text(
            "Any battle damage a player takes from battles involving this card is doubled.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let sym_double_step = sym_double
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DoubleBattleDamage)
            .expect("Symmetric DoubleBattleDamage clause must emit DoubleBattleDamage");
        assert_eq!(
            sym_double_step.affected_controller,
            TargetController::AllOnField,
            "'Any battle damage a player takes ... is doubled' must route to AllOnField"
        );

        // 24. Self-referential `"this card's controller"` / `"controller of this card"` burn
        // must route to SelfControl (Samsara Lotus #5592689, Storm Caller #15935204), while
        // `"its controller"` on opponent tokens/monsters stays OpponentControl (Ojama Trio,
        // Ghost Mourner & Moonlit Chill), and symmetric role subjects (`"the turn player"`,
        // `"the Summoning player"`) route to AllOnField (Burning Land #24294108,
        // Sargasso the D.D. Battlefield #1127737).
        let samsara_lotus = compile_card_text(
            "During your End Phase, if you control no Spell or Trap Cards, you can Special Summon this card from your Graveyard in face-up Attack Position. This card's controller takes 1000 damage during each of their Standby Phases.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let samsara_burn = samsara_lotus
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Samsara Lotus must emit DamageLP");
        assert_eq!(
            samsara_burn.affected_controller,
            TargetController::SelfControl,
            "Samsara Lotus 'This card's controller takes 1000 damage' must route to SelfControl"
        );
        assert_eq!(samsara_burn.lp_amount, LpAmountSpec::Exact(1000));

        let storm_caller = compile_card_text(
            "You can put your opponent's monsters that are destroyed by battle with other Psychic-Type monsters on top of their owner's Deck instead of sending them to the Graveyard. When this card is destroyed by a card effect, this card's controller takes damage equal to its original ATK.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let storm_burn = storm_caller
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Storm Caller must emit DamageLP");
        assert_eq!(
            storm_burn.affected_controller,
            TargetController::SelfControl,
            "Storm Caller 'this card's controller takes damage equal to its original ATK' must route to SelfControl"
        );
        assert_eq!(storm_burn.lp_amount, LpAmountSpec::EqualAtk);

        let ojama_trio = compile_card_text(
            "Special Summon 3 \"Ojama Tokens\" (Beast/LIGHT/Level 2/ATK 0/DEF 1000) to your opponent's field in Defense Position. They cannot be Tributed for a Tribute Summon, and each time 1 is destroyed, its controller takes 300 damage.",
            Some(CardType::TRAP),
            None,
        );
        let ojama_burn = ojama_trio
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Ojama Trio must emit DamageLP");
        assert_eq!(
            ojama_burn.affected_controller,
            TargetController::OpponentControl,
            "Ojama Trio 'its controller takes 300 damage' must remain OpponentControl"
        );

        let burning_land = compile_card_text(
            "When this card is activated: If there are any Field Spell Cards on the field, destroy them. During each player's Standby Phase: The turn player takes 500 damage.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let bl_burn = burning_land
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Burning Land must emit DamageLP");
        assert_eq!(
            bl_burn.affected_controller,
            TargetController::AllOnField,
            "Burning Land 'The turn player takes 500 damage' must route to AllOnField"
        );
        assert_eq!(bl_burn.lp_amount, LpAmountSpec::Exact(500));

        let sargasso = compile_card_text(
            "Each time a monster is Xyz Summoned: The Summoning player takes 500 damage. During each player's End Phase, the turn player takes 500 damage if they control a face-up Xyz Monster.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let sargasso_burns: Vec<_> = sargasso
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::DamageLP)
            .collect();
        assert_eq!(
            sargasso_burns.len(),
            2,
            "Sargasso the D.D. Battlefield must emit 2 DamageLP steps"
        );
        for (idx, step) in sargasso_burns.iter().enumerate() {
            assert_eq!(
                step.affected_controller,
                TargetController::AllOnField,
                "Sargasso step {idx} must route to AllOnField"
            );
            assert_eq!(step.lp_amount, LpAmountSpec::Exact(500));
        }

        // PayLP parity for `"this card's controller"`, `"the turn player"`, and `"that player"`.
        let ctrl_pay = compile_card_text(
            "Once per turn, during your Standby Phase, the controller of this card must pay 500 LP.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let ctrl_pay_step = ctrl_pay
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Controller-of-this-card PayLP must emit PayLP");
        assert_eq!(
            ctrl_pay_step.affected_controller,
            TargetController::SelfControl
        );

        let sym_pay = compile_card_text(
            "During each player's Standby Phase: That player pays 500 LP.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let sym_pay_step = sym_pay
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Symmetric 'That player pays 500 LP' must emit PayLP");
        assert_eq!(
            sym_pay_step.affected_controller,
            TargetController::AllOnField
        );

        // 25. Symmetric RecoverLP clauses (`"1 player"`, `"the turn player"`, `"that player"`)
        // must route to AllOnField (Cooling Embers #83819309).
        let cooling_embers = compile_card_text(
            "If a player gains LP (except during the Damage Step): You can Special Summon this card from your hand. Once per turn, if a player gains LP while this card is in the Monster Zone (except during the Damage Step): You can make 1 player gain 1000 LP.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ce_heal = cooling_embers
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Cooling Embers must emit RecoverLP");
        assert_eq!(
            ce_heal.affected_controller,
            TargetController::AllOnField,
            "Cooling Embers 'You can make 1 player gain 1000 LP' must route to AllOnField"
        );
        assert_eq!(ce_heal.lp_amount, LpAmountSpec::Exact(1000));

        // 26. Multiplied damage reflection (`"takes twice/double/half the ... damage you would have taken, instead"`)
        // must classify as SubActionDetail::ReflectDamage (Crimson Fire #24566654).
        let crimson_fire = compile_card_text(
            "When your opponent activates a Spell/Trap Card that would inflict damage to you, while you control a \"Red Dragon Archfiend\": Your opponent takes twice the effect damage you would have taken, instead.",
            Some(CardType::TRAP | CardType::COUNTER),
            None,
        );
        let cf_steps = crimson_fire.all_visual_steps();
        let cf_reflect = cf_steps
            .iter()
            .find(|s| s.sub_detail == SubActionDetail::ReflectDamage)
            .expect("Crimson Fire must emit SubActionDetail::ReflectDamage");
        assert_eq!(cf_reflect.action, ActionKind::DamageLP);
        assert_eq!(
            cf_reflect.affected_controller,
            TargetController::OpponentControl
        );
        assert!(
            cf_steps
                .iter()
                .all(|s| !(s.action == ActionKind::DamageLP
                    && s.sub_detail == SubActionDetail::None)),
            "Crimson Fire must NOT emit plain Burn DamageLP"
        );

        // 27. Chicken Game (#67616300): Step 1 `"The player with the lowest LP takes no damage."`
        // must route PreventDamage to AllOnField, Step 2 `"The turn player can pay 1000 LP, ...;"`
        // must route Cost PayLP to AllOnField with Exact(1000), and Bullet 3 `"Your opponent gains
        // 1000 LP."` must still route RecoverLP to OpponentControl.
        let chicken_game = compile_card_text(
            "The player with the lowest LP takes no damage. Once per turn, during the Main Phase: The turn player can pay 1000 LP, then activate 1 of these effects;\n● Draw 1 card.\n● Destroy this card.\n● Your opponent gains 1000 LP.\nNeither player can activate cards or effects in response to this effect's activation.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let cg_steps = chicken_game.all_visual_steps();
        let cg_prevent = cg_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::PreventDamage
            })
            .expect("Chicken Game must emit PreventDamage");
        assert_eq!(
            cg_prevent.affected_controller,
            TargetController::AllOnField,
            "Chicken Game Step 1 'The player with the lowest LP takes no damage' must route to AllOnField"
        );
        let cg_pay = cg_steps
            .iter()
            .find(|s| s.action == ActionKind::PayLP && s.timing == StepTiming::Cost)
            .expect("Chicken Game must emit Cost PayLP");
        assert_eq!(
            cg_pay.affected_controller,
            TargetController::AllOnField,
            "Chicken Game Step 2 'The turn player can pay 1000 LP' must route to AllOnField"
        );
        assert_eq!(cg_pay.lp_amount, LpAmountSpec::Exact(1000));
        let cg_heal = cg_steps
            .iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Chicken Game bullet 3 must emit RecoverLP");
        assert_eq!(
            cg_heal.affected_controller,
            TargetController::OpponentControl,
            "Chicken Game bullet 3 'Your opponent gains 1000 LP' must route to OpponentControl"
        );
        assert_eq!(cg_heal.lp_amount, LpAmountSpec::Exact(1000));

        // 28. Mausoleum of the Emperor (#80921533): symmetric bullet intro `"The turn player can
        // activate these effect(s)."` must propagate to bare Cost PayLP bullets, whereas a
        // symmetric condition alone (`Exchange of the Spirit` #17484499) keeps bare `Pay 1000 LP;`
        // on SelfControl, and an explicit opponent Cost PayLP routes to OpponentControl.
        let mausoleum = compile_card_text(
            "During the Main Phase: The turn player can activate these effect(s).\n● Pay 1000 LP; immediately after this effect resolves, Normal Summon/Set 1 monster from your hand that requires 1 Tribute, without Tributing.\n● Pay 2000 LP; immediately after this effect resolves, Normal Summon/Set 1 monster from your hand that requires 2 Tributes, without Tributing.",
            Some(CardType::SPELL | CardType::FIELD),
            None,
        );
        let maus_pays: Vec<_> = mausoleum
            .all_visual_steps()
            .into_iter()
            .filter(|s| s.action == ActionKind::PayLP && s.timing == StepTiming::Cost)
            .collect();
        assert_eq!(
            maus_pays.len(),
            2,
            "Mausoleum of the Emperor must emit 2 Cost PayLP steps"
        );
        assert_eq!(
            maus_pays[0].affected_controller,
            TargetController::AllOnField
        );
        assert_eq!(maus_pays[0].lp_amount, LpAmountSpec::Exact(1000));
        assert_eq!(
            maus_pays[1].affected_controller,
            TargetController::AllOnField
        );
        assert_eq!(maus_pays[1].lp_amount, LpAmountSpec::Exact(2000));

        let exchange = compile_card_text(
            "If both players have 15 or more cards in their GYs: Pay 1000 LP; each player swaps the cards in their GY with the cards in their Deck, then shuffles their Deck.",
            Some(CardType::TRAP),
            None,
        );
        let ex_pay = exchange
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP && s.timing == StepTiming::Cost)
            .expect("Exchange of the Spirit must emit Cost PayLP");
        assert_eq!(
            ex_pay.affected_controller,
            TargetController::SelfControl,
            "Exchange of the Spirit bare 'Pay 1000 LP;' must stay SelfControl"
        );

        let opp_cost_pay = compile_card_text(
            "Once per turn: Your opponent can pay 1000 LP; draw 1 card.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let opp_pay_step = opp_cost_pay
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP && s.timing == StepTiming::Cost)
            .expect("Opponent-subject Cost PayLP must emit PayLP");
        assert_eq!(
            opp_pay_step.affected_controller,
            TargetController::OpponentControl
        );
        assert_eq!(opp_pay_step.lp_amount, LpAmountSpec::Exact(1000));

        // 29. Transitive `"increase <possessor>'s LP / Life Points"` (Burning Algae #41859700,
        // Prime Material Dragon #12298909, symmetric & self possessors).
        let burning_algae = compile_card_text(
            "When this card is sent to the Graveyard, increase your opponent's Life Points by 1000 points.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ba_heal = burning_algae
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Burning Algae must emit RecoverLP");
        assert_eq!(
            ba_heal.affected_controller,
            TargetController::OpponentControl,
            "Burning Algae 'increase your opponent's Life Points by 1000' must route to OpponentControl"
        );
        assert_eq!(ba_heal.lp_amount, LpAmountSpec::Exact(1000));

        let sym_their_inc = compile_card_text(
            "When a player draws a card: Increase their Life Points by 500 points.",
            Some(CardType::SPELL | CardType::CONTINUOUS),
            None,
        );
        let st_heal = sym_their_inc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Symmetric 'increase their Life Points' must emit RecoverLP");
        assert_eq!(
            st_heal.affected_controller,
            TargetController::AllOnField,
            "'When a player draws a card: Increase their Life Points' must route to AllOnField"
        );
        assert_eq!(st_heal.lp_amount, LpAmountSpec::Exact(500));

        let self_inc = compile_card_text(
            "Increase your Life Points by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let self_inc_step = self_inc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Self 'increase your Life Points' must emit RecoverLP");
        assert_eq!(
            self_inc_step.affected_controller,
            TargetController::SelfControl
        );
        assert_eq!(self_inc_step.lp_amount, LpAmountSpec::Exact(1000));

        let sym_inc = compile_card_text(
            "Increase both players' LP by 1000.",
            Some(CardType::SPELL),
            None,
        );
        let sym_inc_step = sym_inc
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Symmetric increase must emit RecoverLP");
        assert_eq!(
            sym_inc_step.affected_controller,
            TargetController::AllOnField
        );
        assert_eq!(sym_inc_step.lp_amount, LpAmountSpec::Exact(1000));

        // 30. PreventDamage negated-auxiliary, relativized opponent, and symmetric turn-player forms.
        for (label, text, expected_ctrl) in [
            (
                "opponent doesn't take",
                "Your opponent doesn't take any battle damage from this battle.",
                TargetController::OpponentControl,
            ),
            (
                "opponent does not take",
                "Your opponent does not take effect damage for the rest of this turn.",
                TargetController::OpponentControl,
            ),
            (
                "damage your opponent takes becomes 0",
                "Any battle damage your opponent takes from battles involving this card becomes 0.",
                TargetController::OpponentControl,
            ),
            (
                "turn player takes no damage",
                "The turn player takes no battle damage this turn.",
                TargetController::AllOnField,
            ),
        ] {
            let compiled =
                compile_card_text(text, Some(CardType::SPELL | CardType::CONTINUOUS), None);
            let prev = compiled
                .all_visual_steps()
                .into_iter()
                .find(|s| {
                    s.action == ActionKind::BattleModifier
                        && s.sub_detail == SubActionDetail::PreventDamage
                })
                .unwrap_or_else(|| panic!("{label} must emit PreventDamage"));
            assert_eq!(
                prev.affected_controller, expected_ctrl,
                "{label} PreventDamage controller mismatch"
            );
        }

        // 31. Vesper Girsu (#97345699) `"● 0: Your LP becomes halved."` and `"half of their/your
        // opponent's LP"` must extract LpAmountSpec::HalfLp.
        let vesper_girsu = compile_card_text(
            "If your opponent controls 2 or more monsters than you do: They can send any number of monsters they control to the GY, after which you apply the following effect based on the number of monsters your opponent controls.\n● 0: Your LP becomes halved.\n● 1: Your opponent gains 2000 LP.\n● 2: Banish your opponent's hand face-up until the End Phase.\n● 3+: Your opponent cannot activate monster effects this turn.",
            Some(CardType::TRAP),
            None,
        );
        let vg_half = vesper_girsu
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Vesper Girsu bullet 0 must emit PayLP");
        assert_eq!(vg_half.affected_controller, TargetController::SelfControl);
        assert_eq!(
            vg_half.lp_amount,
            LpAmountSpec::HalfLp,
            "Vesper Girsu 'Your LP becomes halved.' must extract LpAmountSpec::HalfLp"
        );

        for (label, text) in [
            ("half of their LP", "Both players pay half of their LP."),
            (
                "half of your opponent's LP",
                "Your opponent pays half of your opponent's LP.",
            ),
        ] {
            let compiled = compile_card_text(text, Some(CardType::SPELL), None);
            let pay = compiled
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::PayLP)
                .unwrap_or_else(|| panic!("{label} must emit PayLP"));
            assert_eq!(
                pay.lp_amount,
                LpAmountSpec::HalfLp,
                "{label} must extract HalfLp"
            );
        }

        // 32. Post-nominal transitive LP recovery (`"increase the Life Points of <possessor>"`):
        // Rain of Mercy (#66719324) and Morale Boost (#93671934) must route to AllOnField,
        // while opponent/self post-nominal possessors route accurately.
        let rain_of_mercy = compile_card_text(
            "Increase the Life Points of both players by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let rom_heal = rain_of_mercy
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Rain of Mercy must emit RecoverLP");
        assert_eq!(
            rom_heal.affected_controller,
            TargetController::AllOnField,
            "Rain of Mercy 'Increase the Life Points of both players by 1000 points.' must route to AllOnField"
        );
        assert_eq!(rom_heal.lp_amount, LpAmountSpec::Exact(1000));

        let morale_boost = compile_card_text(
            "Each time a player equips an Equip Spell Card, increase the Life Points of the controller of that Equip Spell Card by 1000 points. Each time an Equip Spell Card is removed from the field, the controller of that Equip Spell Card takes 1000 points of damage.",
            Some(CardType::SPELL),
            None,
        );
        let mb_heal = morale_boost
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("Morale Boost must emit RecoverLP");
        assert_eq!(
            mb_heal.affected_controller,
            TargetController::AllOnField,
            "Morale Boost 'increase the Life Points of the controller of that Equip Spell Card' under symmetric context must route to AllOnField"
        );
        assert_eq!(mb_heal.lp_amount, LpAmountSpec::Exact(1000));

        let post_nom_opp = compile_card_text(
            "Increase the Life Points of your opponent by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let pno_heal = post_nom_opp
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("post-nominal opponent heal must emit RecoverLP");
        assert_eq!(
            pno_heal.affected_controller,
            TargetController::OpponentControl
        );

        let post_nom_self = compile_card_text(
            "Increase the Life Points of the controller of this card by 1000 points.",
            Some(CardType::SPELL),
            None,
        );
        let pns_heal = post_nom_self
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::RecoverLP)
            .expect("post-nominal self heal must emit RecoverLP");
        assert_eq!(pns_heal.affected_controller, TargetController::SelfControl);

        // 33. Active `"halve <possessor>'s LP"` routing and `LpAmountSpec::HalfLp` extraction:
        // Dirge of the Lost Dragon (#40971261) plus symmetric/opponent/self active halving.
        let dirge_dragon = compile_card_text(
            "Activate this card by declaring 1 card name. Each time the declared card, or its effect, is activated, halve its owner's LP immediately after it resolves. During the End Phase, if this card halved a player's LP this turn, send this card to the GY. While your opponent controls a monster, this card cannot be destroyed by card effects.",
            Some(CardType::TRAP),
            None,
        );
        let dirge_halve = dirge_dragon
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::PayLP)
            .expect("Dirge of the Lost Dragon must emit PayLP for 'halve its owner's LP'");
        assert_eq!(
            dirge_halve.affected_controller,
            TargetController::AllOnField,
            "Dirge of the Lost Dragon 'halve its owner's LP' must route to AllOnField"
        );
        assert_eq!(
            dirge_halve.lp_amount,
            LpAmountSpec::HalfLp,
            "Dirge of the Lost Dragon 'halve its owner's LP' must extract LpAmountSpec::HalfLp"
        );

        for (label, text, expected_ctrl) in [
            (
                "halve both players' LP",
                "Halve both players' LP.",
                TargetController::AllOnField,
            ),
            (
                "halve your opponent's LP",
                "Halve your opponent's LP.",
                TargetController::OpponentControl,
            ),
            (
                "halve your LP",
                "Halve your LP.",
                TargetController::SelfControl,
            ),
            (
                "halve each player's LP",
                "Halve each player's LP.",
                TargetController::AllOnField,
            ),
        ] {
            let compiled = compile_card_text(text, Some(CardType::SPELL), None);
            let step = compiled
                .all_visual_steps()
                .into_iter()
                .find(|s| matches!(s.action, ActionKind::PayLP | ActionKind::DamageLP))
                .unwrap_or_else(|| panic!("{label} must emit PayLP or DamageLP"));
            assert_eq!(
                step.affected_controller, expected_ctrl,
                "{label} controller routing mismatch"
            );
            assert_eq!(
                step.lp_amount,
                LpAmountSpec::HalfLp,
                "{label} must extract HalfLp"
            );
        }

        // 34. Bare `"Main Phase"` skip: Master Peace, the True Dracoverlord (#12800564)
        // must map `"your opponent skips their next Main Phase"` to `Some(DuelPhase::Main1)`.
        let master_peace = compile_card_text(
            "Requires 3 Tributes to Normal Summon (cannot be Normal Set). To Tribute Summon this card face-up, you can Tribute Continuous Spells/Traps you control, as well as monsters. You can only use each of the following effects of \"Master Peace, the True Dracoverlord\" once per turn. When your opponent activates a monster effect in their hand or field and you control this Tribute Summoned card (Quick Effect): You can negate the activation, and if you do, destroy that monster. If this Tribute Summoned card is destroyed by battle, or is destroyed by an opponent's card effect while in its owner's Monster Zone: You can activate this effect; your opponent skips their next Main Phase.",
            Some(CardType::MONSTER),
            None,
        );
        let mp_skip = master_peace
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::SkipPhaseOrTurn)
            .expect("Master Peace, the True Dracoverlord must emit SkipPhaseOrTurn");
        assert_eq!(
            mp_skip.phase_timing.target_phase,
            Some(DuelPhase::Main1),
            "Bare 'Main Phase' skip must resolve to Some(DuelPhase::Main1)"
        );
        assert_eq!(
            mp_skip.affected_controller,
            TargetController::OpponentControl
        );

        // 35. Explicit Spell/Trap and Pendulum Scale declarations + clause-boundary truncation:
        // Chow Len the Prophet (#95905259), The Despair Uranus (#32588805), Pendulum Shift (#69982329).
        let chow_len = compile_card_text(
            "Once per turn: You can declare either Spell or Trap, then target 1 Set card in your opponent's Spell & Trap Zone; look at that target, and if it is the declared card type, that card cannot be activated this turn.",
            Some(CardType::MONSTER),
            None,
        );
        let cl_decl = chow_len
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::DeclareCardOrType
            })
            .expect("Chow Len the Prophet must emit DeclareCardOrType");
        assert_eq!(
            cl_decl.declaration_kind,
            DeclarationKind::CardCategory,
            "Chow Len 'declare either Spell or Trap' must classify as CardCategory"
        );

        let despair_uranus = compile_card_text(
            "When this card is Tribute Summoned while you control no Spells/Traps: You can activate this effect; your opponent declares either Continuous Spell or Continuous Trap, then you Set 1 card of that type directly from your Deck. This card gains 300 ATK for each face-up Spell/Trap you control. Face-up cards in your Spell & Trap Zone cannot be destroyed by card effects.",
            Some(CardType::MONSTER),
            None,
        );
        let du_decl = despair_uranus
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::DeclareCardOrType
            })
            .expect("The Despair Uranus must emit DeclareCardOrType");
        assert_eq!(
            du_decl.declaration_kind,
            DeclarationKind::CardCategory,
            "The Despair Uranus 'declares either Continuous Spell or Continuous Trap' must classify as CardCategory"
        );

        let pendulum_shift = compile_card_text(
            "Target 1 card in either player's Pendulum Zone and declare a Pendulum Scale from 1 to 10; this turn, that card becomes that Pendulum Scale.",
            Some(CardType::SPELL),
            None,
        );
        let ps_decl = pendulum_shift
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::DeclareCardOrType
            })
            .expect("Pendulum Shift must emit DeclareCardOrType");
        assert_eq!(
            ps_decl.declaration_kind,
            DeclarationKind::LevelOrNumber,
            "Pendulum Shift 'declare a Pendulum Scale from 1 to 10' must classify as LevelOrNumber"
        );

        let bounded_type_decl = compile_card_text(
            "Declare 1 Monster Type; destroy all Spell and Trap Cards on the field.",
            Some(CardType::SPELL),
            None,
        );
        let btd_decl = bounded_type_decl
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::DeclareCardOrType
            })
            .expect("Clause-bounded Monster Type declaration must emit DeclareCardOrType");
        assert_eq!(
            btd_decl.declaration_kind,
            DeclarationKind::MonsterType,
            "Clause boundary ';' must prevent subsequent 'Spell and Trap' from overriding MonsterType"
        );

        // 36. Passive Battle Damage halving/doubling with prepositional Life Points recipients:
        // Susa Soldier (#40473581) and Piranha Army (#50823978) must emit BattleModifier
        // (`HalveBattleDamage` / `DoubleBattleDamage`) rather than falling into passive LP halving
        // or DirectAttack.
        let susa_soldier = compile_card_text(
            "This card cannot be Special Summoned. This card returns to the owner's hand during the End Phase of the turn that this card is Normal Summoned or flipped face-up. The Battle Damage this card inflicts to your opponent's Life Points is halved.",
            Some(CardType::MONSTER),
            None,
        );
        let susa_steps = susa_soldier.all_visual_steps();
        let susa_halve = susa_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::HalveBattleDamage
            })
            .expect("Susa Soldier must emit BattleModifier(HalveBattleDamage)");
        assert_eq!(
            susa_halve.affected_controller,
            TargetController::OpponentControl,
            "Susa Soldier 'The Battle Damage this card inflicts to your opponent's Life Points is halved.' must target OpponentControl"
        );
        assert!(
            !susa_steps
                .iter()
                .any(|s| matches!(s.action, ActionKind::DamageLP | ActionKind::PayLP)),
            "Susa Soldier must not emit DamageLP(StatHalve) or PayLP"
        );

        let piranha_army = compile_card_text(
            "The Battle Damage this card inflicts by attacking your opponent's Life Points directly is doubled.",
            Some(CardType::MONSTER),
            None,
        );
        let piranha_steps = piranha_army.all_visual_steps();
        let piranha_double = piranha_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::DoubleBattleDamage
            })
            .expect("Piranha Army must emit BattleModifier(DoubleBattleDamage)");
        assert_eq!(
            piranha_double.affected_controller,
            TargetController::OpponentControl,
            "Piranha Army 'The Battle Damage this card inflicts by attacking your opponent's Life Points directly is doubled.' must target OpponentControl"
        );

        // 37. Role-possessor subjects in `detect_damage_lp_controller` (expanded clause-bounded
        // subject scan): Morale Boost (#93671934) Step 2 must route to AllOnField, while
        // self/opponent role-possessor subjects route to SelfControl / OpponentControl.
        let mb_burn = morale_boost
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Morale Boost Step 2 must emit DamageLP");
        assert_eq!(
            mb_burn.affected_controller,
            TargetController::AllOnField,
            "Morale Boost Step 2 'the controller of that Equip Spell Card takes 1000 points of damage.' must route to AllOnField"
        );
        assert_eq!(mb_burn.lp_amount, LpAmountSpec::Exact(1000));

        let aegis_of_gaia = compile_card_text(
            "Gain 3000 LP. If this face-up card leaves the field, the controller of this card takes 3000 damage.",
            Some(CardType::TRAP),
            None,
        );
        let aegis_burn = aegis_of_gaia
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Aegis of Gaia must emit DamageLP");
        assert_eq!(
            aegis_burn.affected_controller,
            TargetController::SelfControl,
            "Aegis of Gaia 'the controller of this card takes 3000 damage' must route to SelfControl"
        );

        let opp_role_burn = compile_card_text(
            "When an opponent's Equip Spell Card leaves the field, the controller of your opponent's Equip Spell Card takes 1000 damage.",
            Some(CardType::SPELL),
            None,
        );
        let orb_step = opp_role_burn
            .all_visual_steps()
            .into_iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Opponent role-possessor damage clause must emit DamageLP");
        assert_eq!(
            orb_step.affected_controller,
            TargetController::OpponentControl
        );

        // 38. Demonstrative `"end this Battle Phase"`: Photon Jumper (#97639441) must emit both
        // SkipPhaseOrTurn(Battle) and EndBattlePhase(Battle).
        let photon_jumper = compile_card_text(
            "When an opponent's monster declares an attack: You can activate this effect; skip your next Battle Phase, also Special Summon this card from your hand, then end this Battle Phase. If this card is sent to the GY: You can add 1 \"Photon\" or \"Galaxy\" Spell/Trap from your Deck to your hand. You can only use each effect of \"Photon Jumper\" once per turn.",
            Some(CardType::MONSTER),
            None,
        );
        let pj_steps = photon_jumper.all_visual_steps();
        let pj_skip = pj_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::DeclareOrRule
                    && s.sub_detail == SubActionDetail::SkipPhaseOrTurn
            })
            .expect("Photon Jumper must emit SkipPhaseOrTurn");
        assert_eq!(pj_skip.phase_timing.target_phase, Some(DuelPhase::Battle));
        assert_eq!(pj_skip.affected_controller, TargetController::SelfControl);

        let pj_end_bp = pj_steps
            .iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::EndBattlePhase
            })
            .expect("Photon Jumper 'then end this Battle Phase' must emit EndBattlePhase");
        assert_eq!(pj_end_bp.phase_timing.target_phase, Some(DuelPhase::Battle));

        // 39. Delayed Standby/End Phase triggers across Modern PSCT possessor/quantifier/next forms:
        // Artifact Dagda (#7480763), Cynet Backdoor (#43839002), Elemental HERO Lady Heat (#95362816),
        // Box of Friends (#81587028), and Blast Sphere (#26302522).
        for (name, text, ct, expected_phase) in [
            (
                "Artifact Dagda (#7480763)",
                "2 monsters with different names\nWhen an effect of another card on the field is activated (Quick Effect): You can Set 1 \"Artifact\" monster from your hand or Deck to your Spell & Trap Zone as a Spell, but destroy it during your opponent's next End Phase.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                DuelPhase::End,
            ),
            (
                "Cynet Backdoor (#43839002)",
                "Target 1 Cyberse monster you control; banish it, and if you do, add 1 Cyberse monster from your Deck to your hand, whose ATK is lower than that monster's original ATK. During your next Standby Phase, return that monster banished by this effect to the field, and it can attack directly that turn.",
                CardType::SPELL | CardType::QUICKPLAY,
                DuelPhase::Standby,
            ),
            (
                "Elemental HERO Lady Heat (#95362816)",
                "During each of your End Phases: Inflict 200 damage to your opponent for each face-up \"Elemental HERO\" monster you control.",
                CardType::MONSTER | CardType::EFFECT,
                DuelPhase::End,
            ),
            (
                "Box of Friends (#81587028)",
                "If this card is destroyed and sent to the GY: You can Special Summon 2 Normal Monsters with 0 ATK or DEF and different names from your Deck in Defense Position, but they cannot be used as Synchro Material, also they are destroyed during your next End Phase.",
                CardType::MONSTER | CardType::EFFECT,
                DuelPhase::End,
            ),
            (
                "Blast Sphere (#26302522)",
                "If this face-down Defense Position card was attacked by an opponent's monster, before damage calculation: Equip this card to the attacking monster. Then, during your opponent's next Standby Phase: Destroy the monster this card is equipped to, and if you do, inflict damage to your opponent equal to its ATK.",
                CardType::MONSTER | CardType::EFFECT,
                DuelPhase::Standby,
            ),
        ] {
            let compiled = compile_card_text(text, Some(ct), None);
            assert!(
                compiled
                    .all_visual_steps()
                    .iter()
                    .any(|s| s.phase_timing.delayed_phase == Some(expected_phase)),
                "{name} must populate PhaseTimingSpec.delayed_phase = Some({expected_phase:?}), got {:?}",
                compiled.all_visual_steps()
            );
        }

        // 40. Independent damage/LP clause subject barrier across `and` inside `is_negated_token_window`:
        // Dinowrestler Martial Ampelo (#54446813) must emit BattleModifier::HalveBattleDamage
        // with TargetController::SelfControl rather than letting `cannot` bleed past `and the battle damage`.
        let martial_ampelo = compile_card_text(
            "During damage calculation, if your other \"Dinowrestler\" monster battles an opponent's monster with an equal or higher ATK (Quick Effect): You can send this card from your hand or field to the GY; for that battle, your monster cannot be destroyed and the battle damage you take is halved.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let ampelo_halve = martial_ampelo
            .all_visual_steps()
            .into_iter()
            .find(|s| {
                s.action == ActionKind::BattleModifier
                    && s.sub_detail == SubActionDetail::HalveBattleDamage
            })
            .expect("Dinowrestler Martial Ampelo must emit BattleModifier::HalveBattleDamage");
        assert_eq!(
            ampelo_halve.affected_controller,
            TargetController::SelfControl,
            "Dinowrestler Martial Ampelo HalveBattleDamage must route to SelfControl"
        );

        let lp_subject_barrier = compile_card_text(
            "For that battle, your monster cannot be destroyed and your LP is halved.",
            Some(CardType::TRAP),
            None,
        );
        let lp_barrier_half = lp_subject_barrier
            .all_visual_steps()
            .into_iter()
            .find(|s| matches!(s.action, ActionKind::PayLP | ActionKind::DamageLP))
            .expect("Independent LP clause after 'cannot ... and your LP' must not be swallowed");
        assert_eq!(lp_barrier_half.lp_amount, LpAmountSpec::HalfLp);

        // 41. Modern PSCT `"pay LP in multiples of N"` extraction into `LpAmountSpec::PerItem(N)`:
        // Final Light (#17956906), The Agent of Destruction - Venus (#99054885),
        // Vampire Fraulein (#6039967), and Cosmic Tree Irmistil (#74139959).
        for (name, text, ct, expected_step_amount) in [
            (
                "Final Light (#17956906)",
                "Pay LP in multiples of 1000, then target 1 \"Valkyrie\" monster in your GY with a different name for every 1000 LP paid; Special Summon them, then your opponent can Special Summon monsters with 2000 or less ATK from their GY, up to the number of monsters you Special Summoned by this effect.",
                CardType::SPELL,
                1000u32,
            ),
            (
                "The Agent of Destruction - Venus (#99054885)",
                "You can banish 1 \"The Agent of Creation - Venus\" from your GY; Special Summon this card from your hand. You can pay LP in multiples of 500, then for every 500 LP paid, target 1 of your \"Mystical Shine Ball\" that is banished or in your GY; Special Summon them, but place them on the bottom of the Deck when they leave the field.",
                CardType::MONSTER | CardType::EFFECT,
                500u32,
            ),
            (
                "Vampire Fraulein (#6039967)",
                "When a monster declares an attack: You can Special Summon this card from your hand in Defense Position. You can only use this effect of \"Vampire Fraulein\" once per turn. Once per battle, if your Zombie monster battles an opponent's monster, during that damage calculation (Quick Effect): You can pay LP in multiples of 100 (max. 3000); your battling monster gains that much ATK/DEF during that damage calculation only.",
                CardType::MONSTER | CardType::EFFECT,
                100u32,
            ),
            (
                "Cosmic Tree Irmistil (#74139959)",
                "3+ Effect Monsters\nYou can only control 1 \"Cosmic Tree Irmistil\". Each time your opponent Special Summons a monster(s) face-up during the Main Phase, you gain LP equal to their ATK. Once per turn (Quick Effect): You can pay LP in multiples of 1000 (max. 3000); this card gains that much ATK.",
                CardType::MONSTER | CardType::LINK | CardType::EFFECT,
                1000u32,
            ),
        ] {
            let compiled = compile_card_text(text, Some(ct), None);
            let pay = compiled
                .all_visual_steps()
                .into_iter()
                .find(|s| s.action == ActionKind::PayLP)
                .unwrap_or_else(|| panic!("{name} must emit ActionKind::PayLP"));
            assert_eq!(
                pay.lp_amount,
                LpAmountSpec::PerItem(expected_step_amount),
                "{name} 'pay LP in multiples of {expected_step_amount}' must extract LpAmountSpec::PerItem({expected_step_amount})"
            );
        }

        // 42. Generalized delayed Standby/End Phase detection across ordinals (`1st`, `2nd`, `3rd`)
        // and `until`/`at` determiner chains: Gold Sarcophagus (#75500286), Future Fusion (#77565204),
        // Fortune Fairy Swee (#5298175), Appointer of the Red Lotus (#43262273), Blustering Winds (#22346472).
        for (name, text, ct, expected_phase) in [
            (
                "Gold Sarcophagus (#75500286)",
                "Banish 1 card from your Deck, face-up. During your 2nd Standby Phase after this card's activation, add that card to the hand.",
                CardType::SPELL,
                DuelPhase::Standby,
            ),
            (
                "Future Fusion (#77565204)",
                "During your 1st Standby Phase after this card's activation: Show 1 Fusion Monster in your Extra Deck and send the Fusion Materials listed on it from your Main Deck to the GY. During your 2nd Standby Phase after this card's activation: Fusion Summon 1 Fusion Monster from your Extra Deck with the same name as the monster you showed, and target it with this card.",
                CardType::SPELL | CardType::CONTINUOUS,
                DuelPhase::Standby,
            ),
            (
                "Fortune Fairy Swee (#5298175)",
                "When you draw this card: You can reveal it; Special Summon it from your hand. If this card is Special Summoned from the hand: You can target 1 other face-up monster on the field; banish it until the Standby Phase of your next turn. You can only use each effect of \"Fortune Fairy Swee\" once per turn.",
                CardType::MONSTER | CardType::EFFECT,
                DuelPhase::Standby,
            ),
            (
                "Appointer of the Red Lotus (#43262273)",
                "Pay 2000 LP and reveal your entire hand; look at your opponent's hand and banish 1 card from their hand, until your opponent's next End Phase.",
                CardType::TRAP,
                DuelPhase::End,
            ),
            (
                "Blustering Winds (#22346472)",
                "Target 1 face-up monster you control; it gains 1000 ATK and DEF until your next Standby Phase.",
                CardType::SPELL,
                DuelPhase::Standby,
            ),
            (
                "Electromagnetic Bagworm (#7914843)",
                "FLIP: Target 1 Machine-Type monster your opponent controls; take control of that target until your next End Phase.",
                CardType::MONSTER | CardType::FLIP | CardType::EFFECT,
                DuelPhase::End,
            ),
        ] {
            let compiled = compile_card_text(text, Some(ct), None);
            assert!(
                compiled
                    .all_visual_steps()
                    .iter()
                    .any(|s| s.phase_timing.delayed_phase == Some(expected_phase)),
                "{name} must detect delayed_phase = Some({expected_phase:?}), got {:?}",
                compiled.all_visual_steps()
            );
        }
        // Negative boundary: `"until the end of this turn"` has no Phase noun and must NOT set delayed_phase.
        let end_of_turn_only = compile_card_text(
            "Target 1 face-up monster you control; it gains 500 ATK until the end of this turn.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        assert!(
            end_of_turn_only
                .all_visual_steps()
                .iter()
                .all(|s| s.phase_timing.delayed_phase.is_none()),
            "'until the end of this turn' must not falsely set delayed_phase"
        );

        // 43. Decoupled combat damage-scale modifiers coexisting with DirectAttack / PiercingDamage:
        // Crystal Beast Amethyst Cat (#32933942), Dragunity Pilum (#52977572),
        // Blue-Eyes Chaos MAX Dragon (#55410871), and Metalfoes Orichalc (#28016193).
        for (name, text, ct, primary_detail, scale_detail) in [
            (
                "Crystal Beast Amethyst Cat (#32933942)",
                "This card can attack your opponent directly, but when it uses this effect, any battle damage it inflicts to your opponent is halved. If this face-up card is destroyed in a Monster Zone, you can place it face-up in your Spell & Trap Zone as a Continuous Spell, instead of sending it to the GY.",
                CardType::MONSTER | CardType::EFFECT,
                SubActionDetail::DirectAttack,
                SubActionDetail::HalveBattleDamage,
            ),
            (
                "Dragunity Pilum (#52977572)",
                "When this card is Normal Summoned: You can Special Summon 1 Winged Beast \"Dragunity\" monster from your hand, then equip it with this card. While this card is equipped to a monster, that monster can attack your opponent directly, but when it does so using this effect, the battle damage inflicted to your opponent is halved.",
                CardType::MONSTER | CardType::TUNER | CardType::EFFECT,
                SubActionDetail::DirectAttack,
                SubActionDetail::HalveBattleDamage,
            ),
            (
                "Blue-Eyes Chaos MAX Dragon (#55410871)",
                "You can Ritual Summon this card with \"Chaos Form\". Must be Ritual Summoned. Your opponent cannot target this card with card effects, also it cannot be destroyed by your opponent's card effects. If this card attacks a Defense Position monster, inflict double piercing battle damage.",
                CardType::MONSTER | CardType::RITUAL | CardType::EFFECT,
                SubActionDetail::PiercingDamage,
                SubActionDetail::DoubleBattleDamage,
            ),
            (
                "Metalfoes Orichalc (#28016193)",
                "2 \"Metalfoes\" monsters\nIf a \"Metalfoes\" monster you control attacks a Defense Position monster, inflict double piercing battle damage to your opponent. If this card is sent from the field to the GY: You can target 1 card on the field; destroy it.",
                CardType::MONSTER | CardType::FUSION | CardType::EFFECT,
                SubActionDetail::PiercingDamage,
                SubActionDetail::DoubleBattleDamage,
            ),
        ] {
            let compiled = compile_card_text(text, Some(ct), None);
            let steps = compiled.all_visual_steps();
            let primary = steps
                .iter()
                .find(|s| s.action == ActionKind::BattleModifier && s.sub_detail == primary_detail)
                .unwrap_or_else(|| {
                    panic!("{name} must emit BattleModifier::{primary_detail:?}, got {steps:?}")
                });
            let scale = steps
                .iter()
                .find(|s| s.action == ActionKind::BattleModifier && s.sub_detail == scale_detail)
                .unwrap_or_else(|| {
                    panic!("{name} must also emit BattleModifier::{scale_detail:?}, got {steps:?}")
                });
            assert_eq!(
                primary.affected_controller,
                TargetController::OpponentControl,
                "{name} {primary_detail:?} must target OpponentControl"
            );
            assert_eq!(
                scale.affected_controller,
                TargetController::OpponentControl,
                "{name} {scale_detail:?} must target OpponentControl"
            );
        }

        // 44. DirectAttack attacker-subject routing: opponent-owned direct attacks route to
        // TargetController::SelfControl (#player-lp-hud), while player-owned direct attacks route
        // to TargetController::OpponentControl (#opp-lp-hud).
        let doble_passe = compile_card_text(
            "When an opponent's monster declares an attack on a face-up Attack Position monster you control: Make your opponent's attack a direct attack instead and inflict damage to your opponent equal to the ATK of the attack target you control. Also, that monster you control can attack your opponent directly this turn.",
            Some(CardType::TRAP),
            None,
        );
        let dp_steps = doble_passe.all_visual_steps();
        let dp_directs: Vec<_> = dp_steps
            .iter()
            .filter(|s| s.sub_detail == SubActionDetail::DirectAttack)
            .collect();
        assert_eq!(
            dp_directs.len(),
            2,
            "Doble Passe must emit 2 DirectAttack steps (opponent's redirected direct attack + your monster's direct attack), got {dp_steps:?}"
        );
        assert_eq!(
            dp_directs[0].affected_controller,
            TargetController::SelfControl,
            "Doble Passe 'Make your opponent's attack a direct attack instead' must route to SelfControl (#player-lp-hud)"
        );
        assert_eq!(
            dp_directs[1].affected_controller,
            TargetController::OpponentControl,
            "Doble Passe 'that monster you control can attack your opponent directly' must route to OpponentControl (#opp-lp-hud)"
        );
        let dp_burn = dp_steps
            .iter()
            .find(|s| s.action == ActionKind::DamageLP)
            .expect("Doble Passe must emit DamageLP");
        assert_eq!(
            dp_burn.affected_controller,
            TargetController::OpponentControl,
            "Doble Passe burn damage must route to OpponentControl"
        );

        let astral_barrier = compile_card_text(
            "If your opponent's monster attacks a monster you control: You can make the attack a direct attack instead.",
            Some(CardType::TRAP | CardType::CONTINUOUS),
            None,
        );
        let ab_direct = astral_barrier
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DirectAttack)
            .expect("Astral Barrier must emit DirectAttack");
        assert_eq!(
            ab_direct.affected_controller,
            TargetController::SelfControl,
            "Astral Barrier opponent attack redirected to direct attack must route to SelfControl"
        );

        let glow_moss = compile_card_text(
            "If this card is attacking, you can change it to a direct attack instead.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let gm_direct = glow_moss
            .all_visual_steps()
            .into_iter()
            .find(|s| s.sub_detail == SubActionDetail::DirectAttack)
            .expect("Neo-Spacian Glow Moss must emit DirectAttack");
        assert_eq!(
            gm_direct.affected_controller,
            TargetController::OpponentControl,
            "Neo-Spacian Glow Moss player-owned attacking monster must stay OpponentControl"
        );
    }
}
