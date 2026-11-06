use crate::lexer::{
    format_clause_summary_label, is_active_tribute_verb_at, slice_tokens_in_span, tokenize_psct,
    ActionVerbToken, ClauseTokenView, HeadCategory, ProtectionMap, SpannedToken, SubTypeToken,
    Token,
};
use crate::parser::parse_sentence_with_tokens;
use crate::types::{
    AnnotatedSpan, Block, CardType, EntitySpan, ModalBullet, ParsedSentence, RestrictionKind, Span,
};

/// Splits raw card text into `(pendulum_blocks, monster_blocks)` in Pass 1.
pub fn split_card_text(raw_text: &str, card_type: Option<CardType>) -> (Vec<Block>, Vec<Block>) {
    if raw_text.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let all_tokens = tokenize_psct(raw_text);
    split_card_text_with_tokens(raw_text, &all_tokens, card_type)
}

pub(crate) fn split_card_text_with_tokens(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    card_type: Option<CardType>,
) -> (Vec<Block>, Vec<Block>) {
    if raw_text.is_empty() {
        return (Vec::new(), Vec::new());
    }

    match detect_pendulum_split(raw_text, all_tokens) {
        Some((pend_span, monster_span)) => {
            let pend_blocks = split_section(raw_text, all_tokens, pend_span, card_type, true);
            let monster_blocks =
                split_section(raw_text, all_tokens, monster_span, card_type, false);
            (pend_blocks, monster_blocks)
        }
        None => {
            let monster_blocks = split_section(
                raw_text,
                all_tokens,
                Span::new(0, raw_text.len()),
                card_type,
                false,
            );
            (Vec::new(), monster_blocks)
        }
    }
}

/// Detects `[ Pendulum Effect ]` ... `[ Monster Effect ]` / `[ Flavor Text ]` sections
/// using `logos` section header tokens, returning contiguous `(pendulum_span, monster_span)` covering `0..raw_text.len()`.
fn detect_pendulum_split(raw_text: &str, tokens: &[SpannedToken<'_>]) -> Option<(Span, Span)> {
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
    all_tokens: &[SpannedToken<'_>],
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

        let line_tokens = slice_tokens_in_span(all_tokens, line_span);

        if is_section_header_or_divider(line_tokens) {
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
                is_always_treated_as_rule: false,
            });
            if is_normal_monster {
                seen_content_line = true;
            }
            continue;
        }

        // First content line of an Extra Deck monster (or token-classified material line)
        if !is_pendulum_box && !seen_content_line && is_material_line(line_tokens, card_type) {
            let mat_view = ClauseTokenView::from_tokens(line_tokens);
            let uses_opponent_field_as_material =
                mat_view.has_seq(&["opponent", "controls"]) && mat_view.has_word("material");
            blocks.push(Block::MaterialLine {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
                query: None,
                uses_opponent_field_as_material,
            });
            seen_content_line = true;
            continue;
        }
        seen_content_line = true;

        // Split the line into non-bullet and bullet segments
        let segments = split_line_into_segments(raw_text, line_tokens, line_span);
        for seg in segments {
            match seg {
                LineSegment::Bullet {
                    full_span,
                    marker_span,
                    body_span,
                } => {
                    let sent_spans = split_sentences_in_range(raw_text, body_span);
                    let (parsed, trailing) = match sent_spans.split_first() {
                        Some((&first_span, rest)) => {
                            let first_sent =
                                parse_sentence_with_tokens(raw_text, first_span, all_tokens);
                            let rest_sents = rest
                                .iter()
                                .map(|&sp| parse_sentence_with_tokens(raw_text, sp, all_tokens))
                                .collect();
                            (first_sent, rest_sents)
                        }
                        None => (
                            parse_sentence_with_tokens(raw_text, body_span, all_tokens),
                            Vec::new(),
                        ),
                    };
                    attach_bullet_to_blocks(
                        raw_text,
                        all_tokens,
                        &mut blocks,
                        &mut effect_index,
                        ModalBullet {
                            span: full_span,
                            leading_trivia_and_marker: marker_span,
                            sentence: parsed,
                            trailing_sentences: trailing,
                        },
                    );
                }
                LineSegment::Sentences(sent_spans) => {
                    for sent_span in sent_spans {
                        let sent_str = sent_span.slice(raw_text).trim();
                        if sent_str.is_empty() {
                            blocks.push(Block::TriviaGap { span: sent_span });
                            continue;
                        }

                        let sent_tokens = slice_tokens_in_span(all_tokens, sent_span);
                        let has_prior_effect_or_summon = blocks.iter().any(|b| {
                            matches!(
                                b,
                                Block::NumberedEffect { .. }
                                    | Block::InherentSummon { .. }
                                    | Block::SummonCondition { .. }
                            )
                        });
                        match classify_non_effect_sentence(
                            sent_str,
                            sent_tokens,
                            has_prior_effect_or_summon,
                        ) {
                            Some(NonEffectSentenceKind::FlavorOrReminder) => {
                                let rem_view = ClauseTokenView::from_tokens(sent_tokens);
                                let is_always_treated_as_rule =
                                    rem_view.has_seq(&["always", "treated", "as"]);
                                blocks.push(Block::FlavorOrReminder {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    is_always_treated_as_rule,
                                });
                            }
                            Some(NonEffectSentenceKind::SummonCondition) => {
                                let sc_view = ClauseTokenView::from_tokens_with_parens(sent_tokens);
                                let is_with_external_only = sc_view.has_any_seq(&[
                                    &["with", "the", "effect", "of"],
                                    &["with", "a", "\""],
                                    &["with", "\""],
                                ]) && !sc_view
                                    .has_seq(&["equipped", "with"]);
                                let first_summon_pos = sent_tokens
                                    .iter()
                                    .position(|t| {
                                        !t.in_paren
                                            && (matches!(
                                                t.tok,
                                                Token::ActionVerb(
                                                    ActionVerbToken::SpecialSummon
                                                        | ActionVerbToken::ExtraSummon
                                                        | ActionVerbToken::NormalSummon
                                                )
                                            ) || t.is_any_word(&["summon", "summoned"]))
                                    })
                                    .unwrap_or(0);
                                let cannot_pos = sent_tokens[first_summon_pos..]
                                    .iter()
                                    .position(|t| !t.in_paren && t.is_word("cannot"))
                                    .map(|rel| first_summon_pos + rel)
                                    .unwrap_or(sent_tokens.len());
                                let proc_slice = &sent_tokens[first_summon_pos..cannot_pos];
                                let has_by_proc = proc_slice.iter().enumerate().any(|(idx, t)| {
                                    !t.in_paren
                                        && t.is_word("by")
                                        && !proc_slice.get(idx + 1).is_some_and(|n| {
                                            n.is_any_word(&[
                                                "other", "battle", "card", "a", "an", "its", "the",
                                            ]) || n.tok == Token::Quoted
                                        })
                                });
                                let has_while_or_using_proc = !is_with_external_only
                                    && proc_slice.iter().any(|t| {
                                        !t.in_paren
                                            && (t.is_any_word(&[
                                                "while", "without", "during", "if", "when",
                                                "unless",
                                            ]) || t.tok == Token::Using)
                                    });
                                let has_inherent_summon_proc = sc_view.starts_with_seq(&["must"])
                                    && (has_by_proc || has_while_or_using_proc);
                                let (
                                    tributes_opponent_monsters,
                                    summons_from_gy_or_banished,
                                    has_self_lock,
                                    procedure_summary,
                                ) = if has_inherent_summon_proc {
                                    parse_inherent_summon_semantics(sent_str, sent_tokens)
                                } else {
                                    (
                                        tributes_or_uses_opponent_monsters(sent_tokens, &sc_view),
                                        false,
                                        sc_view.has_seq(&["you", "cannot"]),
                                        String::new(),
                                    )
                                };
                                blocks.push(Block::SummonCondition {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    has_inherent_summon_proc,
                                    tributes_opponent_monsters,
                                    summons_from_gy_or_banished,
                                    has_self_lock,
                                    procedure_summary,
                                    visual_steps: Vec::new(),
                                });
                            }
                            Some(NonEffectSentenceKind::Restriction(kind)) => {
                                let r_view = ClauseTokenView::from_tokens(sent_tokens);
                                let is_self_lock = r_view.has_seq(&["you", "cannot"])
                                    || r_view.has_seq(&["cannot", "attack"])
                                    || r_view.has_seq(&["cannot", "declare", "an", "attack"])
                                    || r_view.has_seq(&["cannot", "be", "used", "as"]);
                                blocks.push(Block::RestrictionBlock {
                                    span: sent_span,
                                    kind,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    is_self_lock,
                                });
                            }
                            Some(NonEffectSentenceKind::InherentSummon) => {
                                let (
                                    tributes_opponent_monsters,
                                    summons_from_gy_or_banished,
                                    has_self_lock,
                                    procedure_summary,
                                ) = parse_inherent_summon_semantics(sent_str, sent_tokens);
                                blocks.push(Block::InherentSummon {
                                    span: sent_span,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    visual_steps: Vec::new(),
                                    tributes_opponent_monsters,
                                    summons_from_gy_or_banished,
                                    has_self_lock,
                                    procedure_summary,
                                });
                            }
                            None => {
                                let parsed =
                                    parse_sentence_with_tokens(raw_text, sent_span, all_tokens);
                                match should_attach_as_continuation(sent_tokens, &parsed, &blocks) {
                                    true => attach_continuation_to_blocks(
                                        raw_text,
                                        all_tokens,
                                        &mut blocks,
                                        parsed,
                                    ),
                                    false => {
                                        effect_index = effect_index.saturating_add(1);
                                        blocks.push(Block::NumberedEffect {
                                            index: effect_index,
                                            span: sent_span,
                                            sentences: vec![parsed],
                                            bullets: Vec::new(),
                                            trailing_sentences: Vec::new(),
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
    has_prior_effect_or_summon: bool,
) -> Option<NonEffectSentenceKind> {
    if is_parenthetical_reminder(sent_str)
        || matches!(tokens.first().map(|t| t.tok), Some(Token::Star))
    {
        return Some(NonEffectSentenceKind::FlavorOrReminder);
    }
    if is_summon_condition(tokens) {
        return Some(NonEffectSentenceKind::SummonCondition);
    }
    if let Some(kind) = classify_restriction_sentence(tokens, has_prior_effect_or_summon) {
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
fn split_line_into_segments(
    raw_text: &str,
    line_tokens: &[SpannedToken<'_>],
    line_span: Span,
) -> Vec<LineSegment> {
    let line_str = line_span.slice(raw_text);
    let base = line_span.start;

    if !line_str.contains('●') {
        return vec![LineSegment::Sentences(split_sentences_in_range(
            raw_text, line_span,
        ))];
    }

    let bullet_positions: Vec<usize> = line_tokens
        .iter()
        .filter(|t| !t.in_paren && t.tok == Token::Bullet)
        .map(|t| t.span.start.saturating_sub(base))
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
    if idx >= 2 && bytes[idx - 2] == b'.' && bytes[idx - 1].is_ascii_alphabetic() {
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

fn classify_restriction_sentence(
    tokens: &[SpannedToken<'_>],
    has_prior_effect_or_summon: bool,
) -> Option<RestrictionKind> {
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
            && (has_prior_effect_or_summon
                || ClauseTokenView::from_tokens(tokens).has_seq(&["the", "turn", "you"]))
        {
            return Some(RestrictionKind::OtherRestriction);
        }
        // `[This card] cannot [declare an] attack the turn ...`
        let starts_cannot_attack = (tokens[0].slice.eq_ignore_ascii_case("cannot")
            && (tokens[1].slice.eq_ignore_ascii_case("attack")
                || (tokens.len() >= 4
                    && tokens[1].slice.eq_ignore_ascii_case("declare")
                    && tokens[2].slice.eq_ignore_ascii_case("an")
                    && tokens[3].slice.eq_ignore_ascii_case("attack"))))
            || (tokens[0].slice.eq_ignore_ascii_case("this")
                && tokens[1].tok == Token::HeadCategory(HeadCategory::Card)
                && tokens[2].slice.eq_ignore_ascii_case("cannot")
                && (tokens[3].slice.eq_ignore_ascii_case("attack")
                    || (tokens.len() >= 6
                        && tokens[3].slice.eq_ignore_ascii_case("declare")
                        && tokens[4].slice.eq_ignore_ascii_case("an")
                        && tokens[5].slice.eq_ignore_ascii_case("attack"))));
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
        let view = ClauseTokenView::from_tokens(tokens);
        // Passive HOPT (`The/Each/This effect of "..." can only be used/activated once per turn.`)
        if (has_once_per_turn || has_once_per_duel)
            && view.has_any_seq(&[
                &["can", "only", "be", "used"],
                &["can", "only", "be", "activated"],
            ])
        {
            if has_once_per_duel {
                return Some(RestrictionKind::OncePerDuel);
            }
            if view.has_seq(&["can", "only", "be", "activated"]) {
                return Some(RestrictionKind::HardOncePerTurnActivate);
            }
            return Some(RestrictionKind::HardOncePerTurnUse);
        }
        // `[This card] cannot be used as [Fusion/Synchro/Xyz/Link] Material...`
        let starts_cannot_or_this_card_cannot = tokens[0].is_word("cannot")
            || (tokens[0].is_word("this")
                && matches!(tokens[1].tok, Token::HeadCategory(_))
                && tokens[2].is_word("cannot"));
        if starts_cannot_or_this_card_cannot
            && view.has_any_seq(&[
                &["cannot", "be", "used", "as"],
                &["nor", "used", "as", "material"],
            ])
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

    // `Requires 3 Tributes from either side of the field to Normal Summon ...` (Sphere Mode)
    if tokens.first().is_some_and(|t| t.is_word("requires"))
        && tokens
            .iter()
            .any(|t| t.tok == Token::HeadCategory(HeadCategory::Tribute))
        && tokens
            .iter()
            .any(|t| t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon))
    {
        return true;
    }

    for idx in 0..tokens.len() {
        let rem = &tokens[idx..];
        // `you can [also] Special/Xyz/Link/Normal Summon[/Set] this card` OR `you can also Xyz/Special/Link Summon "<Name>"`
        if rem.len() >= 4
            && rem[0].slice.eq_ignore_ascii_case("you")
            && rem[1].slice.eq_ignore_ascii_case("can")
        {
            let is_also = rem[2].slice.eq_ignore_ascii_case("also");
            let verb_idx = match is_also {
                true => 3,
                false => 2,
            };
            if rem.len() > verb_idx + 1
                && matches!(
                    rem[verb_idx].tok,
                    Token::ActionVerb(
                        ActionVerbToken::SpecialSummon
                            | ActionVerbToken::ExtraSummon
                            | ActionVerbToken::NormalSummon
                    )
                )
            {
                if rem.len() >= verb_idx + 3
                    && rem[verb_idx + 1].slice.eq_ignore_ascii_case("this")
                    && rem[verb_idx + 2].tok == Token::HeadCategory(HeadCategory::Card)
                {
                    return true;
                }
                if is_also && rem[verb_idx + 1].tok == Token::Quoted {
                    return true;
                }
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
fn should_attach_as_continuation(
    tokens: &[SpannedToken<'_>],
    parsed: &ParsedSentence,
    blocks: &[Block],
) -> bool {
    let last_non_trivia = blocks.iter().rev().find(|b| {
        !matches!(b, Block::TriviaGap { .. } | Block::RestrictionBlock { .. })
            && !matches!(
                b,
                Block::FlavorOrReminder {
                    is_always_treated_as_rule: false,
                    ..
                }
            )
    });
    let view = ClauseTokenView::from_tokens(tokens);
    let is_in_response_to = (view.has_word("cannot")
        || view.has_seq(&["neither", "player", "can"]))
        && (view.has_seq(&["in", "response", "to"])
            || view.has_seq(&["when", "that", "monster", "is"]));

    match last_non_trivia {
        Some(Block::NumberedEffect {
            sentences, bullets, ..
        }) => {
            // If the preceding NumberedEffect only holds a leading Trap hand/Set activation condition
            // (e.g., Dominus Impulse, Dominus Purge, Dominus Spark, Artmage Impasto) or a pre-PSCT
            // "Activate only when/if..." / "To activate this card..." sentence, attach the main effect to it!
            if bullets.is_empty()
                && !sentences.is_empty()
                && (sentences.iter().all(|s| {
                    s.is_trap_hand_activation
                        || s.is_trap_set_turn_activation
                        || (!s.is_activated()
                            && (s.resolution.summary_label.starts_with("Activate only ")
                                || s.resolution
                                    .summary_label
                                    .starts_with("To activate this card")))
                }) || (sentences.iter().any(|s| {
                    s.cost_or_target
                        .as_ref()
                        .is_some_and(|c| c.is_modal_preamble || c.is_sequential_bullet_preamble)
                        || s.resolution.is_modal_preamble
                        || s.resolution.is_sequential_bullet_preamble
                }) && !parsed.is_activated()
                    && view.has_any_seq(&[
                        &["activate", "both"],
                        &["activate", "up", "to"],
                        &["apply", "both"],
                        &["resolve", "in", "sequence"],
                        &["in", "sequence"],
                    ])))
            {
                return true;
            }
            if !bullets.is_empty()
                && !(parsed.is_trap_hand_activation
                    || parsed.is_trap_set_turn_activation
                    || is_in_response_to)
            {
                return false;
            }
        }
        Some(Block::InherentSummon { .. }) => {}
        _ => return false,
    }

    if parsed.is_trap_hand_activation
        || parsed.is_trap_set_turn_activation
        || parsed.is_quick_effect_continuation
    {
        return true;
    }

    if tokens
        .iter()
        .any(|t| !t.in_paren && matches!(t.tok, Token::Colon | Token::Semicolon))
    {
        return false;
    }

    if is_in_response_to {
        return true;
    }

    if view.starts_with_seq(&[
        "this", "card", "must", "be", "face-up", "on", "the", "field", "to",
    ]) || view.starts_with_seq(&["after", "this", "effect", "resolves"])
        || view.starts_with_seq(&["after", "that"])
        || view.starts_with_seq(&["after", "activation"])
        || view.has_any_seq(&[
            &["after", "activation"],
            &["after", "this", "card's", "activation"],
        ])
        || view.starts_with_seq(&["if", "you", "activated", "this", "card"])
        || view.starts_with_seq(&["when", "it", "leaves", "the", "field"])
        || view.starts_with_seq(&["when", "they", "leave", "the", "field"])
        || view.starts_with_seq(&[
            "when", "this", "card", "leaves", "the", "field", ",", "destroy",
        ])
        || view.starts_with_seq(&[
            "when", "this", "card", "leaves", "the", "field", ",", "banish",
        ])
        || view.starts_with_seq(&[
            "when", "this", "card", "leaves", "the", "field", "destroy", "that",
        ])
        || view.starts_with_seq(&[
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
        || view.starts_with_seq(&[
            "when",
            "that",
            "target",
            "is",
            "destroyed",
            ",",
            "destroy",
            "this",
            "card",
        ])
        || view.starts_with_seq(&[
            "when", "that", "monster", "leaves", "the", "field", ",", "destroy", "this", "card",
        ])
        || view.starts_with_seq(&[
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
        || view.starts_with_seq(&[
            "when", "the", "equipped", "monster", "leaves", "the", "field", ",", "destroy", "this",
            "card",
        ])
        || view.starts_with_seq(&["if", "set"])
        || view.starts_with_seq(&["the", "set"])
        || view.starts_with_seq(&["that", "set"])
        || view.starts_with_seq(&["those", "set"])
        || view.has_any_seq(&[
            &["can", "be", "activated", "this", "turn"],
            &["activate", "it", "the", "turn", "it", "was", "set"],
        ])
        || view.starts_with_seq(&["these", "changes"])
        || view.starts_with_seq(&["these", "effects"])
        || view.starts_with_seq(&["those", "effects"])
        || view.starts_with_seq(&["while", "that", "token"])
        || view.starts_with_seq(&["while", "this", "token"])
        || view.starts_with_seq(&["while", "these", "tokens"])
        || view.starts_with_seq(&["while", "those", "tokens"])
        || view.starts_with_seq(&["your", "other", "monsters", "cannot", "attack"])
        || view.starts_with_seq(&["other", "monsters", "you", "control", "cannot", "attack"])
        || view.starts_with_seq(&["other", "monsters", "cannot", "attack"])
        || (tokens.first().is_some_and(|t| t.is_word("only"))
            && view.has_seq(&["using", "this", "effect"]))
        || view.starts_with_seq(&["you", "must", "also"])
        || view.starts_with_seq(&["when", "you", "do"])
        || view.starts_with_seq(&["when", "summoned", "this", "way"])
        || view.starts_with_seq(&["when", "it", "is"])
        || view.starts_with_seq(&["when", "they", "are"])
        || view.starts_with_seq(&["for", "each", "chosen"])
        || view.starts_with_seq(&["for", "each", "targeted"])
        || view.starts_with_seq(&["for", "each", "excavated"])
        || view.starts_with_seq(&["for", "each", "revealed"])
        || (view.starts_with_seq(&["if", "this", "card", "was"])
            && view.has_any_seq(&[
                &["this", "way"],
                &["by", "this", "effect"],
                &["equipped", "with", "this"],
            ]))
        || (view.starts_with_seq(&["if", "summoning"]) && view.has_seq(&["this", "way"]))
        || (view.starts_with_seq(&["if", "you"])
            && view.has_any_seq(&[
                &["this", "way"],
                &["you", "cannot"],
                &["to", "activate", "this"],
                &["by", "this", "effect"],
                &["at", "activation"],
                &["at", "resolution"],
                &["when", "this", "effect", "is", "activated"],
                &["when", "this", "card", "is", "activated"],
                &["as", "material"],
                &["as", "fusion", "material"],
                &["as", "synchro", "material"],
                &["as", "xyz", "material"],
                &["as", "link", "material"],
            ]))
        || (tokens.first().is_some_and(|t| {
            matches!(t.tok, Token::HeadCategory(_)) || t.is_any_word(&["a", "any"])
        }) && view.has_any_seq(&[
            &["by", "this", "effect"],
            &["by", "this", "card's", "effect"],
            &["by", "this", "card's", "effects"],
        ]))
        || (view.has_word("must")
            && view.has_any_seq(&[
                &["to", "activate", "and", "to", "resolve"],
                &["to", "activate", "and", "resolve"],
            ]))
        || view.starts_with_seq(&["this", "card", "cannot", "declare", "an", "attack"])
        || view.starts_with_seq(&["this", "card", "cannot", "attack", "the", "turn"])
        || (view.starts_with_seq(&["during", "the", "end", "phase"])
            && (view.has_any_seq(&[
                &["by", "this", "effect"],
                &["that", "monster"],
                &["those", "monsters"],
                &["this", "turn"],
            ]) || view
                .starts_with_seq(&["during", "the", "end", "phase", "of", "this", "turn"])))
    {
        return true;
    }

    match tokens {
        // Discourse connectives (`Otherwise, ...`, `Then, ...`, `Then ...`, `Also, ...`, `However, ...`)
        [t0, ..] if t0.is_any_word(&["otherwise", "then", "however"]) => true,
        [t0, t1, ..] if t0.slice.eq_ignore_ascii_case("also") && t1.tok == Token::Comma => true,

        // Conditional continuations (`If you do/did/cannot`, `If it is`, `If they are`, `If Summoned this way`)
        [t0, t1, t2, ..]
            if t0.slice.eq_ignore_ascii_case("if")
                && t1.slice.eq_ignore_ascii_case("you")
                && t2.is_any_word(&["do", "did", "cannot", "can't"]) =>
        {
            true
        }
        [t0, t1, t2, ..]
            if t0.slice.eq_ignore_ascii_case("if")
                && ((t1.slice.eq_ignore_ascii_case("it")
                    && t2.is_any_word(&[
                        "is", "isn't", "was", "wasn't", "does", "did", "cannot", "can't",
                        "couldn't", "has", "had",
                    ]))
                    || (t1.slice.eq_ignore_ascii_case("they")
                        && t2.is_any_word(&[
                            "are", "were", "do", "did", "cannot", "can't", "have", "had", "chose",
                            "choose", "picked", "pick", "call", "called",
                        ]))
                    || (t1.slice.eq_ignore_ascii_case("summoned")
                        && t2.slice.eq_ignore_ascii_case("this"))) =>
        {
            true
        }

        // Possessive anaphoric NP (`Its effects...`, `Their effects...`, `Its ATK...`, `Their ATK...`)
        [t0, t1, ..]
            if (t0.slice.eq_ignore_ascii_case("its") || t0.slice.eq_ignore_ascii_case("their"))
                && (t1.tok == Token::SubType(SubTypeToken::Effect)
                    || matches!(t1.tok, Token::StatKw(_) | Token::LevelRankLinkKw(_))
                    || t1.is_any_word(&[
                        "effects",
                        "effect(s)",
                        "name",
                        "names",
                        "battle",
                        "original",
                    ])) =>
        {
            true
        }

        // Subject pronoun anaphora (`It gains...`, `It cannot...`, `It can...`, `They cannot...`, `It is treated as...`)
        [t0, t1, ..]
            if (t0.slice.eq_ignore_ascii_case("it") || t0.slice.eq_ignore_ascii_case("they"))
                && (matches!(t1.tok, Token::ActionVerb(_))
                    || t1.is_any_word(&[
                        "cannot", "can't", "can", "must", "is", "are", "was", "were", "becomes",
                        "become", "has", "have", "will", "does", "do", "also", "attacks", "attack",
                    ])) =>
        {
            true
        }

        // `This effect ...` (`This effect cannot be negated.`, `This effect can be activated...`)
        [t0, t1, ..]
            if t0.slice.eq_ignore_ascii_case("this")
                && (t1.tok == Token::SubType(SubTypeToken::Effect)
                    || t1.is_any_word(&["effect", "effects"])) =>
        {
            true
        }

        // Demonstrative anaphoric NP (`That monster...`, `Those monsters...`, `These Set Traps...`, `These Tokens...`)
        [t0, t1, ..]
            if t0.is_any_word(&["that", "those", "these"])
                && (matches!(
                    t1.tok,
                    Token::HeadCategory(_)
                        | Token::SubType(_)
                        | Token::ActionVerb(
                            ActionVerbToken::Set
                                | ActionVerbToken::SpecialSummon
                                | ActionVerbToken::NormalSummon
                                | ActionVerbToken::ExtraSummon
                        )
                ) || t1.is_any_word(&[
                    "monster",
                    "monsters",
                    "monster's",
                    "card",
                    "cards",
                    "card's",
                    "target",
                    "targets",
                    "token",
                    "tokens",
                    "token's",
                    "tokens'",
                    "player",
                    "summoned",
                    "face-up",
                ])) =>
        {
            true
        }

        // Definite anaphoric NP (`The selected/targeted/Summoned/excavated/revealed/remaining ...`)
        [t0, t1, ..]
            if t0.slice.eq_ignore_ascii_case("the")
                && t1.is_any_word(&[
                    "selected",
                    "targeted",
                    "summoned",
                    "detached",
                    "excavated",
                    "revealed",
                    "remaining",
                    "rest",
                ]) =>
        {
            true
        }

        // Self-attack restriction (`This card cannot attack...`)
        [t0, t1, t2, t3, ..]
            if t0.slice.eq_ignore_ascii_case("this")
                && t1.tok == Token::HeadCategory(HeadCategory::Card)
                && t2.slice.eq_ignore_ascii_case("cannot")
                && t3.slice.eq_ignore_ascii_case("attack") =>
        {
            true
        }

        // Duration / lingering continuations (`For the rest of...`, `Until the end of...`)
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
                && (t2.slice.eq_ignore_ascii_case("end")
                    || t2.slice.eq_ignore_ascii_case("next"))
                && (t3.slice.eq_ignore_ascii_case("of")
                    || t3.slice.eq_ignore_ascii_case("phase")
                    || t3.slice.eq_ignore_ascii_case("turn")) =>
        {
            true
        }

        // Imperative disposal/action on anaphoric `it` / `them` / `the rest` / `the remaining` / `revealed` / `excavated`
        [t0, t1, ..]
            if matches!(
                t0.tok,
                Token::ActionVerb(
                    ActionVerbToken::Destroy
                        | ActionVerbToken::Banish
                        | ActionVerbToken::Shuffle
                        | ActionVerbToken::Send
                        | ActionVerbToken::Return
                        | ActionVerbToken::Place
                        | ActionVerbToken::Add
                        | ActionVerbToken::SpecialSummon
                )
            ) && (t1.is_any_word(&["it", "them", "that", "those"])
                || (t1.is_word("the")
                    && tokens
                        .get(2)
                        .is_some_and(|t2| t2.is_any_word(&["rest", "remaining"])))
                || tokens[1..tokens.len().min(5)]
                    .iter()
                    .any(|nt| nt.is_any_word(&["revealed", "excavated"]))) =>
        {
            true
        }

        // `This Token...` / `This Token's...`
        [t0, t1, ..]
            if t0.slice.eq_ignore_ascii_case("this")
                && t1.is_any_word(&["tokens", "token", "token's", "tokens'"]) =>
        {
            true
        }

        // `You can use this effect...`
        [t0, t1, t2, t3, t4, ..]
            if t0.slice.eq_ignore_ascii_case("you")
                && t1.slice.eq_ignore_ascii_case("can")
                && t2.slice.eq_ignore_ascii_case("use")
                && t3.slice.eq_ignore_ascii_case("this")
                && (t4.tok == Token::SubType(SubTypeToken::Effect)
                    || t4.slice.eq_ignore_ascii_case("effect")) =>
        {
            true
        }
        _ => false,
    }
}

fn fold_intervening_restriction_into_numbered_effect(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    blocks: &mut Vec<Block>,
    require_bullet_preamble: bool,
) {
    let trailing_gap = match blocks.last() {
        Some(&Block::TriviaGap { span }) => {
            blocks.pop();
            Some(span)
        }
        _ => None,
    };

    let num_pos = blocks.iter().rposition(|b| {
        !matches!(
            b,
            Block::RestrictionBlock { .. }
                | Block::TriviaGap { .. }
                | Block::FlavorOrReminder {
                    is_always_treated_as_rule: false,
                    ..
                }
        )
    });
    let has_restriction_after = num_pos.is_some_and(|pos| {
        blocks[pos + 1..]
            .iter()
            .any(|b| matches!(b, Block::RestrictionBlock { .. }))
    });

    if let (true, Some(pos)) = (has_restriction_after, num_pos) {
        let should_fold = match &blocks[pos] {
            Block::NumberedEffect { sentences, .. } => {
                !require_bullet_preamble
                    || sentences.iter().any(|s| {
                        s.cost_or_target
                            .as_ref()
                            .is_some_and(|c| c.is_modal_preamble || c.is_sequential_bullet_preamble)
                            || s.resolution.is_sequential_bullet_preamble
                            || crate::query::contains_ignore_ascii_case(
                                &s.resolution.summary_label,
                                "these effects",
                            )
                            || crate::query::contains_ignore_ascii_case(
                                &s.resolution.summary_label,
                                "following effect",
                            )
                    })
            }
            _ => false,
        };
        if should_fold {
            let tail: Vec<Block> = blocks.drain(pos + 1..).collect();
            let mut pending_gap: Option<Span> = None;
            let mut folded_sentences = Vec::new();
            for b in tail {
                match b {
                    Block::TriviaGap { span } => {
                        pending_gap = Some(match pending_gap {
                            Some(prev) => Span::new(prev.start, span.end),
                            None => span,
                        });
                    }
                    Block::RestrictionBlock { mut span, .. }
                    | Block::FlavorOrReminder { mut span, .. } => {
                        if let Some(pre_gap) = pending_gap.take() {
                            span.start = pre_gap.start;
                        }
                        folded_sentences
                            .push(parse_sentence_with_tokens(raw_text, span, all_tokens));
                    }
                    _ => {}
                }
            }
            if let Some(Block::NumberedEffect {
                span,
                sentences,
                bullets,
                trailing_sentences,
                ..
            }) = blocks.last_mut()
            {
                for r_parsed in folded_sentences {
                    span.end = r_parsed.span.end;
                    if bullets.is_empty() {
                        sentences.push(r_parsed);
                    } else {
                        trailing_sentences.push(r_parsed);
                    }
                }
            }
            if let Some(rem_gap) = pending_gap {
                blocks.push(Block::TriviaGap { span: rem_gap });
            }
        }
    }

    if let Some(gap_span) = trailing_gap {
        match blocks.last_mut() {
            Some(Block::TriviaGap { span }) => {
                span.end = gap_span.end;
            }
            _ => blocks.push(Block::TriviaGap { span: gap_span }),
        }
    }
}

fn attach_continuation_to_blocks(
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    blocks: &mut Vec<Block>,
    mut parsed: ParsedSentence,
) {
    fold_intervening_restriction_into_numbered_effect(raw_text, all_tokens, blocks, false);
    if let Some(&Block::TriviaGap { span: gap_span }) = blocks.last() {
        blocks.pop();
        parsed.leading_trivia = Span::new(gap_span.start, parsed.leading_trivia.end);
        parsed.span = Span::new(gap_span.start, parsed.span.end);
    }

    // If a parenthetical reminder (`Block::FlavorOrReminder`) sits immediately after a
    // `NumberedEffect` or `InherentSummon` and before this continuation sentence
    // (e.g. Paleozoic `(This card is NOT treated as a Trap.)` or TY-PHON `(Transfer its materials to this card.)`),
    // fold the reminder before attaching `parsed` so span ordering and lossless reconstruction hold.
    if matches!(
        blocks.last(),
        Some(Block::FlavorOrReminder {
            is_always_treated_as_rule: false,
            ..
        })
    ) {
        let can_fold = match blocks.len() {
            n if n >= 2 => {
                matches!(
                    blocks[n - 2],
                    Block::NumberedEffect { .. } | Block::InherentSummon { .. }
                ) || (n >= 3
                    && matches!(blocks[n - 2], Block::TriviaGap { .. })
                    && matches!(
                        blocks[n - 3],
                        Block::NumberedEffect { .. } | Block::InherentSummon { .. }
                    ))
            }
            _ => false,
        };
        if can_fold {
            if let Some(Block::FlavorOrReminder {
                span: mut rem_span, ..
            }) = blocks.pop()
            {
                if let Some(&Block::TriviaGap { span: pre_gap }) = blocks.last() {
                    blocks.pop();
                    rem_span.start = pre_gap.start;
                }
                match blocks.last_mut() {
                    Some(Block::NumberedEffect {
                        span,
                        sentences,
                        bullets,
                        trailing_sentences,
                        ..
                    }) => {
                        let rem_parsed = parse_sentence_with_tokens(raw_text, rem_span, all_tokens);
                        span.end = rem_parsed.span.end;
                        if bullets.is_empty() {
                            sentences.push(rem_parsed);
                        } else {
                            trailing_sentences.push(rem_parsed);
                        }
                    }
                    Some(Block::InherentSummon { span, leaves, .. }) => {
                        span.end = rem_span.end;
                        *leaves = vec![AnnotatedSpan {
                            span: *span,
                            entity: EntitySpan::PlainText,
                        }];
                    }
                    _ => {}
                }
            }
        }
    }

    match blocks.last_mut() {
        Some(Block::NumberedEffect {
            span,
            sentences,
            bullets,
            trailing_sentences,
            ..
        }) => {
            if parsed.is_quick_effect_continuation {
                let cont_slice = parsed.span.slice(raw_text);
                let cont_excludes_dmg =
                    crate::query::contains_ignore_ascii_case(cont_slice, "damage step")
                        && (crate::query::contains_ignore_ascii_case(cont_slice, "cannot")
                            || crate::query::contains_ignore_ascii_case(cont_slice, "except"));
                for prev in sentences.iter_mut() {
                    if let Some(c) = &mut prev.condition {
                        c.is_quick_effect = true;
                        if cont_excludes_dmg {
                            c.excludes_damage_step = true;
                        }
                    } else if let Some(cost) = &mut prev.cost_or_target {
                        cost.is_quick_effect = true;
                    }
                }
            }
            span.end = parsed.span.end;
            if bullets.is_empty() {
                sentences.push(parsed);
            } else {
                trailing_sentences.push(parsed);
            }
        }
        Some(Block::InherentSummon {
            span,
            leaves,
            has_self_lock,
            ..
        }) => {
            if parsed
                .resolution
                .sub_clauses
                .iter()
                .any(|sc| sc.is_self_lock)
            {
                *has_self_lock = true;
            }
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
    raw_text: &str,
    all_tokens: &[SpannedToken<'_>],
    blocks: &mut Vec<Block>,
    effect_index: &mut u8,
    mut bullet: ModalBullet,
) {
    fold_intervening_restriction_into_numbered_effect(raw_text, all_tokens, blocks, true);
    if let Some(&Block::TriviaGap { span: gap_span }) = blocks.last() {
        if matches!(
            blocks.get(blocks.len().saturating_sub(2)),
            Some(Block::NumberedEffect { .. })
        ) {
            blocks.pop();
            bullet.span.start = gap_span.start;
            bullet.leading_trivia_and_marker.start = gap_span.start;
        }
    }

    let split_independent_bullet = match blocks.last() {
        Some(Block::NumberedEffect {
            sentences,
            bullets,
            trailing_sentences: block_trailing,
            ..
        }) => {
            !block_trailing.is_empty()
                || (sentences.is_empty()
                    && !bullets.is_empty()
                    && bullet.sentence.is_activated()
                    && bullets.iter().all(|b| b.sentence.is_activated()))
        }
        _ => true,
    };

    if split_independent_bullet {
        *effect_index = effect_index.saturating_add(1);
        blocks.push(Block::NumberedEffect {
            index: *effect_index,
            span: Span::new(bullet.span.start, bullet.span.start),
            sentences: Vec::new(),
            bullets: Vec::new(),
            trailing_sentences: Vec::new(),
        });
    }

    if let Some(Block::NumberedEffect { span, bullets, .. }) = blocks.last_mut() {
        span.end = bullet.span.end;
        bullets.push(bullet);
    }
}

fn tributes_or_uses_opponent_monsters(
    tokens: &[SpannedToken<'_>],
    view: &ClauseTokenView<'_>,
) -> bool {
    if view.has_seq(&["without", "tributing"])
        || view.has_any_seq(&[&["cannot", "tribute"], &["cannot", "use"]])
    {
        return false;
    }
    if view.has_any_seq(&[
        &["tributes", "from", "either", "side"],
        &["opponent", "controls", "as", "material"],
    ]) {
        return true;
    }
    let Some(mat_pos) = tokens.iter().enumerate().position(|(idx, t)| {
        !t.in_paren
            && (t.tok == Token::Using
                || is_active_tribute_verb_at(tokens, idx)
                || t.is_any_word(&["tributes", "tributed", "sending"]))
    }) else {
        return false;
    };
    let tail_view = ClauseTokenView::from_tokens(&tokens[mat_pos..]);
    tail_view.has_any_seq(&[
        &["they", "control"],
        &["opponent", "controls"],
        &["opponent's", "field"],
        &["opponent's", "monster"],
        &["opponent's", "monsters"],
        &["either", "field"],
        &["either", "side"],
        &["either", "player's", "field"],
    ])
}

pub(crate) fn parse_inherent_summon_semantics(
    sent_str: &str,
    sent_tokens: &[SpannedToken<'_>],
) -> (bool, bool, bool, String) {
    let view = ClauseTokenView::from_tokens_with_parens(sent_tokens);
    let tributes_opponent_monsters = tributes_or_uses_opponent_monsters(sent_tokens, &view);
    let summons_from_gy_or_banished = view.has_any_seq(&[
        &["from", "your", "gy"],
        &["from", "your", "graveyard"],
        &["hand", "or", "gy"],
        &["hand", "or", "graveyard"],
    ]);
    let has_self_lock = view.has_seq(&["you", "cannot"]) || view.has_seq(&["cannot", "attack"]);

    let summon_self_label = if sent_tokens.iter().any(|t| {
        !t.in_paren
            && t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon)
            && t.slice
                .get(..3)
                .is_some_and(|p| p.eq_ignore_ascii_case("xyz"))
    }) {
        "Xyz Summon self"
    } else if sent_tokens
        .iter()
        .any(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::NormalSummon))
    {
        "Normal Summon self"
    } else {
        "Special Summon self"
    };

    let base_offset = sent_tokens.first().map(|t| t.span.start).unwrap_or(0);
    let summons_to_opponent_field = (sent_tokens.first().is_some_and(|t| t.is_word("requires"))
        && tributes_opponent_monsters)
        || view.has_any_seq(&[
            &["to", "your", "opponent's", "field"],
            &["to", "their", "field"],
            &["to", "your", "opponent's", "side"],
        ]);

    let first_summon_idx = sent_tokens
        .iter()
        .position(|t| {
            !t.in_paren
                && (matches!(
                    t.tok,
                    Token::ActionVerb(
                        ActionVerbToken::SpecialSummon
                            | ActionVerbToken::ExtraSummon
                            | ActionVerbToken::NormalSummon
                    )
                ) || t.is_any_word(&["summon", "summoned"]))
        })
        .unwrap_or(0);

    let tail_end_byte = sent_tokens[first_summon_idx..]
        .iter()
        .enumerate()
        .find_map(|(rel_i, t)| {
            let abs_i = first_summon_idx + rel_i;
            if !t.in_paren && t.tok == Token::Comma {
                let after = &sent_tokens[abs_i + 1..];
                if after
                    .first()
                    .is_some_and(|n| n.tok == Token::And || n.is_word("but"))
                    && after.iter().take(4).any(|n| n.is_word("cannot"))
                {
                    return Some(t.span.start);
                }
            }
            None
        })
        .unwrap_or(base_offset + sent_str.len());
    let tail_rel_end = tail_end_byte
        .saturating_sub(base_offset)
        .min(sent_str.len());

    let post_summon_by_tok =
        sent_tokens[first_summon_idx..]
            .iter()
            .enumerate()
            .find_map(|(rel_i, t)| {
                let abs_i = first_summon_idx + rel_i;
                if !t.in_paren
                    && t.span.start < tail_end_byte
                    && t.is_word("by")
                    && !sent_tokens.get(abs_i + 1).is_some_and(|n| {
                        n.is_any_word(&["other", "battle", "card", "a", "an", "its", "the"])
                            || n.tok == Token::Quoted
                    })
                {
                    Some(t)
                } else {
                    None
                }
            });

    let you_can_idx = (0..sent_tokens.len()).find(|&idx| {
        let rem = &sent_tokens[idx..];
        rem.len() >= 3
            && !rem[0].in_paren
            && rem[0].is_word("you")
            && rem[1].is_word("can")
            && (matches!(
                rem[2].tok,
                Token::ActionVerb(
                    ActionVerbToken::SpecialSummon
                        | ActionVerbToken::ExtraSummon
                        | ActionVerbToken::NormalSummon
                )
            ) || (rem[2].is_word("also")
                && rem.get(3).is_some_and(|t3| {
                    matches!(
                        t3.tok,
                        Token::ActionVerb(
                            ActionVerbToken::SpecialSummon
                                | ActionVerbToken::ExtraSummon
                                | ActionVerbToken::NormalSummon
                        )
                    )
                })))
    });

    let procedure_summary = if tributes_opponent_monsters && summons_to_opponent_field {
        if sent_tokens.first().is_some_and(|t| t.is_word("requires")) {
            "Tribute opponent's monsters -> Normal Summon to their field".to_string()
        } else {
            "Tribute opponent's monster -> Special Summon to their field".to_string()
        }
    } else if let Some(by_tok) = post_summon_by_tok {
        let rel_end = by_tok
            .span
            .end
            .saturating_sub(base_offset)
            .min(tail_rel_end);
        let mut raw_how = sent_str[rel_end..tail_rel_end].trim().trim_end_matches('.');
        while raw_how.ends_with(')') {
            if let Some(open_p) = raw_how.rfind('(') {
                raw_how = raw_how[..open_p].trim().trim_end_matches('.');
            } else {
                break;
            }
        }
        let how = format_clause_summary_label(raw_how, 64);
        if !how.is_empty() {
            format!("{how} -> {summon_self_label}")
        } else {
            format_clause_summary_label(sent_str, 64)
        }
    } else if let Some(yc_idx) = you_can_idx.filter(|&i| i > 0) {
        if let Some(comma_tok) = sent_tokens[..yc_idx]
            .iter()
            .rfind(|t| !t.in_paren && t.tok == Token::Comma)
        {
            let rel_start = comma_tok
                .span
                .start
                .saturating_sub(base_offset)
                .min(sent_str.len());
            let cond = format_clause_summary_label(&sent_str[..rel_start], 64);
            if !cond.is_empty() {
                format!("{cond} -> {summon_self_label}")
            } else {
                format_clause_summary_label(sent_str, 64)
            }
        } else {
            format_clause_summary_label(sent_str, 64)
        }
    } else if sent_tokens.first().is_some_and(|t| t.is_word("requires")) {
        let n = sent_tokens
            .iter()
            .find_map(|t| match t.tok {
                Token::Number(n) => Some(n),
                _ => None,
            })
            .unwrap_or(3);
        format!("Tribute {n} monsters -> {summon_self_label}")
    } else if let Some(mod_tok) = sent_tokens[first_summon_idx + 1..]
        .iter()
        .enumerate()
        .find_map(|(rel_i, t)| {
            let abs_i = first_summon_idx + 1 + rel_i;
            if t.in_paren || t.span.start >= tail_end_byte {
                return None;
            }
            if t.is_any_word(&["without", "while", "during", "if", "when", "unless"])
                || matches!(t.tok, Token::With | Token::Using)
            {
                return Some(t);
            }
            if t.is_word("to")
                && sent_tokens
                    .get(abs_i + 1)
                    .is_some_and(|n| n.is_word("your"))
                && sent_tokens[abs_i + 2..sent_tokens.len().min(abs_i + 6)]
                    .iter()
                    .any(|zt| {
                        zt.is_any_word(&["zone", "zones", "center", "main"])
                            || matches!(
                                zt.tok,
                                Token::Zone(crate::visualizer::DuelZone::MonsterZone)
                            )
                    })
            {
                return Some(t);
            }
            None
        })
    {
        let rel_start = mod_tok
            .span
            .start
            .saturating_sub(base_offset)
            .min(tail_rel_end);
        let mut raw_how = sent_str[rel_start..tail_rel_end]
            .trim()
            .trim_end_matches('.');
        while raw_how.ends_with(')') {
            if let Some(open_p) = raw_how.rfind('(') {
                raw_how = raw_how[..open_p].trim().trim_end_matches('.');
            } else {
                break;
            }
        }
        let how = format_clause_summary_label(raw_how, 64);
        if !how.is_empty() {
            format!("{how} -> {summon_self_label}")
        } else {
            format_clause_summary_label(sent_str, 64)
        }
    } else if tributes_opponent_monsters {
        format!("Tribute opponent's monster -> {summon_self_label}")
    } else if you_can_idx == Some(0) {
        summon_self_label.to_string()
    } else {
        format_clause_summary_label(sent_str, 64)
    };

    (
        tributes_opponent_monsters,
        summons_from_gy_or_banished,
        has_self_lock,
        procedure_summary,
    )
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
