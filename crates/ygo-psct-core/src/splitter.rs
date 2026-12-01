use crate::lexer::{
    format_clause_summary_label, is_active_tribute_verb_at, slice_tokens_in_span, tokenize_psct,
    ActionVerbToken, ClauseTokenView, HeadCategory, ProtectionMap, SpannedToken, SubTypeToken,
    Token,
};
use crate::parser::parse_sentence_with_tokens;
use crate::types::{
    AnnotatedSpan, Block, CardType, EntitySpan, ModalBullet, ParsedSentence, RestrictionKind,
    SelfLockKind, Span,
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

    let (mut pend_blocks, mut monster_blocks) = match detect_pendulum_split(raw_text, all_tokens) {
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
    };
    if card_type.is_some_and(|ct| ct.is_extra_deck()) {
        clear_extra_deck_self_hand_flags(&mut pend_blocks);
        clear_extra_deck_self_hand_flags(&mut monster_blocks);
    }
    (pend_blocks, monster_blocks)
}

fn clear_extra_deck_self_hand_flags(blocks: &mut [Block]) {
    for block in blocks {
        if let Block::NumberedEffect {
            sentences,
            bullets,
            trailing_sentences,
            ..
        } = block
        {
            for sent in sentences
                .iter_mut()
                .chain(bullets.iter_mut().flat_map(|b| b.all_sentences_mut()))
                .chain(trailing_sentences.iter_mut())
            {
                if let Some(cond) = &mut sent.condition {
                    cond.self_in_hand = false;
                    cond.activates_from_hand = false;
                }
                if let Some(cost) = &mut sent.cost_or_target {
                    cost.activates_from_hand_self = false;
                }
            }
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
                                let is_by_external_effect_only = sc_view.has_any_seq(&[
                                    &["by", "a", "card", "effect"],
                                    &["by", "card", "effect"],
                                    &["by", "the", "effect", "of"],
                                    &["by", "an", "effect"],
                                ]);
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
                                    .or_else(|| {
                                        sc_view
                                            .starts_with_seq(&["must", "be", "equipped"])
                                            .then_some(0)
                                    });
                                let has_inherent_summon_proc = if let Some(summon_pos) =
                                    first_summon_pos
                                {
                                    let cannot_pos = sent_tokens[summon_pos..]
                                        .iter()
                                        .position(|t| !t.in_paren && t.is_word("cannot"))
                                        .map(|rel| summon_pos + rel)
                                        .unwrap_or(sent_tokens.len());
                                    let rel_clause_pos = sent_tokens[summon_pos..cannot_pos]
                                        .windows(2)
                                        .position(|w| {
                                            !w[0].in_paren
                                                && !w[1].in_paren
                                                && w[0].is_any_word(&["that", "which"])
                                                && w[1].is_any_word(&["was", "were", "is", "are"])
                                        })
                                        .map(|rel| summon_pos + rel)
                                        .unwrap_or(cannot_pos);
                                    let proc_slice = &sent_tokens[summon_pos..cannot_pos];
                                    let by_slice = &sent_tokens[summon_pos..rel_clause_pos];
                                    let has_by_proc = !is_with_external_only
                                        && !is_by_external_effect_only
                                        && by_slice.iter().enumerate().any(|(idx, t)| {
                                            !t.in_paren
                                                && t.is_word("by")
                                                && !by_slice.get(idx + 1).is_some_and(|n| {
                                                    n.is_any_word(&[
                                                        "other", "battle", "card", "a", "an",
                                                        "its", "the",
                                                    ]) || n.tok == Token::Quoted
                                                })
                                        });
                                    let has_while_or_using_proc = !is_with_external_only
                                        && !is_by_external_effect_only
                                        && proc_slice.iter().any(|t| {
                                            !t.in_paren
                                                && (t.is_any_word(&[
                                                    "while", "without", "during", "if", "when",
                                                    "unless",
                                                ]) || t.tok == Token::Using)
                                        });
                                    let is_ritual_must = sc_view.has_any_seq(&[
                                        &["must", "be", "ritual", "summoned"],
                                        &["must", "first", "be", "ritual", "summoned"],
                                    ]);
                                    let is_must_summon_head = sc_view.starts_with_seq(&["must"])
                                        || sc_view.starts_with_seq(&[
                                            "cannot",
                                            "be",
                                            "normal",
                                            "summoned",
                                            ",",
                                            "except",
                                            "by",
                                            "tributing",
                                        ])
                                        || (sc_view.starts_with_seq(&["this"])
                                            && sc_view
                                                .has_zone(crate::visualizer::DuelZone::ExtraDeck)
                                            && sc_view.has_word("must"));
                                    is_must_summon_head
                                        && !is_ritual_must
                                        && (has_by_proc || has_while_or_using_proc)
                                } else {
                                    false
                                };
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
                                let self_lock_zones_mask = if has_self_lock {
                                    compute_self_lock_zones_mask(sent_tokens)
                                } else {
                                    0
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
                                    self_lock_zones_mask,
                                    procedure_summary,
                                    visual_steps: Vec::new(),
                                });
                            }
                            Some(NonEffectSentenceKind::Restriction(kind)) => {
                                let r_view = ClauseTokenView::from_tokens(sent_tokens);
                                let is_same_chain_restriction =
                                    r_view.has_seq(&["in", "the", "same", "chain"]);
                                let is_same_effect_opt_restriction = r_view.has_any_seq(&[
                                    &["cannot", "apply", "that", "same", "effect"],
                                    &["cannot", "use", "that", "same", "effect"],
                                    &["cannot", "activate", "that", "same", "effect"],
                                    &["cannot", "choose", "the", "same", "effect"],
                                    &["cannot", "choose", "that", "same", "effect"],
                                    &["cannot", "apply", "that", "effect"],
                                    &["cannot", "apply", "the", "same", "effect"],
                                    &["cannot", "use", "the", "same", "effect"],
                                    &["cannot", "activate", "the", "same", "effect"],
                                ]);
                                let has_coordinated_self_lock =
                                    r_view.has_any_seq(&[
                                        &["and", "cannot"],
                                        &["and", "can't"],
                                        &["nor", "can", "you"],
                                        &["nor", "special", "summon"],
                                        &["nor", "normal", "summon"],
                                        &["nor", "attack"],
                                        &["nor", "activate"],
                                    ]) && (r_view.has_any_word(&[
                                        "summon", "summons", "attack", "attacks", "activate",
                                        "draw", "set", "conduct", "tribute",
                                    ]) || sent_tokens.iter().any(|t| {
                                        !t.in_paren
                                            && matches!(
                                                t.tok,
                                                Token::ActionVerb(
                                                    ActionVerbToken::SpecialSummon
                                                        | ActionVerbToken::NormalSummon
                                                        | ActionVerbToken::ExtraSummon
                                                        | ActionVerbToken::Draw
                                                        | ActionVerbToken::Set
                                                        | ActionVerbToken::Tribute
                                                )
                                            )
                                    }));
                                let is_self_lock = !is_same_chain_restriction
                                    && !is_same_effect_opt_restriction
                                    && (r_view.has_seq(&["you", "cannot"])
                                        || has_coordinated_self_lock
                                        || r_view.has_seq(&["cannot", "attack"])
                                        || r_view.has_seq(&["cannot", "declare", "an", "attack"])
                                        || r_view.has_seq(&["cannot", "be", "used", "as"])
                                        || r_view
                                            .has_seq(&["only", "this", "card", "can", "attack"]));
                                let mut self_lock_zones_mask =
                                    if is_self_lock || r_view.has_seq(&["a", "maximum", "of"]) {
                                        crate::chunker::chunk_sub_clause(sent_tokens)
                                            .infer_prohibition_zones_mask(sent_tokens)
                                    } else {
                                        0
                                    };
                                if is_self_lock
                                    && ((r_view.has_seq(&["you", "control", "cannot", "attack"])
                                        && !r_view.has_any_seq(&[
                                            &["this", "card"],
                                            &["that", "monster"],
                                            &["that", "target"],
                                        ]))
                                        || r_view.has_any_seq(&[
                                            &["other", "monsters", "cannot", "attack"],
                                            &["your", "other", "monsters", "cannot", "attack"],
                                            &[
                                                "other", "monsters", "you", "control", "cannot",
                                                "attack",
                                            ],
                                            &["cannot", "be", "tributed"],
                                        ])
                                        || (r_view.has_seq(&["or", "attack"])
                                            && r_view.has_seq(&[
                                                "during", "the", "turn", "you", "activate",
                                            ]))
                                        || (r_view
                                            .has_seq(&["your", "monsters", "cannot", "attack"])
                                            && sent_tokens.iter().any(|t| t.is_word("except")))
                                        || ((r_view.has_seq(&["cannot", "declare", "attacks"])
                                            || r_view
                                                .has_seq(&["cannot", "declare", "an", "attack"]))
                                            && r_view.has_seq(&["except", "with"]))
                                        || r_view
                                            .has_seq(&["only", "this", "card", "can", "attack"]))
                                {
                                    self_lock_zones_mask |= crate::types::duel_zone_mask_bit(
                                        crate::visualizer::DuelZone::MonsterZone,
                                    );
                                }
                                let is_attack_restriction = (r_view.has_seq(&["cannot", "attack"])
                                    || r_view.has_seq(&["cannot", "declare", "an", "attack"])
                                    || r_view.has_seq(&["cannot", "declare", "attacks"])
                                    || r_view.has_seq(&["only", "this", "card", "can", "attack"]))
                                    && !r_view.has_seq(&["special", "summon"]);
                                let is_material_restriction =
                                    r_view.has_seq(&["cannot", "be", "used", "as"]);
                                let is_single_card_self_lock = is_self_lock
                                    && !r_view.has_seq(&["you", "cannot"])
                                    && !has_coordinated_self_lock
                                    && !r_view.has_seq(&["your", "monsters"])
                                    && !r_view.has_seq(&["other", "monsters"])
                                    && !r_view.has_seq(&["monsters", "you", "control"])
                                    && !r_view.has_seq(&["only", "this", "card", "can", "attack"]);
                                let (self_lock_kind, secondary_self_lock_kind) = if is_self_lock {
                                    classify_restriction_self_lock_kinds(
                                        sent_tokens,
                                        is_attack_restriction,
                                        is_material_restriction,
                                    )
                                } else {
                                    (SelfLockKind::None, SelfLockKind::None)
                                };
                                blocks.push(Block::RestrictionBlock {
                                    span: sent_span,
                                    kind,
                                    leaves: vec![AnnotatedSpan {
                                        span: sent_span,
                                        entity: EntitySpan::PlainText,
                                    }],
                                    is_self_lock,
                                    self_lock_zones_mask,
                                    is_single_card_self_lock,
                                    is_attack_restriction,
                                    is_material_restriction,
                                    self_lock_kind,
                                    secondary_self_lock_kind,
                                    visual_steps: Vec::new(),
                                });
                            }
                            Some(NonEffectSentenceKind::InherentSummon) => {
                                let (
                                    tributes_opponent_monsters,
                                    summons_from_gy_or_banished,
                                    has_self_lock,
                                    procedure_summary,
                                ) = parse_inherent_summon_semantics(sent_str, sent_tokens);
                                let self_lock_zones_mask = if has_self_lock {
                                    compute_self_lock_zones_mask(sent_tokens)
                                } else {
                                    0
                                };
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
                                    self_lock_zones_mask,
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
    if (is_parenthetical_reminder(sent_str) && !is_actionable_parenthetical_rule(tokens))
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

/// Returns `true` when a standalone parenthetical sentence `( ... )` is an actionable
/// conditional resolution rule containing a genuine card-movement consequence rather than
/// pure reminder text (e.g. `Ocean Dragon Lord - Kairyu-Shin`: `"(If a player controls 2
/// or more, they must send some to the GY so they only control 1.)"`, `Vaylantz`:
/// `"(If the zone is occupied, destroy the occupying card.)"`, `Doombearer Psychopompos`:
/// `"(If they have more monsters, banish this card, ...)"`).
pub(crate) fn is_actionable_parenthetical_rule(tokens: &[SpannedToken<'_>]) -> bool {
    if tokens.len() < 6 {
        return false;
    }
    let eff_end = if tokens.last().is_some_and(|t| t.tok == Token::Period) {
        tokens.len() - 1
    } else {
        tokens.len()
    };
    if eff_end < 6 {
        return false;
    }
    let first = &tokens[0];
    let last = &tokens[eff_end - 1];
    if first.tok != Token::LParen || last.tok != Token::RParen {
        return false;
    }
    let inner = &tokens[1..eff_end - 1];
    // Reject multi-group parentheticals like `(...) ... (...)`
    let mut depth: i32 = 1;
    for t in inner {
        match t.tok {
            Token::LParen => depth += 1,
            Token::RParen => {
                depth -= 1;
                if depth == 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    let starts_with_if = inner.first().is_some_and(|t| t.is_word("if"));
    let starts_with_when_activate = inner.len() >= 5
        && inner[0].is_word("when")
        && inner[1].is_word("you")
        && inner[2].is_word("activate")
        && inner[3].is_word("this")
        && inner[4].is_word("card");
    if !starts_with_if && !starts_with_when_activate {
        return false;
    }
    let Some(comma_idx) = inner.iter().position(|t| t.tok == Token::Comma) else {
        return false;
    };
    let consequence = &inner[comma_idx + 1..];
    // Exclude pure reminder / position-only / rule-clarification parentheticals
    if consequence.windows(2).any(|w| {
        (w[0].is_word("treated") && w[1].is_word("as"))
            || (w[0].is_word("original") && w[1].is_word("position"))
            || (w[0].is_word("do") && w[1].is_word("not"))
    }) {
        return false;
    }
    consequence.iter().any(|t| {
        matches!(
            t.tok,
            Token::ActionVerb(
                ActionVerbToken::Send
                    | ActionVerbToken::Destroy
                    | ActionVerbToken::Banish
                    | ActionVerbToken::Discard
                    | ActionVerbToken::Tribute
                    | ActionVerbToken::Shuffle
                    | ActionVerbToken::SpecialSummon
            )
        ) || (starts_with_when_activate && t.tok == Token::ActionVerb(ActionVerbToken::Reveal))
    })
}

/// Zero-allocation passthrough for normal token slices; for standalone actionable
/// parenthetical rules (`is_actionable_parenthetical_rule`), strips the outer `(` `)`
/// and clears `in_paren` on depth-1 tokens so the regular parser/chunker/visualizer
/// pipeline extracts their real `Move` steps uniformly.
pub(crate) fn unwrap_actionable_paren_tokens<'a>(
    tokens: &'a [SpannedToken<'a>],
) -> std::borrow::Cow<'a, [SpannedToken<'a>]> {
    if !is_actionable_parenthetical_rule(tokens) {
        return std::borrow::Cow::Borrowed(tokens);
    }
    let eff_end = if tokens.last().is_some_and(|t| t.tok == Token::Period) {
        tokens.len() - 1
    } else {
        tokens.len()
    };
    let mut out = Vec::with_capacity(eff_end.saturating_sub(2));
    let mut nested_depth: usize = 0;
    for t in &tokens[1..eff_end - 1] {
        if t.tok == Token::LParen {
            nested_depth += 1;
        }
        let mut cloned = *t;
        if nested_depth == 0 {
            cloned.in_paren = false;
        }
        out.push(cloned);
        if t.tok == Token::RParen {
            nested_depth = nested_depth.saturating_sub(1);
        }
    }
    std::borrow::Cow::Owned(out)
}

/// Unwraps depth-1 `in_paren` flags for a sub-clause slice belonging to an actionable
/// parenthetical sentence (including multi-subclause parentheticals like `Doombearer Psychopompos`).
pub(crate) fn unwrap_sub_tokens_in_actionable_paren<'a>(
    sub_tokens: &'a [SpannedToken<'a>],
    sent_is_actionable_paren: bool,
) -> std::borrow::Cow<'a, [SpannedToken<'a>]> {
    if !sent_is_actionable_paren {
        return unwrap_actionable_paren_tokens(sub_tokens);
    }
    let mut start = 0usize;
    let mut end = sub_tokens.len();
    if start < end && sub_tokens[start].tok == Token::LParen {
        start += 1;
    }
    if end > start && sub_tokens[end - 1].tok == Token::Period {
        end -= 1;
    }
    if end > start && sub_tokens[end - 1].tok == Token::RParen {
        end -= 1;
    }
    let mut out = Vec::with_capacity(end.saturating_sub(start));
    let mut nested_depth: usize = 0;
    for t in &sub_tokens[start..end] {
        if t.tok == Token::LParen {
            nested_depth += 1;
        }
        let mut cloned = *t;
        if nested_depth == 0 {
            cloned.in_paren = false;
        }
        out.push(cloned);
        if t.tok == Token::RParen {
            nested_depth = nested_depth.saturating_sub(1);
        }
    }
    std::borrow::Cow::Owned(out)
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

    // 2b. `This [face-down] card in the Extra Deck must [first] be ...` (`Odd-Eyes Arcray Dragon`)
    if tokens[0].is_word("this")
        && tokens.len() >= 6
        && tokens[..tokens.len().min(8)]
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::Zone(crate::visualizer::DuelZone::ExtraDeck))
        && tokens[..tokens.len().min(10)].windows(2).any(|w| {
            !w[0].in_paren
                && !w[1].in_paren
                && w[0].is_word("must")
                && w[1].is_any_word(&["be", "first", "either"])
        })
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

/// Returns `true` when `tokens` express a strict once-per-turn frequency cap
/// (`"once per turn"`, `"1 ... effect per turn"`, `"1 \"<Name>\" per turn"`),
/// excluding multi-use caps (`"twice per turn"`, `"thrice per turn"`, `"2 times per turn"`,
/// `"a number of times per turn"`).
pub(crate) fn is_strict_once_per_turn_tokens(tokens: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in tokens.iter().enumerate() {
        match t.tok {
            Token::OncePerTurn => return true,
            Token::EffectPerTurn => {
                let preceded_by_multi = tokens[idx.saturating_sub(3)..idx].iter().any(|prev| {
                    matches!(prev.tok, Token::Number(2..))
                        || prev.is_any_word(&["twice", "thrice", "times"])
                });
                if !preceded_by_multi {
                    return true;
                }
            }
            Token::PerTurn => {
                let preceded_by_multi = tokens[idx.saturating_sub(3)..idx].iter().any(|prev| {
                    matches!(prev.tok, Token::Number(2..))
                        || prev.is_any_word(&["twice", "thrice", "times", "time"])
                });
                if !preceded_by_multi {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Structurally classifies the prohibition verb(s) of a standalone self-locking `RestrictionBlock`
/// by inspecting the predicate immediately following `"cannot"` / `"can't"` (never scanning trailing
/// `"the turn you activate ..."` clauses). Returns `(primary, secondary)` so coordinated two-verb
/// restrictions (`"You cannot Special Summon or conduct your Battle Phase..."`,
/// `"You cannot Special Summon ..., nor conduct your Battle Phase, ..."`) preserve both locks (`B4-10`).
fn classify_restriction_self_lock_kinds(
    tokens: &[SpannedToken<'_>],
    is_attack_restriction: bool,
    is_material_restriction: bool,
) -> (SelfLockKind, SelfLockKind) {
    if is_material_restriction {
        return (SelfLockKind::MaterialLock, SelfLockKind::None);
    }
    if let Some(neg_pos) = tokens
        .iter()
        .position(|t| !t.in_paren && t.is_any_word(&["cannot", "can't"]))
    {
        let tail = &tokens[neg_pos + 1..];
        let mut pred_end = tail.len().min(24);
        for (i, tok) in tail.iter().enumerate().take(pred_end) {
            if tok.in_paren {
                pred_end = i;
                break;
            }
            if tok.tok == Token::Comma {
                // Allow coordinated `", nor ..."` / `", or ..."` prohibition predicates to stay inside the
                // predicate window (e.g. `Harpie Lady Phoenix Formation`), while breaking before trailing
                // temporal frames (`", the turn you activate ..."`, `", during the turn ..."`).
                let next_is_coord = tail.get(i + 1).is_some_and(|n| {
                    !n.in_paren && (n.is_word("nor") || matches!(n.tok, Token::Or | Token::AndOr))
                });
                if !next_is_coord {
                    pred_end = i;
                    break;
                }
            }
            if i + 2 < tail.len()
                && tok.is_word("the")
                && tail[i + 1].is_word("turn")
                && tail[i + 2].is_word("you")
            {
                pred_end = i;
                break;
            }
            if i + 3 < tail.len()
                && tok.is_word("during")
                && tail[i + 1].is_word("the")
                && tail[i + 2].is_word("turn")
                && tail[i + 3].is_word("you")
            {
                pred_end = i;
                break;
            }
            if i + 2 < tail.len()
                && tok.is_word("for")
                && tail[i + 1].is_word("the")
                && tail[i + 2].is_word("rest")
            {
                pred_end = i;
                break;
            }
            if tok.is_word("until") {
                pred_end = i;
                break;
            }
        }
        let pred = &tail[..pred_end];
        let pv = ClauseTokenView::from_tokens(pred);
        let has_summon = pred.iter().any(|t| {
            matches!(
                t.tok,
                Token::ActionVerb(
                    ActionVerbToken::SpecialSummon
                        | ActionVerbToken::NormalSummon
                        | ActionVerbToken::ExtraSummon
                )
            )
        }) || pv.has_word("summon");
        let has_attack_or_bp = is_attack_restriction
            || pv.has_any_seq(&[
                &["conduct", "your", "battle", "phase"],
                &["conduct", "the", "battle", "phase"],
                &["conduct", "a", "battle", "phase"],
                &["enter", "your", "battle", "phase"],
            ])
            || pv.has_any_word(&["attack", "attacks"]);
        let has_activation = pred.iter().any(|t| t.is_word("activate"));
        let has_draw = pred
            .iter()
            .any(|t| t.is_word("draw") || t.tok == Token::ActionVerb(ActionVerbToken::Draw));
        let has_set = pred
            .iter()
            .any(|t| t.is_word("set") || t.tok == Token::ActionVerb(ActionVerbToken::Set));
        let has_material = pv.has_seq(&["be", "used", "as"]);

        let mut primary = SelfLockKind::None;
        let mut secondary = SelfLockKind::None;
        let mut push_kind = |k: SelfLockKind| {
            if primary == SelfLockKind::None {
                primary = k;
            } else if secondary == SelfLockKind::None && primary != k {
                secondary = k;
            }
        };
        if has_summon {
            push_kind(SelfLockKind::SummonLock);
        }
        if has_attack_or_bp {
            push_kind(SelfLockKind::AttackOrBattlePhaseLock);
        }
        if has_activation {
            push_kind(SelfLockKind::ActivationLock);
        }
        if has_draw {
            push_kind(SelfLockKind::DrawLock);
        }
        if has_set {
            push_kind(SelfLockKind::SetLock);
        }
        if has_material {
            push_kind(SelfLockKind::MaterialLock);
        }
        if primary != SelfLockKind::None {
            return (primary, secondary);
        }
    }
    if is_attack_restriction {
        return (SelfLockKind::AttackOrBattlePhaseLock, SelfLockKind::None);
    }
    (SelfLockKind::GenericLock, SelfLockKind::None)
}

fn classify_restriction_sentence(
    tokens: &[SpannedToken<'_>],
    has_prior_effect_or_summon: bool,
) -> Option<RestrictionKind> {
    let has_per_duel = tokens
        .iter()
        .any(|t| matches!(t.tok, Token::OncePerDuel | Token::PerDuel));
    let has_once_per_chain = tokens.iter().any(|t| t.tok == Token::OncePerChain);
    let has_strict_once_per_turn = is_strict_once_per_turn_tokens(tokens);
    let has_any_per_turn = tokens.iter().any(|t| {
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
                if has_per_duel {
                    return Some(RestrictionKind::OncePerDuel);
                }
                if has_once_per_chain {
                    return Some(RestrictionKind::OncePerChain);
                }
                if has_strict_once_per_turn {
                    return Some(RestrictionKind::HardOncePerTurnUse);
                }
                if has_any_per_turn {
                    return Some(RestrictionKind::OtherRestriction);
                }
            } else if second.slice.eq_ignore_ascii_case("activate") {
                if has_per_duel {
                    return Some(RestrictionKind::OncePerDuel);
                }
                if has_once_per_chain {
                    return Some(RestrictionKind::OncePerChain);
                }
                if has_strict_once_per_turn {
                    return Some(RestrictionKind::HardOncePerTurnActivate);
                }
                return Some(RestrictionKind::OtherRestriction);
            } else if second.slice.eq_ignore_ascii_case("control") && !has_clause_sep {
                return Some(RestrictionKind::OtherRestriction);
            } else if matches!(
                second.tok,
                Token::ActionVerb(
                    ActionVerbToken::SpecialSummon
                        | ActionVerbToken::ExtraSummon
                        | ActionVerbToken::NormalSummon
                ) | Token::SubType(_)
            ) && (has_per_duel || has_any_per_turn)
            {
                if has_per_duel {
                    return Some(RestrictionKind::OncePerDuel);
                }
                return Some(RestrictionKind::OtherRestriction);
            }
        }
    }

    if !has_clause_sep && tokens.len() >= 4 {
        let view = ClauseTokenView::from_tokens(tokens);
        // `"You can use this effect of \"...\" up to twice per turn."` (without `"only"`, B4-08)
        if has_any_per_turn && view.has_seq(&["you", "can", "use", "this", "effect", "of"]) {
            if has_strict_once_per_turn {
                return Some(RestrictionKind::HardOncePerTurnUse);
            }
            return Some(RestrictionKind::OtherRestriction);
        }
        // `"You cannot activate the following effects of \"...\" in the same Chain."` (B4-09)
        if tokens[0].slice.eq_ignore_ascii_case("you")
            && tokens[1].slice.eq_ignore_ascii_case("cannot")
            && view.has_seq(&["in", "the", "same", "chain"])
        {
            return Some(RestrictionKind::OtherRestriction);
        }
        let has_turn_word = tokens
            .iter()
            .any(|t| t.slice.eq_ignore_ascii_case("turn") || matches!(t.tok, Token::PerTurn));
        // `You cannot ... the turn you activate / Special Summon ...`
        if tokens[0].slice.eq_ignore_ascii_case("you")
            && tokens[1].slice.eq_ignore_ascii_case("cannot")
            && has_turn_word
            && (has_prior_effect_or_summon || view.has_seq(&["the", "turn", "you"]))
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
        // Passive HOPT (`The/Each/This effect of "..." can only be used/activated once per turn.`)
        if (has_any_per_turn || has_per_duel || has_once_per_chain)
            && view.has_any_seq(&[
                &["can", "only", "be", "used"],
                &["can", "only", "be", "activated"],
            ])
        {
            if has_per_duel {
                return Some(RestrictionKind::OncePerDuel);
            }
            if has_once_per_chain {
                return Some(RestrictionKind::OncePerChain);
            }
            if !has_strict_once_per_turn {
                return Some(RestrictionKind::OtherRestriction);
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
            && !view.has_seq(&["cannot", "be", "tributed"])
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
                if rem.len() >= verb_idx + 3
                    && rem[verb_idx + 1].is_word("it")
                    && rem[verb_idx + 2].tok == Token::LParen
                    && tokens[..idx]
                        .iter()
                        .any(|t| !t.in_paren && t.is_word("this"))
                {
                    return true;
                }
                if is_also && rem[verb_idx + 1].tok == Token::Quoted {
                    return true;
                }
            }
        }
    }

    // `You can Tribute ... when you Tribute Summon this card` (`VIP Whale`) /
    // `You can Tribute ... for the Tribute Summon of this card` (`Cloudian - Nimbusman`)
    if tokens.len() >= 8
        && tokens[0].is_word("you")
        && tokens[1].is_word("can")
        && matches!(
            tokens[2].tok,
            Token::ActionVerb(ActionVerbToken::Tribute)
                | Token::HeadCategory(HeadCategory::Tribute)
        )
        && (tokens.windows(3).any(|w| {
            !w[0].in_paren
                && w[0].tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
                && w[1].is_word("this")
                && w[2].tok == Token::HeadCategory(HeadCategory::Card)
        }) || tokens.windows(4).any(|w| {
            !w[0].in_paren
                && w[0].tok == Token::ActionVerb(ActionVerbToken::NormalSummon)
                && w[1].is_word("of")
                && w[2].is_word("this")
                && w[3].tok == Token::HeadCategory(HeadCategory::Card)
        }))
    {
        return true;
    }

    // `This card can [also] be Xyz/Special/Tribute Summoned ...`
    if tokens.len() >= 6
        && tokens[0].slice.eq_ignore_ascii_case("this")
        && tokens[1].tok == Token::HeadCategory(HeadCategory::Card)
        && tokens[2].slice.eq_ignore_ascii_case("can")
        && ((tokens[3].slice.eq_ignore_ascii_case("also")
            && tokens[4].slice.eq_ignore_ascii_case("be"))
            || (tokens[3].slice.eq_ignore_ascii_case("be")
                && matches!(
                    tokens[4].tok,
                    Token::ActionVerb(
                        ActionVerbToken::NormalSummon | ActionVerbToken::SpecialSummon
                    )
                )
                && tokens.iter().any(|t| !t.in_paren && t.is_word("by"))))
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
    if is_actionable_parenthetical_rule(tokens)
        && matches!(last_non_trivia, Some(Block::NumberedEffect { .. }))
    {
        return true;
    }
    let has_intervening_restriction = blocks
        .iter()
        .rev()
        .take_while(|b| {
            matches!(
                b,
                Block::TriviaGap { .. }
                    | Block::RestrictionBlock { .. }
                    | Block::FlavorOrReminder {
                        is_always_treated_as_rule: false,
                        ..
                    }
            )
        })
        .any(|b| matches!(b, Block::RestrictionBlock { .. }));
    let view = ClauseTokenView::from_tokens(tokens);
    let is_material_summon_rule = view.has_any_seq(&[
        &["using", "this", "card", "as", "material"],
        &["using", "this", "card", "as", "a", "material"],
        &["using", "this", "card", "as", "synchro", "material"],
        &["using", "this", "card", "as", "xyz", "material"],
        &["using", "this", "card", "as", "fusion", "material"],
        &["using", "this", "card", "as", "link", "material"],
    ]);
    let is_in_response_to = !has_intervening_restriction
        && !is_material_summon_rule
        && (view.has_word("cannot") || view.has_seq(&["neither", "player", "can"]))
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
                        &["choose", "the", "same", "effect"],
                        &["resolve", "each", "effect"],
                        &["choose", "the", "effect", "instead"],
                        &["activation", "and", "effect", "cannot", "be", "negated"],
                        &["activation", "cannot", "be", "negated"],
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
                &["the", "chosen", "card"],
                &["the", "chosen", "cards"],
                &["the", "chosen", "monster"],
                &["the", "chosen", "monsters"],
                &["the", "revealed", "card"],
                &["the", "revealed", "cards"],
                &["the", "revealed", "monster"],
                &["the", "revealed", "monsters"],
                &["the", "excavated", "card"],
                &["the", "excavated", "cards"],
                &["the", "excavated", "monster"],
                &["the", "excavated", "monsters"],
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

    if tokens.windows(4).any(|w| {
        !w[0].in_paren
            && !w[1].in_paren
            && !w[2].in_paren
            && !w[3].in_paren
            && w[0].is_word("equal")
            && w[1].is_word("to")
            && w[2].is_any_word(&["the", "that"])
            && w[3].is_word("roll")
    }) {
        return true;
    }

    if tokens.windows(5).any(|w| {
        !w[0].in_paren
            && !w[1].in_paren
            && !w[2].in_paren
            && !w[3].in_paren
            && !w[4].in_paren
            && w[0].is_word("at")
            && w[1].is_word("resolution")
            && w[2].is_word("of")
            && w[3].is_word("this")
            && w[4].is_word("effect")
    }) {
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
                    "zone",
                    "zones",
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
                let cont_tokens = tokenize_psct(cont_slice);
                let cont_view = ClauseTokenView::from_tokens_with_parens(&cont_tokens);
                let cont_excludes_dmg = crate::parser::view_excludes_damage_step(&cont_view);
                for prev in sentences.iter_mut() {
                    if let Some(c) = &mut prev.condition {
                        c.is_quick_effect = true;
                        if cont_excludes_dmg {
                            c.excludes_damage_step = true;
                        }
                    } else if let Some(cost) = &mut prev.cost_or_target {
                        cost.is_quick_effect = true;
                        if cont_excludes_dmg {
                            cost.excludes_damage_step = true;
                        }
                    }
                    prev.is_optional_when = false;
                }
            }
            if parsed.is_anaphoric_set_turn_grant {
                let prev_sets_trap_or_st = sentences
                    .iter()
                    .chain(bullets.iter().flat_map(|b| b.all_sentences()))
                    .any(|prev| sentence_sets_trap_or_st(raw_text, prev));
                if prev_sets_trap_or_st {
                    parsed.grants_set_turn_trap_activation = true;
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
            self_lock_zones_mask,
            ..
        }) => {
            for sc in &parsed.resolution.sub_clauses {
                if sc.is_self_lock {
                    *has_self_lock = true;
                    let sc_toks = slice_tokens_in_span(all_tokens, sc.body_span());
                    *self_lock_zones_mask |= crate::chunker::chunk_sub_clause(sc_toks)
                        .infer_prohibition_zones_mask(sc_toks);
                }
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

    if let Some(Block::NumberedEffect {
        span,
        sentences,
        bullets,
        ..
    }) = blocks.last_mut()
    {
        promote_anaphoric_set_turn_in_bullet(raw_text, sentences, &mut bullet);
        span.end = bullet.span.end;
        bullets.push(bullet);
    }
}

fn sentence_sets_trap_or_st(raw_text: &str, prev: &ParsedSentence) -> bool {
    prev.resolution
        .sub_clauses
        .iter()
        .any(|sc| sc.is_direct_st_set)
        || {
            let p_toks = tokenize_psct(prev.span.slice(raw_text));
            let p_view = ClauseTokenView::from_tokens(&p_toks);
            p_view.has_verb(ActionVerbToken::Set)
                && p_view.has_any_word(&[
                    "trap",
                    "traps",
                    "spell/trap",
                    "spells/traps",
                    "quick-play",
                ])
        }
}

fn sentence_mentions_set_and_st_context(
    raw_text: &str,
    parent_sentences: &[ParsedSentence],
    bullet_sent: &ParsedSentence,
) -> bool {
    if sentence_sets_trap_or_st(raw_text, bullet_sent) {
        return true;
    }
    let b_toks = tokenize_psct(bullet_sent.span.slice(raw_text));
    let b_view = ClauseTokenView::from_tokens(&b_toks);
    if !b_view.has_verb(ActionVerbToken::Set) {
        return false;
    }
    parent_sentences.iter().any(|ps| {
        let p_toks = tokenize_psct(ps.span.slice(raw_text));
        let p_view = ClauseTokenView::from_tokens(&p_toks);
        p_view.has_any_word(&["trap", "traps", "spell/trap", "spells/traps", "quick-play"])
    })
}

fn promote_anaphoric_set_turn_in_bullet(
    raw_text: &str,
    parent_sentences: &[ParsedSentence],
    bullet: &mut ModalBullet,
) {
    let mut prior_sets_st =
        sentence_mentions_set_and_st_context(raw_text, parent_sentences, &bullet.sentence);
    for ts in &mut bullet.trailing_sentences {
        if ts.is_anaphoric_set_turn_grant && prior_sets_st {
            ts.grants_set_turn_trap_activation = true;
        }
        if sentence_mentions_set_and_st_context(raw_text, parent_sentences, ts) {
            prior_sets_st = true;
        }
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

/// Finds the token index of the top-level `"by"` introducing an inherent summon procedure action
/// (`"by Tributing ..."`, `"by banishing ..."`, `"by sending ..."`, `"by shuffling ..."`,
/// `"by discarding ..."`, `"by returning ..."`, etc.), ignoring `"by a card effect"` / `"by other ways"`
/// and `"by having ..."`.
pub(crate) fn find_inherent_summon_proc_by_idx(tokens: &[SpannedToken<'_>]) -> Option<usize> {
    for (idx, t) in tokens.iter().enumerate() {
        if t.in_paren || !t.is_word("by") {
            continue;
        }
        let Some(next) = tokens.get(idx + 1).filter(|n| !n.in_paren) else {
            continue;
        };
        let is_proc_verb = matches!(
            next.tok,
            Token::ActionVerb(
                ActionVerbToken::Banish
                    | ActionVerbToken::Send
                    | ActionVerbToken::Tribute
                    | ActionVerbToken::Discard
                    | ActionVerbToken::Shuffle
                    | ActionVerbToken::Return
                    | ActionVerbToken::Detach
                    | ActionVerbToken::Pay
                    | ActionVerbToken::Place
                    | ActionVerbToken::Set
                    | ActionVerbToken::Attach
            )
        ) || next.tok == Token::HeadCategory(HeadCategory::Tribute)
            || next.is_word("removing")
            || next.is_word("releasing")
            || next.is_word("equipping")
            || next.is_word("changing")
            || next.is_word("flipping");
        if is_proc_verb {
            return Some(idx);
        }
    }
    None
}

fn compute_self_lock_zones_mask(sent_tokens: &[SpannedToken<'_>]) -> u16 {
    let mut mask = 0u16;
    let mut seg_start = 0usize;
    for (ti, tok) in sent_tokens.iter().enumerate() {
        if !tok.in_paren && tok.tok == Token::Period {
            let seg = &sent_tokens[seg_start..ti];
            if !seg.is_empty() {
                mask |= crate::chunker::chunk_sub_clause(seg).infer_prohibition_zones_mask(seg);
            }
            seg_start = ti + 1;
        }
    }
    if seg_start < sent_tokens.len() {
        let seg = &sent_tokens[seg_start..];
        mask |= crate::chunker::chunk_sub_clause(seg).infer_prohibition_zones_mask(seg);
    }
    mask
}

/// Finds the start of a non-cost state condition `"by having ..."` / `"by there being ..."`
/// inside an inherent summon sentence (e.g., Rainbow Dragon, Orbital Hydralander, Windrose).
pub(crate) fn find_inherent_summon_state_by_idx(sent_tokens: &[SpannedToken<'_>]) -> Option<usize> {
    for idx in 0..sent_tokens.len() {
        if sent_tokens[idx].in_paren || !sent_tokens[idx].is_word("by") {
            continue;
        }
        let Some(next_idx) = ((idx + 1)..sent_tokens.len()).find(|&k| !sent_tokens[k].in_paren)
        else {
            continue;
        };
        let next = &sent_tokens[next_idx];
        if next.is_any_word(&["having", "possessing"]) {
            return Some(idx);
        }
        if next.is_word("there") {
            let after_there = ((next_idx + 1)..sent_tokens.len())
                .find(|&k| !sent_tokens[k].in_paren)
                .map(|k| &sent_tokens[k]);
            if after_there.is_some_and(|t| t.is_word("being")) {
                return Some(idx);
            }
        }
    }
    None
}

pub(crate) fn parse_inherent_summon_semantics(
    sent_str: &str,
    sent_tokens: &[SpannedToken<'_>],
) -> (bool, bool, bool, String) {
    let view = ClauseTokenView::from_tokens_with_parens(sent_tokens);
    let tributes_opponent_monsters = tributes_or_uses_opponent_monsters(sent_tokens, &view);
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
    // Only inspect summon-origin tokens AFTER the summon verb and BEFORE `"by <action>"` /
    // `"by having"` / `"by there being"` so neither a leading `"If ... in your GY,"` condition
    // (Fairyant the Circular Sorcerer) nor a state/cost clause `"by having ... in your GY"`
    // (Rainbow Dragon, Orbital Hydralander, Windrose) misclassifies self-summon origin as GY.
    let proc_by_end = find_inherent_summon_proc_by_idx(sent_tokens).unwrap_or(sent_tokens.len());
    let state_by_end = find_inherent_summon_state_by_idx(sent_tokens).unwrap_or(sent_tokens.len());
    let cond_word_end = sent_tokens[first_summon_idx..]
        .iter()
        .position(|t| !t.in_paren && t.is_any_word(&["while", "if", "when"]))
        .map(|rel| first_summon_idx + rel)
        .unwrap_or(sent_tokens.len());
    let summon_origin_end = proc_by_end.min(state_by_end).min(cond_word_end);
    let summon_origin_start = first_summon_idx.min(summon_origin_end);
    let summons_from_gy_or_banished = sent_tokens[summon_origin_start..summon_origin_end]
        .iter()
        .any(|t| {
            matches!(
                t.tok,
                Token::Zone(
                    crate::visualizer::DuelZone::GY | crate::visualizer::DuelZone::Banished
                )
            )
        });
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
