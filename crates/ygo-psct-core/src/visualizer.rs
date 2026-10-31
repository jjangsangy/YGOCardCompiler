use crate::db::CardIndex;
use crate::lexer::{
    tokenize_psct, ActionVerbToken, HeadCategory, SpannedToken, SubTypeToken, Token,
};
use crate::query::CardQuery;
use crate::types::{Block, CardDocument, ConjunctionKind, ParsedSentence};
use serde::{Deserialize, Serialize};
use winnow::combinator::alt;
use winnow::prelude::*;
use winnow::token::any;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepTiming {
    Condition,
    Cost,
    Target,
    Resolution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionKind {
    Move,
    Target,
    Negate,
    ChangeStat,
    PayLP,
    RollOrCoin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CountSpec {
    Exact(u8),
    UpTo(u8),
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

    pub const fn coords(self) -> (i32, i32) {
        match self {
            DuelZone::Field => (67, 62),
            DuelZone::MonsterZone => (238, 62),
            DuelZone::XyzMaterial => (414, 62),
            DuelZone::Banished => (528, 62),
            DuelZone::ExtraDeck => (67, 160),
            DuelZone::SpellTrapZone => (238, 160),
            DuelZone::GY => (414, 160),
            DuelZone::Deck => (528, 160),
            DuelZone::Hand => (295, 265),
        }
    }

    pub const fn baseline_count(self) -> i32 {
        match self {
            DuelZone::Deck => 35,
            DuelZone::Hand => 5,
            DuelZone::ExtraDeck => 15,
            DuelZone::MonsterZone => 2,
            DuelZone::SpellTrapZone => 2,
            DuelZone::GY => 3,
            DuelZone::Banished => 0,
            DuelZone::Field => 1,
            DuelZone::XyzMaterial => 2,
        }
    }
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
        }
    }
}

impl CountSpec {
    pub fn display_label(self) -> String {
        match self {
            CountSpec::Exact(n) => n.to_string(),
            CountSpec::UpTo(n) => format!("Up to {n}"),
            CountSpec::All => "All".to_string(),
        }
    }

    pub const fn numeric_delta(self) -> i32 {
        match self {
            CountSpec::Exact(n) | CountSpec::UpTo(n) => n as i32,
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
}

/// Populates `visual_steps` across all blocks and sentences in `doc`.
pub fn populate_visual_steps(doc: &mut CardDocument, _index: Option<&CardIndex>) {
    let raw_text = doc.raw_text.clone();
    for block in doc
        .pendulum_blocks
        .iter_mut()
        .chain(doc.monster_blocks.iter_mut())
    {
        match block {
            Block::InherentSummon {
                span, visual_steps, ..
            } => {
                let text = span.slice(&raw_text);
                *visual_steps = extract_steps_from_clause(text, StepTiming::Resolution, None, None);
            }
            Block::NumberedEffect {
                sentences, bullets, ..
            } => {
                for sent in sentences {
                    populate_sentence_visual_steps(&raw_text, sent);
                }
                for bullet in bullets {
                    populate_sentence_visual_steps(&raw_text, &mut bullet.sentence);
                }
            }
            _ => {}
        }
    }
}

fn populate_sentence_visual_steps(raw_text: &str, sent: &mut ParsedSentence) {
    if let Some(cond) = &mut sent.condition {
        let text = cond.span.slice(raw_text);
        cond.visual_steps = extract_steps_from_clause(text, StepTiming::Condition, None, None);
    }

    if let Some(cost) = &mut sent.cost_or_target {
        let text = cost.span.slice(raw_text);
        let tokens = tokenize_psct(text);
        // Check if `, then target ...` splits a Cost action from a Target declaration
        let then_target_idx = tokens.windows(2).position(|w| {
            !w[0].in_paren
                && w[0].tok == Token::Conjunction(ConjunctionKind::Then)
                && w[1].slice.eq_ignore_ascii_case("target")
        });

        match then_target_idx {
            Some(idx) => {
                let split_tok = &tokens[idx];
                let cost_part = &text[..split_tok.span.start];
                let target_part = &text[split_tok.span.end..];
                let mut steps = extract_steps_from_clause(cost_part, StepTiming::Cost, None, None);
                steps.extend(extract_steps_from_clause(
                    target_part,
                    StepTiming::Target,
                    Some(ConjunctionKind::Then),
                    None,
                ));
                cost.visual_steps = steps;
            }
            None => {
                let starts_with_target = match tokens.as_slice() {
                    [first, ..] if first.slice.eq_ignore_ascii_case("target") => true,
                    [first, second, third, ..]
                        if first.slice.eq_ignore_ascii_case("you")
                            && second.slice.eq_ignore_ascii_case("can")
                            && third.slice.eq_ignore_ascii_case("target") =>
                    {
                        true
                    }
                    _ => false,
                };
                let timing = match starts_with_target {
                    true => StepTiming::Target,
                    false => StepTiming::Cost,
                };
                cost.visual_steps = extract_steps_from_clause(text, timing, None, None);
            }
        }
    }

    for sub in &mut sent.resolution.sub_clauses {
        let body_span = match &sub.leading_conjunction {
            Some(conj) => crate::types::Span::new(conj.span.end, sub.span.end),
            None => sub.span,
        };
        let text = body_span.slice(raw_text);
        let conj_kind = sub.leading_conjunction.as_ref().map(|c| c.kind);
        let query = sub.queries.first().cloned();
        sub.visual_steps =
            extract_steps_from_clause(text, StepTiming::Resolution, conj_kind, query);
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
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClauseActionSpec {
    Discard,
    Draw,
    Detach,
    Tribute,
    Banish,
    SendToGy,
    PlaceOnDeck,
    AddToHand,
    SpecialSummon { is_extra_summon: bool },
    NormalSummon,
    Destroy,
    ReturnToHand,
    ShuffleIntoDeck,
    SetCard,
    AttachMaterial,
    Target,
    Negate,
    PayLp,
    ChangeStat,
}

impl ClauseActionSpec {
    const fn verb_token(self) -> ActionVerbToken {
        match self {
            Self::Discard => ActionVerbToken::Discard,
            Self::Draw => ActionVerbToken::Draw,
            Self::Detach => ActionVerbToken::Detach,
            Self::Tribute => ActionVerbToken::Tribute,
            Self::Banish => ActionVerbToken::Banish,
            Self::SendToGy => ActionVerbToken::Send,
            Self::PlaceOnDeck => ActionVerbToken::Place,
            Self::AddToHand => ActionVerbToken::Add,
            Self::SpecialSummon {
                is_extra_summon: true,
            } => ActionVerbToken::ExtraSummon,
            Self::SpecialSummon {
                is_extra_summon: false,
            } => ActionVerbToken::SpecialSummon,
            Self::NormalSummon => ActionVerbToken::NormalSummon,
            Self::Destroy => ActionVerbToken::Destroy,
            Self::ReturnToHand => ActionVerbToken::Return,
            Self::ShuffleIntoDeck => ActionVerbToken::Shuffle,
            Self::SetCard => ActionVerbToken::Set,
            Self::AttachMaterial => ActionVerbToken::Attach,
            Self::Target => ActionVerbToken::Target,
            Self::Negate => ActionVerbToken::Negate,
            Self::PayLp => ActionVerbToken::Pay,
            Self::ChangeStat => ActionVerbToken::ChangeStat,
        }
    }

    fn into_visual_step(
        self,
        tokens: &[SpannedToken<'_>],
        timing: StepTiming,
        conjunction: Option<ConjunctionKind>,
        subject_label: String,
        query: Option<CardQuery>,
        count: CountSpec,
    ) -> VisualStep {
        let effective_timing = match self {
            Self::Target => StepTiming::Target,
            _ => timing,
        };
        let (action, move_reason) = map_verb_to_action(self.verb_token(), effective_timing)
            .unwrap_or((ActionKind::Move, None));

        match self {
            Self::Discard => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: vec![DuelZone::Hand],
                to_zone: Some(DuelZone::GY),
            },
            Self::Draw => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: vec![DuelZone::Deck],
                to_zone: Some(DuelZone::Hand),
            },
            Self::Detach => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: vec![DuelZone::XyzMaterial],
                to_zone: Some(DuelZone::GY),
            },
            Self::Tribute => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: vec![DuelZone::MonsterZone],
                to_zone: Some(DuelZone::GY),
            },
            Self::Banish => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                to_zone: Some(DuelZone::Banished),
            },
            Self::SendToGy => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Hand, DuelZone::Field]),
                to_zone: Some(DuelZone::GY),
            },
            Self::PlaceOnDeck => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(
                    tokens,
                    &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY],
                ),
                to_zone: Some(DuelZone::Deck),
            },
            Self::AddToHand => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Deck]),
                to_zone: Some(DuelZone::Hand),
            },
            Self::SpecialSummon { is_extra_summon } => {
                let from_zones = match is_extra_summon {
                    true => {
                        let using_pos = tokens
                            .iter()
                            .position(|t| !t.in_paren && t.tok == Token::Using)
                            .unwrap_or(tokens.len());
                        infer_source_zones(&tokens[..using_pos], &[DuelZone::ExtraDeck])
                    }
                    false => infer_source_zones(tokens, &[DuelZone::Hand]),
                };
                VisualStep {
                    timing: effective_timing,
                    conjunction,
                    action,
                    move_reason,
                    subject_label,
                    query,
                    count,
                    from_zones,
                    to_zone: Some(DuelZone::MonsterZone),
                }
            }
            Self::NormalSummon => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: vec![DuelZone::Hand],
                to_zone: Some(DuelZone::MonsterZone),
            },
            Self::Destroy => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field]),
                to_zone: Some(DuelZone::GY),
            },
            Self::ReturnToHand => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                to_zone: Some(DuelZone::Hand),
            },
            Self::ShuffleIntoDeck => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                to_zone: Some(DuelZone::Deck),
            },
            Self::SetCard => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(
                    tokens,
                    &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY],
                ),
                to_zone: Some(DuelZone::SpellTrapZone),
            },
            Self::AttachMaterial => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field, DuelZone::GY]),
                to_zone: Some(DuelZone::XyzMaterial),
            },
            Self::Target => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count,
                from_zones: infer_source_zones(tokens, &[DuelZone::Field]),
                to_zone: None,
            },
            Self::Negate => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query,
                count: CountSpec::Exact(1),
                from_zones: vec![DuelZone::Field],
                to_zone: None,
            },
            Self::PayLp => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query: None,
                count: CountSpec::Exact(1),
                from_zones: Vec::new(),
                to_zone: None,
            },
            Self::ChangeStat => VisualStep {
                timing: effective_timing,
                conjunction,
                action,
                move_reason,
                subject_label,
                query: None,
                count: CountSpec::Exact(1),
                from_zones: vec![DuelZone::MonsterZone],
                to_zone: None,
            },
        }
    }
}

/// Trims a clause token stream before relative/subordinate clauses (`that was ...`, `whose ...`, `where ...`, `except ...`)
/// so subordinate verbs and zones do not pollute the main clause's `VisualStep`.
fn top_level_action_tokens<'a>(tokens: &'a [SpannedToken<'a>]) -> &'a [SpannedToken<'a>] {
    for (idx, tok) in tokens.iter().enumerate() {
        if tok.in_paren {
            continue;
        }
        if tok.tok == Token::Except {
            return &tokens[..idx];
        }
        if tok.slice.eq_ignore_ascii_case("whose") || tok.slice.eq_ignore_ascii_case("where") {
            return &tokens[..idx];
        }
        if tok.tok == Token::That {
            if let Some(next) = tokens.get(idx + 1) {
                if next.slice.eq_ignore_ascii_case("was")
                    || next.slice.eq_ignore_ascii_case("were")
                    || next.slice.eq_ignore_ascii_case("is")
                    || next.slice.eq_ignore_ascii_case("are")
                    || next.slice.eq_ignore_ascii_case("has")
                    || next.slice.eq_ignore_ascii_case("had")
                {
                    return &tokens[..idx];
                }
            }
        }
    }
    tokens
}

fn is_negated_token_window(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    let start = idx.saturating_sub(6);
    for t in tokens[start..idx].iter().rev() {
        if matches!(
            t.tok,
            Token::Period | Token::Semicolon | Token::Colon | Token::Comma
        ) {
            break;
        }
        if t.slice.eq_ignore_ascii_case("cannot")
            || t.slice.eq_ignore_ascii_case("can't")
            || t.slice.eq_ignore_ascii_case("not")
            || t.slice.eq_ignore_ascii_case("neither")
            || t.slice.eq_ignore_ascii_case("never")
            || t.slice.eq_ignore_ascii_case("without")
            || t.slice.eq_ignore_ascii_case("instead")
            || t.slice.eq_ignore_ascii_case("would")
        {
            return true;
        }
    }
    false
}

fn is_passive_summon_noun(tokens: &[SpannedToken<'_>], idx: usize) -> bool {
    if idx == 0 {
        return false;
    }
    let prev = &tokens[idx - 1];
    if (prev.slice.eq_ignore_ascii_case("its")
        || prev.slice.eq_ignore_ascii_case("a")
        || prev.slice.eq_ignore_ascii_case("the"))
        && idx >= 2
    {
        let prev2 = &tokens[idx - 2];
        if prev2.slice.eq_ignore_ascii_case("for")
            || prev2.slice.eq_ignore_ascii_case("of")
            || prev2.slice.eq_ignore_ascii_case("during")
            || prev2.slice.eq_ignore_ascii_case("after")
        {
            return true;
        }
    }
    false
}

/// Extracts one or more `VisualStep` transitions from a clause snippet using `logos` tokens.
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
    let tokens = top_level_action_tokens(&full_tokens);
    let count = parse_count_spec_tokens(tokens);
    let subject = extract_subject_label(trimmed, &full_tokens);

    let has_active_verb = |target: ActionVerbToken| -> bool {
        tokens.iter().enumerate().any(|(idx, t)| {
            !t.in_paren
                && match target {
                    ActionVerbToken::Tribute => {
                        (t.tok == Token::ActionVerb(ActionVerbToken::Tribute)
                            || (t.tok == Token::HeadCategory(HeadCategory::Tribute)
                                && t.slice.eq_ignore_ascii_case("tribute")))
                            && !is_negated_token_window(tokens, idx)
                    }
                    _ => {
                        t.tok == Token::ActionVerb(target) && !is_negated_token_window(tokens, idx)
                    }
                }
        })
    };

    let has_zone = |zone: DuelZone| -> bool {
        full_tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::Zone(zone))
    };

    let mut specs = Vec::new();

    if has_active_verb(ActionVerbToken::Discard) {
        specs.push(ClauseActionSpec::Discard);
    }
    if has_active_verb(ActionVerbToken::Draw) {
        specs.push(ClauseActionSpec::Draw);
    }
    if has_active_verb(ActionVerbToken::Detach) {
        specs.push(ClauseActionSpec::Detach);
    }
    if has_active_verb(ActionVerbToken::Tribute) {
        specs.push(ClauseActionSpec::Tribute);
    }
    if has_active_verb(ActionVerbToken::Banish) {
        specs.push(ClauseActionSpec::Banish);
    }
    if has_active_verb(ActionVerbToken::Send) && has_zone(DuelZone::GY) {
        specs.push(ClauseActionSpec::SendToGy);
    } else if has_active_verb(ActionVerbToken::Place)
        && has_zone(DuelZone::Deck)
        && tokens
            .iter()
            .any(|t| t.slice.eq_ignore_ascii_case("top") || t.slice.eq_ignore_ascii_case("bottom"))
    {
        specs.push(ClauseActionSpec::PlaceOnDeck);
    }
    if has_active_verb(ActionVerbToken::Add) && has_zone(DuelZone::Hand) {
        specs.push(ClauseActionSpec::AddToHand);
    }
    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let is_extra_summon = tokens.iter().enumerate().any(|(idx, t)| {
            !t.in_paren
                && t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon)
                && !is_negated_token_window(tokens, idx)
                && !is_passive_summon_noun(tokens, idx)
        });
        let is_special_summon = is_extra_summon
            || tokens.iter().enumerate().any(|(idx, t)| {
                !t.in_paren
                    && t.tok == Token::ActionVerb(ActionVerbToken::SpecialSummon)
                    && !is_negated_token_window(tokens, idx)
                    && !is_passive_summon_noun(tokens, idx)
            });
        if is_special_summon {
            specs.push(ClauseActionSpec::SpecialSummon { is_extra_summon });
        } else {
            let is_normal_summon = tokens.iter().enumerate().any(|(idx, t)| {
                !t.in_paren
                    && t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
                    && !is_negated_token_window(tokens, idx)
                    && !is_passive_summon_noun(tokens, idx)
            });
            if is_normal_summon {
                specs.push(ClauseActionSpec::NormalSummon);
            }
        }
    }
    if has_active_verb(ActionVerbToken::Destroy) {
        specs.push(ClauseActionSpec::Destroy);
    }
    if has_active_verb(ActionVerbToken::Return) && has_zone(DuelZone::Hand) {
        specs.push(ClauseActionSpec::ReturnToHand);
    } else if (has_active_verb(ActionVerbToken::Shuffle)
        || has_active_verb(ActionVerbToken::Return))
        && (has_zone(DuelZone::Deck) || has_zone(DuelZone::ExtraDeck))
    {
        specs.push(ClauseActionSpec::ShuffleIntoDeck);
    }
    if !matches!(timing, StepTiming::Target | StepTiming::Condition) {
        let has_set_verb = tokens.iter().enumerate().any(|(idx, t)| {
            if t.in_paren
                || t.tok != Token::ActionVerb(ActionVerbToken::Set)
                || is_negated_token_window(tokens, idx)
            {
                return false;
            }
            tokens.get(idx + 1).is_some_and(|next| {
                matches!(
                    next.tok,
                    Token::Number(_)
                        | Token::UpToKw
                        | Token::Quoted
                        | Token::That
                        | Token::HeadCategory(_)
                ) || next.slice.eq_ignore_ascii_case("it")
                    || next.slice.eq_ignore_ascii_case("them")
                    || next.slice.eq_ignore_ascii_case("this")
                    || next.slice.eq_ignore_ascii_case("a")
                    || next.slice.eq_ignore_ascii_case("an")
            })
        });
        if has_set_verb {
            specs.push(ClauseActionSpec::SetCard);
        }
        let has_attach_verb = tokens.iter().enumerate().any(|(idx, t)| {
            !t.in_paren
                && t.tok == Token::ActionVerb(ActionVerbToken::Attach)
                && !is_negated_token_window(tokens, idx)
                && tokens[idx + 1..].iter().any(|w| {
                    w.slice.eq_ignore_ascii_case("to") || w.slice.eq_ignore_ascii_case("material")
                })
        });
        if has_attach_verb {
            specs.push(ClauseActionSpec::AttachMaterial);
        }
    }
    if timing == StepTiming::Target && has_active_verb(ActionVerbToken::Target) {
        specs.push(ClauseActionSpec::Target);
    }
    if has_active_verb(ActionVerbToken::Negate) {
        specs.push(ClauseActionSpec::Negate);
    }
    if has_active_verb(ActionVerbToken::Pay)
        && tokens.iter().any(|t| t.slice.eq_ignore_ascii_case("lp"))
    {
        specs.push(ClauseActionSpec::PayLp);
    }
    if has_active_verb(ActionVerbToken::ChangeStat)
        && tokens.iter().any(|t| matches!(t.tok, Token::StatKw(_)))
    {
        specs.push(ClauseActionSpec::ChangeStat);
    }

    specs
        .into_iter()
        .map(|spec| {
            spec.into_visual_step(
                tokens,
                timing,
                conjunction,
                subject.clone(),
                attached_query.clone(),
                count,
            )
        })
        .collect()
}

/// Parses a `CountSpec` (`UpTo(n)` or `Exact(n)`) from a token slice using `winnow`.
fn parse_winnow_count<'a>(input: &mut &[SpannedToken<'a>]) -> ModalResult<CountSpec> {
    alt((
        (
            any.verify(|t: &SpannedToken<'a>| !t.in_paren && t.tok == Token::UpToKw),
            any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
                (true, Token::Number(n)) if n > 0 && n <= 255 => Some(CountSpec::UpTo(n as u8)),
                _ => None,
            }),
        )
            .map(|(_, c)| c),
        any.verify_map(|t: SpannedToken<'a>| match (!t.in_paren, t.tok) {
            (true, Token::Number(n)) if (1..=10).contains(&n) => Some(CountSpec::Exact(n as u8)),
            _ => None,
        }),
    ))
    .parse_next(input)
}

fn parse_count_spec_tokens(tokens: &[SpannedToken<'_>]) -> CountSpec {
    if tokens.windows(2).any(|w| {
        matches!(
            w[0].tok,
            Token::ActionVerb(
                ActionVerbToken::Destroy | ActionVerbToken::Banish | ActionVerbToken::Send
            )
        ) && w[1].tok == Token::AllKw
    }) {
        return CountSpec::All;
    }
    // First look for `up to N` anywhere in the token stream
    for idx in 0..tokens.len() {
        if tokens[idx].tok == Token::UpToKw {
            let mut slice = &tokens[idx..];
            if let Ok(spec) = parse_winnow_count.parse_next(&mut slice) {
                return spec;
            }
        }
    }
    // Otherwise look for the first `1..=10` count token
    for idx in 0..tokens.len() {
        let mut slice = &tokens[idx..];
        if let Ok(spec) = parse_winnow_count.parse_next(&mut slice) {
            return spec;
        }
    }
    CountSpec::Exact(1)
}

fn infer_source_zones(tokens: &[SpannedToken<'_>], default_zones: &[DuelZone]) -> Vec<DuelZone> {
    let mut has_hand = false;
    let mut has_extra = false;
    let mut has_deck = false;
    let mut has_gy = false;
    let mut has_banished = false;
    let mut has_st_zone = false;
    let mut has_monster_zone = false;
    let mut has_field = false;

    let mut in_source_prep = false;
    let mut in_dest_prep = false;

    for (idx, tok) in tokens.iter().enumerate() {
        if tok.slice.eq_ignore_ascii_case("from")
            || tok.slice.eq_ignore_ascii_case("in")
            || tok.slice.eq_ignore_ascii_case("of")
        {
            in_source_prep = true;
            in_dest_prep = false;
            continue;
        }
        if tok.slice.eq_ignore_ascii_case("to")
            || tok.slice.eq_ignore_ascii_case("into")
            || tok.slice.eq_ignore_ascii_case("onto")
        {
            in_dest_prep = true;
            in_source_prep = false;
            continue;
        }

        match tok.tok {
            Token::Zone(DuelZone::Hand) if in_source_prep && !in_dest_prep => {
                has_hand = true;
            }
            Token::Zone(DuelZone::ExtraDeck) if in_source_prep && !in_dest_prep => {
                has_extra = true;
            }
            Token::Zone(DuelZone::Deck) if in_source_prep && !in_dest_prep => {
                has_deck = true;
            }
            Token::Zone(DuelZone::GY) if in_source_prep && !in_dest_prep => {
                has_gy = true;
            }
            Token::Zone(DuelZone::Banished) if idx > 0 && !in_dest_prep => {
                has_banished = true;
            }
            Token::Zone(DuelZone::SpellTrapZone) if !in_dest_prep => {
                has_st_zone = true;
            }
            Token::Zone(DuelZone::MonsterZone) if !in_dest_prep => {
                has_monster_zone = true;
            }
            Token::SubType(SubTypeToken::Field) if !in_dest_prep => {
                let is_field_spell = tokens
                    .get(idx + 1)
                    .is_some_and(|n| n.tok == Token::HeadCategory(HeadCategory::Spell));
                if !is_field_spell {
                    let preceded_by_st = tokens[..idx]
                        .iter()
                        .any(|p| p.tok == Token::HeadCategory(HeadCategory::SpellOrTrap));
                    if preceded_by_st {
                        has_st_zone = true;
                    } else {
                        has_field = true;
                    }
                }
            }
            _ => {}
        }

        if tok.slice.eq_ignore_ascii_case("control") || tok.slice.eq_ignore_ascii_case("controls") {
            let has_monster_head = tokens[..idx]
                .iter()
                .any(|p| p.tok == Token::HeadCategory(HeadCategory::Monster));
            if has_monster_head {
                has_monster_zone = true;
            } else {
                has_field = true;
            }
        }

        if tok.slice.eq_ignore_ascii_case("targeted") || tok.tok == Token::That {
            if let Some(next) = tokens.get(idx + 1) {
                if next.tok == Token::HeadCategory(HeadCategory::Monster) {
                    has_monster_zone = true;
                } else if next.tok == Token::HeadCategory(HeadCategory::Card)
                    || next.tok == Token::ActionVerb(ActionVerbToken::Target)
                {
                    has_field = true;
                }
            }
        }
    }

    if has_extra {
        has_deck = false;
    }

    let mut zones = Vec::new();
    if has_hand {
        zones.push(DuelZone::Hand);
    }
    if has_extra {
        zones.push(DuelZone::ExtraDeck);
    } else if has_deck {
        zones.push(DuelZone::Deck);
    }
    if has_gy {
        zones.push(DuelZone::GY);
    }
    if has_banished {
        zones.push(DuelZone::Banished);
    }
    if has_st_zone {
        zones.push(DuelZone::SpellTrapZone);
    } else if has_monster_zone {
        zones.push(DuelZone::MonsterZone);
    } else if has_field {
        zones.push(DuelZone::Field);
    }

    match zones.is_empty() {
        true => default_zones.to_vec(),
        false => zones,
    }
}

fn extract_subject_label(clause_text: &str, tokens: &[SpannedToken<'_>]) -> String {
    if let Some(quoted_tok) = tokens.iter().find(|t| {
        t.tok == Token::Quoted
            && !crate::db::is_negative_or_excluded_card_reference(clause_text, t.span)
            && !crate::db::is_restriction_self_reference(clause_text, t.span)
    }) {
        return quoted_tok.slice.to_string();
    }
    let trimmed = clause_text.trim().trim_end_matches('.');
    match trimmed.chars().count() <= 48 {
        true => trimmed.to_string(),
        false => {
            let prefix: String = trimmed.chars().take(45).collect();
            format!("{prefix}...")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twin_twisters_cost_vs_dark_world_dealings_effect_discard() {
        let twin_cost = "Discard 1 card, then target up to 2 Spells/Traps on the field";
        let steps = extract_steps_from_clause(twin_cost, StepTiming::Cost, None, None);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].timing, StepTiming::Cost);
        assert_eq!(steps[0].move_reason, Some(MoveReason::Discard));
        assert_eq!(steps[0].from_zones, vec![DuelZone::Hand]);
        assert_eq!(steps[0].to_zone, Some(DuelZone::GY));

        let dwd_res2 = "each player discards 1 card.";
        let steps2 = extract_steps_from_clause(
            dwd_res2,
            StepTiming::Resolution,
            Some(ConjunctionKind::Then),
            None,
        );
        assert_eq!(steps2.len(), 1);
        assert_eq!(steps2[0].timing, StepTiming::Resolution);
        assert_eq!(steps2[0].conjunction, Some(ConjunctionKind::Then));
        assert_eq!(steps2[0].move_reason, Some(MoveReason::Discard));
    }

    #[test]
    fn infers_accurate_zones_for_branded_fusion_and_tearlaments_kitkallos() {
        // Branded Fusion: SpecialSummon from ExtraDeck only (ignoring "using 2 monsters from your hand, Deck, or field")
        let branded = "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material.";
        let branded_steps = extract_steps_from_clause(branded, StepTiming::Resolution, None, None);
        assert_eq!(branded_steps.len(), 1);
        assert_eq!(
            branded_steps[0].move_reason,
            Some(MoveReason::SpecialSummon)
        );
        assert_eq!(branded_steps[0].from_zones, vec![DuelZone::ExtraDeck]);
        assert_eq!(branded_steps[0].to_zone, Some(DuelZone::MonsterZone));

        // Tearlaments Kitkallos Effect ②: Special Summon from Hand or GY -> MonsterZone, then send targeted monster from MonsterZone -> GY
        let kit_ss = "Special Summon 1 \"Tearlaments\" monster from your hand or GY";
        let kit_ss_steps = extract_steps_from_clause(kit_ss, StepTiming::Resolution, None, None);
        assert_eq!(kit_ss_steps.len(), 1);
        assert_eq!(
            kit_ss_steps[0].from_zones,
            vec![DuelZone::Hand, DuelZone::GY]
        );
        assert_eq!(kit_ss_steps[0].to_zone, Some(DuelZone::MonsterZone));

        let kit_send = "send the targeted monster to the GY.";
        let kit_send_steps = extract_steps_from_clause(
            kit_send,
            StepTiming::Resolution,
            Some(ConjunctionKind::AndIfYouDo),
            None,
        );
        assert_eq!(kit_send_steps.len(), 1);
        assert_eq!(kit_send_steps[0].from_zones, vec![DuelZone::MonsterZone]);
        assert_eq!(kit_send_steps[0].to_zone, Some(DuelZone::GY));
    }
}
