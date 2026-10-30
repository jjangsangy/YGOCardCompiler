use crate::lexer::{
    tokenize_psct, ActionVerbToken, HeadCategory, ProtectionMap, SpannedToken, SubTypeToken, Token,
};
use crate::parser::parse_sentence;
use crate::types::{
    AnnotatedSpan, Block, CardType, EntitySpan, ModalBullet, ParsedSentence, RestrictionKind, Span,
};

/// Splits raw card text into `(pendulum_blocks, monster_blocks)` in Pass 1.
pub fn split_card_text(raw_text: &str, card_type: Option<CardType>) -> (Vec<Block>, Vec<Block>) {
    if raw_text.is_empty() {
        return (Vec::new(), Vec::new());
    }

    match detect_pendulum_split(raw_text) {
        Some((pend_span, monster_span)) => {
            let pend_blocks = split_section(raw_text, pend_span, card_type, true);
            let monster_blocks = split_section(raw_text, monster_span, card_type, false);
            (pend_blocks, monster_blocks)
        }
        None => {
            let monster_blocks =
                split_section(raw_text, Span::new(0, raw_text.len()), card_type, false);
            (Vec::new(), monster_blocks)
        }
    }
}

/// Detects `[ Pendulum Effect ]` ... `[ Monster Effect ]` / `[ Flavor Text ]` sections
/// using `logos` section header tokens, returning contiguous `(pendulum_span, monster_span)` covering `0..raw_text.len()`.
fn detect_pendulum_split(raw_text: &str) -> Option<(Span, Span)> {
    let tokens = tokenize_psct(raw_text);
    let has_pend_header = tokens.iter().any(|t| t.tok == Token::HeaderPendulumEffect);

    let monster_header_idx = tokens
        .iter()
        .find(|t| matches!(t.tok, Token::HeaderMonsterEffect | Token::HeaderFlavorText))
        .map(|t| t.span.start);

    match (monster_header_idx, has_pend_header) {
        (Some(monster_idx), _) => {
            let before = &raw_text[..monster_idx];
            let split_at = find_divider_start_before(before).unwrap_or(monster_idx);
            match split_at > 0 {
                true => Some((Span::new(0, split_at), Span::new(split_at, raw_text.len()))),
                false => None,
            }
        }
        (None, true) => {
            let div_idx = tokens
                .iter()
                .find(|t| t.tok == Token::Divider)
                .map(|t| t.span.start)?;
            let line_start = raw_text[..div_idx]
                .rfind('\n')
                .map(|i| i + 1)
                .unwrap_or(div_idx);
            match line_start > 0 {
                true => Some((
                    Span::new(0, line_start),
                    Span::new(line_start, raw_text.len()),
                )),
                false => None,
            }
        }
        _ => None,
    }
}

fn find_divider_start_before(before: &str) -> Option<usize> {
    let trimmed = before.trim_end_matches([' ', '\t', '\r', '\n']);
    let last_line_start = trimmed.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let last_line = trimmed[last_line_start..].trim();
    match last_line.starts_with("---") {
        true => Some(last_line_start),
        false => None,
    }
}

fn split_section(
    raw_text: &str,
    section_span: Span,
    card_type: Option<CardType>,
    is_pendulum_box: bool,
) -> Vec<Block> {
    if section_span.is_empty() {
        return Vec::new();
    }

    let is_normal_monster = !is_pendulum_box
        && card_type
            .map(|ct| {
                ct.contains(CardType::MONSTER)
                    && ct.contains(CardType::NORMAL)
                    && !ct.contains(CardType::EFFECT)
            })
            .unwrap_or(false);

    let line_spans = split_physical_lines(raw_text, section_span);
    let mut blocks: Vec<Block> = Vec::new();
    let mut effect_index: u8 = 0;
    let mut seen_content_line = false;

    for line_span in line_spans {
        let line_str = line_span.slice(raw_text);
        let trimmed = line_str.trim();

        if trimmed.is_empty() {
            blocks.push(Block::TriviaGap { span: line_span });
            continue;
        }

        let line_tokens = tokenize_psct(trimmed);

        if is_section_header_or_divider(&line_tokens) {
            blocks.push(Block::HeaderMarker {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
            });
            continue;
        }

        if matches!(line_tokens.first().map(|t| t.tok), Some(Token::Star)) || is_normal_monster {
            blocks.push(Block::FlavorOrReminder {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
            });
            if is_normal_monster {
                seen_content_line = true;
            }
            continue;
        }

        // First content line of an Extra Deck monster (or token-classified material line)
        if !is_pendulum_box && !seen_content_line && is_material_line(&line_tokens, card_type) {
            blocks.push(Block::MaterialLine {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
                query: None,
            });
            seen_content_line = true;
            continue;
        }
        seen_content_line = true;

        // Split the line into non-bullet and bullet segments
        let segments = split_line_into_segments(raw_text, line_span);
        for seg in segments {
            match seg {
                LineSegment::Bullet {
                    full_span,
                    marker_span,
                    body_span,
                } => {
                    let parsed = parse_sentence(raw_text, body_span);
                    attach_bullet_to_blocks(
                        &mut blocks,
                        &mut effect_index,
                        full_span,
                        marker_span,
                        parsed,
                    );
                }
                LineSegment::Sentences(sent_spans) => {
                    for sent_span in sent_spans {
                        let sent_str = sent_span.slice(raw_text).trim();
                        if sent_str.is_empty() {
                            blocks.push(Block::TriviaGap { span: sent_span });
                            continue;
                        }

                        let sent_tokens = tokenize_psct(sent_str);
                        match classify_non_effect_sentence(sent_str, &sent_tokens) {
                            Some(NonEffectSentenceKind::FlavorOrReminder) => {
                                blocks.push(Block::FlavorOrReminder {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                });
                            }
                            Some(NonEffectSentenceKind::SummonCondition) => {
                                blocks.push(Block::SummonCondition {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                });
                            }
                            Some(NonEffectSentenceKind::Restriction(kind)) => {
                                blocks.push(Block::RestrictionBlock {
                                    span: sent_span,
                                    kind,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                });
                            }
                            Some(NonEffectSentenceKind::InherentSummon) => {
                                blocks.push(Block::InherentSummon {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    visual_steps: Vec::new(),
                                });
                            }
                            None => {
                                let parsed = parse_sentence(raw_text, sent_span);
                                match should_attach_as_continuation(&sent_tokens, &blocks) {
                                    true => attach_continuation_to_blocks(&mut blocks, parsed),
                                    false => {
                                        effect_index = effect_index.saturating_add(1);
                                        blocks.push(Block::NumberedEffect {
                                            index: effect_index,
                                            span: sent_span,
                                            sentences: vec![parsed],
                                            bullets: Vec::new(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    blocks
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NonEffectSentenceKind {
    FlavorOrReminder,
    SummonCondition,
    Restriction(RestrictionKind),
    InherentSummon,
}

fn classify_non_effect_sentence(
    sent_str: &str,
    tokens: &[SpannedToken<'_>],
) -> Option<NonEffectSentenceKind> {
    if is_parenthetical_reminder(sent_str)
        || matches!(tokens.first().map(|t| t.tok), Some(Token::Star))
    {
        return Some(NonEffectSentenceKind::FlavorOrReminder);
    }
    if is_summon_condition(tokens) {
        return Some(NonEffectSentenceKind::SummonCondition);
    }
    if let Some(kind) = classify_restriction_sentence(tokens) {
        return Some(NonEffectSentenceKind::Restriction(kind));
    }
    if is_inherent_summon(tokens) {
        return Some(NonEffectSentenceKind::InherentSummon);
    }
    None
}

/// Splits `section_span` into physical lines, keeping each line's `\r\n` or `\n` attached to the end of that line.
fn split_physical_lines(raw_text: &str, section_span: Span) -> Vec<Span> {
    let slice = section_span.slice(raw_text);
    let bytes = slice.as_bytes();
    let base = section_span.start;
    let mut lines = Vec::new();
    let mut start = 0usize;

    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            lines.push(Span::new(base + start, base + i + 1));
            start = i + 1;
        }
    }
    if start < bytes.len() {
        lines.push(Span::new(base + start, base + bytes.len()));
    }
    lines
}

fn is_section_header_or_divider(tokens: &[SpannedToken<'_>]) -> bool {
    matches!(
        tokens.first().map(|t| t.tok),
        Some(
            Token::HeaderPendulumEffect
                | Token::HeaderMonsterEffect
                | Token::HeaderFlavorText
                | Token::Divider
        )
    )
}

fn is_material_line(tokens: &[SpannedToken<'_>], card_type: Option<CardType>) -> bool {
    if tokens.is_empty() {
        return false;
    }

    // Material lines never contain top-level `:` or `;` or end with `.`
    if tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon))
    {
        return false;
    }
    if tokens
        .iter()
        .rfind(|t| !t.in_paren)
        .is_some_and(|t| t.tok == Token::Period)
    {
        return false;
    }

    // Top-level `+` (`"Dark Magician" + 1 Dragon monster`)
    if tokens.iter().any(|t| !t.in_paren && t.tok == Token::Plus) {
        return true;
    }

    if card_type.is_some_and(|ct| ct.is_extra_deck()) {
        return true;
    }

    // Heuristic when `card_type` is not supplied (`2 Level 4 monsters`, `2+ Effect Monsters`)
    matches!(
        tokens.first().map(|t| t.tok),
        Some(Token::Number(_) | Token::CountPlus(_))
    ) && tokens.iter().any(|t| {
        matches!(
            t.tok,
            Token::HeadCategory(
                HeadCategory::Monster
                    | HeadCategory::Tuner
                    | HeadCategory::NonTuner
                    | HeadCategory::Card
            )
        )
    })
}

#[derive(Debug)]
enum LineSegment {
    Sentences(Vec<Span>),
    Bullet {
        full_span: Span,
        marker_span: Span,
        body_span: Span,
    },
}

/// Splits a physical line into non-bullet sentence runs and `●` bullet segments using `logos` tokens.
fn split_line_into_segments(raw_text: &str, line_span: Span) -> Vec<LineSegment> {
    let line_str = line_span.slice(raw_text);
    let base = line_span.start;

    if !line_str.contains('●') {
        return vec![LineSegment::Sentences(split_sentences_in_range(
            raw_text, line_span,
        ))];
    }

    let tokens = tokenize_psct(line_str);
    let bullet_positions: Vec<usize> = tokens
        .iter()
        .filter(|t| !t.in_paren && t.tok == Token::Bullet)
        .map(|t| t.span.start)
        .collect();

    if bullet_positions.is_empty() {
        return vec![LineSegment::Sentences(split_sentences_in_range(
            raw_text, line_span,
        ))];
    }

    let mut segments = Vec::new();
    let first_bullet = bullet_positions[0];

    let prefix_str = &line_str[..first_bullet];
    let first_bullet_lead_start = match prefix_str.trim().is_empty() {
        true => 0,
        false => {
            let pre_span = Span::new(base, base + first_bullet);
            segments.push(LineSegment::Sentences(split_sentences_in_range(
                raw_text, pre_span,
            )));
            first_bullet
        }
    };

    for (idx, &b_pos) in bullet_positions.iter().enumerate() {
        let seg_start = match idx {
            0 => first_bullet_lead_start,
            _ => b_pos,
        };
        let seg_end = bullet_positions
            .get(idx + 1)
            .copied()
            .unwrap_or(line_str.len());

        let after_bullet = b_pos + '●'.len_utf8();
        let marker_end = match line_str[after_bullet..seg_end].starts_with(' ') {
            true => after_bullet + 1,
            false => after_bullet,
        };

        segments.push(LineSegment::Bullet {
            full_span: Span::new(base + seg_start, base + seg_end),
            marker_span: Span::new(base + seg_start, base + marker_end),
            body_span: Span::new(base + marker_end, base + seg_end),
        });
    }

    segments
}

/// Splits a non-bullet range `range_span` into contiguous sentence spans,
/// protecting `.` inside `"..."` and `(...)`.
pub fn split_sentences_in_range(raw_text: &str, range_span: Span) -> Vec<Span> {
    if range_span.is_empty() {
        return Vec::new();
    }

    let slice = range_span.slice(raw_text);
    let base = range_span.start;
    let map = ProtectionMap::build(slice);
    let bytes = slice.as_bytes();
    let len = bytes.len();

    let mut sentences = Vec::new();
    let mut cur_start = 0usize;
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        let is_top_period = b == b'.' && !map.is_protected(i) && is_valid_sentence_period(bytes, i);
        let is_paren_sentence_end = b == b')'
            && i >= 1
            && bytes[i - 1] == b'.'
            && is_standalone_paren_sentence(slice, cur_start, i);

        if is_top_period || is_paren_sentence_end {
            let mut end_idx = i + 1;
            if slice[end_idx..].trim().is_empty() {
                end_idx = len;
            }
            sentences.push(Span::new(base + cur_start, base + end_idx));
            cur_start = end_idx;
            i = end_idx;
            continue;
        }
        i += 1;
    }

    if cur_start < len {
        sentences.push(Span::new(base + cur_start, base + len));
    }

    sentences
}

fn is_valid_sentence_period(bytes: &[u8], idx: usize) -> bool {
    if idx + 1 < bytes.len() && bytes[idx + 1] == b'.' {
        return false;
    }
    if idx > 0 && bytes[idx - 1] == b'.' {
        return false;
    }
    match bytes.get(idx + 1) {
        None => true,
        Some(&next) => next.is_ascii_whitespace() || next == b'(' || next == b'"' || next >= 0x80,
    }
}

fn is_standalone_paren_sentence(slice: &str, cur_start: usize, close_paren_idx: usize) -> bool {
    let sub = &slice[cur_start..=close_paren_idx];
    let trimmed = sub.trim_start();
    trimmed.starts_with('(') && trimmed.ends_with(".)")
}

fn is_parenthetical_reminder(trimmed: &str) -> bool {
    trimmed.starts_with('(') && trimmed.ends_with(')')
}

fn is_summon_condition(tokens: &[SpannedToken<'_>]) -> bool {
    let has_clause_sep = tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon));
    if has_clause_sep || tokens.len() < 3 {
        return false;
    }

    // 1. `Cannot be [Normal / Special / ...] Summoned...`
    if tokens[0].slice.eq_ignore_ascii_case("cannot")
        && tokens[1].slice.eq_ignore_ascii_case("be")
        && tokens[2..tokens.len().min(7)].iter().any(|t| {
            t.slice.eq_ignore_ascii_case("summoned")
                || t.slice.eq_ignore_ascii_case("summoned/set")
                || matches!(
                    t.tok,
                    Token::ActionVerb(
                        ActionVerbToken::NormalSummon
                            | ActionVerbToken::SpecialSummon
                            | ActionVerbToken::ExtraSummon
                    )
                )
        })
    {
        return true;
    }

    // 2. `Must [be / first be / either be] ...`
    if tokens[0].slice.eq_ignore_ascii_case("must")
        && (tokens[1].slice.eq_ignore_ascii_case("be")
            || tokens[1].slice.eq_ignore_ascii_case("first")
            || tokens[1].slice.eq_ignore_ascii_case("either"))
    {
        return true;
    }

    // 3. `You can Ritual Summon this card with ...`
    if tokens.len() >= 5
        && tokens[0].slice.eq_ignore_ascii_case("you")
        && tokens[1].slice.eq_ignore_ascii_case("can")
        && tokens[2].tok == Token::ActionVerb(ActionVerbToken::SpecialSummon)
        && tokens[2]
            .slice
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("ritual"))
        && tokens[3].slice.eq_ignore_ascii_case("this")
        && tokens[4].tok == Token::HeadCategory(HeadCategory::Card)
    {
        return true;
    }

    false
}

fn classify_restriction_sentence(tokens: &[SpannedToken<'_>]) -> Option<RestrictionKind> {
    let has_once_per_duel = tokens.iter().any(|t| t.tok == Token::OncePerDuel);
    let has_once_per_turn = tokens.iter().any(|t| {
        matches!(
            t.tok,
            Token::OncePerTurn | Token::EffectPerTurn | Token::PerTurn
        )
    });
    let has_clause_sep = tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon));

    // Token-based classification for `"You can only <verb> ..."` sentences
    if let [first, second, ..] = tokens {
        if first.tok == Token::YouCanOnly {
            if second.slice.eq_ignore_ascii_case("use")
                || second.slice.eq_ignore_ascii_case("gain")
                || second.slice.eq_ignore_ascii_case("apply")
            {
                if has_once_per_duel {
                    return Some(RestrictionKind::OncePerDuel);
                }
                if has_once_per_turn {
                    return Some(RestrictionKind::HardOncePerTurnUse);
                }
            } else if second.slice.eq_ignore_ascii_case("activate") {
                return match has_once_per_duel {
                    true => Some(RestrictionKind::OncePerDuel),
                    false => Some(RestrictionKind::HardOncePerTurnActivate),
                };
            } else if (second.slice.eq_ignore_ascii_case("control") && !has_clause_sep)
                || (matches!(
                    second.tok,
                    Token::ActionVerb(
                        ActionVerbToken::SpecialSummon
                            | ActionVerbToken::ExtraSummon
                            | ActionVerbToken::NormalSummon
                    ) | Token::SubType(_)
                ) && (has_once_per_duel || has_once_per_turn))
            {
                return Some(RestrictionKind::OtherRestriction);
            }
        }
    }

    if !has_clause_sep && tokens.len() >= 4 {
        let has_turn_word = tokens
            .iter()
            .any(|t| t.slice.eq_ignore_ascii_case("turn") || matches!(t.tok, Token::PerTurn));
        // `You cannot ... the turn you activate / Special Summon ...`
        if tokens[0].slice.eq_ignore_ascii_case("you")
            && tokens[1].slice.eq_ignore_ascii_case("cannot")
            && has_turn_word
        {
            return Some(RestrictionKind::OtherRestriction);
        }
        // `[This card] cannot attack the turn ...`
        let starts_cannot_attack = (tokens[0].slice.eq_ignore_ascii_case("cannot")
            && tokens[1].slice.eq_ignore_ascii_case("attack"))
            || (tokens[0].slice.eq_ignore_ascii_case("this")
                && tokens[1].tok == Token::HeadCategory(HeadCategory::Card)
                && tokens[2].slice.eq_ignore_ascii_case("cannot")
                && tokens[3].slice.eq_ignore_ascii_case("attack"));
        if starts_cannot_attack && has_turn_word {
            return Some(RestrictionKind::OtherRestriction);
        }
        // `There can only be 1 "..." on the field.`
        if tokens.len() >= 5
            && tokens[0].slice.eq_ignore_ascii_case("there")
            && tokens[1].slice.eq_ignore_ascii_case("can")
            && tokens[2].slice.eq_ignore_ascii_case("only")
            && tokens[3].slice.eq_ignore_ascii_case("be")
            && tokens[4].tok == Token::Number(1)
        {
            return Some(RestrictionKind::OtherRestriction);
        }
    }

    None
}

fn is_inherent_summon(tokens: &[SpannedToken<'_>]) -> bool {
    // Inherent summons NEVER have a top-level `:` or `;` (they do not start a Chain)
    if tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon))
    {
        return false;
    }

    for idx in 0..tokens.len() {
        let rem = &tokens[idx..];
        // `you can [also] Special/Xyz/Link/Normal Summon[/Set] this card`
        if rem.len() >= 5
            && rem[0].slice.eq_ignore_ascii_case("you")
            && rem[1].slice.eq_ignore_ascii_case("can")
        {
            let verb_idx = match rem[2].slice.eq_ignore_ascii_case("also") {
                true => 3,
                false => 2,
            };
            if rem.len() >= verb_idx + 3
                && matches!(
                    rem[verb_idx].tok,
                    Token::ActionVerb(
                        ActionVerbToken::SpecialSummon
                            | ActionVerbToken::ExtraSummon
                            | ActionVerbToken::NormalSummon
                    )
                )
                && rem[verb_idx + 1].slice.eq_ignore_ascii_case("this")
                && rem[verb_idx + 2].tok == Token::HeadCategory(HeadCategory::Card)
            {
                return true;
            }
        }
    }

    // `This card can also be Xyz/Special Summoned ...`
    if tokens.len() >= 6
        && tokens[0].slice.eq_ignore_ascii_case("this")
        && tokens[1].tok == Token::HeadCategory(HeadCategory::Card)
        && tokens[2].slice.eq_ignore_ascii_case("can")
        && tokens[3].slice.eq_ignore_ascii_case("also")
        && tokens[4].slice.eq_ignore_ascii_case("be")
    {
        return true;
    }

    false
}

/// Checks whether `tokens` is a continuation sentence that belongs to the
/// immediately preceding `Block::NumberedEffect` or `Block::InherentSummon`
/// rather than starting a new `① ② ③` effect.
fn should_attach_as_continuation(tokens: &[SpannedToken<'_>], blocks: &[Block]) -> bool {
    let last_non_trivia = blocks
        .iter()
        .rev()
        .find(|b| !matches!(b, Block::TriviaGap { .. }));
    match last_non_trivia {
        Some(Block::NumberedEffect { bullets, .. }) if bullets.is_empty() => {}
        Some(Block::InherentSummon { .. }) => {}
        _ => return false,
    }

    if tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon))
    {
        return false;
    }

    match tokens {
        [t0, t1, t2, ..]
            if t0.slice.eq_ignore_ascii_case("if")
                && t1.slice.eq_ignore_ascii_case("you")
                && (t2.slice.eq_ignore_ascii_case("do")
                    || t2.slice.eq_ignore_ascii_case("did")) =>
        {
            true
        }
        [t0, t1, t2, ..]
            if t0.slice.eq_ignore_ascii_case("if")
                && ((t1.slice.eq_ignore_ascii_case("it")
                    && t2.slice.eq_ignore_ascii_case("is"))
                    || (t1.slice.eq_ignore_ascii_case("they")
                        && t2.slice.eq_ignore_ascii_case("are"))
                    || (t1.slice.eq_ignore_ascii_case("summoned")
                        && t2.slice.eq_ignore_ascii_case("this"))) =>
        {
            true
        }
        [t0, t1, ..]
            if (t0.slice.eq_ignore_ascii_case("its") || t0.slice.eq_ignore_ascii_case("their"))
                && (t1.tok == Token::SubType(SubTypeToken::Effect)
                    || t1.slice.eq_ignore_ascii_case("effects")
                    || t1.slice.eq_ignore_ascii_case("effect(s)")) =>
        {
            true
        }
        [t0, t1, t2, ..]
            if (t0.slice.eq_ignore_ascii_case("it") || t0.slice.eq_ignore_ascii_case("they"))
                && t1.slice.eq_ignore_ascii_case("cannot")
                && t2.slice.eq_ignore_ascii_case("attack") =>
        {
            true
        }
        [t0, t1, t2, t3, ..]
            if t0.slice.eq_ignore_ascii_case("this")
                && t1.tok == Token::HeadCategory(HeadCategory::Card)
                && t2.slice.eq_ignore_ascii_case("cannot")
                && t3.slice.eq_ignore_ascii_case("attack") =>
        {
            true
        }
        [t0, t1, ..] if t0.slice.eq_ignore_ascii_case("also") && t1.tok == Token::Comma => true,
        [t0, t1, t2, t3, ..]
            if t0.slice.eq_ignore_ascii_case("for")
                && t1.slice.eq_ignore_ascii_case("the")
                && t2.slice.eq_ignore_ascii_case("rest")
                && t3.slice.eq_ignore_ascii_case("of") =>
        {
            true
        }
        [t0, t1, t2, t3, ..]
            if t0.slice.eq_ignore_ascii_case("until")
                && t1.slice.eq_ignore_ascii_case("the")
                && t2.slice.eq_ignore_ascii_case("end")
                && t3.slice.eq_ignore_ascii_case("of") =>
        {
            true
        }
        [t0, t1, ..]
            if matches!(
                t0.tok,
                Token::ActionVerb(
                    ActionVerbToken::Destroy | ActionVerbToken::Banish | ActionVerbToken::Shuffle
                )
            ) && (t1.slice.eq_ignore_ascii_case("it")
                || t1.slice.eq_ignore_ascii_case("them")) =>
        {
            true
        }
        [t0, t1, t2, ..]
            if (t0.slice.eq_ignore_ascii_case("these")
                || t0.slice.eq_ignore_ascii_case("this"))
                && (t1.slice.eq_ignore_ascii_case("tokens")
                    || t1.slice.eq_ignore_ascii_case("token"))
                && t2.slice.eq_ignore_ascii_case("cannot") =>
        {
            true
        }
        [t0, t1, t2, t3, ..]
            if t0.slice.eq_ignore_ascii_case("it")
                && t1.slice.eq_ignore_ascii_case("is")
                && t2.slice.eq_ignore_ascii_case("treated")
                && t3.slice.eq_ignore_ascii_case("as") =>
        {
            true
        }
        _ => false,
    }
}

fn attach_continuation_to_blocks(blocks: &mut Vec<Block>, mut parsed: ParsedSentence) {
    if let Some(&Block::TriviaGap { span: gap_span }) = blocks.last() {
        blocks.pop();
        parsed.leading_trivia = Span::new(gap_span.start, parsed.leading_trivia.end);
        parsed.span = Span::new(gap_span.start, parsed.span.end);
    }

    match blocks.last_mut() {
        Some(Block::NumberedEffect {
            span, sentences, ..
        }) => {
            span.end = parsed.span.end;
            sentences.push(parsed);
        }
        Some(Block::InherentSummon { span, leaves, .. }) => {
            span.end = parsed.span.end;
            *leaves = vec![AnnotatedSpan {
                span: *span,
                entity: EntitySpan::PlainText,
            }];
        }
        _ => {}
    }
}

fn attach_bullet_to_blocks(
    blocks: &mut Vec<Block>,
    effect_index: &mut u8,
    mut full_span: Span,
    mut marker_span: Span,
    parsed: ParsedSentence,
) {
    if let Some(&Block::TriviaGap { span: gap_span }) = blocks.last() {
        if matches!(
            blocks.get(blocks.len().saturating_sub(2)),
            Some(Block::NumberedEffect { .. })
        ) {
            blocks.pop();
            full_span.start = gap_span.start;
            marker_span.start = gap_span.start;
        }
    }

    if !matches!(blocks.last(), Some(Block::NumberedEffect { .. })) {
        *effect_index = effect_index.saturating_add(1);
        blocks.push(Block::NumberedEffect {
            index: *effect_index,
            span: Span::new(full_span.start, full_span.start),
            sentences: Vec::new(),
            bullets: Vec::new(),
        });
    }

    if let Some(Block::NumberedEffect { span, bullets, .. }) = blocks.last_mut() {
        span.end = full_span.end;
        bullets.push(ModalBullet {
            span: full_span,
            leading_trivia_and_marker: marker_span,
            sentence: parsed,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_periods_inside_quotes_without_false_breaks() {
        let text = r#"If "D.D. Crow" or "B.E.S. Big Core" is on the field: You can add 1 "U.A. Stadium" from your Deck to your hand. You can only use this effect of "D.D. Test" once per turn."#;
        let (_, blocks) = split_card_text(text, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::NumberedEffect { index: 1, .. }));
        assert!(matches!(
            blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnUse,
                ..
            }
        ));
    }

    #[test]
    fn distinguishes_inherent_vs_activated_summon() {
        let cyber_dragon =
            "If only your opponent controls a monster, you can Special Summon this card (from your hand).";
        let (_, blocks) = split_card_text(cyber_dragon, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(blocks.len(), 1);
        assert!(matches!(blocks[0], Block::InherentSummon { .. }));
    }

    #[test]
    fn groups_continuation_sentences_and_bullets() {
        let text = "Activate 1 of these effects;\n● Special Summon 1 monster from your GY. Its effects are negated.\n● Draw 1 card.";
        let (_, blocks) = split_card_text(text, Some(CardType::SPELL));
        assert_eq!(blocks.len(), 1);
        if let Block::NumberedEffect { index, bullets, .. } = &blocks[0] {
            assert_eq!(*index, 1);
            assert_eq!(bullets.len(), 2);
        } else {
            panic!("Expected NumberedEffect");
        }
    }

    #[test]
    fn classifies_restrictions_and_footnotes_on_fenrir_ash_branded_prosperity() {
        // 1. Kashtira Fenrir: InherentSummon + OPT RestrictionBlock + ① + ②
        let fenrir = "If you control no monsters, you can Special Summon this card (from your hand). You can only use each of the following effects of \"Kashtira Fenrir\" once per turn. During your Main Phase: You can add 1 \"Kashtira\" monster from your Deck to your hand. When this card declares an attack, or if your opponent activates a monster effect (except during the Damage Step): You can target 1 face-up card your opponent controls; banish it, face-down.";
        let (_, fenrir_blocks) =
            split_card_text(fenrir, Some(CardType::MONSTER | CardType::EFFECT));
        assert_eq!(fenrir_blocks.len(), 4);
        assert!(matches!(fenrir_blocks[0], Block::InherentSummon { .. }));
        assert!(matches!(
            fenrir_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnUse,
                ..
            }
        ));
        assert!(matches!(
            fenrir_blocks[2],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            fenrir_blocks[3],
            Block::NumberedEffect { index: 2, .. }
        ));

        // 2. Ash Blossom & Joyous Spring: ① with 3 bullets + OPT RestrictionBlock + TriviaGap + FlavorOrReminder footnote
        let ash = "When a card or effect is activated that includes any of these effects (Quick Effect): You can discard this card; negate that effect.\n● Add a card(s) from the Deck to the hand.\n● Special Summon a Monster Card(s) from the Deck.\n● Send a card(s) from the Deck to the GY.\nYou can only use this effect of \"Ash Blossom & Joyous Spring\" once per turn.\n\n* The above text is unofficial and describes the card's functionality in the OCG.";
        let (_, ash_blocks) = split_card_text(
            ash,
            Some(CardType::MONSTER | CardType::EFFECT | CardType::TUNER),
        );
        let ash_numbered: Vec<_> = ash_blocks
            .iter()
            .filter(|b| matches!(b, Block::NumberedEffect { .. }))
            .collect();
        assert_eq!(ash_numbered.len(), 1);
        assert!(matches!(
            ash_blocks.last(),
            Some(Block::FlavorOrReminder { .. })
        ));

        // 3. Branded Fusion: ① + turn-wide lock RestrictionBlock + OPT RestrictionBlock
        let branded = "Fusion Summon 1 Fusion Monster that mentions \"Fallen of Albaz\" as material from your Extra Deck, using 2 monsters from your hand, Deck, or field as Fusion Material. You cannot Special Summon monsters from the Extra Deck, except Fusion Monsters, the turn you activate this card. You can only activate 1 \"Branded Fusion\" per turn.";
        let (_, branded_blocks) = split_card_text(branded, Some(CardType::SPELL));
        assert_eq!(branded_blocks.len(), 3);
        assert!(matches!(
            branded_blocks[0],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            branded_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::OtherRestriction,
                ..
            }
        ));
        assert!(matches!(
            branded_blocks[2],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnActivate,
                ..
            }
        ));

        // 4. Pot of Prosperity: ① + OPT RestrictionBlock + turn-wide draw lock RestrictionBlock
        let prosperity = "Banish 3 or 6 cards of your choice from your Extra Deck, face-down; for the rest of this turn after this card resolves, any damage your opponent takes is halved, also excavate cards from the top of your Deck equal to the number of cards banished, add 1 excavated card to your hand, place the rest on the bottom of your Deck in any order. You can only activate 1 \"Pot of Prosperity\" per turn. You cannot draw cards by card effects the turn you activate this card.";
        let (_, prosp_blocks) = split_card_text(prosperity, Some(CardType::SPELL));
        assert_eq!(prosp_blocks.len(), 3);
        assert!(matches!(
            prosp_blocks[0],
            Block::NumberedEffect { index: 1, .. }
        ));
        assert!(matches!(
            prosp_blocks[1],
            Block::RestrictionBlock {
                kind: RestrictionKind::HardOncePerTurnActivate,
                ..
            }
        ));
        assert!(matches!(
            prosp_blocks[2],
            Block::RestrictionBlock {
                kind: RestrictionKind::OtherRestriction,
                ..
            }
        ));

        // 5. Qliphort Scout (Pendulum Normal Monster): Pendulum box has ① NumberedEffect,
        //    Monster box with "C:\\sophia\\zefra.exe" flavor text has zero NumberedEffect blocks
        let qliphort_scout = "[ Pendulum Effect ]\nOnce per turn: You can pay 800 LP; add 1 \"Qli\" card from your Deck to your hand, except \"Qliphort Scout\".\n----------------------------------------\n[ Flavor Text ]\nBooting up in Replica Mode…\nAn error has occurred when executing C:\\sophia\\zefra.exe\nUnknown publisher.\nAllow C:\\tierra\\qliphort.exe ? <Y/N>...[Y]\nBooting in Autonomy Mode…";
        let (pend_blocks, monster_blocks) = split_card_text(
            qliphort_scout,
            Some(CardType::MONSTER | CardType::NORMAL | CardType::PENDULUM),
        );
        assert!(pend_blocks
            .iter()
            .any(|b| matches!(b, Block::NumberedEffect { index: 1, .. })));
        assert!(!monster_blocks
            .iter()
            .any(|b| matches!(b, Block::NumberedEffect { .. })));
        assert!(monster_blocks
            .iter()
            .filter(|b| !matches!(b, Block::HeaderMarker { .. } | Block::TriviaGap { .. }))
            .all(|b| matches!(b, Block::FlavorOrReminder { .. })));
    }
}
