use crate::db::CardIndex;
use crate::query::CardQuery;
use crate::types::{Block, CardDocument, ConjunctionKind, ParsedSentence};
use serde::{Deserialize, Serialize};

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

    pub fn id_str(self) -> &'static str {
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

    pub fn coords(self) -> (i32, i32) {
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

    pub fn baseline_count(self) -> i32 {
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
    pub fn as_str(self) -> &'static str {
        match self {
            StepTiming::Condition => "Condition",
            StepTiming::Cost => "Cost",
            StepTiming::Target => "Target",
            StepTiming::Resolution => "Resolution",
        }
    }

    pub fn upper_label(self) -> &'static str {
        match self {
            StepTiming::Condition => "CONDITION",
            StepTiming::Cost => "COST",
            StepTiming::Target => "TARGET",
            StepTiming::Resolution => "RESOLUTION",
        }
    }
}

impl ActionKind {
    pub fn as_str(self) -> &'static str {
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
    pub fn as_str(self) -> &'static str {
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

    pub fn numeric_delta(self) -> i32 {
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

pub fn is_simultaneous_conjunction(conj: Option<ConjunctionKind>) -> bool {
    matches!(
        conj,
        Some(ConjunctionKind::AndIfYouDo | ConjunctionKind::Also | ConjunctionKind::And)
    )
}

pub fn describe_conjunction_badge(conj: Option<ConjunctionKind>) -> &'static str {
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
        if can_merge {
            if let Some(prev) = frames.last_mut() {
                prev.indices.push(idx);
                prev.steps.push(step.clone());
                prev.timeline_label = if step.conjunction == Some(ConjunctionKind::AndIfYouDo) {
                    "SIMULTANEOUS (, and if you do, • A Required for B)".to_string()
                } else {
                    "SIMULTANEOUS (, also • Independent)".to_string()
                };
            }
        } else {
            let timeline_label = match step.conjunction {
                Some(ConjunctionKind::Then) => "SEQUENTIAL (, then • A Required for B)".to_string(),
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
        // A Cost/Target clause (`;`) may have both a cost action and a `, then target ...` or `;` target declaration
        let lower = text.to_ascii_lowercase();
        if let Some(then_target_pos) = lower.find(", then target ") {
            let cost_part = &text[..then_target_pos];
            let target_part = &text[then_target_pos + ", then ".len()..];
            let mut steps = extract_steps_from_clause(cost_part, StepTiming::Cost, None, None);
            steps.extend(extract_steps_from_clause(
                target_part,
                StepTiming::Target,
                Some(ConjunctionKind::Then),
                None,
            ));
            cost.visual_steps = steps;
        } else if lower.trim_start().starts_with("target ")
            || lower.trim_start().starts_with("you can target ")
        {
            cost.visual_steps = extract_steps_from_clause(text, StepTiming::Target, None, None);
        } else {
            cost.visual_steps = extract_steps_from_clause(text, StepTiming::Cost, None, None);
        }
    }

    for sub in &mut sent.resolution.sub_clauses {
        let body_span = if let Some(conj) = &sub.leading_conjunction {
            crate::types::Span::new(conj.span.end, sub.span.end)
        } else {
            sub.span
        };
        let text = body_span.slice(raw_text);
        let conj_kind = sub.leading_conjunction.as_ref().map(|c| c.kind);
        let query = sub.queries.first().cloned();
        sub.visual_steps =
            extract_steps_from_clause(text, StepTiming::Resolution, conj_kind, query);
    }
}

/// Extracts one or more `VisualStep` transitions from a clause snippet.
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

    let lower = trimmed.to_ascii_lowercase();
    let count = parse_count_spec(&lower);
    let subject = extract_subject_label(trimmed);
    let mut steps = Vec::new();

    // 1. Discard (`discard` / `discards`)
    if contains_verb(&lower, "discard") || contains_verb(&lower, "discards") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Discard),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones: vec![DuelZone::Hand],
            to_zone: Some(DuelZone::GY),
        });
    }

    // 2. Draw (`draw` / `draws`)
    if contains_verb(&lower, "draw") || contains_verb(&lower, "draws") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Draw),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones: vec![DuelZone::Deck],
            to_zone: Some(DuelZone::Hand),
        });
    }

    // 3. Detach Xyz Material
    if contains_verb(&lower, "detach") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Detach),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones: vec![DuelZone::XyzMaterial],
            to_zone: Some(DuelZone::GY),
        });
    }

    // 4. Tribute
    if contains_verb(&lower, "tribute") || contains_verb(&lower, "tributing") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Tribute),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones: vec![DuelZone::MonsterZone],
            to_zone: Some(DuelZone::GY),
        });
    }

    // 5. Banish
    if contains_verb(&lower, "banish") {
        let from_zones = infer_source_zones(&lower, &[DuelZone::Field, DuelZone::GY]);
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Banish),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::Banished),
        });
    }

    // 6. Send to the GY / Place on top of Deck
    if contains_verb(&lower, "send") && lower.contains("to the gy") {
        let from_zones = infer_source_zones(&lower, &[DuelZone::Hand, DuelZone::Field]);
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Send),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::GY),
        });
    } else if contains_verb(&lower, "place")
        && lower.contains("on top of")
        && lower.contains("deck")
    {
        let from_zones =
            infer_source_zones(&lower, &[DuelZone::Hand, DuelZone::Deck, DuelZone::GY]);
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Send),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::Deck),
        });
    }

    // 7. Add to hand
    if contains_verb(&lower, "add") && lower.contains("to your hand") {
        let from_zones = infer_source_zones(&lower, &[DuelZone::Deck]);
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::AddToHand),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::Hand),
        });
    }

    // 8. Special / Fusion / Synchro / Xyz / Link / Ritual Summon
    if timing != StepTiming::Target
        && timing != StepTiming::Condition
        && (contains_summon_action(&lower, "special summon")
            || contains_summon_action(&lower, "fusion summon")
            || contains_summon_action(&lower, "synchro summon")
            || contains_summon_action(&lower, "xyz summon")
            || contains_summon_action(&lower, "link summon")
            || contains_summon_action(&lower, "ritual summon"))
    {
        let is_extra_summon = contains_summon_action(&lower, "fusion summon")
            || contains_summon_action(&lower, "synchro summon")
            || contains_summon_action(&lower, "xyz summon")
            || contains_summon_action(&lower, "link summon");
        let from_zones = if is_extra_summon {
            let summon_head = lower
                .split(", using ")
                .next()
                .unwrap_or(&lower)
                .split(" using ")
                .next()
                .unwrap_or(&lower);
            infer_source_zones(summon_head, &[DuelZone::ExtraDeck])
        } else {
            infer_source_zones(&lower, &[DuelZone::Hand])
        };
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::SpecialSummon),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::MonsterZone),
        });
    }

    // 9. Destroy
    if contains_verb(&lower, "destroy")
        && !lower.contains("destroyed by")
        && !lower.contains("would destroy")
    {
        let from_zones = infer_source_zones(&lower, &[DuelZone::Field]);
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Move,
            move_reason: Some(MoveReason::Destroy),
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: Some(DuelZone::GY),
        });
    }

    // 10. Target declaration (in CostOrTarget clause)
    if timing == StepTiming::Target && contains_verb(&lower, "target") {
        let from_zones = infer_source_zones(&lower, &[DuelZone::Field]);
        steps.push(VisualStep {
            timing: StepTiming::Target,
            conjunction,
            action: ActionKind::Target,
            move_reason: None,
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count,
            from_zones,
            to_zone: None,
        });
    }

    // 11. Negate
    if contains_verb(&lower, "negate") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::Negate,
            move_reason: None,
            subject_label: subject.clone(),
            query: attached_query.clone(),
            count: CountSpec::Exact(1),
            from_zones: vec![DuelZone::Field],
            to_zone: None,
        });
    }

    // 12. Pay LP
    if contains_verb(&lower, "pay") && lower.contains("lp") {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::PayLP,
            move_reason: None,
            subject_label: subject.clone(),
            query: None,
            count: CountSpec::Exact(1),
            from_zones: Vec::new(),
            to_zone: None,
        });
    }

    // 13. Stat modification (`gains ... ATK` / `loses ... ATK`)
    if (lower.contains("gains ") || lower.contains("loses "))
        && (lower.contains("atk") || lower.contains("def"))
    {
        steps.push(VisualStep {
            timing,
            conjunction,
            action: ActionKind::ChangeStat,
            move_reason: None,
            subject_label: subject,
            query: None,
            count: CountSpec::Exact(1),
            from_zones: vec![DuelZone::MonsterZone],
            to_zone: None,
        });
    }

    steps
}

fn is_negated_before(lower: &str, pos: usize) -> bool {
    let mut window_start = pos.saturating_sub(45);
    while window_start < pos && !lower.is_char_boundary(window_start) {
        window_start += 1;
    }
    let window = &lower[window_start..pos];
    let segment = window.rsplit(['.', ';', ':', ',']).next().unwrap_or(window);
    segment.contains("cannot ")
        || segment.contains("can't ")
        || segment.contains("not ")
        || segment.contains("neither player can ")
        || segment.contains("never ")
}

fn contains_summon_action(lower: &str, phrase: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = lower[start..].find(phrase) {
        let abs = start + pos;
        let end = abs + phrase.len();
        let before_ok = abs == 0 || !lower.as_bytes()[abs - 1].is_ascii_alphanumeric();
        let after_ok = end >= lower.len() || !lower.as_bytes()[end].is_ascii_alphanumeric();
        if before_ok && after_ok && !is_negated_before(lower, abs) {
            let prefix = &lower[..abs];
            let is_passive_noun_phrase = prefix.ends_with("for its ")
                || prefix.ends_with("of its ")
                || prefix.ends_with("for a ")
                || prefix.ends_with("for the ")
                || prefix.ends_with("during the ")
                || prefix.ends_with("after its ")
                || prefix.contains("was used as material");
            if !is_passive_noun_phrase {
                return true;
            }
        }
        start = abs + 1;
    }
    false
}

fn contains_verb(lower: &str, verb: &str) -> bool {
    let mut start = 0usize;
    while let Some(pos) = lower[start..].find(verb) {
        let abs = start + pos;
        let end = abs + verb.len();
        let before_ok = abs == 0 || !lower.as_bytes()[abs - 1].is_ascii_alphanumeric();
        let after_ok = end >= lower.len() || !lower.as_bytes()[end].is_ascii_alphanumeric();
        if before_ok && after_ok && !is_negated_before(lower, abs) {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn parse_count_spec(lower: &str) -> CountSpec {
    if lower.contains("destroy all ")
        || lower.contains("banish all ")
        || lower.contains("send all ")
    {
        return CountSpec::All;
    }
    if let Some(pos) = lower.find("up to ") {
        let after = &lower[pos + "up to ".len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u8>() {
            return CountSpec::UpTo(n);
        }
    }
    for token in lower.split_whitespace() {
        if let Ok(n) = token.parse::<u8>() {
            if n > 0 && n <= 10 {
                return CountSpec::Exact(n);
            }
        }
    }
    CountSpec::Exact(1)
}

fn infer_source_zones(lower: &str, default_zones: &[DuelZone]) -> Vec<DuelZone> {
    let mut zones = Vec::new();
    if lower.contains("from your hand")
        || lower.contains("(from your hand)")
        || lower.contains("in your hand")
    {
        zones.push(DuelZone::Hand);
    }
    if lower.contains("from your extra deck")
        || lower.contains("in the extra deck")
        || lower.contains("in your extra deck")
    {
        zones.push(DuelZone::ExtraDeck);
    } else if lower.contains("from your deck")
        || lower.contains("of your deck")
        || lower.contains("from the deck")
        || lower.contains("from your hand, deck")
        || lower.contains("from your hand or deck")
        || lower.contains("from your hand and/or deck")
    {
        zones.push(DuelZone::Deck);
    }
    if lower.contains("from your gy")
        || lower.contains("from the gy")
        || lower.contains("in your gy")
        || lower.contains("in the gy")
        || lower.contains("from your hand or gy")
        || lower.contains("from your hand, deck, or gy")
        || lower.contains("from your hand, deck, and/or gy")
        || lower.contains("from your deck or gy")
        || lower.contains("from your field or gy")
        || lower.contains("from your hand and/or gy")
        || lower.contains("from your deck and/or gy")
        || lower.contains("from your field and/or gy")
        || lower.contains("in your hand or gy")
    {
        zones.push(DuelZone::GY);
    }
    if (lower.contains("that is banished") || lower.contains("banished "))
        && !lower.starts_with("banish")
    {
        zones.push(DuelZone::Banished);
    }
    if lower.contains("spells/traps on the field") || lower.contains("spell/trap on the field") {
        zones.push(DuelZone::SpellTrapZone);
    } else if lower.contains("monster you control")
        || lower.contains("monster your opponent controls")
        || lower.contains("monsters you control")
        || lower.contains("targeted monster")
        || lower.contains("that monster")
    {
        zones.push(DuelZone::MonsterZone);
    } else if lower.contains("on the field")
        || lower.contains("you control")
        || lower.contains("your opponent controls")
        || lower.contains("from your hand and/or field")
        || lower.contains("targeted card")
        || lower.contains("that target")
    {
        zones.push(DuelZone::Field);
    }

    if zones.is_empty() {
        default_zones.to_vec()
    } else {
        zones
    }
}

fn extract_subject_label(clause_text: &str) -> String {
    // If there is a quoted card/archetype name in the clause, include it
    if let Some(q1) = clause_text.find('"') {
        if let Some(q2_rel) = clause_text[q1 + 1..].find('"') {
            let quoted = &clause_text[q1..=q1 + 1 + q2_rel];
            return quoted.to_string();
        }
    }
    let trimmed = clause_text.trim().trim_end_matches('.');
    if trimmed.chars().count() <= 48 {
        trimmed.to_string()
    } else {
        let prefix: String = trimmed.chars().take(45).collect();
        format!("{prefix}...")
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
