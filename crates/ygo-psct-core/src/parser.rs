use crate::chunker::{ClausePolarity as ChunkPolarity, ModifierKind, ObliqueRole};
use crate::lexer::{
    format_clause_summary_label, is_active_tribute_verb_at, slice_tokens_in_span,
    split_outer_trivia, tokenize_psct, ActionVerbToken, ClauseTokenView, HeadCategory,
    SpannedToken, SubTypeToken, Token,
};
use crate::types::{
    AffectedItemClass, AnnotatedSpan, ClauseActor, ClauseLocationSemantics, ClausePolarity,
    ConditionClause, ConjunctionKind, ConjunctionToken, CostOrTargetClause, EntitySpan,
    NegateScope, OptScope, ParsedSentence, ResolutionClause, ResolutionSubClause, Span,
    TargetController, TriggerKind,
};
use crate::visualizer::{DuelPhase, DuelZone};

/// Parses a single sentence slice `raw_text[sentence_span.start..sentence_span.end]`
/// into its PSCT Condition (`:`), Cost/Target (`;`), and Resolution sub-clauses
/// using the `logos` DFA token stream.
///
/// Initially populates leaf spans with `EntitySpan::PlainText`; Pass 3 (`ner.rs`)
/// and `visualizer.rs` enrich those leaf spans and attach `VisualStep`s.
pub fn parse_sentence(raw_text: &str, sentence_span: Span) -> ParsedSentence {
    let slice = sentence_span.slice(raw_text);
    let (leading_trivia, content_span, trailing_trivia) =
        split_outer_trivia(slice, sentence_span.start);
    if content_span.is_empty() {
        return empty_parsed_sentence(sentence_span, leading_trivia, content_span, trailing_trivia);
    }
    let content_str = content_span.slice(raw_text);
    let tokens = tokenize_psct(content_str);
    parse_sentence_inner(
        raw_text,
        sentence_span,
        leading_trivia,
        content_span,
        trailing_trivia,
        content_span.start,
        &tokens,
    )
}

/// Parses a single sentence using a pre-tokenized `all_tokens` slice (`DC-F14`),
/// avoiding redundant per-sentence `tokenize_psct` calls and heap allocations.
pub(crate) fn parse_sentence_with_tokens(
    raw_text: &str,
    sentence_span: Span,
    all_tokens: &[SpannedToken<'_>],
) -> ParsedSentence {
    let slice = sentence_span.slice(raw_text);
    let (leading_trivia, content_span, trailing_trivia) =
        split_outer_trivia(slice, sentence_span.start);
    if content_span.is_empty() {
        return empty_parsed_sentence(sentence_span, leading_trivia, content_span, trailing_trivia);
    }
    let raw_tokens = slice_tokens_in_span(all_tokens, content_span);
    let unwrapped = crate::splitter::unwrap_actionable_paren_tokens(raw_tokens);
    let tokens = unwrapped.as_ref();
    parse_sentence_inner(
        raw_text,
        sentence_span,
        leading_trivia,
        content_span,
        trailing_trivia,
        0,
        tokens,
    )
}

fn empty_parsed_sentence(
    sentence_span: Span,
    leading_trivia: Span,
    content_span: Span,
    trailing_trivia: Span,
) -> ParsedSentence {
    ParsedSentence {
        span: sentence_span,
        leading_trivia,
        condition: None,
        cost_or_target: None,
        resolution: ResolutionClause {
            span: content_span,
            sub_clauses: Vec::new(),
            starts_with_you_can: false,
            mentions_main_deck: false,
            is_modal_preamble: false,
            is_sequential_bullet_preamble: false,
            summary_label: String::new(),
        },
        trailing_trivia,
        opt_scope: OptScope::None,
        is_optional_when: false,
        is_destruction_replacement: false,
        is_trap_hand_activation: false,
        is_spell_hand_activation: false,
        is_trap_set_turn_activation: false,
        is_quick_effect_continuation: false,
        is_conditional_name_alias: false,
        starts_with_activate_this_card: false,
        is_otherwise_fallback: false,
        is_must_be_in_gy_to_activate: false,
        grants_material_effect_bullets: false,
        grants_xmaterial_effect_bullets: false,
        grants_material_check_bullets: false,
        grants_field_monster_effect_bullets: false,
        establishes_equip_subject: false,
        grants_continuous_effect_bullets: false,
        grants_set_turn_trap_activation: false,
        is_quick_effect_inline: false,
        is_anaphoric_set_turn_grant: false,
    }
}

fn parse_sentence_inner(
    raw_text: &str,
    sentence_span: Span,
    leading_trivia: Span,
    content_span: Span,
    trailing_trivia: Span,
    token_base: usize,
    tokens: &[SpannedToken<'_>],
) -> ParsedSentence {
    let semi_abs = tokens
        .iter()
        .find(|t| !t.in_paren && t.tok == Token::Semicolon)
        .map(|t| token_base + t.span.start);

    // Use the last top-level colon before `semi_abs` (excluding `either:` / `OR:` and
    // target-list colons like `"you can Tribute ... to Special Summon from your hand or Deck: 1 ..."`)
    // so multi-colon bullet prefixes (`Heads: When ...:`, `4+: Once per turn:`) group into ConditionClause.
    let valid_colon_abs = tokens
        .iter()
        .enumerate()
        .rfind(|&(idx, t)| {
            !t.in_paren
                && t.tok == Token::Colon
                && semi_abs.is_none_or(|s| token_base + t.span.start < s)
                && !tokens
                    .get(idx.wrapping_sub(1))
                    .is_some_and(|prev| prev.is_any_word(&["either", "or"]))
                && !(semi_abs.is_none()
                    && ClauseTokenView::from_tokens(&tokens[..idx]).has_seq(&["you", "can"])
                    && ClauseTokenView::from_tokens(&tokens[..idx])
                        .has_seq(&["to", "special", "summon"]))
        })
        .map(|(_, t)| token_base + t.span.start);

    // Official TCG/OCG errata edge cases where a cost or target clause is delimited by a colon
    // instead of a semicolon (e.g. `Zenmairch`, `Epigonen, the Impersonation Invader`,
    // `Mekk-Knight Spectrum Supreme`, `Gunkan Suship Uni`, `Division`).
    let (valid_colon_abs, semi_abs) = match (valid_colon_abs, semi_abs) {
        (Some(c_abs), None) => {
            let rel_pre = Span::new(
                content_span.start.saturating_sub(token_base),
                c_abs.saturating_sub(token_base),
            );
            let pre_toks = slice_tokens_in_span(tokens, rel_pre);
            let pre_view = ClauseTokenView::from_tokens(pre_toks);
            let has_cond_head = pre_view.has_any_word(&[
                "if", "when", "while", "once", "during", "after", "before", "at", "quick", "flip",
                "each",
            ]);
            let starts_cost_or_target = pre_view.starts_with_seq(&["target"])
                || pre_view.starts_with_seq(&["you", "can", "target"])
                || pre_view.starts_with_seq(&["tribute"])
                || pre_view.starts_with_seq(&["you", "can", "tribute"])
                || pre_view.starts_with_seq(&["send"])
                || pre_view.starts_with_seq(&["you", "can", "send"])
                || pre_view.starts_with_seq(&["discard"])
                || pre_view.starts_with_seq(&["you", "can", "discard"])
                || pre_view.starts_with_seq(&["banish"])
                || pre_view.starts_with_seq(&["you", "can", "banish"])
                || pre_view.starts_with_seq(&["pay"])
                || pre_view.starts_with_seq(&["you", "can", "pay"]);
            if !has_cond_head
                && starts_cost_or_target
                && !pre_view.has_seq(&["to", "special", "summon"])
            {
                (None, Some(c_abs))
            } else {
                (Some(c_abs), None)
            }
        }
        other => other,
    };

    let mut cursor_abs = content_span.start;

    let condition = match valid_colon_abs {
        Some(c_abs) => {
            let clause_span = Span::new(content_span.start, c_abs);
            let colon_span = Span::new(c_abs, c_abs + 1);
            let rel_span = Span::new(
                clause_span.start.saturating_sub(token_base),
                clause_span.end.saturating_sub(token_base),
            );
            let cond_tokens = slice_tokens_in_span(tokens, rel_span);
            let cond = build_condition_clause(clause_span, colon_span, cond_tokens);
            cursor_abs = c_abs + 1;
            Some(cond)
        }
        None => None,
    };

    let is_period_activate_targeting = semi_abs.is_none() && condition.is_none() && {
        let full_v = ClauseTokenView::from_tokens(tokens);
        full_v.starts_with_seq(&["activate", "this", "card", "by", "targeting"])
            || [
                "sending",
                "banishing",
                "discarding",
                "tributing",
                "revealing",
                "paying",
                "detaching",
            ]
            .iter()
            .any(|g| {
                full_v.starts_with_seq(&["activate", "this", "card", "by", g])
                    || full_v.starts_with_seq(&["activate", "by", g])
                    || full_v.starts_with_seq(&[
                        "you", "can", "activate", "this", "card", "the", "turn", "it", "was",
                        "set", ",", "by", g,
                    ])
                    || full_v.starts_with_seq(&[
                        "you", "can", "activate", "this", "card", "the", "turn", "it", "was",
                        "set", "by", g,
                    ])
            })
    };

    // Period-terminated modal cost preamble (`Daigusto Emeral`, `Number 46: Dragluon`,
    // `Awakening of the Crystal Ultimates`, `Wightmare`, `Evil★Twin GG EZ`, `Gateway of the Six`):
    // `"You can detach 1 material from this card, then activate 1 of these effects."` /
    // `"You can remove Bushido Counters from your field to activate 1 of these effects."`
    // Split the activation cost before `", then / to activate 1 of ..."` into `cost_or_target`,
    // keeping `"activate 1 of these effects."` as `resolution` so `is_modal_preamble` stays intact.
    let period_modal_cost_split_abs: Option<(usize, usize)> =
        if semi_abs.is_none() && !is_period_activate_targeting {
            let tail_rel = Span::new(
                cursor_abs.saturating_sub(token_base),
                content_span.end.saturating_sub(token_base),
            );
            let tail_toks = slice_tokens_in_span(tokens, tail_rel);
            tail_toks.iter().enumerate().find_map(|(idx, t)| {
                if t.in_paren {
                    return None;
                }
                let is_then_or_and_conj = matches!(
                    t.tok,
                    Token::Conjunction(ConjunctionKind::Then | ConjunctionKind::AndIfYouDo)
                ) || t.is_word("to")
                    || (t.tok == Token::Comma
                        && tail_toks
                            .get(idx + 1)
                            .is_some_and(|n| !n.in_paren && n.tok == Token::And));
                if !is_then_or_and_conj {
                    return None;
                }
                let after_idx = if t.tok == Token::Comma {
                    idx + 2
                } else {
                    idx + 1
                };
                if after_idx >= tail_toks.len() {
                    return None;
                }
                let after_view = ClauseTokenView::from_tokens(&tail_toks[after_idx..]);
                let starts_activate_modal = after_view
                    .starts_with_seq(&["activate", "1", "of", "these", "effects"])
                    || after_view.starts_with_seq(&[
                        "activate",
                        "1",
                        "of",
                        "the",
                        "following",
                        "effects",
                    ])
                    || after_view.starts_with_seq(&["activate", "one", "of", "these", "effects"])
                    || after_view.starts_with_seq(&["activate", "these", "effects"]);
                if !starts_activate_modal {
                    return None;
                }
                let before_slice = &tail_toks[..idx];
                let has_cost_verb = before_slice.iter().enumerate().any(|(b_idx, bt)| {
                    !bt.in_paren
                        && (matches!(
                            bt.tok,
                            Token::ActionVerb(
                                ActionVerbToken::Detach
                                    | ActionVerbToken::Reveal
                                    | ActionVerbToken::Discard
                                    | ActionVerbToken::Tribute
                                    | ActionVerbToken::Send
                                    | ActionVerbToken::Banish
                            )
                        ) || crate::lexer::is_active_tribute_verb_at(before_slice, b_idx)
                            || bt.is_any_word(&["remove", "removing"]))
                });
                if !has_cost_verb {
                    return None;
                }
                let cost_end_abs = token_base + t.span.start;
                let res_start_abs = token_base + tail_toks[after_idx].span.start;
                (cost_end_abs > cursor_abs && res_start_abs <= content_span.end)
                    .then_some((cost_end_abs, res_start_abs))
            })
        } else {
            None
        };

    let mut cost_or_target = match semi_abs {
        Some(s_abs) if s_abs >= cursor_abs => {
            let clause_span = Span::new(cursor_abs, s_abs);
            let semicolon_span = Span::new(s_abs, s_abs + 1);
            let rel_span = Span::new(
                clause_span.start.saturating_sub(token_base),
                clause_span.end.saturating_sub(token_base),
            );
            let cost_tokens = slice_tokens_in_span(tokens, rel_span);
            let cost_str = clause_span.slice(raw_text);
            let cost =
                build_cost_or_target_clause(clause_span, semicolon_span, cost_str, cost_tokens);
            cursor_abs = s_abs + 1;
            Some(cost)
        }
        _ if is_period_activate_targeting => {
            let clause_span = content_span;
            let semicolon_span = Span::new(content_span.end, content_span.end);
            let cost_str = clause_span.slice(raw_text);
            let cost = build_cost_or_target_clause(clause_span, semicolon_span, cost_str, tokens);
            cursor_abs = content_span.end;
            Some(cost)
        }
        _ if period_modal_cost_split_abs.is_some() => {
            let (cost_end_abs, res_start_abs) = period_modal_cost_split_abs.unwrap();
            let clause_span = Span::new(cursor_abs, cost_end_abs);
            let semicolon_span = Span::new(cost_end_abs, res_start_abs);
            let rel_span = Span::new(
                clause_span.start.saturating_sub(token_base),
                clause_span.end.saturating_sub(token_base),
            );
            let cost_tokens = slice_tokens_in_span(tokens, rel_span);
            let cost_str = clause_span.slice(raw_text);
            let cost =
                build_cost_or_target_clause(clause_span, semicolon_span, cost_str, cost_tokens);
            cursor_abs = res_start_abs;
            Some(cost)
        }
        _ => None,
    };

    // Propagate antecedent condition's controller onto anaphoric targets
    // (`"If your opponent has 2 cards in their Pendulum Zones: Target those 2 cards"`,
    // `"If a Flip monster(s) you control is flipped face-up: You can target 1 of them"`,
    // `"When your opponent Special Summons a monster(s): Activate this card by targeting 1 of those Summoned monsters, with less ATK than ..."`).
    if let (Some(cond), Some(cost)) = (condition.as_ref(), cost_or_target.as_mut()) {
        if cost.targets {
            let cost_rel = Span::new(
                cost.span.start.saturating_sub(token_base),
                cost.span.end.saturating_sub(token_base),
            );
            let cost_toks = slice_tokens_in_span(tokens, cost_rel);
            let cost_v = ClauseTokenView::from_tokens(cost_toks);
            let cond_rel = Span::new(
                cond.span.start.saturating_sub(token_base),
                cond.span.end.saturating_sub(token_base),
            );
            let cond_toks = slice_tokens_in_span(tokens, cond_rel);
            let cond_full_v = ClauseTokenView::from_tokens(cond_toks);

            // Resolve possessive `"their GY"` / `"their field"` / `"they control"` in a Target
            // clause when the antecedent condition explicitly names `"your opponent"` (`Kycoo`).
            if cost.target_controller != TargetController::OpponentControl
                && cost_v.has_any_seq(&[
                    &["in", "their", "gy"],
                    &["in", "their", "graveyard"],
                    &["on", "their", "field"],
                    &["they", "control"],
                ])
                && !cost_v.has_any_word(&["your", "either", "both"])
                && cond_full_v.has_any_word(&["opponent", "opponent's"])
                && !cond_full_v.has_any_seq(&[
                    &["both", "players"],
                    &["either", "player"],
                    &["each", "player"],
                ])
            {
                cost.target_controller = TargetController::OpponentControl;
            }

            if matches!(
                cost.target_controller,
                TargetController::Any | TargetController::AllOnField
            ) {
                let has_anaphoric_target = cost_v.has_any_seq(&[
                    &["target", "those"],
                    &["target", "that"],
                    &["target", "it"],
                    &["target", "them"],
                    &["target", "the", "one"],
                    &["target", "1", "of", "them"],
                    &["target", "1", "of", "those"],
                    &["targeting", "1", "of", "them"],
                    &["targeting", "1", "of", "those"],
                    &["targeting", "that"],
                    &["targeting", "those"],
                ]) && !cost_v
                    .has_any_seq(&[&["target", "that", "many"], &["targeting", "that", "many"]]);
                // Bound explicit controller check before comparative phrases (`"with less ATK than..."`).
                let pre_comp_end = cost_toks
                    .iter()
                    .position(|t| {
                        !t.in_paren
                            && t.is_any_word(&["than", "whose", "equal", "less", "lower", "higher"])
                    })
                    .unwrap_or(cost_toks.len());
                let pre_comp_v = ClauseTokenView::from_tokens(&cost_toks[..pre_comp_end]);
                let cost_has_explicit_ctrl = pre_comp_v.has_any_word(&[
                    "your",
                    "opponent",
                    "opponent's",
                    "either",
                    "both",
                    "their",
                    "control",
                    "controls",
                ]);
                if has_anaphoric_target && !cost_has_explicit_ctrl {
                    // Truncate trailing `"while this card is in your ..."` self-location clauses and
                    // `"because of your card effect"` causal phrases so this card's own location or
                    // effect ownership does not override the triggering monster's controller
                    // (`Trickstar Colchica`, `Fallin' Cheatah`, `Traptrix Allomerus`).
                    let cond_while_end = cond_toks
                        .windows(3)
                        .position(|w| {
                            !w[0].in_paren
                                && w[0].is_word("while")
                                && w[1].is_word("this")
                                && matches!(w[2].tok, Token::HeadCategory(_))
                        })
                        .unwrap_or(cond_toks.len());
                    let cond_because_end = cond_toks
                        .iter()
                        .position(|t| !t.in_paren && t.is_word("because"))
                        .unwrap_or(cond_toks.len());
                    let cond_event_end = cond_while_end.min(cond_because_end);
                    let cond_v = ClauseTokenView::from_tokens(&cond_toks[..cond_event_end]);
                    let is_event_subset_target = cost_v.has_any_seq(&[
                        &["target", "1", "of", "them"],
                        &["target", "1", "of", "those"],
                        &["targeting", "1", "of", "them"],
                        &["targeting", "1", "of", "those"],
                    ]) && cond_v.has_any_word(&[
                        "destroyed",
                        "sent",
                        "banished",
                        "summoned",
                        "summons",
                    ]);
                    let cond_opp = cond_v.has_any_seq(&[
                        &["your", "opponent", "has"],
                        &["your", "opponent", "controls"],
                        &["your", "opponent", "sets"],
                        &["to", "your", "opponent's", "field"],
                        &["on", "your", "opponent's", "field"],
                        &["in", "their"],
                    ]);
                    let cond_self = cond_v.has_any_seq(&[
                        &["you", "control"],
                        &["you", "have"],
                        &["in", "your", "monster"],
                        &["in", "your", "pendulum"],
                        &["in", "your", "spell"],
                        &["in", "your", "gy"],
                        &["to", "your", "gy"],
                        &["to", "your", "graveyard"],
                    ]);
                    let cond_explicit_dest_side = cond_v.has_any_seq(&[
                        &["to", "your", "gy"],
                        &["to", "your", "graveyard"],
                        &["to", "your", "opponent's", "field"],
                        &["on", "your", "opponent's", "field"],
                        &["your", "opponent", "sets"],
                    ]);
                    if !is_event_subset_target || cond_explicit_dest_side {
                        if cond_opp && !cond_self {
                            cost.target_controller = TargetController::OpponentControl;
                        } else if cond_self && !cond_opp && !cond_v.has_word("either") {
                            cost.target_controller = TargetController::SelfControl;
                        }
                    }
                }
            }
        }
    }

    let res_span = Span::new(cursor_abs, content_span.end);
    let rel_res = Span::new(
        res_span.start.saturating_sub(token_base),
        res_span.end.saturating_sub(token_base),
    );
    let res_tokens = slice_tokens_in_span(tokens, rel_res);
    let res_view_pre = ClauseTokenView::from_tokens(res_tokens);
    let res_summons_self_from_hand_coord = res_view_pre.has_any_seq(&[
        &[
            "special", "summon", "both", "this", "card", "from", "your", "hand",
        ],
        &[
            "special", "summon", "both", "this", "card", "in", "your", "hand",
        ],
        &[
            "special", "summon", "this", "card", "from", "your", "hand", "and",
        ],
    ]) || (cost_or_target
        .as_ref()
        .is_some_and(|c| c.reveals_for_cost)
        && res_view_pre.has_any_seq(&[
            &[
                "special", "summon", "either", "the", "revealed", "monster", "or", "this", "card",
            ],
            &[
                "special", "summon", "either", "that", "monster", "or", "this", "card",
            ],
            &["special", "summon", "either", "this", "card", "or"],
        ]));
    let mut condition = condition;
    if res_summons_self_from_hand_coord {
        if let Some(ref mut cost) = cost_or_target {
            cost.activates_from_hand_self = true;
        } else if let Some(ref mut cond) = condition {
            cond.activates_from_hand = true;
            cond.self_in_hand = true;
        }
    }
    let is_activated = condition.is_some() || cost_or_target.is_some();
    let sent_targets = cost_or_target.as_ref().is_some_and(|c| c.targets);
    let mut resolution =
        parse_resolution_clause_with_tokens(raw_text, res_span, token_base, res_tokens);
    enrich_resolution_semantics(
        &mut resolution,
        token_base,
        res_tokens,
        condition.as_ref(),
        cost_or_target.as_ref(),
        is_activated,
        sent_targets,
    );

    let sent_view = ClauseTokenView::from_tokens(tokens);
    let sent_paren_view = ClauseTokenView::from_tokens_with_parens(tokens);
    let opt_scope = parse_sentence_opt_scope(tokens, &sent_view);
    let is_quick_effect_inline = tokens.iter().any(|t| t.in_paren)
        && sent_paren_view.has_any_seq(&[
            &["this", "is", "a", "quick", "effect"],
            &["this", "effect", "becomes", "a", "quick", "effect"],
        ]);
    let is_quick = is_quick_effect_inline
        || condition.as_ref().is_some_and(|c| c.is_quick_effect)
        || cost_or_target.as_ref().is_some_and(|c| c.is_quick_effect);
    let after_colon_starts_you_can = match &cost_or_target {
        Some(c) => c.starts_with_you_can,
        None => resolution.starts_with_you_can,
    };
    let is_optional_when = !is_quick
        && condition.as_ref().is_some_and(|c| c.can_miss_timing_when)
        && after_colon_starts_you_can;

    let res_view = ClauseTokenView::from_tokens(res_tokens);
    let is_destruction_replacement = sent_view.has_word("instead")
        && (sent_view.has_seq(&["would", "be", "destroyed"])
            || (sent_view.has_seq(&["if", "a"]) && res_view.has_word("destroyed")));
    let is_trap_hand_activation = sent_view.has_any_seq(&[
        &["activate", "this", "card", "from", "your", "hand"],
        &["activated", "from", "your", "hand"],
    ]);
    let is_spell_hand_activation = !sent_view.has_word("cannot")
        && sent_view.has_any_word(&["activate", "activates", "activated"])
        && sent_view.has_seq(&["from", "your", "hand"])
        && sent_view.has_any_word(&["spell", "spells"])
        && !sent_view.has_any_word(&["trap", "traps"]);
    let sent_prohibits_set_turn_act = sent_view.has_any_seq(&[
        &["cannot", "be", "activated"],
        &["can't", "be", "activated"],
        &["cannot", "activate"],
        &["can't", "activate"],
    ]);
    let is_trap_set_turn_activation = !sent_prohibits_set_turn_act
        && (sent_view.has_any_seq(&[
            &[
                "activate", "this", "card", "the", "turn", "it", "was", "set",
            ],
            &["activated", "the", "turn", "it", "was", "set"],
            &["activate", "it", "the", "turn", "it", "was", "set"],
        ]) || (!is_activated
            && (sent_view.starts_with_seq(&["if", "set"])
                || sent_view.starts_with_seq(&["if", "this", "card", "was", "set"])
                || sent_view.starts_with_seq(&["that", "set"])
                || sent_view.starts_with_seq(&["those", "set"])
                || sent_view.starts_with_seq(&["the", "set"]))
            && sent_view.has_any_seq(&[
                &["can", "be", "activated", "this", "turn"],
                &["can", "be", "activated", "the", "turn"],
                &["activate", "it", "this", "turn"],
                &["activate", "them", "this", "turn"],
            ])));
    let has_inline_set_turn_grant = !is_trap_set_turn_activation
        && !sent_prohibits_set_turn_act
        && sent_view.has_verb(ActionVerbToken::Set)
        && sent_view.has_any_word(&["trap", "traps", "quick-play"])
        && sent_view.has_any_seq(&[
            &["it", "can", "be", "activated", "this", "turn"],
            &["they", "can", "be", "activated", "this", "turn"],
            &["it", "can", "be", "activated", "the", "turn"],
            &["they", "can", "be", "activated", "the", "turn"],
            &["you", "can", "activate", "it", "this", "turn"],
            &["you", "can", "activate", "them", "this", "turn"],
            &["you", "can", "activate", "it", "the", "turn"],
            &["you", "can", "activate", "them", "the", "turn"],
        ]);
    let is_anaphoric_set_turn_grant = has_inline_set_turn_grant
        || (!is_activated
            && !sent_prohibits_set_turn_act
            && !is_trap_set_turn_activation
            && (sent_view.starts_with_seq(&["it", "can", "be", "activated", "this", "turn"])
                || sent_view.starts_with_seq(&["they", "can", "be", "activated", "this", "turn"])
                || sent_view.starts_with_seq(&["it", "can", "be", "activated", "the", "turn"])
                || sent_view.starts_with_seq(&["they", "can", "be", "activated", "the", "turn"])
                || (sent_view.starts_with_seq(&["these", "set"])
                    && sent_view.has_seq(&["can", "be", "activated", "this", "turn"]))));
    let is_quick_effect_continuation = sent_view
        .starts_with_seq(&["this", "is", "a", "quick", "effect"])
        || sent_view.starts_with_seq(&[
            "this",
            "effect",
            "can",
            "be",
            "activated",
            "during",
            "either",
            "player's",
        ]);
    let is_conditional_name_alias = res_view.has_seq(&["name", "becomes", "\""])
        && (res_view.has_word("field") || res_view.has_zone(DuelZone::GY));
    let starts_with_activate_this_card = sent_view.starts_with_seq(&["activate", "this", "card"]);
    let is_otherwise_fallback = sent_view.starts_with_seq(&["otherwise"]);
    let is_must_be_in_gy_to_activate = (!is_activated
        && sentence_must_be_in_gy_to_activate(tokens))
        || cost_or_target.as_ref().is_some_and(|c| {
            let ct = slice_tokens_in_span(tokens, c.span);
            let cv = ClauseTokenView::from_tokens(ct);
            cv.has_any_seq(&[
                &["activate", "this", "effect", "in", "the", "gy"],
                &["activate", "this", "effect", "in", "your", "gy"],
                &["activate", "this", "effect", "in", "the", "graveyard"],
                &["activate", "this", "effect", "in", "your", "graveyard"],
            ]) || (c.targets
                && c.target_zones.contains(&DuelZone::GY)
                && cv.has_seq(&["including", "this", "card"]))
        });
    let is_xmaterial_grant_preamble = sent_view.has_any_seq(&[
        &["has", "this", "card", "as", "material"],
        &["has", "this", "card", "as", "xyz", "material"],
    ]);
    let has_gains_bullet_effect = sent_view.has_any_seq(&[
        &["gains", "this", "effect"],
        &["gains", "these", "effects"],
        &["gains", "the", "following", "effect"],
        &["gains", "the", "following", "effects"],
    ]);
    let has_plural_gain_bullet_effect = sent_view.has_any_seq(&[
        &["gain", "this", "effect"],
        &["gain", "these", "effects"],
        &["gain", "the", "following", "effect"],
        &["gain", "the", "following", "effects"],
    ]);
    let grants_xmaterial_effect_bullets =
        !is_activated && is_xmaterial_grant_preamble && has_gains_bullet_effect;
    let grants_material_effect_bullets = !is_activated
        && !is_xmaterial_grant_preamble
        && (sent_view.has_any_seq(&[
            &["as", "material", "gains"],
            &["as", "xyz", "material", "gains"],
            &["as", "synchro", "material", "gains"],
            &["as", "fusion", "material", "gains"],
            &["as", "link", "material", "gains"],
            &["using", "this", "card", "as", "material"],
        ]) || (sent_view.has_seq(&["as", "material"])
            && sent_view.has_seq(&["including", "this", "card"])))
        && has_gains_bullet_effect;
    let establishes_equip_subject = !is_activated
        && (sent_view.starts_with_seq(&["equip", "only", "to"])
            || sent_view.starts_with_seq(&["you", "can", "only", "equip", "this", "card", "to"]));
    let grants_material_check_bullets = !grants_xmaterial_effect_bullets
        && !grants_material_effect_bullets
        && (sent_view.has_any_seq(&[
            &["used", "as", "fusion", "material", "for", "this", "card"],
            &["used", "as", "synchro", "material", "for", "this", "card"],
            &["used", "as", "xyz", "material", "for", "this", "card"],
            &["used", "as", "link", "material", "for", "this", "card"],
            &["by", "tributing", "1", "of", "the", "following"],
            &["by", "tributing", "these", "monsters"],
        ]) && (has_gains_bullet_effect
            || sent_view.has_any_seq(&[
                &["gets", "the", "appropriate", "effect"],
                &["gains", "the", "appropriate", "effects"],
                &["gains", "the", "appropriate", "effect"],
            ])));
    let grants_field_monster_effect_bullets = !is_activated
        && !grants_xmaterial_effect_bullets
        && !grants_material_effect_bullets
        && (has_gains_bullet_effect || has_plural_gain_bullet_effect)
        && !sent_view.has_any_seq(&[
            &["this", "card", "gains"],
            &["this", "monster", "gains"],
            &["equipped", "monster", "gains"],
            &["summoned", "using"],
            &["as", "material"],
            &["as", "xyz", "material"],
        ])
        && (sent_view.has_seq(&["you", "control"]) || sent_view.has_seq(&["on", "the", "field"]));

    let grants_continuous_effect_bullets = !grants_material_effect_bullets
        && !grants_xmaterial_effect_bullets
        && (sent_view.has_any_seq(&[
            &["this", "card", "gains", "this", "effect"],
            &["this", "card", "gains", "these", "effects"],
            &["this", "card", "gains", "the", "following", "effect"],
            &["this", "card", "gains", "the", "following", "effects"],
            &["this", "card", "gets", "the", "appropriate", "effect"],
            &["gain", "the", "appropriate", "effect"],
            &["this", "card", "gets", "the", "following", "effect"],
            &["this", "monster", "gets", "the", "following", "effect"],
            &["equip", "spell", "with", "these", "effects"],
            &["equip", "spell", "with", "this", "effect"],
            &["equip", "spell", "with", "the", "following", "effect"],
            &["equip", "spell", "with", "the", "following", "effects"],
            &["equip", "card", "with", "these", "effects"],
            &["equip", "card", "with", "this", "effect"],
            &["equip", "card", "with", "the", "following", "effect"],
            &["equip", "card", "with", "the", "following", "effects"],
            &["effect", "monster", "with", "the", "following", "effect"],
            &[
                "equip",
                "this",
                "card",
                "to",
                "it",
                "with",
                "the",
                "following",
                "effect",
            ],
            &[
                "equip",
                "this",
                "card",
                "to",
                "it",
                "with",
                "the",
                "following",
                "effects",
            ],
            &["apply", "this", "effect", "until", "the", "end", "of"],
            &["apply", "this", "effect", "for", "the", "rest", "of"],
            &["each", "player", "receives", "effects"],
        ]) || (sent_view.has_word("battles")
            && sent_view.has_seq(&["apply", "these", "effects"]))
            || sent_view.has_any_seq(&[
                &["gains", "the", "following", "effect", "based", "on"],
                &["gains", "effects", "based", "on"],
                &["gains", "these", "effects", "based", "on"],
            ])
            || (sent_view.has_seq(&["toss", "a", "coin"]) && !sent_view.has_word("call")));

    let grants_set_turn_trap_activation = has_inline_set_turn_grant
        || (!is_trap_set_turn_activation
            && !sent_prohibits_set_turn_act
            && sent_view.has_any_word(&["activate", "activated"])
            && sent_view.has_any_seq(&[
                &["was", "set", "this", "turn"],
                &["were", "set", "this", "turn"],
                &["the", "turn", "it", "was", "set"],
                &["the", "turn", "they", "were", "set"],
            ])
            && sent_view.has_any_word(&["trap", "traps", "quick-play"]));

    ParsedSentence {
        span: sentence_span,
        leading_trivia,
        condition,
        cost_or_target,
        resolution,
        trailing_trivia,
        opt_scope,
        is_optional_when,
        is_destruction_replacement,
        is_trap_hand_activation,
        is_spell_hand_activation,
        is_trap_set_turn_activation,
        is_quick_effect_continuation,
        is_conditional_name_alias,
        starts_with_activate_this_card,
        is_otherwise_fallback,
        is_must_be_in_gy_to_activate,
        grants_material_effect_bullets,
        grants_xmaterial_effect_bullets,
        grants_material_check_bullets,
        grants_field_monster_effect_bullets,
        establishes_equip_subject,
        grants_continuous_effect_bullets,
        grants_set_turn_trap_activation,
        is_quick_effect_inline,
        is_anaphoric_set_turn_grant,
    }
}

fn parse_sentence_opt_scope(
    tokens: &[SpannedToken<'_>],
    sent_view: &ClauseTokenView<'_>,
) -> OptScope {
    let full_view = ClauseTokenView::from_tokens_with_parens(tokens);
    if tokens
        .iter()
        .any(|t| matches!(t.tok, Token::OncePerDuel | Token::PerDuel))
        || full_view.has_any_seq(&[&["once", "per", "duel"], &["per", "duel"]])
    {
        return OptScope::OncePerDuel;
    }
    if tokens.iter().any(|t| t.tok == Token::OncePerChain)
        || full_view.has_seq(&["once", "per", "chain"])
    {
        return OptScope::OncePerChain;
    }
    if tokens.iter().any(|t| t.tok == Token::OnceWhileFaceUp)
        || full_view.has_seq(&["once", "while", "face-up"])
    {
        return OptScope::OnceWhileFaceUp;
    }
    let has_strict_turn_limit = crate::splitter::is_strict_once_per_turn_tokens(tokens);
    if has_strict_turn_limit {
        if tokens.iter().any(|t| t.tok == Token::YouCanOnly) {
            if full_view.has_seq(&["you", "can", "only", "activate"]) {
                return OptScope::HardOncePerTurnActivate;
            }
            if full_view.has_any_seq(&[
                &["you", "can", "only", "use"],
                &["you", "can", "only", "gain"],
                &["you", "can", "only", "apply"],
            ]) {
                return OptScope::HardOncePerTurnUse;
            }
        }
        if full_view.has_seq(&["can", "only", "be", "activated"]) {
            return OptScope::HardOncePerTurnActivate;
        }
        if full_view.has_seq(&["can", "only", "be", "used"]) {
            return OptScope::HardOncePerTurnUse;
        }
    }
    if tokens
        .iter()
        .any(|t| !t.in_paren && t.tok == Token::OncePerTurn)
        || sent_view.has_any_seq(&[
            &["once", "per", "turn"],
            &["once", "per", "opponent's", "turn"],
        ])
    {
        return OptScope::SoftOncePerTurn;
    }
    OptScope::None
}

/// Structurally recognizes `"This card must be in the/your GY to activate [and to resolve]..."`
/// using anchored lexer tokens (`HeadCategory::Card`, `Token::Zone(DuelZone::GY)`), without heap allocation.
fn sentence_must_be_in_gy_to_activate(tokens: &[SpannedToken<'_>]) -> bool {
    let np = NonParenCursor(tokens);
    let mut cur = np.next_from(0);
    while let Some(i) = cur {
        if tokens[i].is_word("this") {
            let mut matched = true;
            let mut probe = i;
            for step in 1..9 {
                let Some(next) = np.after(probe) else {
                    matched = false;
                    break;
                };
                probe = next;
                let tok = &tokens[probe];
                let ok = match step {
                    1 => tok.tok == Token::HeadCategory(HeadCategory::Card),
                    2 => tok.is_word("must"),
                    3 => tok.is_word("be"),
                    4 => tok.is_word("in"),
                    5 => tok.is_any_word(&["the", "your"]),
                    6 => tok.tok == Token::Zone(DuelZone::GY),
                    7 => tok.is_word("to"),
                    8 => tok.is_word("activate"),
                    _ => false,
                };
                if !ok {
                    matched = false;
                    break;
                }
            }
            if matched {
                return true;
            }
        }
        cur = np.after(i);
    }
    false
}

fn build_condition_clause(
    clause_span: Span,
    colon_span: Span,
    cond_tokens: &[SpannedToken<'_>],
) -> ConditionClause {
    let view = ClauseTokenView::from_tokens(cond_tokens);
    let has_explicit_quick_marker = cond_tokens
        .iter()
        .any(|t| matches!(t.tok, Token::QuickEffectMarker | Token::DuringEitherPlayers))
        || view.has_any_seq(&[&["quick", "effect"], &["during", "either", "player's"]]);

    let is_umbrella_negation = view.has_seq(&["includes", "any", "of", "these", "effects"]);
    let is_conditional_mechanic_negation = is_umbrella_negation
        || view.has_any_seq(&[
            &["includes", "an", "effect", "that"],
            &["includes", "special", "summoning"],
            &["that", "would", "destroy"],
            &["effect", "that", "destroys"],
            &["that", "targets"],
            &["that", "would", "inflict"],
            &["effect", "that", "inflicts"],
        ]);
    let is_stance_bullet_label = cond_tokens.len() <= 6
        && (view.starts_with_seq(&["while", "in", "attack", "position"])
            || view.starts_with_seq(&["while", "in", "defense", "position"])
            || view.starts_with_seq(&["while", "in", "face-up", "attack", "position"])
            || view.starts_with_seq(&["while", "in", "face-up", "defense", "position"])
            || view.starts_with_seq(&["while", "in", "face-down", "defense", "position"]));
    let is_bullet_label_only = is_stance_bullet_label
        || (!has_explicit_quick_marker
            && (cond_tokens.len() <= 3
                || (cond_tokens.len() <= 5
                    && !cond_tokens
                        .iter()
                        .any(|t| !t.in_paren && matches!(t.tok, Token::Zone(_)))
                    && (view.has_seq(&["or", "more"])
                        || view.has_seq(&["or", "higher"])
                        || view.has_seq(&["or", "lower"]))))
            && !view.has_any_word(&[
                "when", "if", "once", "twice", "thrice", "per", "during", "while", "after",
                "before", "flip",
            ]));
    let is_on_summon = has_self_summon_trigger(&view);
    let self_attach =
        analyze_self_condition_attachment_tokens(cond_tokens, is_on_summon, is_bullet_label_only);
    let is_gy_or_banished_self = self_attach.is_gy_or_banished_self;
    let self_in_hand = self_attach.self_in_hand;
    let activates_from_hand = self_in_hand;
    let self_in_gy = self_attach.self_in_gy;
    let self_in_banished = self_attach.self_in_banished;
    let self_on_field = self_attach.self_on_field;
    let self_destroyed = self_attach.self_destroyed;
    let self_tributed = self_attach.self_tributed;
    let self_discarded = self_attach.self_discarded;
    let self_tributed_end_phase_delayed = self_attach.self_tributed_end_phase_delayed;
    let self_destroyed_while_equipped = self_attach.self_destroyed_while_equipped;
    let is_trap_gy_fast_condition = compute_is_trap_gy_fast_condition(&view);

    let is_opponent_trigger =
        view.has_any_seq(&[&["when", "your", "opponent"], &["if", "your", "opponent"]]);
    let is_card_activation_window =
        view.starts_with_seq(&["when", "this", "card", "is", "activated"])
            || view.starts_with_seq(&["when", "you", "activate", "this", "card"]);

    let is_chain_activation_response = !is_card_activation_window
        && view.has_any_word(&["when", "if"])
        && (view.has_any_seq(&[
            &["is", "activated"],
            &["are", "activated"],
            &["activates", "a"],
            &["activates", "an"],
            &["activates", "its"],
            &["activates", "their"],
            &["activates", "1"],
            &["activates", "the"],
        ]) || view.has_seq(&["effect", "is", "activated"]));

    // Structured condition-head `"when"` detection skipping leading comma-delimited frequency,
    // phase, or state prefixes (`Once per turn,`, `Once, while ...,`, `During your Draw Phase,`,
    // `Up to twice per turn,`) while excluding Chain activation responses, Battle Step attack
    // declarations/targets, Damage Step windows, and battle-only destruction triggers (B3-07).
    let head_is_when = {
        let words = view.words();
        if view.starts_with_after_opt(&["when"]) {
            true
        } else {
            let mut found = false;
            for (idx, &w) in words.iter().enumerate() {
                if w.eq_ignore_ascii_case("when") && idx > 0 && words[idx - 1] == "," {
                    let prefix = &words[..idx - 1];
                    let prefix_is_framing = prefix.first().is_some_and(|fw| {
                        word_eq_any(
                            fw,
                            &[
                                "once", "twice", "up", "during", "while", "at", "after", "if",
                            ],
                        )
                    });
                    if prefix_is_framing
                        && !prefix.iter().any(|pw| {
                            pw.eq_ignore_ascii_case("if") || pw.eq_ignore_ascii_case("when")
                        })
                    {
                        found = true;
                        break;
                    }
                }
            }
            found
        }
    };
    let is_pure_battle_destruction = view.has_seq(&["by", "battle"])
        && !view.has_any_seq(&[
            &["or", "card", "effect"],
            &["or", "by", "card", "effect"],
            &["or", "an", "opponent's", "card", "effect"],
            &["or", "by", "an", "opponent's", "card", "effect"],
            &["or", "opponent's", "card", "effect"],
            &["or", "a", "card", "effect"],
            &["or", "by", "a", "card", "effect"],
        ]);
    let is_battle_damage_trigger = view.has_seq(&["battle", "damage"])
        && view.has_any_word(&["inflicts", "inflict", "takes", "take", "inflicted"]);

    let has_turn_except_gy = view.has_any_seq(&[
        &["except", "the", "turn"],
        &["except", "during", "the", "turn"],
        &["except", "on", "the", "turn"],
    ]);
    let has_stative_while_in_gy = view.has_any_seq(&[
        &["while", "this", "card", "is", "in", "your", "gy"],
        &["while", "this", "card", "is", "in", "the", "gy"],
        &["while", "this", "card", "is", "in", "your", "graveyard"],
        &["while", "this", "card", "is", "in", "the", "graveyard"],
    ]);
    let is_gy_or_banish_event = if has_turn_except_gy || has_stative_while_in_gy {
        !view.has_seq(&["each", "time"])
            && has_gy_or_banish_event_outside_turn_exception(view.words())
    } else {
        is_gy_or_banished_self
            || (view.has_any_seq(&[
                &["sent", "to", "the", "gy"],
                &["sent", "to", "the", "graveyard"],
                &["is", "banished"],
                &["currently", "banished"],
            ]) && !view.has_seq(&["each", "time"]))
    };

    let full_view = ClauseTokenView::from_tokens_with_parens(cond_tokens);
    let (full_activation_phase, full_has_non_battle_phase, full_has_battle_phase) =
        extract_anchored_condition_phases(&full_view);
    let _ = full_activation_phase;
    let has_non_battle_phase_restriction = full_has_non_battle_phase
        && !full_has_battle_phase
        && !full_view.has_any_seq(&[&["damage", "step"], &["damage", "calculation"]]);
    let explicit_dmg_step_exclusion = view_excludes_damage_step(&full_view);
    let is_damage_step_window = full_view
        .has_any_seq(&[&["damage", "step"], &["damage", "calculation"]])
        && !explicit_dmg_step_exclusion
        && !has_non_battle_phase_restriction;
    let can_miss_timing_when = !is_card_activation_window
        && !is_chain_activation_response
        && head_is_when
        && !is_pure_battle_destruction
        && !is_battle_damage_trigger
        && !is_damage_step_window
        && !view.has_any_seq(&[
            &["is", "activated"],
            &["are", "activated"],
            &["activates", "a"],
            &["activates", "an"],
            &["activates", "its"],
            &["activates", "their"],
            &["would", "be"],
            &["declares", "an", "attack"],
            &["declares", "a", "direct", "attack"],
            &["attack", "is", "declared"],
            &["direct", "attack", "is", "declared"],
            &["targeted", "for", "an", "attack"],
            &["this", "card", "attacks"],
            &["monster", "attacks"],
            &["monster", "you", "control", "attacks"],
            &["takes", "battle", "damage"],
            &["take", "battle", "damage"],
            &["inflicts", "battle", "damage"],
            &["inflict", "battle", "damage"],
            &["battle", "damage", "is", "inflicted"],
            &["at", "the", "start", "of", "the", "damage", "step"],
            &["before", "damage", "calculation"],
            &["during", "damage", "calculation"],
            &["after", "damage", "calculation"],
            &["at", "the", "end", "of", "the", "damage", "step"],
        ]);
    let is_attack_declaration_only = !is_damage_step_window
        && view.has_any_seq(&[
            &["declares", "an", "attack"],
            &["declares", "a", "direct", "attack"],
            &["attack", "is", "declared"],
            &["direct", "attack", "is", "declared"],
            &["targeted", "for", "an", "attack"],
        ]);
    let excludes_damage_step = explicit_dmg_step_exclusion
        || has_non_battle_phase_restriction
        || is_attack_declaration_only;

    let is_battle_or_damage_event = (view.has_any_seq(&[
        &["declares", "an", "attack"],
        &["declares", "a", "direct", "attack"],
        &["attack", "is", "declared"],
        &["direct", "attack", "is", "declared"],
        &["targeted", "for", "an", "attack"],
        &["damage", "step"],
        &["damage", "calculation"],
        &["battle", "damage"],
        &["effect", "damage"],
        &["inflicts", "battle", "damage"],
        &["takes", "damage"],
        &["you", "take", "damage"],
    ]) && !explicit_dmg_step_exclusion)
        || view.has_any_word(&["battles", "battled", "battling", "attacked"]);

    let (activation_phase, _, _) = extract_anchored_condition_phases(&view);
    let has_non_main_phase = matches!(
        activation_phase,
        Some(DuelPhase::Standby | DuelPhase::End | DuelPhase::Battle | DuelPhase::Draw)
    ) || (view.has_any_word(&["damage"]) && !explicit_dmg_step_exclusion);
    let has_trigger_conj =
        view.has_any_word(&["if", "when", "whenever", "after"]) || view.has_seq(&["each", "time"]);
    let is_opp_turn_quick = view.has_seq(&["during", "your", "opponent's"])
        && !view.has_seq(&["except", "during", "your", "opponent's"])
        && !is_on_summon
        && !is_gy_or_banish_event
        && !is_battle_or_damage_event
        && !view.has_any_word(&["if", "when", "whenever", "after"])
        && !view.has_seq(&["each", "time"])
        && !matches!(
            activation_phase,
            Some(DuelPhase::Standby | DuelPhase::End | DuelPhase::Draw)
        )
        && !view.has_any_seq(&[
            &["opponent's", "standby", "phase"],
            &["opponent's", "end", "phase"],
            &["opponent's", "draw", "phase"],
            &["declares", "an", "attack"],
            &["declares", "a", "direct", "attack"],
            &["attack", "is", "declared"],
            &["direct", "attack", "is", "declared"],
            &["is", "destroyed"],
            &["is", "summoned"],
            &["is", "normal", "summoned"],
            &["is", "special", "summoned"],
        ]);
    let is_quick_effect = has_explicit_quick_marker || is_opp_turn_quick;
    let state_tail = {
        let w = view.words();
        if w.len() >= 4
            && w[0].eq_ignore_ascii_case("once")
            && w[1].eq_ignore_ascii_case("per")
            && w[2].eq_ignore_ascii_case("turn")
        {
            if w[3] == "," {
                &w[4..]
            } else {
                &w[3..]
            }
        } else {
            w
        }
    };
    let starts_with_state_guard = (state_tail.len() >= 3
        && state_tail[0].eq_ignore_ascii_case("if")
        && state_tail[1].eq_ignore_ascii_case("you")
        && (word_eq_any(state_tail[2], &["control", "have"])
            || (state_tail.len() >= 5
                && state_tail[2].eq_ignore_ascii_case("do")
                && state_tail[3].eq_ignore_ascii_case("not")
                && word_eq_any(state_tail[4], &["control", "have"]))))
        || (state_tail.len() >= 4
            && state_tail[0].eq_ignore_ascii_case("if")
            && state_tail[1].eq_ignore_ascii_case("your")
            && state_tail[2].eq_ignore_ascii_case("opponent")
            && word_eq_any(state_tail[3], &["controls", "has"]))
        || (state_tail.len() >= 7
            && state_tail[0].eq_ignore_ascii_case("if")
            && state_tail[1].eq_ignore_ascii_case("this")
            && state_tail[2].eq_ignore_ascii_case("card")
            && state_tail[3].eq_ignore_ascii_case("is")
            && state_tail[4].eq_ignore_ascii_case("in")
            && state_tail[5].eq_ignore_ascii_case("your")
            && state_tail[6].eq_ignore_ascii_case("hand"));
    let is_ignition_condition = !is_quick_effect
        && (view.has_seq(&["during", "your", "main", "phase"])
            || view.has_seq(&["during", "the", "main", "phase"])
            || (view.starts_with_seq(&["once", "per", "turn"]) && !has_trigger_conj)
            || (starts_with_state_guard && !view.has_any_word(&["when", "whenever", "after"])))
        && !has_non_main_phase
        && !is_battle_or_damage_event
        && !has_present_trigger_event(&view);

    let trigger_kind = if is_on_summon {
        TriggerKind::OnSummon
    } else if is_gy_or_banish_event {
        TriggerKind::GyOrBanishEvent
    } else if is_chain_activation_response {
        TriggerKind::ActivationResponse
    } else if is_battle_or_damage_event {
        TriggerKind::BattleOrDamageEvent
    } else if activation_phase.is_some() {
        TriggerKind::PhaseEvent
    } else if is_card_activation_window {
        TriggerKind::None
    } else {
        TriggerKind::StateEvent
    };

    // Bound item-class inspection before subordinate `that ...` clauses when `activates` / `activated`
    // precedes `that` (e.g. `when a Spell/Trap Card is activated that targets a monster`).
    let class_bound = cond_tokens
        .iter()
        .enumerate()
        .position(|(idx, t)| {
            !t.in_paren
                && t.tok == Token::That
                && cond_tokens[..idx].iter().any(|p| {
                    p.is_any_word(&[
                        "activates",
                        "activated",
                        "effect",
                        "effects",
                        "card",
                        "cards",
                    ])
                })
        })
        .unwrap_or(cond_tokens.len());
    let class_view = if class_bound < cond_tokens.len() {
        ClauseTokenView::from_tokens(&cond_tokens[..class_bound])
    } else {
        ClauseTokenView::from_tokens(cond_tokens)
    };

    let has_st = class_view.has_any_word(&["spell", "spells", "trap", "traps"])
        || class_view.has_any_seq(&[
            &["equip", "card"],
            &["equip", "cards"],
            &["field", "card"],
            &["field", "cards"],
        ]);
    let has_mon = class_view.has_any_seq(&[
        &["monster", "effect"],
        &["monster", "effects"],
        &["monster's", "effect"],
        &["monster", "card"],
        &["monster", "activates"],
        &["controls", "activates"],
    ]) || (!has_st
        && !class_view.has_any_seq(&[
            &["would", "be", "summoned"],
            &["is", "summoned"],
            &["are", "summoned"],
        ])
        && class_view.has_any_word(&["monster", "monsters"]));
    let context_item_class = if (has_st && has_mon)
        || class_view.has_unqualified_card_or_effect()
        || view.has_unqualified_card_or_effect()
        || (!has_st
            && !has_mon
            && class_view.has_any_word(&["card", "cards", "card's"])
            && !class_view.has_self_ref())
    {
        AffectedItemClass::AnyCard
    } else if has_st {
        AffectedItemClass::SpellTrap
    } else if has_mon {
        AffectedItemClass::Monster
    } else {
        AffectedItemClass::Unspecified
    };

    let opt_scope = if cond_tokens
        .iter()
        .any(|t| matches!(t.tok, Token::OncePerDuel | Token::PerDuel))
        || view.has_any_seq(&[&["once", "per", "duel"], &["per", "duel"]])
    {
        OptScope::OncePerDuel
    } else if cond_tokens.iter().any(|t| t.tok == Token::OncePerChain)
        || view.has_seq(&["once", "per", "chain"])
    {
        OptScope::OncePerChain
    } else if cond_tokens.iter().any(|t| t.tok == Token::OnceWhileFaceUp)
        || view.has_seq(&["once", "while", "face-up"])
    {
        OptScope::OnceWhileFaceUp
    } else if cond_tokens.iter().any(|t| t.tok == Token::OncePerTurn)
        || view.has_seq(&["once", "per", "turn"])
    {
        OptScope::SoftOncePerTurn
    } else {
        OptScope::None
    };

    let trigger_summon_mechanic = {
        use crate::types::SummonMechanic;
        if view.has_any_seq(&[&["xyz", "summon"], &["xyz", "summoned"]]) {
            SummonMechanic::Xyz
        } else if view.has_any_seq(&[&["synchro", "summon"], &["synchro", "summoned"]]) {
            SummonMechanic::Synchro
        } else if view.has_any_seq(&[&["fusion", "summon"], &["fusion", "summoned"]]) {
            SummonMechanic::Fusion
        } else if view.has_any_seq(&[&["link", "summon"], &["link", "summoned"]]) {
            SummonMechanic::Link
        } else if view.has_any_seq(&[&["ritual", "summon"], &["ritual", "summoned"]]) {
            SummonMechanic::Ritual
        } else {
            SummonMechanic::Standard
        }
    };

    ConditionClause {
        span: clause_span,
        colon_span,
        leaves: initial_leaves(clause_span),
        is_quick_effect,
        trigger_kind,
        can_miss_timing_when,
        is_umbrella_negation,
        is_conditional_mechanic_negation,
        is_bullet_label_only,
        activates_from_hand,
        is_gy_or_banished_self,
        self_in_hand,
        self_in_gy,
        self_in_banished,
        self_on_field,
        self_destroyed,
        self_tributed,
        self_discarded,
        self_tributed_end_phase_delayed,
        self_destroyed_while_equipped,
        is_trap_gy_fast_condition,
        is_opponent_trigger,
        is_card_activation_window,
        activation_phase,
        is_ignition_condition,
        is_damage_step_window,
        excludes_damage_step,
        context_item_class,
        trigger_summon_mechanic,
        opt_scope,
        queries: Vec::new(),
        visual_steps: Vec::new(),
    }
}

fn has_self_summon_trigger(view: &ClauseTokenView<'_>) -> bool {
    if view.has_any_seq(&[
        &["main", "phase"],
        &["standby", "phase"],
        &["end", "phase"],
        &["battle", "phase"],
        &["battle", "step"],
        &["draw", "phase"],
    ]) {
        return false;
    }
    let words = view.words();
    let mut i = 0;
    while i + 3 <= words.len() {
        if !words[i].eq_ignore_ascii_case("this") {
            i += 1;
            continue;
        }
        if i > 0 && words[i - 1].eq_ignore_ascii_case("while") {
            i += 1;
            continue;
        }
        let noun = words[i + 1];
        if !noun.eq_ignore_ascii_case("card") && !noun.eq_ignore_ascii_case("monster") {
            i += 1;
            continue;
        }
        let copula = words[i + 2];
        if !copula.eq_ignore_ascii_case("is") {
            i += 1;
            continue;
        }
        let mut k = i + 3;
        while k < words.len() {
            let w = words[k];
            if w.eq_ignore_ascii_case("summoned") {
                let retrospective_turn = words.get(k + 1..k + 3).is_some_and(|pair| {
                    (pair[0].eq_ignore_ascii_case("this") || pair[0].eq_ignore_ascii_case("last"))
                        && pair[1].eq_ignore_ascii_case("turn")
                });
                if !retrospective_turn {
                    return true;
                }
                break;
            }
            if w == ","
                || [
                    "or", "normal", "flip", "special", "fusion", "synchro", "xyz", "link",
                    "ritual", "tribute", "pendulum", "properly",
                ]
                .iter()
                .any(|m| w.eq_ignore_ascii_case(m))
            {
                k += 1;
                continue;
            }
            break;
        }
        i += 1;
    }
    false
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SelfConditionAttachment {
    pub is_gy_or_banished_self: bool,
    pub self_in_hand: bool,
    pub self_in_gy: bool,
    pub self_in_banished: bool,
    pub self_on_field: bool,
    pub self_destroyed: bool,
    pub self_tributed: bool,
    pub self_discarded: bool,
    pub self_tributed_end_phase_delayed: bool,
    pub self_destroyed_while_equipped: bool,
}

#[inline]
fn word_eq_any(w: &str, list: &[&str]) -> bool {
    list.iter().any(|cand| w.eq_ignore_ascii_case(cand))
}

#[inline]
fn is_self_np_head_token(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::HeadCategory(
            HeadCategory::Card
                | HeadCategory::Monster
                | HeadCategory::Spell
                | HeadCategory::Trap
                | HeadCategory::SpellOrTrap
        )
    ) || t.is_word("card's")
        || t.is_word("monster's")
}

/// Zero-allocation cursor over `&[SpannedToken<'_>]` that skips parenthetical tokens (`in_paren`).
#[derive(Clone, Copy)]
struct NonParenCursor<'a, 's>(&'a [SpannedToken<'s>]);

impl<'a, 's> NonParenCursor<'a, 's> {
    #[inline]
    fn next_from(self, idx: usize) -> Option<usize> {
        let mut i = idx;
        while i < self.0.len() {
            if !self.0[i].in_paren {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[inline]
    fn next_in(self, idx: usize, limit: usize) -> Option<usize> {
        let bound = limit.min(self.0.len());
        let mut i = idx;
        while i < bound {
            if !self.0[i].in_paren {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[inline]
    fn after(self, idx: usize) -> Option<usize> {
        self.next_from(idx + 1)
    }

    #[inline]
    fn prev_before(self, idx: usize) -> Option<usize> {
        let mut i = idx;
        while i > 0 {
            i -= 1;
            if !self.0[i].in_paren {
                return Some(i);
            }
        }
        None
    }

    #[inline]
    fn nth_from(self, idx: usize, n: usize) -> Option<(usize, &'a SpannedToken<'s>)> {
        let mut cur = self.next_from(idx)?;
        for _ in 0..n {
            cur = self.after(cur)?;
        }
        Some((cur, &self.0[cur]))
    }

    #[inline]
    fn iter_range(
        self,
        start: usize,
        end: usize,
    ) -> impl Iterator<Item = (usize, &'a SpannedToken<'s>)> {
        let bound = end.min(self.0.len());
        let s = start.min(bound);
        self.0[s..bound]
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.in_paren)
            .map(move |(rel, t)| (s + rel, t))
    }
}

#[inline]
fn is_self_np_modifier_token(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::SubType(_)
            | Token::ActionVerb(
                ActionVerbToken::Set
                    | ActionVerbToken::SpecialSummon
                    | ActionVerbToken::ExtraSummon
                    | ActionVerbToken::NormalSummon
                    | ActionVerbToken::Destroy
                    | ActionVerbToken::Reveal
                    | ActionVerbToken::Excavate
            )
            | Token::Zone(DuelZone::Banished)
            | Token::Comma
            | Token::Or
            | Token::And
    ) || t.is_any_word(&[
        "face-up",
        "face-down",
        "equipped",
        "co-linked",
        "linked",
        "newly",
        "revealed",
        "excavated",
        "summoned",
        "destroyed",
        "attack",
        "defense",
        "position",
        "tuned",
    ])
}

/// Matches `this [qualifier*] (card|monster|spell|trap|...)` starting at `start` in `tokens[..limit]`,
/// returning `(head_idx, end_idx, has_banished_mod, has_equipped_mod)`.
fn match_self_np_at(
    tokens: &[SpannedToken<'_>],
    start: usize,
    limit: usize,
) -> Option<(usize, usize, bool, bool)> {
    let bound = limit.min(tokens.len());
    let np = NonParenCursor(tokens);
    let first = np.next_in(start, bound)?;
    if !tokens[first].is_word("this") {
        return None;
    }
    let mut j = np.next_in(first + 1, bound);
    let mut np_mod_banished = false;
    let mut np_mod_equipped = false;
    while let Some(cur) = j {
        let t = &tokens[cur];
        if is_self_np_head_token(t) {
            let mut end = cur + 1;
            if t.is_any_word(&["card's", "monster's"]) {
                if let Some(nx) = np.next_in(end, bound) {
                    if tokens[nx].is_any_word(&["activation", "summon", "effect"]) {
                        end = nx + 1;
                    }
                }
            }
            return Some((cur, end, np_mod_banished, np_mod_equipped));
        }
        if t.tok == Token::Zone(DuelZone::Banished) && t.is_word("banished") {
            np_mod_banished = true;
            j = np.next_in(cur + 1, bound);
            continue;
        }
        if t.is_word("equipped") {
            np_mod_equipped = true;
            j = np.next_in(cur + 1, bound);
            continue;
        }
        if is_self_np_modifier_token(t) {
            j = np.next_in(cur + 1, bound);
            continue;
        }
        break;
    }
    None
}

#[inline]
fn token_is_copula_or_aux(t: &SpannedToken<'_>) -> bool {
    t.is_any_word(&["is", "are", "was", "were", "would", "has", "had"])
}

#[inline]
fn token_is_clause_introducer(t: &SpannedToken<'_>) -> bool {
    t.tok == Token::Except
        || t.is_any_word(&[
            "if", "when", "while", "whenever", "during", "unless", "until", "before", "after",
        ])
}

#[inline]
fn token_is_field_zone(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::Zone(DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone)
            | Token::SubType(SubTypeToken::Field)
    ) || t.is_any_word(&["zone", "zones", "fields"])
}

#[inline]
fn is_self_active_field_verb(t: &SpannedToken<'_>) -> bool {
    (matches!(
        t.tok,
        Token::ActionVerb(ActionVerbToken::Destroy | ActionVerbToken::Inflict)
    ) && t.slice.ends_with(['s', 'S']))
        || t.is_any_word(&["points", "battles", "attacks", "attacked", "battled"])
}

#[inline]
fn is_passive_move_participle(t: &SpannedToken<'_>) -> bool {
    matches!(
        t.tok,
        Token::ActionVerb(
            ActionVerbToken::SpecialSummon
                | ActionVerbToken::ExtraSummon
                | ActionVerbToken::NormalSummon
                | ActionVerbToken::Set
        )
    ) || (t.tok == Token::ActionVerb(ActionVerbToken::Discard) && t.is_word("discarded"))
        || t.is_any_word(&[
            "sent", "tributed", "detached", "summoned", "added", "returned", "shuffled", "placed",
        ])
}

fn tokens_after_coord_has_new_subject_predicate(tokens: &[SpannedToken<'_>]) -> bool {
    let np = NonParenCursor(tokens);
    let Some(first_idx) = np.next_from(0) else {
        return false;
    };
    let first = &tokens[first_idx];
    if first.is_any_word(&["you", "there", "they", "either", "neither"]) {
        return true;
    }
    let starts_np = matches!(first.tok, Token::Number(_) | Token::AllKw)
        || first.is_any_word(&[
            "a", "an", "the", "your", "another", "other", "no", "any", "each", "both",
        ]);
    if !starts_np {
        return false;
    }
    for (_, t) in np.iter_range(first_idx + 1, tokens.len()).take(9) {
        if matches!(t.tok, Token::Comma | Token::And | Token::Or | Token::AndOr)
            || token_is_clause_introducer(t)
        {
            break;
        }
        if token_is_copula_or_aux(t)
            || (matches!(
                t.tok,
                Token::ActionVerb(ActionVerbToken::Declare | ActionVerbToken::Inflict)
            ) && t.slice.ends_with(['s', 'S']))
            || t.is_any_word(&["have", "control", "controls", "activates", "leaves"])
        {
            return true;
        }
    }
    false
}

pub(crate) fn analyze_self_condition_attachment_tokens(
    cond_tokens: &[SpannedToken<'_>],
    is_on_summon: bool,
    is_bullet_label_only: bool,
) -> SelfConditionAttachment {
    let mut out = SelfConditionAttachment::default();
    let np = NonParenCursor(cond_tokens);
    if np.next_from(0).is_none() {
        return out;
    }

    if is_bullet_label_only {
        for (_, t) in np.iter_range(0, cond_tokens.len()) {
            match t.tok {
                Token::Zone(DuelZone::GY) => {
                    out.self_in_gy = true;
                    out.is_gy_or_banished_self = true;
                }
                Token::Zone(DuelZone::Banished) => {
                    out.self_in_banished = true;
                    out.is_gy_or_banished_self = true;
                }
                Token::Zone(DuelZone::Hand) => {
                    out.self_in_hand = true;
                }
                _ if token_is_field_zone(t) => {
                    out.self_on_field = true;
                }
                _ => {}
            }
        }
        return out;
    }

    let mut explicit_copula_field_presence = false;

    // 1. Structured idiomatic & subjectless self-location clauses using lexer tokens
    for (idx, t) in np.iter_range(0, cond_tokens.len()) {
        // `"when/if you draw this card"`
        if t.tok == Token::ActionVerb(ActionVerbToken::Draw) {
            if let Some(p1) = np.prev_before(idx) {
                if cond_tokens[p1].is_word("you")
                    && np
                        .prev_before(p1)
                        .is_some_and(|p2| cond_tokens[p2].is_any_word(&["if", "when"]))
                    && match_self_np_at(cond_tokens, idx + 1, cond_tokens.len()).is_some()
                {
                    out.self_in_hand = true;
                }
            }
        }
        // `"this is the only card in your hand"`
        if t.is_word("this")
            && np.nth_from(idx, 1).is_some_and(|(_, n)| n.is_word("is"))
            && np.nth_from(idx, 2).is_some_and(|(_, n)| n.is_word("the"))
            && np.nth_from(idx, 3).is_some_and(|(_, n)| n.is_word("only"))
            && np
                .nth_from(idx, 4)
                .is_some_and(|(_, n)| n.tok == Token::HeadCategory(HeadCategory::Card))
            && np.nth_from(idx, 5).is_some_and(|(_, n)| n.is_word("in"))
            && np.nth_from(idx, 6).is_some_and(|(_, n)| n.is_word("your"))
            && np
                .nth_from(idx, 7)
                .is_some_and(|(_, n)| n.tok == Token::Zone(DuelZone::Hand))
        {
            out.self_in_hand = true;
        }
        // `"in your/the GY is this card"` / `"in your GY, including/except this card"`
        if t.tok == Token::Zone(DuelZone::GY) {
            if let Some(p1) = np.prev_before(idx) {
                if cond_tokens[p1].is_any_word(&["your", "the"])
                    && np
                        .prev_before(p1)
                        .is_some_and(|p2| cond_tokens[p2].is_word("in"))
                {
                    let is_copula_self = np.nth_from(idx + 1, 0).is_some_and(|(r0, n)| {
                        n.is_word("is")
                            && match_self_np_at(cond_tokens, r0 + 1, cond_tokens.len()).is_some()
                    });
                    let is_incl_or_excl_self = np
                        .nth_from(idx + 1, 0)
                        .is_some_and(|(_, n)| n.tok == Token::Comma)
                        && np.nth_from(idx + 1, 1).is_some_and(|(r1, n)| {
                            matches!(n.tok, Token::Including | Token::Except)
                                && match_self_np_at(cond_tokens, r1 + 1, cond_tokens.len())
                                    .is_some()
                        });
                    let is_other_than_self = np
                        .nth_from(idx + 1, 0)
                        .is_some_and(|(_, n)| n.is_word("other"))
                        && np.nth_from(idx + 1, 1).is_some_and(|(r1, n)| {
                            n.is_word("than")
                                && match_self_np_at(cond_tokens, r1 + 1, cond_tokens.len())
                                    .is_some()
                        });
                    if is_copula_self || is_incl_or_excl_self || is_other_than_self {
                        out.self_in_gy = true;
                        out.is_gy_or_banished_self = true;
                    }
                }
            }
        }
        // `"control(s) this card/monster"`
        if t.is_any_word(&["control", "controls"])
            && match_self_np_at(cond_tokens, idx + 1, cond_tokens.len()).is_some()
        {
            out.self_on_field = true;
        }
        // `"have/has this card ... in your/the GY/hand/banishment"`
        if t.is_any_word(&["have", "has"]) {
            if let Some((_, self_end, _, _)) =
                match_self_np_at(cond_tokens, idx + 1, cond_tokens.len())
            {
                for (k, kt) in np.iter_range(self_end, cond_tokens.len()) {
                    if token_is_clause_introducer(kt) {
                        break;
                    }
                    if kt.is_word("in") {
                        for (_, zt) in np.iter_range(k + 1, cond_tokens.len()).take(4) {
                            match zt.tok {
                                Token::Zone(DuelZone::GY) => {
                                    out.self_in_gy = true;
                                    out.is_gy_or_banished_self = true;
                                }
                                Token::Zone(DuelZone::Banished) => {
                                    out.self_in_banished = true;
                                    out.is_gy_or_banished_self = true;
                                }
                                Token::Zone(DuelZone::Hand) => {
                                    out.self_in_hand = true;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        // Subjectless `"while [face-up] on the field [or in the GY]"`, `"while in your GY [or on the field]"`, `"while [currently] banished"`, `"while equipped to"`
        if t.is_word("while") {
            let starts_subjectless_loc = np.nth_from(idx + 1, 0).is_some_and(|(t0_idx, t0)| {
                t0.is_any_word(&["in", "on", "face-up", "equipped"])
                    || t0.tok == Token::Zone(DuelZone::Banished)
                    || (t0.is_word("currently")
                        && np.after(t0_idx).is_some_and(|t1| {
                            cond_tokens[t1].tok == Token::Zone(DuelZone::Banished)
                        }))
            });
            if starts_subjectless_loc {
                for (k, lt) in np.iter_range(idx + 1, cond_tokens.len()) {
                    if lt.tok == Token::Comma || token_is_clause_introducer(lt) {
                        break;
                    }
                    if matches!(lt.tok, Token::And | Token::Or | Token::AndOr)
                        && tokens_after_coord_has_new_subject_predicate(&cond_tokens[k + 1..])
                    {
                        break;
                    }
                    match lt.tok {
                        Token::Zone(DuelZone::GY) => {
                            out.self_in_gy = true;
                            out.is_gy_or_banished_self = true;
                        }
                        Token::Zone(DuelZone::Banished) => {
                            out.self_in_banished = true;
                            out.is_gy_or_banished_self = true;
                        }
                        Token::Zone(DuelZone::Hand) => {
                            out.self_in_hand = true;
                        }
                        Token::Zone(
                            DuelZone::Field | DuelZone::MonsterZone | DuelZone::SpellTrapZone,
                        )
                        | Token::SubType(SubTypeToken::Field) => {
                            out.self_on_field = true;
                            explicit_copula_field_presence = true;
                        }
                        _ if lt.is_word("equipped") => {
                            out.self_on_field = true;
                            explicit_copula_field_presence = true;
                        }
                        _ => {}
                    }
                }
            }
        }
        // Subjectless `"if/when [destroyed and] sent from the field to the/your GY"`
        if t.is_any_word(&["if", "when"]) || t.tok == Token::Comma {
            let sent_idx = if let Some((t0_idx, t0)) = np.nth_from(idx + 1, 0) {
                if t0.is_word("sent") {
                    Some(t0_idx)
                } else if t0.is_word("destroyed")
                    && np
                        .nth_from(t0_idx, 1)
                        .is_some_and(|(_, t1)| t1.tok == Token::And)
                {
                    np.nth_from(t0_idx, 2)
                        .and_then(|(t2_idx, t2)| t2.is_word("sent").then_some(t2_idx))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(s_idx) = sent_idx {
                if np
                    .nth_from(s_idx, 1)
                    .is_some_and(|(_, n)| n.is_word("from"))
                    && np.nth_from(s_idx, 2).is_some_and(|(_, n)| n.is_word("the"))
                    && np
                        .nth_from(s_idx, 3)
                        .is_some_and(|(_, n)| n.tok == Token::SubType(SubTypeToken::Field))
                    && np.nth_from(s_idx, 4).is_some_and(|(_, n)| n.is_word("to"))
                    && np
                        .nth_from(s_idx, 5)
                        .is_some_and(|(_, n)| n.is_any_word(&["the", "your"]))
                    && np
                        .nth_from(s_idx, 6)
                        .is_some_and(|(_, n)| n.tok == Token::Zone(DuelZone::GY))
                {
                    out.self_in_gy = true;
                    out.is_gy_or_banished_self = true;
                }
            }
        }
    }

    // 2. Grammatical attachment for each non-oblique `this [qualifier*] (card|monster|...)` NP
    let mut saw_subject_self = false;
    let mut cur_i = np.next_from(0);
    while let Some(i) = cur_i {
        let is_itself = cond_tokens[i].is_word("itself");
        let is_coref_it = saw_subject_self
            && cond_tokens[i].is_word("it")
            && np
                .after(i)
                .is_some_and(|nx| token_is_copula_or_aux(&cond_tokens[nx]));

        let (np_head_end, np_mod_banished, np_mod_equipped) = if is_coref_it || is_itself {
            (i + 1, false, false)
        } else {
            if !cond_tokens[i].is_word("this") {
                cur_i = np.after(i);
                continue;
            }
            if let Some(p_idx) = np.prev_before(i) {
                let prev = &cond_tokens[p_idx];
                let is_self_event_of = prev.is_word("of")
                    && np.prev_before(p_idx).is_some_and(|p2| {
                        cond_tokens[p2].is_any_word(&[
                            "activation",
                            "summon",
                            "effect",
                            "effects",
                            "owner",
                            "possession",
                        ])
                    });
                let is_oblique_prep = matches!(prev.tok, Token::Except | Token::With)
                    || prev.is_any_word(&[
                        "than", "to", "as", "from", "by", "of", "into", "onto", "under",
                    ]);
                if !is_self_event_of && is_oblique_prep {
                    cur_i = np.after(i);
                    continue;
                }
            }
            let Some((_, end_idx, mod_ban, mod_eq)) =
                match_self_np_at(cond_tokens, i, cond_tokens.len())
            else {
                cur_i = np.after(i);
                continue;
            };
            saw_subject_self = true;
            (end_idx, mod_ban, mod_eq)
        };

        if np_mod_banished {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if np_mod_equipped {
            out.self_on_field = true;
        }

        // Active verb directly governing `this card` as direct object
        // (e.g., `"by Tributing this card"`, `"if you discard this card"`, `"sends this card to the GY"`, `"banishes this card"`)
        let prev_tok = np.prev_before(i).map(|p| &cond_tokens[p]);
        let preceded_by_active_tribute = prev_tok.is_some_and(|p| {
            matches!(
                p.tok,
                Token::ActionVerb(ActionVerbToken::Tribute)
                    | Token::HeadCategory(HeadCategory::Tribute)
            ) || p.is_word("tributed")
        });
        let preceded_by_active_discard =
            prev_tok.is_some_and(|p| p.tok == Token::ActionVerb(ActionVerbToken::Discard));
        let preceded_by_active_banish = prev_tok.is_some_and(|p| {
            p.tok == Token::ActionVerb(ActionVerbToken::Banish)
                || (p.tok == Token::Zone(DuelZone::Banished) && p.is_word("banished"))
        });
        let preceded_by_active_send = prev_tok.is_some_and(|p| {
            matches!(
                p.tok,
                Token::ActionVerb(ActionVerbToken::Send | ActionVerbToken::Detach) | Token::Using
            ) || p.is_any_word(&["sent", "detached", "use", "uses", "used"])
        }) || preceded_by_active_tribute
            || preceded_by_active_discard;

        if preceded_by_active_tribute {
            out.self_tributed = true;
        }
        if preceded_by_active_discard {
            out.self_discarded = true;
        }
        if preceded_by_active_banish {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if preceded_by_active_send || preceded_by_active_banish {
            for (t_idx, tt) in np.iter_range(np_head_end, cond_tokens.len()).take(12) {
                if token_is_clause_introducer(tt) {
                    break;
                }
                if tt.is_word("to") {
                    for (_, zt) in np.iter_range(t_idx + 1, cond_tokens.len()).take(4) {
                        match zt.tok {
                            Token::Zone(DuelZone::GY) => {
                                out.is_gy_or_banished_self = true;
                                out.self_in_gy = true;
                            }
                            Token::Zone(DuelZone::Banished) => {
                                out.is_gy_or_banished_self = true;
                                out.self_in_banished = true;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        let mut m_opt = np.next_from(np_head_end);
        let mut post_np_hand = false;
        let mut post_np_gy = false;
        let mut post_np_banished = false;
        let mut post_np_field = false;

        // Scan optional post-nominal modifiers (`you control`, `in its owner's possession`, `in your Pendulum Zone`, `, while ...,`)
        // before `this card`'s own verb / copula.
        while let Some(m) = m_opt {
            let t = &cond_tokens[m];
            if token_is_copula_or_aux(t)
                || is_self_active_field_verb(t)
                || t.is_any_word(&["can", "cannot", "leaves"])
            {
                break;
            }
            if t.tok == Token::Comma {
                if let Some(nx) = np.after(m) {
                    if token_is_copula_or_aux(&cond_tokens[nx]) {
                        m_opt = Some(nx);
                        break;
                    }
                    if cond_tokens[nx].is_any_word(&["while", "equipped", "face-up", "not"])
                        || cond_tokens[nx].tok == Token::ActionVerb(ActionVerbToken::Set)
                    {
                        if let Some((close_idx, _)) = np
                            .iter_range(nx + 1, cond_tokens.len())
                            .find(|(_, cw)| cw.tok == Token::Comma)
                        {
                            if let Some(after_close) = np.after(close_idx) {
                                if token_is_copula_or_aux(&cond_tokens[after_close]) {
                                    m_opt = Some(after_close);
                                    break;
                                }
                            }
                        }
                    }
                }
                break;
            }
            if token_is_clause_introducer(t) {
                break;
            }
            if matches!(t.tok, Token::And | Token::Or)
                && (tokens_after_coord_has_new_subject_predicate(&cond_tokens[m + 1..])
                    || np.after(m).is_some_and(|nx| {
                        cond_tokens[nx].is_any_word(&["have", "has", "had", "control", "controls"])
                    }))
            {
                let is_joint_plural_subject = t.tok == Token::And
                    && np
                        .iter_range(m + 1, cond_tokens.len())
                        .take(8)
                        .any(|(_, jw)| jw.is_any_word(&["are", "were"]));
                if !is_joint_plural_subject {
                    break;
                }
            }
            if t.is_any_word(&["control", "controls"])
                || (t.is_word("on")
                    && np.nth_from(m, 1).is_some_and(|(_, p0)| p0.is_word("the"))
                    && np
                        .nth_from(m, 2)
                        .is_some_and(|(_, p1)| p1.tok == Token::SubType(SubTypeToken::Field)))
            {
                post_np_field = true;
            } else if t.is_word("in") {
                for (_, zt) in np.iter_range(m + 1, cond_tokens.len()).take(5) {
                    if matches!(zt.tok, Token::Comma | Token::And | Token::With)
                        || token_is_copula_or_aux(zt)
                        || token_is_clause_introducer(zt)
                    {
                        break;
                    }
                    match zt.tok {
                        Token::Zone(DuelZone::Hand) => post_np_hand = true,
                        Token::Zone(DuelZone::GY) => post_np_gy = true,
                        Token::Zone(DuelZone::Banished) => post_np_banished = true,
                        _ if token_is_field_zone(zt) => post_np_field = true,
                        _ => {}
                    }
                }
            }
            m_opt = np.after(m);
        }

        // Case A: Active finite verb on `this card`
        if let Some(m) = m_opt {
            let verb = &cond_tokens[m];
            if is_self_active_field_verb(verb) {
                out.self_on_field = true;
                cur_i = np.after(m);
                continue;
            }
            if verb.is_word("leaves") {
                cur_i = np.after(m);
                continue;
            }
            if verb.is_any_word(&["has", "had"])
                && !np
                    .after(m)
                    .is_some_and(|nx| cond_tokens[nx].is_any_word(&["been", "left"]))
            {
                out.self_on_field = true;
                cur_i = np.after(m);
                continue;
            }

            // Case B: Copula / passive auxiliary VP on `this card` (`is ...`, `was ...`, `would be ...`, `has been ...`)
            if token_is_copula_or_aux(verb) {
                let mut vp_end = cond_tokens.len();
                for (v_pos, t) in np.iter_range(m + 1, cond_tokens.len()) {
                    if (token_is_clause_introducer(t) && !t.is_any_word(&["while", "during"]))
                        || t.is_word("once")
                        || (t.is_word("because")
                            && !np
                                .after(v_pos)
                                .is_some_and(|nx| cond_tokens[nx].is_word("of")))
                    {
                        vp_end = v_pos;
                        break;
                    }
                    if t.is_any_word(&["while", "during"])
                        && tokens_after_coord_has_new_subject_predicate(&cond_tokens[v_pos + 1..])
                    {
                        vp_end = v_pos;
                        break;
                    }
                    if t.tok == Token::Comma {
                        if let Some(mut ac_idx) = np.after(v_pos) {
                            if matches!(
                                cond_tokens[ac_idx].tok,
                                Token::And | Token::Or | Token::AndOr
                            ) {
                                if let Some(nx) = np.after(ac_idx) {
                                    ac_idx = nx;
                                }
                            }
                            if token_is_clause_introducer(&cond_tokens[ac_idx])
                                || tokens_after_coord_has_new_subject_predicate(
                                    &cond_tokens[ac_idx..],
                                )
                            {
                                vp_end = v_pos;
                                break;
                            }
                        }
                    }
                    if matches!(t.tok, Token::And | Token::Or)
                        && tokens_after_coord_has_new_subject_predicate(&cond_tokens[v_pos + 1..])
                    {
                        vp_end = v_pos;
                        break;
                    }
                }

                let mut vp_moves_or_destroys_self = false;
                let mut vp_destroyed_idx: Option<usize> = None;
                let mut vp_banished_idx: Option<usize> = None;
                let mut vp_tributed = false;
                let mut vp_discarded = false;

                for (v_idx, vt) in np.iter_range(m, vp_end) {
                    if vt.is_word("destroyed") {
                        vp_moves_or_destroys_self = true;
                        vp_destroyed_idx = Some(v_idx);
                    } else if vt.is_word("left") {
                        vp_moves_or_destroys_self = true;
                    } else if vt.tok == Token::ActionVerb(ActionVerbToken::Discard)
                        && vt.is_word("discarded")
                    {
                        vp_moves_or_destroys_self = true;
                        vp_discarded = true;
                    } else if vt.is_word("tributed") {
                        vp_moves_or_destroys_self = true;
                        vp_tributed = true;
                    } else if vt.tok == Token::Zone(DuelZone::Banished) && vt.is_word("banished") {
                        let banished_by_self = np.prev_before(v_idx).is_some_and(|p_idx| {
                            p_idx >= m && {
                                let p = &cond_tokens[p_idx];
                                matches!(p.tok, Token::Number(_))
                                    || p.is_any_word(&["a", "an", "the"])
                            }
                        });
                        if !banished_by_self {
                            out.self_in_banished = true;
                            out.is_gy_or_banished_self = true;
                            vp_moves_or_destroys_self = true;
                            vp_banished_idx = Some(v_idx);
                        }
                    }

                    if is_passive_move_participle(vt) {
                        vp_moves_or_destroys_self = true;
                        let is_subjunctive_would = verb.is_word("would");
                        let moves_to_hand_verb = vt.is_any_word(&["added", "returned"]);
                        for (t_idx, tt) in np.iter_range(v_idx + 1, vp_end) {
                            if is_subjunctive_would {
                                if tt.is_word("from") {
                                    for (_, zt) in np.iter_range(t_idx + 1, vp_end).take(4) {
                                        if token_is_field_zone(zt) {
                                            out.self_on_field = true;
                                            explicit_copula_field_presence = true;
                                        }
                                    }
                                }
                                continue;
                            }
                            if tt.is_word("to") {
                                for (_, zt) in np.iter_range(t_idx + 1, vp_end).take(4) {
                                    match zt.tok {
                                        Token::Zone(DuelZone::GY) => {
                                            out.is_gy_or_banished_self = true;
                                            out.self_in_gy = true;
                                        }
                                        Token::Zone(DuelZone::Banished) => {
                                            out.is_gy_or_banished_self = true;
                                            out.self_in_banished = true;
                                        }
                                        Token::Zone(DuelZone::Hand) if moves_to_hand_verb => {
                                            out.self_in_hand = true;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    } else if vt.is_word("in") {
                        let prev_vp_tok = np
                            .prev_before(v_idx)
                            .filter(|&p| p >= m)
                            .map(|p| &cond_tokens[p]);
                        let prev_from = prev_vp_tok.is_some_and(|p| p.is_word("from"));
                        let copula_in = prev_vp_tok.is_some_and(|p| {
                            token_is_copula_or_aux(p)
                                || p.is_any_word(&["currently", "still", "now"])
                        });
                        if !prev_from && (copula_in || !vp_moves_or_destroys_self) {
                            for (_, zt) in np.iter_range(v_idx + 1, vp_end).take(12) {
                                match zt.tok {
                                    Token::Zone(DuelZone::Hand) => {
                                        out.self_in_hand = true;
                                    }
                                    Token::Zone(DuelZone::GY) => {
                                        out.self_in_gy = true;
                                        out.is_gy_or_banished_self = true;
                                    }
                                    Token::Zone(DuelZone::Banished) => {
                                        out.self_in_banished = true;
                                        out.is_gy_or_banished_self = true;
                                    }
                                    Token::Zone(
                                        DuelZone::Field
                                        | DuelZone::MonsterZone
                                        | DuelZone::SpellTrapZone,
                                    )
                                    | Token::SubType(SubTypeToken::Field) => {
                                        out.self_on_field = true;
                                        explicit_copula_field_presence = true;
                                    }
                                    _ if zt.is_any_word(&["zone", "zones"]) => {
                                        out.self_on_field = true;
                                        explicit_copula_field_presence = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    } else if !vp_moves_or_destroys_self
                        && (vt.is_word("equipped")
                            || (vt.tok == Token::SubType(SubTypeToken::Continuous)
                                && np.next_in(v_idx + 1, vp_end).is_some_and(|p| {
                                    matches!(
                                        cond_tokens[p].tok,
                                        Token::HeadCategory(
                                            HeadCategory::Spell | HeadCategory::Trap
                                        )
                                    )
                                }))
                            || (vt.tok == Token::SubType(SubTypeToken::Equip)
                                && np.next_in(v_idx + 1, vp_end).is_some_and(|p| {
                                    matches!(
                                        cond_tokens[p].tok,
                                        Token::HeadCategory(
                                            HeadCategory::Spell | HeadCategory::Card
                                        )
                                    )
                                }))
                            || (vt.is_word("on")
                                && np.next_in(v_idx + 1, vp_end).is_some_and(|p0| {
                                    cond_tokens[p0].is_word("the")
                                        && np.next_in(p0 + 1, vp_end).is_some_and(|p1| {
                                            cond_tokens[p1].tok
                                                == Token::SubType(SubTypeToken::Field)
                                        })
                                })))
                    {
                        out.self_on_field = true;
                        explicit_copula_field_presence = true;
                    }
                }

                // Respect conjunctive `"destroyed and banished"` (ends up banished, NOT GY/Extra Deck)
                // vs disjunctive `"destroyed or banished"` (could end up in GY/Extra Deck OR banished).
                if let Some(d_idx) = vp_destroyed_idx {
                    let conjunctive_banished = vp_banished_idx.is_some_and(|b_idx| {
                        b_idx > d_idx && {
                            let has_and = np
                                .iter_range(d_idx + 1, b_idx)
                                .any(|(_, bt)| bt.tok == Token::And);
                            let has_or = np
                                .iter_range(d_idx + 1, b_idx)
                                .any(|(_, bt)| matches!(bt.tok, Token::Or | Token::AndOr));
                            has_and && !has_or
                        }
                    });
                    if !conjunctive_banished {
                        out.self_destroyed = true;
                    }
                }
                if vp_tributed {
                    out.self_tributed = true;
                }
                if vp_discarded {
                    out.self_discarded = true;
                }

                if !vp_moves_or_destroys_self {
                    if post_np_hand {
                        out.self_in_hand = true;
                    }
                    if post_np_gy {
                        out.self_in_gy = true;
                        out.is_gy_or_banished_self = true;
                    }
                    if post_np_banished {
                        out.self_in_banished = true;
                        out.is_gy_or_banished_self = true;
                    }
                    if post_np_field
                        && !out.self_in_hand
                        && !out.self_in_gy
                        && !out.self_in_banished
                    {
                        out.self_on_field = true;
                    }
                }

                cur_i = np.next_from(vp_end);
                continue;
            }
        }

        // Case C: Bare NP with locative PP (`this card in your hand`, `this card in your GY`)
        if post_np_hand {
            out.self_in_hand = true;
        }
        if post_np_gy {
            out.self_in_gy = true;
            out.is_gy_or_banished_self = true;
        }
        if post_np_banished {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if post_np_field && !out.self_in_hand && !out.self_in_gy && !out.self_in_banished {
            out.self_on_field = true;
        }

        cur_i = m_opt;
    }

    let cond_full_v = ClauseTokenView::from_tokens(cond_tokens);
    if is_on_summon
        && !cond_full_v.has_any_seq(&[
            &["sent", "to", "the", "gy"],
            &["sent", "to", "your", "gy"],
            &["destroyed", "and", "sent"],
        ])
    {
        out.self_in_gy = false;
        out.self_in_banished = false;
        out.self_in_hand = false;
        out.is_gy_or_banished_self = false;
    }
    if cond_full_v.has_self_ref()
        && !is_on_summon
        && cond_full_v.has_any_seq(&[
            &["then", "is", "destroyed", "by", "battle"],
            &["and", "is", "destroyed", "by", "battle"],
        ])
    {
        out.self_in_gy = true;
        out.is_gy_or_banished_self = true;
    }
    // Delayed End-Phase self-Tributed trigger (`Evil HERO Infernal Prodigy`:
    // `"during the End Phase, if this card was Tributed this turn"`) and self-destroyed
    // while-equipped trigger (`Smoke Grenade of the Thief`: `"destroyed ... while equipped to"`):
    // expose structured flags here; `CardType`-aware `board_aura.rs` and `visualizer.rs` resolve
    // them to `SelfOriginKind::Gy` only for non-Pendulum cards.
    if !is_on_summon {
        if out.self_tributed
            && cond_full_v.has_seq(&["during", "the", "end", "phase"])
            && cond_full_v.has_seq(&["was", "tributed", "this", "turn"])
        {
            out.self_tributed_end_phase_delayed = true;
        }
        if out.self_destroyed && cond_full_v.has_seq(&["while", "equipped", "to"]) {
            out.self_destroyed_while_equipped = true;
        }
    }
    if cond_full_v.has_any_seq(&[
        &[
            "this", "card", "is", "added", "from", "your", "gy", "to", "your", "hand",
        ],
        &[
            "this", "card", "is", "added", "from", "your", "gy", "to", "the", "hand",
        ],
        &[
            "this", "card", "is", "added", "from", "the", "gy", "to", "your", "hand",
        ],
        &[
            "this", "card", "is", "added", "from", "the", "gy", "to", "the", "hand",
        ],
        &[
            "this", "card", "is", "returned", "from", "your", "gy", "to", "your", "hand",
        ],
        &[
            "this", "card", "is", "returned", "from", "your", "gy", "to", "the", "hand",
        ],
        &[
            "this", "card", "is", "returned", "from", "the", "gy", "to", "your", "hand",
        ],
        &[
            "this", "card", "is", "returned", "from", "the", "gy", "to", "the", "hand",
        ],
    ]) {
        out.self_in_gy = false;
        out.is_gy_or_banished_self = false;
        out.self_in_hand = true;
    }
    if (out.self_in_gy || out.self_in_banished || out.self_in_hand || out.is_gy_or_banished_self)
        && !explicit_copula_field_presence
    {
        out.self_on_field = false;
    }
    out
}

/// Returns `true` when `words` contain an actual GY-send or banish trigger event
/// outside `"except [during|on] the turn ..."` turn-restriction exceptions (B4-11).
fn has_gy_or_banish_event_outside_turn_exception(words: &[&str]) -> bool {
    let mut idx = 0usize;
    while idx < words.len() {
        if let Some(next_idx) = skip_turn_restriction_exception(words, idx) {
            idx = next_idx;
            continue;
        }
        let w = words[idx];
        if w.eq_ignore_ascii_case("sent") {
            let tail = &words[idx + 1..];
            if (tail.len() >= 3
                && tail[0].eq_ignore_ascii_case("to")
                && (tail[1].eq_ignore_ascii_case("the") || tail[1].eq_ignore_ascii_case("your"))
                && (tail[2].eq_ignore_ascii_case("gy")
                    || tail[2].eq_ignore_ascii_case("graveyard")))
                || (tail
                    .first()
                    .is_some_and(|t| t.eq_ignore_ascii_case("there")))
            {
                return true;
            }
        }
        if (w.eq_ignore_ascii_case("is")
            || w.eq_ignore_ascii_case("are")
            || w.eq_ignore_ascii_case("currently"))
            && words
                .get(idx + 1)
                .is_some_and(|n| n.eq_ignore_ascii_case("banished"))
        {
            return true;
        }
        idx += 1;
    }
    false
}

fn skip_turn_restriction_exception(words: &[&str], idx: usize) -> Option<usize> {
    if !words[idx].eq_ignore_ascii_case("except") {
        return None;
    }
    let rem = &words[idx + 1..];
    let is_turn_exception = (rem.len() >= 2
        && rem[0].eq_ignore_ascii_case("the")
        && rem[1].eq_ignore_ascii_case("turn"))
        || (rem.len() >= 3
            && rem[0].eq_ignore_ascii_case("during")
            && rem[1].eq_ignore_ascii_case("the")
            && rem[2].eq_ignore_ascii_case("turn"));
    if !is_turn_exception {
        return None;
    }
    let mut next = idx + 1;
    while next < words.len() && words[next] != "," {
        next += 1;
    }
    Some(next)
}

fn is_pre_verbal_event_modifier(tok: &str) -> bool {
    word_eq_any(
        tok,
        &[
            "normal",
            "flip",
            "special",
            "fusion",
            "synchro",
            "xyz",
            "link",
            "ritual",
            "tribute",
            "pendulum",
            "properly",
            "newly",
            "also",
            "even",
            "simultaneously",
            "successfully",
            "randomly",
            "manually",
            "already",
            "just",
        ],
    )
}

fn step_back_pre_verbal_modifiers(words: &[&str], idx: usize) -> usize {
    let mut back = idx;
    while back > 0 {
        let prev = words[back - 1];
        if is_pre_verbal_event_modifier(prev) {
            back -= 1;
            continue;
        }
        if (prev == "," || prev == "/" || word_eq_any(prev, &["or", "and", "and/or"]))
            && ((back >= 2 && is_pre_verbal_event_modifier(words[back - 2]))
                || (back >= 3
                    && words[back - 2] == ","
                    && is_pre_verbal_event_modifier(words[back - 3])))
        {
            back -= 1;
            continue;
        }
        break;
    }
    back
}

fn is_governed_active_event_verb(words: &[&str], idx: usize) -> bool {
    let w = words[idx];
    // Exclude phase noun `Draw Phase` and pre-head mechanic modifier `Tribute Summon(s/ed)`
    if w.eq_ignore_ascii_case("draw")
        && words
            .get(idx + 1)
            .is_some_and(|nx| nx.eq_ignore_ascii_case("phase"))
    {
        return false;
    }
    if w.eq_ignore_ascii_case("tribute")
        && words
            .get(idx + 1)
            .is_some_and(|nx| word_eq_any(nx, &["summon", "summons", "summoned", "summoning"]))
    {
        return false;
    }

    let back = step_back_pre_verbal_modifiers(words, idx);
    let gov = back.checked_sub(1).and_then(|g| words.get(g)).copied();

    // 1. 3rd-person singular active event verbs (`summons`, `activates`, `destroys`, `sends`, `banishes`, `leaves`, etc.)
    if word_eq_any(
        w,
        &[
            "summons",
            "activates",
            "destroys",
            "sends",
            "banishes",
            "tributes",
            "detaches",
            "draws",
            "discards",
            "leaves",
            "declares",
            "inflicts",
            "returns",
            "changes",
            "flips",
            "adds",
            "attacks",
            "battles",
            "battled",
            "battling",
            "attacked",
            "takes",
        ],
    ) {
        if let Some(g) = gov {
            // Exclude determiner/possessive/numeral/quantifier/preposition-headed plural nouns
            // (`your Normal Summons`, `2 Tributes`, `3 or more attacks`) and negated/modal/infinitive clauses (`cannot ...`, `to ...`).
            if g.ends_with("'s")
                || g.ends_with('\'')
                || g.as_bytes().first().is_some_and(u8::is_ascii_digit)
                || word_eq_any(
                    g,
                    &[
                        "to",
                        "can",
                        "cannot",
                        "can't",
                        "could",
                        "must",
                        "may",
                        "should",
                        "will",
                        "would",
                        "not",
                        "don't",
                        "doesn't",
                        "didn't",
                        "was",
                        "were",
                        "had",
                        "been",
                        "be",
                        "a",
                        "an",
                        "the",
                        "my",
                        "your",
                        "their",
                        "its",
                        "this",
                        "these",
                        "those",
                        "no",
                        "any",
                        "all",
                        "each",
                        "every",
                        "both",
                        "more",
                        "fewer",
                        "less",
                        "many",
                        "several",
                        "other",
                        "another",
                        "extra",
                        "additional",
                        "multiple",
                        "direct",
                        "of",
                        "for",
                        "by",
                        "from",
                        "in",
                        "on",
                        "into",
                        "with",
                        "without",
                        "as",
                        "during",
                    ],
                )
            {
                return false;
            }
            // Relative capability clause on a card's printed effect (`with an effect that Special Summons...`)
            if g.eq_ignore_ascii_case("that") {
                let before_that = &words[..back - 1];
                let modifies_static_effect = before_that
                    .iter()
                    .rev()
                    .take(4)
                    .any(|pw| word_eq_any(pw, &["effect", "effects"]))
                    && !before_that
                        .iter()
                        .any(|pw| word_eq_any(pw, &["activated", "activates", "activate"]));
                if modifies_static_effect {
                    return false;
                }
            }
        }
        return true;
    }

    // 2. 2nd-person / plural active event verbs (`if you Tribute Summon`, `if you Normal or Special Summon`, `when you activate`, `if monsters leave`)
    let is_take_damage = w.eq_ignore_ascii_case("take")
        && words
            .get(idx + 1)
            .is_some_and(|nx| word_eq_any(nx, &["damage", "battle", "effect"]));
    if is_take_damage
        || word_eq_any(
            w,
            &[
                "summon", "activate", "destroy", "send", "banish", "draw", "discard", "tribute",
                "detach", "leave", "inflict",
            ],
        )
    {
        let Some(g) = gov else {
            return false;
        };
        if g.ends_with("'s") || g.ends_with('\'') {
            return false;
        }
        if word_eq_any(
            g,
            &[
                "you",
                "they",
                "players",
                "monsters",
                "cards",
                "spells",
                "traps",
                "monster(s)",
                "card(s)",
            ],
        ) || (g.eq_ignore_ascii_case("opponent")
            && back >= 3
            && words[back - 3].eq_ignore_ascii_case("or"))
        {
            return true;
        }
    }

    false
}

fn is_passive_event_participle_word(w: &str) -> bool {
    word_eq_any(
        w,
        &[
            "summoned",
            "destroyed",
            "sent",
            "left",
            "banished",
            "activated",
            "returned",
            "changed",
            "flipped",
            "targeted",
            "drawn",
            "discarded",
            "added",
            "tributed",
            "detached",
            "equipped",
            "placed",
            "negated",
            "inflicted",
            "declared",
            "shuffled",
            "revealed",
            "excavated",
            "attached",
            "moved",
            "removed",
            "resolved",
            "tossed",
            "rolled",
            "halved",
            "doubled",
            "recovered",
        ],
    )
}

fn is_present_passive_copula_at(words: &[&str], aux_idx: usize, participle: &str) -> bool {
    if !word_eq_any(words[aux_idx], &["is", "are"]) {
        return false;
    }
    let mut crossed_prior_verb = false;
    let mut k = aux_idx;
    while k > 0 {
        k -= 1;
        let cw = words[k];
        if cw.eq_ignore_ascii_case("while")
            || (cw.eq_ignore_ascii_case("as")
                && k >= 2
                && words[k - 1].eq_ignore_ascii_case("long")
                && words[k - 2].eq_ignore_ascii_case("as"))
        {
            if !crossed_prior_verb {
                return false;
            }
            break;
        }
        if word_eq_any(cw, &["that", "which", "who"]) {
            if !crossed_prior_verb {
                if word_eq_any(participle, &["banished", "equipped", "placed", "targeted"]) {
                    return false;
                }
                break;
            }
            continue;
        }
        if word_eq_any(
            cw,
            &[
                "if", "when", "whenever", "after", "once", "because", "unless", "until", "before",
                "except",
            ],
        ) {
            break;
        }
        if word_eq_any(
            cw,
            &[
                "is", "are", "was", "were", "has", "have", "had", "control", "controls", "points",
            ],
        ) {
            crossed_prior_verb = true;
        }
    }
    true
}

fn is_present_passive_event_participle(words: &[&str], idx: usize) -> bool {
    let w = words[idx];
    if !is_passive_event_participle_word(w) {
        return false;
    }
    // Pre-nominal attributive participles (`this Link Summoned card`, `Special Summoned monsters`, `3 banished cards`)
    // immediately precede a nominal head rather than taking passive complements/adjuncts.
    if words.get(idx + 1).is_some_and(|nx| {
        word_eq_any(
            nx,
            &[
                "monster",
                "monsters",
                "monster(s)",
                "monster's",
                "card",
                "cards",
                "card(s)",
                "card's",
                "spell",
                "spells",
                "trap",
                "traps",
                "tuner",
                "tuners",
                "token",
                "tokens",
            ],
        )
    }) {
        return false;
    }

    let back = step_back_pre_verbal_modifiers(words, idx);
    let Some(gov) = back.checked_sub(1).and_then(|g| words.get(g)).copied() else {
        return false;
    };

    // 1. Direct present-tense passive copula (`is Special Summoned`, `are destroyed`, `is Normal, Flip, or Special Summoned`)
    if word_eq_any(gov, &["is", "are"]) {
        return is_present_passive_copula_at(words, back - 1, w);
    }

    // 2. Subjectless conditional participle (`If Summoned this way:`, `When Normal Summoned:`, `If sent to the GY:`)
    if word_eq_any(gov, &["if", "when", "whenever"]) {
        return words.get(idx + 1).is_none_or(|nx| {
            *nx == ","
                || word_eq_any(
                    nx,
                    &[
                        "this",
                        "that",
                        "there",
                        "here",
                        "by",
                        "from",
                        "to",
                        "in",
                        "into",
                        "on",
                        "onto",
                        "with",
                        "without",
                        "as",
                        "for",
                        "during",
                        "while",
                        "when",
                        "if",
                        "and",
                        "or",
                        "except",
                        "face-up",
                        "face-down",
                        "properly",
                        "successfully",
                    ],
                )
        });
    }

    // 3. Coordinated passive VP (`is destroyed by battle and sent to the GY` vs. `that was Normal Summoned, or Special Summoned`)
    if word_eq_any(gov, &["and", "or", "and/or"]) {
        let mut saw_prior_participle = false;
        let mut k = back - 1;
        while k > 0 {
            k -= 1;
            let cw = words[k];
            if word_eq_any(cw, &["if", "when", "whenever"]) {
                return saw_prior_participle;
            }
            if word_eq_any(
                cw,
                &[
                    "while", "that", "which", "who", "whose", "because", "unless", "until",
                    "before", "after", "except",
                ],
            ) {
                return false;
            }
            if word_eq_any(
                cw,
                &[
                    "not", "never", "was", "were", "had", "been", "be", "being", "has", "have",
                    "can", "cannot", "can't", "could", "will", "would", "must", "may", "should",
                    "control", "controls",
                ],
            ) {
                return false;
            }
            if word_eq_any(cw, &["is", "are"]) {
                return saw_prior_participle && is_present_passive_copula_at(words, k, w);
            }
            if is_passive_event_participle_word(cw)
                || word_eq_any(
                    cw,
                    &[
                        "used",
                        "revealed",
                        "excavated",
                        "set",
                        "shuffled",
                        "attached",
                    ],
                )
            {
                saw_prior_participle = true;
            }
        }
    }

    false
}

fn has_present_trigger_event(view: &ClauseTokenView<'_>) -> bool {
    let words = view.words();
    let mut idx = 0;
    while idx < words.len() {
        if let Some(next_idx) = skip_turn_restriction_exception(words, idx) {
            idx = next_idx;
            continue;
        }
        if is_governed_active_event_verb(words, idx)
            || is_present_passive_event_participle(words, idx)
        {
            return true;
        }
        idx += 1;
    }
    false
}

fn compute_is_trap_gy_fast_condition(view: &ClauseTokenView<'_>) -> bool {
    let words = view.words();
    if words.is_empty() {
        return true;
    }

    // 1. Direct Spell Speed 2 Chain activation response (`Once per Chain, when a Trap Card is activated while this card is in your GY:`)
    if view.has_word("when")
        && view.has_any_seq(&[
            &["is", "activated"],
            &["activates", "a"],
            &["activates", "an"],
            &["activates", "its"],
            &["card", "or", "effect", "is", "activated"],
        ])
    {
        return true;
    }

    // 2. Inspect condition tokens outside turn-restriction exception phrases (`except [during] the turn ...`)
    let mut idx = 0;
    while idx < words.len() {
        if let Some(next_idx) = skip_turn_restriction_exception(words, idx) {
            idx = next_idx;
            continue;
        }
        let w = words[idx];

        // Trigger-like phases (`End Phase`, `Standby Phase`, `Draw Phase`)
        if word_eq_any(w, &["end", "standby", "draw"])
            && words
                .get(idx + 1)
                .is_some_and(|nx| nx.eq_ignore_ascii_case("phase"))
        {
            return false;
        }

        // Active event verbs, post-damage triggers (excluding modal prospective `would take battle/effect damage`
        // during damage calculation), and governed present-tense passive event participles
        let is_post_damage_trigger = word_eq_any(w, &["battle", "effect"])
            && words
                .get(idx + 1)
                .is_some_and(|nx| nx.eq_ignore_ascii_case("damage"))
            && !words[idx.saturating_sub(5)..idx]
                .iter()
                .any(|pw| pw.eq_ignore_ascii_case("would"));
        if is_governed_active_event_verb(words, idx)
            || is_post_damage_trigger
            || is_present_passive_event_participle(words, idx)
        {
            return false;
        }

        idx += 1;
    }

    true
}

pub(crate) fn view_excludes_damage_step(view: &ClauseTokenView<'_>) -> bool {
    let words = view.words();
    for (idx, w) in words.iter().enumerate() {
        if w.eq_ignore_ascii_case("damage")
            && words.get(idx + 1).is_some_and(|n| {
                n.eq_ignore_ascii_case("step") || n.eq_ignore_ascii_case("calculation")
            })
        {
            let start = idx.saturating_sub(8);
            if words[start..idx].iter().any(|pw| {
                pw.eq_ignore_ascii_case("except")
                    || pw.eq_ignore_ascii_case("not")
                    || pw.eq_ignore_ascii_case("cannot")
            }) {
                return true;
            }
        }
    }
    false
}

/// Preposition-anchored phase extractor for activation `ConditionClause`s (`B3-03`, `B2-09a`).
/// Recognizes phases governed by `"during"`, `"in"`, or `"at [the start/end of]"` (including
/// coordinated `"Main or Battle Phase"`), while rejecting duration phrases (`"until ... Phase"`,
/// e.g. `Max Warrior`) and exclusions (`"except [during] ... Phase"`, e.g. `Droll & Lock Bird`).
/// Returns `(primary_activation_phase, has_non_battle_phase, has_battle_phase)`.
fn extract_anchored_condition_phases(
    view: &ClauseTokenView<'_>,
) -> (Option<DuelPhase>, bool, bool) {
    let words = view.words();
    let mut saw_standby = false;
    let mut saw_end = false;
    let mut saw_draw = false;
    let mut saw_battle = false;
    let mut saw_main2 = false;
    let mut saw_main1 = false;

    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let next_is_phase = words
            .get(i + 1)
            .is_some_and(|n| n.eq_ignore_ascii_case("phase") || n.eq_ignore_ascii_case("phases"));
        let is_coord_main_or_battle = w.eq_ignore_ascii_case("main")
            && words
                .get(i + 1)
                .is_some_and(|n| n.eq_ignore_ascii_case("or"))
            && words
                .get(i + 2)
                .is_some_and(|n| n.eq_ignore_ascii_case("battle"))
            && words.get(i + 3).is_some_and(|n| {
                n.eq_ignore_ascii_case("phase") || n.eq_ignore_ascii_case("phases")
            });

        let phase_opt = if is_coord_main_or_battle {
            Some((DuelPhase::Main1, true))
        } else if next_is_phase {
            if w.eq_ignore_ascii_case("standby") {
                Some((DuelPhase::Standby, false))
            } else if w.eq_ignore_ascii_case("end") {
                Some((DuelPhase::End, false))
            } else if w.eq_ignore_ascii_case("draw") {
                Some((DuelPhase::Draw, false))
            } else if w.eq_ignore_ascii_case("battle") {
                Some((DuelPhase::Battle, false))
            } else if w.eq_ignore_ascii_case("main") {
                let is_mp2 = words.get(i + 2).is_some_and(|n| *n == "2");
                Some((
                    if is_mp2 {
                        DuelPhase::Main2
                    } else {
                        DuelPhase::Main1
                    },
                    false,
                ))
            } else {
                None
            }
        } else {
            None
        };

        if let Some((phase, also_battle)) = phase_opt {
            // Walk backward through determiners/possessives/ordinals/coordination to find the governing preposition.
            let mut k = i;
            let mut accepted = false;
            let min_k = i.saturating_sub(12);
            while k > min_k {
                k -= 1;
                let pw = words[k];
                if pw.eq_ignore_ascii_case("until") || pw.eq_ignore_ascii_case("except") {
                    accepted = false;
                    break;
                }
                if pw.eq_ignore_ascii_case("during")
                    || pw.eq_ignore_ascii_case("in")
                    || pw.eq_ignore_ascii_case("at")
                {
                    let preceded_by_except = k > 0 && words[k - 1].eq_ignore_ascii_case("except");
                    accepted = !preceded_by_except;
                    break;
                }
                if pw.eq_ignore_ascii_case("the")
                    || pw.eq_ignore_ascii_case("a")
                    || pw.eq_ignore_ascii_case("your")
                    || pw.eq_ignore_ascii_case("opponent's")
                    || pw.eq_ignore_ascii_case("their")
                    || pw.eq_ignore_ascii_case("either")
                    || pw.eq_ignore_ascii_case("both")
                    || pw.eq_ignore_ascii_case("each")
                    || pw.eq_ignore_ascii_case("every")
                    || pw.eq_ignore_ascii_case("player's")
                    || pw.eq_ignore_ascii_case("players'")
                    || pw.eq_ignore_ascii_case("next")
                    || pw.eq_ignore_ascii_case("this")
                    || pw.eq_ignore_ascii_case("that")
                    || pw.eq_ignore_ascii_case("current")
                    || pw.eq_ignore_ascii_case("same")
                    || pw.eq_ignore_ascii_case("start")
                    || pw.eq_ignore_ascii_case("end")
                    || pw.eq_ignore_ascii_case("of")
                    || pw.eq_ignore_ascii_case("turn")
                    || pw.eq_ignore_ascii_case("or")
                    || pw.eq_ignore_ascii_case("main")
                    || pw.eq_ignore_ascii_case("battle")
                    || pw.eq_ignore_ascii_case("standby")
                    || pw.eq_ignore_ascii_case("draw")
                    || pw.eq_ignore_ascii_case("phase")
                    || pw.eq_ignore_ascii_case("phases")
                    || pw == "1"
                    || pw == "2"
                    || pw == ","
                    || pw.eq_ignore_ascii_case("1st")
                    || pw.eq_ignore_ascii_case("2nd")
                    || pw.eq_ignore_ascii_case("3rd")
                    || pw.eq_ignore_ascii_case("4th")
                    || pw.eq_ignore_ascii_case("5th")
                    || pw.eq_ignore_ascii_case("first")
                    || pw.eq_ignore_ascii_case("second")
                    || pw.eq_ignore_ascii_case("third")
                {
                    continue;
                }
                break;
            }
            if accepted {
                match phase {
                    DuelPhase::Standby => saw_standby = true,
                    DuelPhase::End => saw_end = true,
                    DuelPhase::Draw => saw_draw = true,
                    DuelPhase::Battle => saw_battle = true,
                    DuelPhase::Main2 => saw_main2 = true,
                    DuelPhase::Main1 => saw_main1 = true,
                }
                if also_battle {
                    saw_battle = true;
                }
            }
        }
        i += 1;
    }

    let primary = if saw_standby {
        Some(DuelPhase::Standby)
    } else if saw_end {
        Some(DuelPhase::End)
    } else if saw_draw {
        Some(DuelPhase::Draw)
    } else if saw_battle {
        Some(DuelPhase::Battle)
    } else if saw_main2 {
        Some(DuelPhase::Main2)
    } else if saw_main1 {
        Some(DuelPhase::Main1)
    } else {
        None
    };
    let has_non_battle = saw_standby || saw_end || saw_draw || saw_main2 || saw_main1;
    (primary, has_non_battle, saw_battle)
}

/// Matches `this [qualifier*] (card|monster|spell|trap|...)` starting at `start` in `tokens[..limit]`,
/// returning the exclusive end token index of the self-NP head.
fn match_cost_self_np_end(
    tokens: &[SpannedToken<'_>],
    start: usize,
    limit: usize,
) -> Option<usize> {
    let bound = limit.min(tokens.len());
    if start >= bound || tokens[start].in_paren || !tokens[start].is_word("this") {
        return None;
    }
    let mut j = start + 1;
    while j < bound {
        let t = &tokens[j];
        if t.in_paren {
            j += 1;
            continue;
        }
        if matches!(
            t.tok,
            Token::HeadCategory(
                HeadCategory::Card
                    | HeadCategory::Monster
                    | HeadCategory::Spell
                    | HeadCategory::Trap
                    | HeadCategory::SpellOrTrap
            )
        ) {
            return Some(j + 1);
        }
        if matches!(
            t.tok,
            Token::SubType(_) | Token::ActionVerb(ActionVerbToken::Set)
        ) || t.is_word("face-up")
            || t.is_word("face-down")
        {
            j += 1;
            continue;
        }
        break;
    }
    None
}

#[inline]
fn next_non_paren_idx(tokens: &[SpannedToken<'_>], mut idx: usize, limit: usize) -> usize {
    let bound = limit.min(tokens.len());
    while idx < bound && (tokens[idx].in_paren || tokens[idx].tok == Token::Comma) {
        idx += 1;
    }
    idx
}

#[inline]
fn prev_non_paren_token<'a>(
    tokens: &'a [SpannedToken<'a>],
    start: usize,
    idx: usize,
) -> Option<&'a SpannedToken<'a>> {
    let mut k = idx;
    while k > start {
        k -= 1;
        if !tokens[k].in_paren {
            return Some(&tokens[k]);
        }
    }
    None
}

/// Structurally classifies whether a cost/target clause activates from the hand (`self_in_hand`)
/// and/or banishes this card from the GY (`banishes_self_from_gy`) using `chunker::chunk_sub_clause`.
///
/// Handles:
/// - `Discard` frames referencing self directly or via `ModifierKind::IncludingClause`
///   (`"discard 2 cards, including this card"`).
/// - `ObliqueRole::Source { zones, .. }` attached specifically to a self-NP (or its
///   `IncludingClause`, excluding `ModifierKind::ExclusionExcept`), including `"from"` and `"in"`
///   and comma-separated multi-zone lists (`"from your field, hand, or GY"`).
/// - Strict attachment isolation across coordinated distinct NPs so field-localized self-NPs
///   (`"banish this card you control and 1 \"S-Force\" card in your hand"`,
///   `"banish this card from your field and 1 monster from your GY"`) never inherit another NP's
///   source zone.
fn analyze_cost_self_zones(cost_tokens: &[SpannedToken<'_>]) -> (bool, bool) {
    let chunk = crate::chunker::chunk_sub_clause(cost_tokens);
    let mut self_in_hand = false;
    let mut banishes_self_from_gy = false;

    for frame in &chunk.predicates {
        if frame.verb.polarity == ChunkPolarity::ProhibitionCannot {
            continue;
        }
        let verb_slice = frame.verb.span.slice(cost_tokens);
        let is_discard_verb = verb_slice
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::Discard));
        let is_banish_verb = verb_slice
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::Banish));

        let arg_start = frame.verb.span.end as usize;
        let arg_end = frame
            .inline_condition
            .as_ref()
            .map_or(frame.frame_span.end, |ic| ic.span.start) as usize;
        let arg_end = arg_end.min(cost_tokens.len());

        let modifiers: &[crate::chunker::ModifierChunk] = frame
            .object
            .as_ref()
            .map_or(&[], |obj| obj.modifiers.as_slice());

        // 1. Check `ModifierKind::IncludingClause` (excluding `ModifierKind::ExclusionExcept`)
        for m in modifiers {
            if m.kind != ModifierKind::IncludingClause {
                continue;
            }
            let m_start = m.span.start as usize;
            let m_end = (m.span.end as usize).min(arg_end);
            let mut incl_has_self = false;
            let mut k = m_start + 1;
            while k < m_end {
                if cost_tokens[k].in_paren {
                    k += 1;
                    continue;
                }
                let at_np_start = k == m_start + 1
                    || prev_non_paren_token(cost_tokens, m_start + 1, k).is_some_and(|p| {
                        matches!(
                            p.tok,
                            Token::And | Token::Or | Token::AndOr | Token::Comma | Token::Including
                        )
                    });
                if at_np_start && match_cost_self_np_end(cost_tokens, k, m_end).is_some() {
                    incl_has_self = true;
                    break;
                }
                k += 1;
            }
            if !incl_has_self {
                continue;
            }
            if is_discard_verb {
                self_in_hand = true;
            }
            // Prefer explicit zone inside the `IncludingClause` itself, else bind to the nearest
            // `ObliqueRole::Source` attached to the modified object NP.
            let mut incl_has_explicit_zone = false;
            for t in &cost_tokens[m_start..m_end] {
                if !t.in_paren {
                    match t.tok {
                        Token::Zone(DuelZone::Hand) => {
                            self_in_hand = true;
                            incl_has_explicit_zone = true;
                        }
                        Token::Zone(DuelZone::GY) => {
                            if is_banish_verb {
                                banishes_self_from_gy = true;
                            }
                            incl_has_explicit_zone = true;
                        }
                        Token::Zone(_) | Token::SubType(SubTypeToken::Field) => {
                            incl_has_explicit_zone = true;
                        }
                        _ => {}
                    }
                }
            }
            if !incl_has_explicit_zone {
                let bound_source = frame
                    .obliques
                    .iter()
                    .rev()
                    .find(|obl| {
                        matches!(obl.role, ObliqueRole::Source { .. })
                            && (obl.span.end as usize) <= m_start
                    })
                    .or_else(|| {
                        frame.obliques.iter().find(|obl| {
                            matches!(obl.role, ObliqueRole::Source { .. })
                                && (obl.span.start as usize) >= m_end
                        })
                    });
                if let Some(obl) = bound_source {
                    if let ObliqueRole::Source { zones, .. } = &obl.role {
                        if zones.contains(&DuelZone::Hand) {
                            self_in_hand = true;
                        }
                        if is_banish_verb && zones.contains(&DuelZone::GY) {
                            banishes_self_from_gy = true;
                        }
                    }
                }
            }
        }

        // 2. Check direct / coordinated object self-NPs outside all ModifierChunk & ObliqueChunk spans
        let idx_in_any_mod_or_obl = |idx: usize| -> bool {
            modifiers.iter().any(|m| m.span.contains(idx))
                || frame.obliques.iter().any(|o| o.span.contains(idx))
        };

        let mut cur = arg_start;
        while cur < arg_end {
            if cost_tokens[cur].in_paren || idx_in_any_mod_or_obl(cur) {
                cur += 1;
                continue;
            }
            let at_object_np_start = match prev_non_paren_token(cost_tokens, arg_start, cur) {
                None => true,
                Some(p) => {
                    matches!(p.tok, Token::And | Token::Or | Token::AndOr | Token::Comma)
                        || p.is_word("both")
                        || p.is_word("either")
                }
            };
            if !at_object_np_start {
                cur += 1;
                continue;
            }
            let Some(self_end) = match_cost_self_np_end(cost_tokens, cur, arg_end) else {
                cur += 1;
                continue;
            };

            if is_discard_verb {
                self_in_hand = true;
            }

            let after_self = next_non_paren_idx(cost_tokens, self_end, arg_end);

            // (a) Immediate field-control `RelativeClause` (`this card you control`) localizes self on field.
            let has_immediate_field_rel = modifiers.iter().any(|m| {
                m.kind == ModifierKind::RelativeClause
                    && m.controller.is_some()
                    && (m.span.start as usize) == after_self
            });
            if has_immediate_field_rel {
                cur = self_end;
                continue;
            }

            // (b) Immediate `ObliqueRole::Source` right after `this card` binds exclusively to `this card`.
            //     If the oblique spans across a compound sibling NP (`"from your GY and 1 card from your hand"`),
            //     only inspect tokens before the sibling conjunct so the sibling's zone never leaks onto `this card`.
            if let Some(imm_src) = frame.obliques.iter().find(|obl| {
                matches!(obl.role, ObliqueRole::Source { .. })
                    && (obl.span.start as usize) == after_self
            }) {
                let obl_slice = imm_src.span.slice(cost_tokens);
                let self_obl_end = obl_slice
                    .iter()
                    .enumerate()
                    .find_map(|(rel, t)| {
                        if !t.in_paren
                            && (t.tok == Token::And || t.is_word("plus"))
                            && obl_slice[rel + 1..].iter().take(4).any(|nt| {
                                !nt.in_paren
                                    && (matches!(
                                        nt.tok,
                                        Token::Number(_)
                                            | Token::HeadCategory(_)
                                            | Token::Quoted
                                            | Token::UpToKw
                                    ) || nt.is_word("other"))
                            })
                        {
                            Some(rel)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(obl_slice.len());
                if self_obl_end < obl_slice.len() {
                    for t in &obl_slice[..self_obl_end] {
                        if !t.in_paren {
                            match t.tok {
                                Token::Zone(DuelZone::Hand) => self_in_hand = true,
                                Token::Zone(DuelZone::GY) if is_banish_verb => {
                                    banishes_self_from_gy = true;
                                }
                                _ => {}
                            }
                        }
                    }
                } else if let ObliqueRole::Source { zones, .. } = &imm_src.role {
                    if zones.contains(&DuelZone::Hand) {
                        self_in_hand = true;
                    }
                    if is_banish_verb && zones.contains(&DuelZone::GY) {
                        banishes_self_from_gy = true;
                    }
                }
                cur = imm_src.span.end as usize;
                continue;
            }

            // (c) Shifted pre-object `ObliqueRole::Source` right before `this card`
            //     (e.g. `"banish from your GY, this card and 1 Dragon or LIGHT monster"`),
            //     or coordinated object NP without its own location sharing a trailing `ObliqueRole::Source`
            //     provided no intervening `Source` oblique or `RelativeClause` localizes a sibling NP first.
            let pre_obj_src = frame.obliques.iter().rev().find(|obl| {
                matches!(obl.role, ObliqueRole::Source { .. })
                    && (obl.span.end as usize) <= cur
                    && next_non_paren_idx(cost_tokens, obl.span.end as usize, cur + 1) == cur
            });
            if let Some(src) = pre_obj_src {
                if let ObliqueRole::Source { zones, .. } = &src.role {
                    if zones.contains(&DuelZone::Hand) {
                        self_in_hand = true;
                    }
                    if is_banish_verb && zones.contains(&DuelZone::GY) {
                        banishes_self_from_gy = true;
                    }
                }
                cur = self_end;
                continue;
            }

            if let Some(shared_src) = frame.obliques.iter().find(|obl| {
                matches!(obl.role, ObliqueRole::Source { .. })
                    && (obl.span.start as usize) > after_self
            }) {
                let src_start = shared_src.span.start as usize;
                let starts_with_coord = cost_tokens.get(after_self).is_some_and(|t| {
                    matches!(t.tok, Token::And | Token::Or | Token::AndOr | Token::Comma)
                });
                let has_intervening_action_or_subord =
                    cost_tokens[after_self..src_start].iter().any(|t| {
                        !t.in_paren
                            && (matches!(t.tok, Token::ActionVerb(_) | Token::Conjunction(_))
                                || t.is_word("by"))
                    });
                let has_intervening_loc = modifiers.iter().any(|m| {
                    m.kind == ModifierKind::RelativeClause
                        && m.controller.is_some()
                        && (m.span.start as usize) >= after_self
                        && (m.span.end as usize) <= src_start
                }) || frame.obliques.iter().any(|o| {
                    matches!(o.role, ObliqueRole::Source { .. })
                        && (o.span.start as usize) >= after_self
                        && (o.span.end as usize) <= src_start
                });
                if starts_with_coord && !has_intervening_action_or_subord && !has_intervening_loc {
                    if let ObliqueRole::Source { zones, .. } = &shared_src.role {
                        if zones.contains(&DuelZone::Hand) {
                            self_in_hand = true;
                        }
                        if is_banish_verb && zones.contains(&DuelZone::GY) {
                            banishes_self_from_gy = true;
                        }
                    }
                }
            }

            cur = self_end;
        }
    }

    (self_in_hand, banishes_self_from_gy)
}

/// Truncates a targeting slice before trailing count/comparison/conditional qualifiers
/// (`"up to the number ..."`, `"equal to ..."`, `"for each ..."`, `"instead if ..."`,
/// `"if you control ..."`, `", or [you can] target <NUM> if ..."`, `", but not more than ..."`,
/// `"less/more/higher/lower/greater [<STAT>] than ..."`) so controller/zone tokens inside
/// comparison or conditional sub-phrases never leak onto the targeted card pool.
fn slice_has_link_pointer_predicate(tokens: &[SpannedToken<'_>]) -> bool {
    let view = ClauseTokenView::from_tokens(tokens);
    view.has_any_seq(&[
        &["link", "monster", "points", "to"],
        &["link", "monster", "you", "control", "points", "to"],
        &[
            "link", "monster", "your", "opponent", "controls", "points", "to",
        ],
        &["monster", "you", "control", "points", "to"],
    ])
}

/// Structurally resolves the controller of a target NP qualified by a Link-pointer relative clause
/// (`"1 face-up monster that a Link Monster you control points to"` -> `Either`,
/// `"1 monster an opponent's Link Monster points to"` -> `Either`,
/// `"1 monster you control that a Link Monster points to"` -> `SelfControl`,
/// `"1 monster your opponent controls that a Link Monster you control points to"` -> `OpponentControl`).
///
/// Only infers `TargetController::Either` when the target head NP preceding the Link-pointer
/// relative clause carries no explicit controller of its own.
fn resolve_link_pointed_target_controller(
    bounded_raw_target: &[SpannedToken<'_>],
    raw_chunk: &crate::chunker::ChunkedSubClause,
) -> Option<TargetController> {
    if !slice_has_link_pointer_predicate(bounded_raw_target) {
        return None;
    }
    let obj = raw_chunk
        .predicates
        .iter()
        .find_map(|p| p.object.as_ref())?;
    let obj_start = obj.span.start as usize;
    let obj_end = (obj.span.end as usize).min(bounded_raw_target.len());
    if obj_start >= obj_end {
        return None;
    }

    // 1. Prefer an explicit `ModifierKind::RelativeClause` on the target `ObjectChunk` that holds
    //    the Link-pointer predicate (`that a Link Monster ... points to`).
    let mut rel_start = obj.modifiers.iter().find_map(|m| {
        if m.kind == crate::chunker::ModifierKind::RelativeClause
            && slice_has_link_pointer_predicate(m.span.slice(bounded_raw_target))
        {
            Some(m.span.start as usize)
        } else {
            None
        }
    });

    // 2. Handle contact (zero-relativizer) Link-pointer relative clauses such as
    //    `"1 monster an opponent's Link Monster points to"` (`Trickstar Mandrake`) or
    //    `"1 monster a Link Monster you control points to"`, anchoring strictly after the target
    //    head NP's first `HeadCategory` noun.
    if rel_start.is_none() {
        let first_head = (obj_start..obj_end).find(|&k| {
            !bounded_raw_target[k].in_paren
                && matches!(bounded_raw_target[k].tok, Token::HeadCategory(_))
        })?;
        let points_idx = ((first_head + 1)..obj_end.saturating_sub(1)).find(|&k| {
            !bounded_raw_target[k].in_paren
                && bounded_raw_target[k].is_word("points")
                && !bounded_raw_target[k + 1].in_paren
                && bounded_raw_target[k + 1].is_word("to")
        })?;
        let mut ptr_start = points_idx;
        let mut found_pointer_noun = false;
        for k in ((first_head + 1)..points_idx).rev() {
            let t = &bounded_raw_target[k];
            if t.in_paren {
                continue;
            }
            if t.is_any_word(&["monster", "monsters"]) {
                found_pointer_noun = true;
                ptr_start = k;
                continue;
            }
            if found_pointer_noun {
                if t.tok == Token::That
                    || t.tok == Token::Quoted
                    || t.is_any_word(&[
                        "link",
                        "a",
                        "an",
                        "the",
                        "your",
                        "opponent's",
                        "their",
                        "either",
                    ])
                {
                    ptr_start = k;
                    if t.tok == Token::That {
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        if found_pointer_noun && ptr_start > first_head {
            rel_start = Some(ptr_start);
        }
    }

    let rel_start = rel_start?;
    if rel_start == 0 || rel_start > bounded_raw_target.len() {
        return None;
    }
    let head_prefix = &bounded_raw_target[..rel_start];
    let head_chunk = crate::chunker::chunk_sub_clause(head_prefix);
    let head_sem = head_chunk.resolve_location_semantics(head_prefix, head_prefix, true);
    let head_ctrl = match head_sem.explicit_from_controller {
        TargetController::SelfCard => TargetController::SelfControl,
        other => other,
    };
    if matches!(
        head_ctrl,
        TargetController::SelfControl
            | TargetController::OpponentControl
            | TargetController::Either
    ) {
        Some(head_ctrl)
    } else {
        Some(TargetController::Either)
    }
}

pub(crate) fn bound_target_qualifier_slice<'a>(
    slice: &'a [SpannedToken<'a>],
) -> &'a [SpannedToken<'a>] {
    let bound = slice
        .iter()
        .enumerate()
        .position(|(idx, t)| {
            if t.in_paren {
                return false;
            }
            let is_elliptical_or_target_if = (t.tok == Token::Comma || t.tok == Token::Or) && {
                let mut k = idx + 1;
                if t.tok == Token::Comma
                    && slice
                        .get(k)
                        .is_some_and(|n| !n.in_paren && n.tok == Token::Or)
                {
                    k += 1;
                }
                if slice
                    .get(k)
                    .is_some_and(|n| !n.in_paren && n.is_word("you"))
                    && slice
                        .get(k + 1)
                        .is_some_and(|n| !n.in_paren && n.is_word("can"))
                {
                    k += 2;
                }
                let has_target_num_if = slice.get(k).is_some_and(|n| {
                    !n.in_paren
                        && (n.tok == Token::ActionVerb(ActionVerbToken::Target)
                            || n.is_any_word(&["target", "targets"]))
                }) && slice
                    .get(k + 1)
                    .is_some_and(|n| !n.in_paren && matches!(n.tok, Token::Number(_)))
                    && slice
                        .get(k + 2)
                        .is_some_and(|n| !n.in_paren && n.is_any_word(&["if", "instead"]));
                // Elliptical conditional count upgrade without repeated `target` verb
                // (`"target up to 3 cards in any GY(s), or up to 5 if \"Exchange of the Spirit\" is on your field or in your GY"`).
                let has_bare_count_if = {
                    let mut c = k;
                    if slice
                        .get(c)
                        .is_some_and(|n| !n.in_paren && n.tok == Token::UpToKw)
                    {
                        c += 1;
                    }
                    slice
                        .get(c)
                        .is_some_and(|n| !n.in_paren && matches!(n.tok, Token::Number(_)))
                        && slice
                            .get(c + 1)
                            .is_some_and(|n| !n.in_paren && n.is_word("if"))
                };
                has_target_num_if || has_bare_count_if
            };
            let is_but_not_more_than = (t.tok == Token::Comma
                && slice
                    .get(idx + 1)
                    .is_some_and(|n| !n.in_paren && n.is_word("but"))
                && slice
                    .get(idx + 2)
                    .is_some_and(|n| !n.in_paren && n.is_word("not"))
                && slice
                    .get(idx + 3)
                    .is_some_and(|n| !n.in_paren && n.is_word("more"))
                && slice
                    .get(idx + 4)
                    .is_some_and(|n| !n.in_paren && n.is_word("than")))
                || (t.is_word("not")
                    && slice
                        .get(idx + 1)
                        .is_some_and(|n| !n.in_paren && n.is_word("more"))
                    && slice
                        .get(idx + 2)
                        .is_some_and(|n| !n.in_paren && n.is_word("than")));
            // Lexer combines `"less than or equal to"` / `"greater than or equal to"` into a
            // single `Token::CmpOp(CmpOp::Le | CmpOp::Ge)` token; truncate before card/controller
            // comparisons (e.g. `"less than or equal to this card's"`), NOT literal numeric bounds
            // (`"with more than 2000 ATK in either GY"` or `"Level 4 or lower"`).
            let is_cmp_op_card_ref = matches!(t.tok, Token::CmpOp(_))
                && t.slice
                    .as_bytes()
                    .first()
                    .is_some_and(|b| matches!(b, b'l' | b'L' | b'g' | b'G'))
                && slice
                    .get(idx + 1)
                    .is_some_and(|nt| !nt.in_paren && !matches!(nt.tok, Token::Number(_)));
            let is_comparative_than = is_cmp_op_card_ref
                || (t.is_any_word(&["less", "more", "higher", "lower", "greater"]) && {
                    let than_idx = if slice
                        .get(idx + 1)
                        .is_some_and(|n| !n.in_paren && n.is_word("than"))
                    {
                        Some(idx + 1)
                    } else if slice.get(idx + 1).is_some_and(|n| {
                        !n.in_paren && matches!(n.tok, Token::StatKw(_) | Token::LevelRankLinkKw(_))
                    }) && slice
                        .get(idx + 2)
                        .is_some_and(|n| !n.in_paren && n.is_word("than"))
                    {
                        Some(idx + 2)
                    } else {
                        None
                    };
                    // Only truncate before comparisons against a card/controller reference
                    // (`"less than or equal to this card's"`, `"less ATK than an 'Evil Eye' monster you control"`),
                    // NOT literal numeric bounds (`"with more than 2000 ATK in either GY"`).
                    than_idx.is_some_and(|ti| {
                        !slice
                            .get(ti + 1)
                            .is_some_and(|nt| !nt.in_paren && matches!(nt.tok, Token::Number(_)))
                    })
                });
            is_elliptical_or_target_if
                || is_but_not_more_than
                || is_comparative_than
                || (t.tok == Token::UpToKw
                    && slice.get(idx + 1).is_some_and(|n| n.is_word("the"))
                    && slice.get(idx + 2).is_some_and(|n| n.is_word("number")))
                || (t.is_word("equal") && slice.get(idx + 1).is_some_and(|n| n.is_word("to")))
                || (t.is_word("for") && slice.get(idx + 1).is_some_and(|n| n.is_word("each")))
                || (t.is_word("instead") && slice.get(idx + 1).is_some_and(|n| n.is_word("if")))
                || (t.is_word("if")
                    && slice.get(idx + 1).is_some_and(|n| n.is_word("you"))
                    && slice.get(idx + 2).is_some_and(|n| n.is_word("control")))
                || (t.is_word("that")
                    && slice.get(idx + 1).is_some_and(|n| n.is_word("began"))
                    && slice.get(idx + 2).is_some_and(|n| n.is_word("the"))
                    && slice.get(idx + 3).is_some_and(|n| n.is_word("duel")))
                || (t.is_word("that")
                    && slice.get(idx + 1).is_some_and(|n| n.is_word("you"))
                    && slice.get(idx + 2).is_some_and(|n| n.is_word("own")))
                || (t.is_word("as")
                    && slice.get(idx + 1).is_some_and(|n| {
                        !n.in_paren && n.is_any_word(&["a", "an", "another", "1"])
                    })
                    && slice[..idx]
                        .iter()
                        .any(|pt| !pt.in_paren && pt.is_word("same")))
        })
        .unwrap_or(slice.len());
    &slice[..bound]
}

/// Recognizes a disjunctive conditional alternative target branch of the form
/// `"<target NP1>, or [,] if <condition>, [you can] target <NP2> [instead]"`
/// (e.g., `Big Welcome Labrynth`, `RESCUE!`, `Breath of the Tistina`, `Raidraptor - Glorious Bright`)
/// and returns `(branch1_tokens, branch2_tokens)`, stripping only the conditional guard sub-clause
/// `"if <condition>, [you can]"` so controller/zone tokens inside `<condition>` never leak while
/// `<NP2>`'s zone and controller are preserved and merged.
pub(crate) fn split_disjunctive_conditional_target_branch<'a>(
    slice: &'a [SpannedToken<'a>],
) -> Option<(&'a [SpannedToken<'a>], &'a [SpannedToken<'a>])> {
    let is_target_verb = |t: &SpannedToken<'_>| {
        !t.in_paren
            && (t.tok == Token::ActionVerb(ActionVerbToken::Target)
                || t.is_any_word(&["target", "targets"]))
    };
    for (idx, t) in slice.iter().enumerate() {
        if t.in_paren || t.tok != Token::Or || idx == 0 {
            continue;
        }
        let mut after_or = idx + 1;
        if slice
            .get(after_or)
            .is_some_and(|n| !n.in_paren && n.tok == Token::Comma)
        {
            after_or += 1;
        }
        if !slice
            .get(after_or)
            .is_some_and(|n| !n.in_paren && n.is_word("if"))
        {
            continue;
        }
        for (rel, st) in slice[after_or + 1..].iter().enumerate() {
            if st.in_paren || st.tok != Token::Comma {
                continue;
            }
            let comma_idx = after_or + 1 + rel;
            let mut k = comma_idx + 1;
            while slice
                .get(k)
                .is_some_and(|n| !n.in_paren && n.is_any_word(&["you", "can", "may", "also"]))
            {
                k += 1;
            }
            if slice.get(k).is_some_and(is_target_verb) {
                let b2_raw = &slice[k..];
                let is_elliptical = b2_raw
                    .get(1)
                    .is_some_and(|n| !n.in_paren && matches!(n.tok, Token::Number(_)))
                    && b2_raw
                        .get(2)
                        .is_some_and(|n| !n.in_paren && n.is_any_word(&["if", "instead"]));
                if !is_elliptical && b2_raw.len() >= 2 {
                    let mut b1_end = idx;
                    while b1_end > 0 && slice[b1_end - 1].tok == Token::Comma {
                        b1_end -= 1;
                    }
                    if b1_end > 0 {
                        return Some((&slice[..b1_end], b2_raw));
                    }
                }
            }
        }
    }
    None
}

#[inline]
const fn merge_disjunctive_target_controllers(
    a: TargetController,
    b: TargetController,
) -> TargetController {
    use TargetController::*;
    match (a, b) {
        (Any, other) | (other, Any) => other,
        (SelfControl | SelfCard, SelfControl | SelfCard) => SelfControl,
        (OpponentControl, OpponentControl) => OpponentControl,
        (AllOnField, AllOnField) => AllOnField,
        (Either, _)
        | (_, Either)
        | (SelfControl | SelfCard, OpponentControl | AllOnField)
        | (OpponentControl | AllOnField, SelfControl | SelfCard)
        | (OpponentControl, AllOnField)
        | (AllOnField, OpponentControl) => Either,
    }
}

pub(crate) fn build_cost_or_target_clause(
    clause_span: Span,
    semicolon_span: Span,
    cost_str: &str,
    cost_tokens: &[SpannedToken<'_>],
) -> CostOrTargetClause {
    let view = ClauseTokenView::from_tokens(cost_tokens);
    let full_cost_view = ClauseTokenView::from_tokens_with_parens(cost_tokens);
    let excludes_damage_step = view_excludes_damage_step(&full_cost_view);
    let is_quick_effect = cost_tokens
        .iter()
        .any(|t| matches!(t.tok, Token::QuickEffectMarker | Token::DuringEitherPlayers))
        || view.has_seq(&["quick", "effect"]);
    let target_pos = cost_tokens.iter().position(|t| {
        !t.in_paren
            && (t.tok == Token::ActionVerb(ActionVerbToken::Target)
                || t.is_any_word(&["target", "targets", "targeting"]))
    });
    let targets = target_pos.is_some();
    let starts_with_you_can = view.starts_with_seq(&["you", "can"]);

    let target_slice = match target_pos {
        Some(pos) => {
            let post_target_cost_idx = cost_tokens[pos + 1..]
                .iter()
                .enumerate()
                .find_map(|(rel_i, t)| {
                    let abs_i = pos + 1 + rel_i;
                    let is_cost_v = !t.in_paren
                        && !t.slice.eq_ignore_ascii_case("discarded")
                        && (matches!(
                            t.tok,
                            Token::ActionVerb(
                                ActionVerbToken::Detach
                                    | ActionVerbToken::Pay
                                    | ActionVerbToken::Discard
                                    | ActionVerbToken::Send
                                    | ActionVerbToken::Banish
                                    | ActionVerbToken::Return
                                    | ActionVerbToken::Shuffle
                            )
                        ) || is_active_tribute_verb_at(cost_tokens, abs_i)
                            || t.is_any_word(&["remove", "removes", "removing"]))
                        && cost_tokens
                            .get(abs_i.wrapping_sub(1))
                            .is_some_and(|p| matches!(p.tok, Token::And | Token::Conjunction(_)));
                    is_cost_v.then_some(abs_i)
                })
                .unwrap_or(cost_tokens.len());
            &cost_tokens[pos..post_target_cost_idx]
        }
        None => cost_tokens,
    };
    let disj_alt_branch = if targets {
        split_disjunctive_conditional_target_branch(target_slice)
    } else {
        None
    };
    let primary_target_slice = disj_alt_branch.map_or(target_slice, |(b1, _)| b1);
    let initial_chunk =
        crate::chunker::chunk_sub_clause_in_context(primary_target_slice, cost_tokens);
    let top_target = initial_chunk.top_level_action_tokens(primary_target_slice);
    let bounded_target = bound_target_qualifier_slice(&top_target);
    let bounded_raw_target = bound_target_qualifier_slice(primary_target_slice);
    let target_view = ClauseTokenView::from_tokens(bounded_target);
    let owned_target_chunk;
    let target_chunk = if bounded_target.len() == primary_target_slice.len() {
        &initial_chunk
    } else {
        owned_target_chunk =
            crate::chunker::chunk_sub_clause_in_context(bounded_target, bounded_raw_target);
        &owned_target_chunk
    };

    let target_sem =
        target_chunk.resolve_location_semantics(bounded_target, bounded_raw_target, true);
    let mut target_controller = match target_sem.explicit_from_controller {
        TargetController::SelfCard => TargetController::SelfControl,
        other => other,
    };

    let mut target_zones = Vec::new();
    if targets {
        let is_symmetric_each_side =
            target_view.has_any_seq(&[
                &["on", "each", "player's", "field"],
                &["on", "each", "field"],
                &["from", "each", "player's", "field"],
                &["from", "each", "field"],
                &["in", "each", "player's", "gy"],
                &["in", "each", "gy"],
                &["from", "each", "player's", "gy"],
                &["from", "each", "gy"],
                &["from", "your", "gy", "and", "your", "opponent's", "gy"],
                &[
                    "from",
                    "your",
                    "field",
                    "and",
                    "your",
                    "opponent's",
                    "field",
                ],
            ]) || ClauseTokenView::from_tokens_with_parens(bounded_raw_target).has_any_seq(&[
                &["1", "from", "each", "field"],
                &["1", "from", "each", "player's", "field"],
                &["targets", "on", "each", "side"],
            ]) || view.has_any_seq(&[
                &["each", "player", "targets"],
                &["each", "player", "selects"],
                &["both", "players", "target"],
                &["both", "players", "select"],
            ]);
        if let Some(conjuncts) =
            crate::chunker::split_conjunctive_multi_controller_target_slices(bounded_raw_target)
        {
            for c in conjuncts {
                for z in c.zones {
                    if !target_zones.contains(&z) {
                        target_zones.push(z);
                    }
                }
            }
            // Leave `cost.target_controller` as `Any` so per-conjunct `StepTiming::Target` steps
            // carry their distinct controllers without projecting a spurious collapsed `Either`.
            target_controller = TargetController::Any;
        } else {
            let explicit_zones = target_chunk.infer_source_zones(bounded_target, &[]);
            let raw_target_view = ClauseTokenView::from_tokens(bounded_raw_target);
            if !explicit_zones.is_empty() {
                target_zones = explicit_zones;
            } else {
                let mut resolved_from_raw = false;
                if bounded_target.len() < bounded_raw_target.len() {
                    let raw_chunk_owned;
                    let raw_chunk = if bounded_raw_target.len() == primary_target_slice.len() {
                        &initial_chunk
                    } else {
                        raw_chunk_owned = crate::chunker::chunk_sub_clause_in_context(
                            bounded_raw_target,
                            cost_tokens,
                        );
                        &raw_chunk_owned
                    };
                    let raw_zones = raw_chunk.infer_source_zones(bounded_raw_target, &[]);
                    if !raw_zones.is_empty() {
                        target_zones = raw_zones;
                        resolved_from_raw = true;
                        if matches!(
                            target_controller,
                            TargetController::Any | TargetController::AllOnField
                        ) {
                            let raw_sem = raw_chunk.resolve_location_semantics(
                                bounded_raw_target,
                                cost_tokens,
                                true,
                            );
                            if raw_sem.explicit_from_controller.is_specified() {
                                target_controller = match raw_sem.explicit_from_controller {
                                    TargetController::SelfCard => TargetController::SelfControl,
                                    other => other,
                                };
                            }
                        }
                    }
                }
                if !resolved_from_raw {
                    if target_view.has_any_seq(&[
                        &["that", "destroyed", "monster"],
                        &["those", "destroyed", "monsters"],
                    ]) || raw_target_view.has_any_seq(&[
                        &["that", "destroyed", "monster"],
                        &["those", "destroyed", "monsters"],
                    ]) || (view.has_seq(&["is", "destroyed"])
                        && (target_view.has_any_seq(&[
                            &["targeting", "1", "of", "them"],
                            &["target", "1", "of", "them"],
                        ]) || raw_target_view.has_any_seq(&[
                            &["targeting", "1", "of", "them"],
                            &["target", "1", "of", "them"],
                        ])))
                    {
                        target_zones.push(DuelZone::GY);
                    } else if target_view
                        .has_seq(&["used", "as", "material", "for", "its", "link", "summon"])
                        || raw_target_view
                            .has_seq(&["used", "as", "material", "for", "its", "link", "summon"])
                    {
                        target_zones.push(DuelZone::GY);
                        target_zones.push(DuelZone::Banished);
                    } else {
                        target_zones.push(DuelZone::Field);
                    }
                }
            }
            if !target_zones.contains(&DuelZone::Banished)
                && bounded_raw_target.iter().enumerate().any(|(bi, bt)| {
                    if bt.in_paren || bt.tok != Token::Zone(DuelZone::Banished) {
                        return false;
                    }
                    let is_attributive = bounded_raw_target
                        .get(bi + 1)
                        .is_some_and(|nt| matches!(nt.tok, Token::HeadCategory(_)));
                    let is_predicative = bi > 0
                        && !bounded_raw_target[bi.saturating_sub(3)..bi]
                            .iter()
                            .any(|pt| !pt.in_paren && pt.tok == Token::Except)
                        && bounded_raw_target[bi.saturating_sub(2)..bi]
                            .iter()
                            .any(|pt| {
                                !pt.in_paren && pt.is_any_word(&["is", "are", "was", "were"])
                            });
                    is_attributive || is_predicative
                })
            {
                target_zones.push(DuelZone::Banished);
            }
            let raw_chunk_for_link_owned;
            let raw_chunk_for_link = if bounded_raw_target.len() == primary_target_slice.len() {
                &initial_chunk
            } else {
                raw_chunk_for_link_owned =
                    crate::chunker::chunk_sub_clause_in_context(bounded_raw_target, cost_tokens);
                &raw_chunk_for_link_owned
            };
            let link_pointed_ctrl =
                resolve_link_pointed_target_controller(bounded_raw_target, raw_chunk_for_link);
            if is_symmetric_each_side {
                target_controller = TargetController::Any;
            } else if view.has_seq(&["its", "controller", "targets"]) {
                target_controller = TargetController::Either;
            } else if view.has_seq(&["turn", "player"]) && target_view.has_seq(&["their", "own"]) {
                target_controller = TargetController::SelfControl;
            } else if let Some(ctrl) = link_pointed_ctrl {
                target_controller = ctrl;
            } else if target_view.has_any_seq(&[
                &["were", "equipped", "to", "this", "card"],
                &["was", "equipped", "to", "this", "card"],
            ]) {
                target_controller = TargetController::Either;
            } else if target_view.has_any_seq(&[
                &["equipped", "to", "this", "card"],
                &["equipped", "to", "it"],
                &["these", "equipped", "monsters"],
                &["this", "equipped", "monster"],
            ]) || (bounded_target.len() < bounded_raw_target.len()
                && ClauseTokenView::from_tokens(bounded_raw_target).has_seq(&[
                    "equipped", "to", "this", "card", "by", "this", "card's", "effect",
                ]))
                || (matches!(
                    target_controller,
                    TargetController::Any | TargetController::AllOnField | TargetController::Either
                ) && {
                    let paren_tv = ClauseTokenView::from_tokens_with_parens(bounded_raw_target);
                    paren_tv.has_any_seq(&[
                        &["on", "your", "field", "and", "1", "in", "your", "gy"],
                        &["in", "your", "gy", "and", "1", "on", "your", "field"],
                    ]) && !paren_tv.has_any_word(&["opponent", "opponent's", "either", "each"])
                })
                || (matches!(
                    target_controller,
                    TargetController::Any | TargetController::AllOnField
                ) && {
                    let raw_tv = ClauseTokenView::from_tokens(bounded_raw_target);
                    raw_tv.has_seq(&["you", "control"])
                        && !raw_tv.has_any_word(&["opponent", "opponent's", "either", "both"])
                })
            {
                target_controller = TargetController::SelfControl;
            } else if matches!(
                target_controller,
                TargetController::Any | TargetController::AllOnField
            ) && {
                let raw_tv = ClauseTokenView::from_tokens(bounded_raw_target);
                raw_tv.has_seq(&["opponent", "controls"])
                    && !raw_tv.has_any_seq(&[&["you", "control"], &["your", "gy"]])
                    && !raw_tv.has_any_word(&["either", "both"])
            } {
                target_controller = TargetController::OpponentControl;
            } else if target_controller == TargetController::Any
                && (target_zones.contains(&DuelZone::Banished)
                    || (target_zones.contains(&DuelZone::GY)
                        && target_view.has_any_seq(&[
                            &["in", "the", "gy"],
                            &["in", "the", "gys"],
                            &["in", "the", "graveyard"],
                            &["in", "the", "graveyards"],
                            &["from", "the", "gy"],
                            &["from", "the", "gys"],
                        ])))
            {
                target_controller = TargetController::Either;
            }
            if let Some((_, b2_raw)) = disj_alt_branch {
                let b2_bounded_raw = bound_target_qualifier_slice(b2_raw);
                let b2_initial =
                    crate::chunker::chunk_sub_clause_in_context(b2_bounded_raw, b2_bounded_raw);
                let b2_top = b2_initial.top_level_action_tokens(b2_bounded_raw);
                let b2_bounded = bound_target_qualifier_slice(&b2_top);
                let b2_owned;
                let b2_chunk = if b2_bounded.len() == b2_bounded_raw.len() {
                    &b2_initial
                } else {
                    b2_owned =
                        crate::chunker::chunk_sub_clause_in_context(b2_bounded, b2_bounded_raw);
                    &b2_owned
                };
                let b2_sem = b2_chunk.resolve_location_semantics(b2_bounded, b2_bounded_raw, true);
                let mut b2_ctrl = match b2_sem.explicit_from_controller {
                    TargetController::SelfCard => TargetController::SelfControl,
                    other => other,
                };
                let b2_explicit_zones = b2_chunk.infer_source_zones(b2_bounded, &[]);
                for z in &b2_explicit_zones {
                    if !target_zones.contains(z) {
                        target_zones.push(*z);
                    }
                }
                if !target_zones.contains(&DuelZone::Banished)
                    && b2_bounded_raw
                        .iter()
                        .any(|bt| !bt.in_paren && bt.tok == Token::Zone(DuelZone::Banished))
                {
                    target_zones.push(DuelZone::Banished);
                }
                let b2_raw_tv = ClauseTokenView::from_tokens(b2_bounded_raw);
                if matches!(
                    b2_ctrl,
                    TargetController::Any | TargetController::AllOnField
                ) {
                    if b2_raw_tv.has_seq(&["you", "control"])
                        && !b2_raw_tv.has_any_word(&["opponent", "opponent's", "either", "both"])
                    {
                        b2_ctrl = TargetController::SelfControl;
                    } else if b2_raw_tv.has_seq(&["opponent", "controls"])
                        && !b2_raw_tv.has_any_seq(&[&["you", "control"], &["your", "gy"]])
                        && !b2_raw_tv.has_any_word(&["either", "both"])
                    {
                        b2_ctrl = TargetController::OpponentControl;
                    }
                }
                if b2_explicit_zones.is_empty()
                    && b2_ctrl != TargetController::Any
                    && !target_zones.contains(&DuelZone::Field)
                {
                    target_zones.push(DuelZone::Field);
                }
                target_controller =
                    merge_disjunctive_target_controllers(target_controller, b2_ctrl);
            }
        }
    }

    let has_st = target_view.has_any_word(&["spell", "spells", "trap", "traps"])
        || target_view.has_any_seq(&[
            &["equip", "card"],
            &["equip", "cards"],
            &["field", "card"],
            &["field", "cards"],
        ]);
    let has_mon = target_view.has_any_word(&["monster", "monsters"]);
    let target_item_class = if (has_st && has_mon)
        || (!has_st && !has_mon && target_view.has_any_word(&["card", "cards"]))
        || target_view.has_any_seq(&[
            &["target", "1", "face-up", "card"],
            &["target", "1", "card"],
            &["target", "2", "cards"],
        ]) {
        AffectedItemClass::AnyCard
    } else if has_st {
        AffectedItemClass::SpellTrap
    } else if has_mon {
        AffectedItemClass::Monster
    } else {
        AffectedItemClass::Unspecified
    };

    let declares_card_name = view.has_any_seq(&[
        &["declare", "1", "card", "name"],
        &["declares", "1", "card", "name"],
    ]);
    let reveals_for_cost = view.has_verb(ActionVerbToken::Reveal);
    let pays_lp_for_cost = view.has_verb(ActionVerbToken::Pay)
        && (view.has_word("lp") || view.has_seq(&["life", "points"]));
    let removes_counter_for_cost =
        view.has_any_word(&["remove", "removes", "removing"]) && view.has_counter_noun();
    let is_modal_preamble = view.has_any_seq(&[
        &["activate", "1", "of", "these", "effects"],
        &["activate", "1", "of", "the", "following", "effects"],
        &["choose", "1", "of", "these", "effects"],
        &["choose", "1", "of", "the", "following", "effects"],
        &["apply", "1", "of", "these", "effects"],
        &["apply", "the", "following", "effect"],
        &["activate", "the", "appropriate", "effect"],
        &["activate", "the", "following", "effect"],
        &["select", "1", "of", "these", "effects"],
        &["choosing", "atk", "or", "def"],
    ]);
    let is_sequential_bullet_preamble = view.has_seq(&["in", "sequence"]);
    let (activates_from_hand_self, banishes_self_from_gy) = analyze_cost_self_zones(cost_tokens);
    let paren_self_lock_zones_mask = extract_paren_self_lock_zones_mask(cost_tokens);
    let has_field_lock = (view.has_any_seq(&[
        &["cannot", "declare", "attacks"],
        &["cannot", "declare", "an", "attack"],
    ]) && view.has_seq(&["except", "with"]))
        || cost_tokens.windows(7).any(|w| {
            w[0].is_word("cannot")
                && w[1].is_word("activate")
                && w[2].is_word("the")
                && w[3].is_any_word(&["effect", "effects"])
                && w[4].is_word("of")
                && w[5].is_word("monsters")
                && (w[6].is_word("special")
                    || w[6].tok == Token::ActionVerb(ActionVerbToken::SpecialSummon))
        });

    let selected_zone_count = extract_selected_zone_count(cost_tokens);

    CostOrTargetClause {
        span: clause_span,
        semicolon_span,
        leaves: initial_leaves(clause_span),
        is_quick_effect,
        targets,
        starts_with_you_can,
        target_zones,
        target_controller,
        target_item_class,
        activates_from_hand_self,
        banishes_self_from_gy,
        declares_card_name,
        reveals_for_cost,
        pays_lp_for_cost,
        removes_counter_for_cost,
        is_modal_preamble,
        is_sequential_bullet_preamble,
        excludes_damage_step,
        paren_self_lock_zones_mask,
        has_field_lock,
        selected_zone_count,
        summary_label: format_clause_summary_label(cost_str, 32),
        queries: Vec::new(),
        visual_steps: Vec::new(),
    }
}

/// Extracts the exact zone slot count (`1..=5`) from a zone-selection clause
/// (e.g. `"Choose up to 3 of your opponent's unused Monster Zones"` -> `3`,
/// `"Select 2 Main Monster Zones on the field"` -> `2`,
/// `"choose 1 unused Main Monster Zone or Spell & Trap Zone"` -> `1`).
fn extract_selected_zone_count(tokens: &[SpannedToken<'_>]) -> u8 {
    for (i, tok) in tokens.iter().enumerate() {
        if tok.in_paren {
            continue;
        }
        let Token::Number(n) = tok.tok else {
            continue;
        };
        if !(1..=5).contains(&n) {
            continue;
        }
        let end = (i + 7).min(tokens.len());
        for next in &tokens[i + 1..end] {
            if next.in_paren {
                continue;
            }
            if matches!(
                next.tok,
                Token::Period | Token::Semicolon | Token::Colon | Token::Comma
            ) {
                break;
            }
            if matches!(
                next.tok,
                Token::Zone(DuelZone::MonsterZone | DuelZone::SpellTrapZone)
            ) || next.is_any_word(&["zone", "zones"])
            {
                return n as u8;
            }
        }
    }
    0
}

/// Structurally extracts `(is_direct_summon_prohibition, prohibition_item_class)` strictly from
/// the prohibition predicate tokens (skipping leading `"If ...,"` condition clauses and stopping
/// at trailing `"when"` / `"while"` / `"if"` / `"except"` / `"until"` / `"during"` boundaries).
fn infer_prohibition_predicate_semantics(tokens: &[SpannedToken<'_>]) -> (bool, AffectedItemClass) {
    // 1. Skip any leading uncoloned conditional prefix (`"If ..., ..."` / `"While ..., ..."`).
    let mut start = 0usize;
    if tokens
        .first()
        .is_some_and(|t| !t.in_paren && t.is_any_word(&["if", "while", "when", "during", "for"]))
    {
        if let Some(comma_idx) = tokens
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::Comma)
        {
            start = comma_idx + 1;
        }
    }
    let main_slice = &tokens[start..];

    // 2. Locate the prohibition modal (`cannot` / `can't` / `neither player can` / `can only` / `must`).
    let modal_idx = main_slice.iter().enumerate().position(|(idx, t)| {
        !t.in_paren
            && (t.is_any_word(&["cannot", "can't", "must"])
                || t.tok == Token::YouCanOnly
                || (t.is_word("can")
                    && main_slice
                        .get(idx + 1)
                        .is_some_and(|n| !n.in_paren && n.is_word("only")))
                || (t.is_word("neither")
                    && main_slice.iter().any(|m| !m.in_paren && m.is_word("can"))))
    });
    let Some(m_idx) = modal_idx else {
        return (false, AffectedItemClass::Unspecified);
    };

    // 3. Determine whether the prohibition is passive (`"<Subject> cannot be ..."`) or active
    //    (`"<Actor> cannot <Verb> <Object>"`). For passive prohibitions, also scan the subject
    //    immediately before `cannot`.
    let after_modal = &main_slice[m_idx + 1..];
    let is_passive_cannot = main_slice[m_idx].is_any_word(&["cannot", "can't"])
        && after_modal
            .first()
            .is_some_and(|t| !t.in_paren && t.is_word("be"));

    // Bounded predicate tail stopping at trailing temporal/exception/agent clauses
    // (`"by card effects"`, `"with card effects"`, `"when ..."`, `"except ..."`).
    let mut tail_end = after_modal.len();
    for (idx, t) in after_modal.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_any_word(&[
            "when", "while", "if", "except", "until", "unless", "by", "with",
        ]) {
            tail_end = idx;
            break;
        }
    }
    let predicate_tail = &after_modal[..tail_end];

    // Stop scanning for direct summon verbs once `"as [a/an/Fusion/Synchro/Xyz/Link] material"`
    // begins so `"cannot be used as material for a Fusion, Synchro, Xyz, or Link Summon"` does not
    // masquerade as a direct summon prohibition (`Aiza`, `Gnomaterial`, `CONTAIN!`).
    let mut direct_summon_end = predicate_tail.len();
    for (idx, t) in predicate_tail.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if t.is_word("as") {
            let lookahead = &predicate_tail[idx + 1..(idx + 5).min(predicate_tail.len())];
            if lookahead
                .iter()
                .any(|u| !u.in_paren && u.is_any_word(&["material", "materials"]))
            {
                direct_summon_end = idx;
                break;
            }
        }
    }
    let is_direct_summon = predicate_tail[..direct_summon_end].iter().any(|t| {
        !t.in_paren
            && (matches!(
                t.tok,
                Token::ActionVerb(
                    ActionVerbToken::SpecialSummon
                        | ActionVerbToken::NormalSummon
                        | ActionVerbToken::ExtraSummon
                )
            ) || t.is_any_word(&["summon", "summoned"]))
    });

    let scan_category = |slice: &[SpannedToken<'_>]| -> (bool, bool, bool) {
        let mut saw_monster = false;
        let mut saw_spell_trap = false;
        let mut saw_any_card = false;
        for (i, t) in slice.iter().enumerate() {
            if t.in_paren {
                continue;
            }
            match t.tok {
                Token::HeadCategory(
                    HeadCategory::Monster | HeadCategory::Tuner | HeadCategory::NonTuner,
                ) => {
                    saw_monster = true;
                }
                Token::HeadCategory(
                    HeadCategory::Spell | HeadCategory::Trap | HeadCategory::SpellOrTrap,
                ) => {
                    saw_spell_trap = true;
                }
                Token::HeadCategory(HeadCategory::Card) => {
                    let prev_is_cat = i > 0
                        && matches!(
                            slice[i - 1].tok,
                            Token::HeadCategory(
                                HeadCategory::Monster
                                    | HeadCategory::Spell
                                    | HeadCategory::Trap
                                    | HeadCategory::SpellOrTrap
                            )
                        );
                    // Do not treat self-referential demonstrative phrases (`"this card"`,
                    // `"this face-up card"`, `"that card"`) inside modifying relative clauses
                    // (e.g., `"monsters this card points to"`, `"monsters in the same column as
                    // this card"`) as widening a category-specific prohibition to `AnyCard`.
                    let is_self_ref_demonstrative = (i > 0
                        && slice[i - 1].is_any_word(&["this", "that"]))
                        || (i > 1
                            && slice[i - 2].is_any_word(&["this", "that"])
                            && slice[i - 1].is_any_word(&[
                                "face-up",
                                "face-down",
                                "link",
                                "linked",
                                "co-linked",
                                "synchro",
                                "xyz",
                                "fusion",
                                "ritual",
                                "pendulum",
                                "equipped",
                                "targeted",
                            ]));
                    if !prev_is_cat && !is_self_ref_demonstrative {
                        saw_any_card = true;
                    }
                }
                _ => {}
            }
        }
        (saw_monster, saw_spell_trap, saw_any_card)
    };

    let (mut saw_monster, mut saw_spell_trap, mut saw_any_card) = scan_category(predicate_tail);
    if is_passive_cannot || (!saw_monster && !saw_spell_trap && !saw_any_card) {
        let (m, st, any) = scan_category(&main_slice[..m_idx]);
        saw_monster |= m;
        saw_spell_trap |= st;
        saw_any_card |= any;
    }

    let item_class = if saw_any_card || (saw_monster && saw_spell_trap) {
        AffectedItemClass::AnyCard
    } else if saw_spell_trap {
        AffectedItemClass::SpellTrap
    } else if saw_monster {
        AffectedItemClass::Monster
    } else {
        AffectedItemClass::Unspecified
    };

    (is_direct_summon, item_class)
}

/// Extracts explicit prohibition zones from parenthetical self-locks inside activation/cost clauses,
/// e.g. `"(also you cannot Special Summon from the Extra Deck for the rest of this turn, except Synchro Monsters)"`.
fn extract_paren_self_lock_zones_mask(tokens: &[SpannedToken<'_>]) -> u16 {
    let mut mask = 0u16;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].tok == Token::LParen {
            let mut j = i + 1;
            let mut inner: Vec<SpannedToken<'_>> = Vec::new();
            let mut has_proh = false;
            while j < tokens.len() && tokens[j].tok != Token::RParen {
                let mut t = tokens[j];
                t.in_paren = false;
                if t.is_any_word(&["cannot", "can't", "neither"]) {
                    has_proh = true;
                }
                inner.push(t);
                j += 1;
            }
            if has_proh && !inner.is_empty() {
                mask |=
                    crate::chunker::chunk_sub_clause(&inner).infer_prohibition_zones_mask(&inner);
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    let cost_view = ClauseTokenView::from_tokens(tokens);
    let has_top_level_lock = cost_view.has_seq(&["you", "cannot"])
        || (tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::YouCanOnly)
            && !tokens.iter().any(|t| {
                matches!(
                    t.tok,
                    Token::OncePerTurn | Token::OncePerDuel | Token::EffectPerTurn | Token::PerTurn
                )
            })
            && !cost_view.has_any_seq(&[&["per", "turn"], &["per", "duel"], &["per", "chain"]]));
    if has_top_level_lock {
        mask |= crate::chunker::chunk_sub_clause(tokens).infer_prohibition_zones_mask(tokens);
    }
    mask
}

fn initial_leaves(span: Span) -> Vec<AnnotatedSpan> {
    match span.is_empty() {
        true => Vec::new(),
        false => vec![AnnotatedSpan {
            span,
            entity: EntitySpan::PlainText,
        }],
    }
}

/// Splits a resolution clause at top-level PSCT conjunctions (`Token::Conjunction`):
/// - `", and if you do, "`
/// - `", also, after that, "`
/// - `", then "` / `", then, "`
/// - `", also "` / `", also, "`
pub fn parse_resolution_clause(raw_text: &str, res_span: Span) -> ResolutionClause {
    if res_span.is_empty() {
        return ResolutionClause {
            span: res_span,
            sub_clauses: Vec::new(),
            starts_with_you_can: false,
            mentions_main_deck: false,
            is_modal_preamble: false,
            is_sequential_bullet_preamble: false,
            summary_label: String::new(),
        };
    }
    let res_str = res_span.slice(raw_text);
    let tokens = tokenize_psct(res_str);
    parse_resolution_clause_with_tokens(raw_text, res_span, res_span.start, &tokens)
}

fn parse_resolution_clause_with_tokens(
    raw_text: &str,
    res_span: Span,
    token_base: usize,
    tokens: &[SpannedToken<'_>],
) -> ResolutionClause {
    if res_span.is_empty() {
        return ResolutionClause {
            span: res_span,
            sub_clauses: Vec::new(),
            starts_with_you_can: false,
            mentions_main_deck: false,
            is_modal_preamble: false,
            is_sequential_bullet_preamble: false,
            summary_label: String::new(),
        };
    }

    let res_str = res_span.slice(raw_text);
    let res_view = ClauseTokenView::from_tokens(tokens);
    let starts_with_you_can = res_view.starts_with_seq(&["you", "can"]);
    let mentions_main_deck = res_view.has_zone(DuelZone::Deck);
    let summary_label = format_clause_summary_label(res_str, 56);

    let matches: Vec<(usize, usize, Option<ConjunctionKind>)> = tokens
        .iter()
        .enumerate()
        .filter_map(|(idx, t)| match (!t.in_paren, t.tok) {
            (true, Token::Conjunction(kind)) => {
                if kind == ConjunctionKind::Also {
                    if let Some(rel_comma) = tokens[idx + 1..]
                        .iter()
                        .position(|nt| !nt.in_paren && nt.tok == Token::Comma)
                    {
                        let comma_idx = idx + 1 + rel_comma;
                        let between = &tokens[idx + 1..comma_idx];
                        let has_verb_or_aux = between.iter().any(|bt| {
                            !bt.in_paren
                                && (matches!(bt.tok, Token::ActionVerb(_))
                                    || bt.is_any_word(&[
                                        "is", "are", "was", "were", "can", "cannot", "must",
                                        "change", "flip", "switch", "equip", "treat",
                                    ]))
                        });
                        let after_comma_is_prep = tokens
                            .get(comma_idx + 1)
                            .is_some_and(|at| at.is_any_word(&["into", "to", "from", "on", "in"]));
                        if !has_verb_or_aux && after_comma_is_prep {
                            return None;
                        }
                    }
                }
                Some((
                    token_base + t.span.start,
                    token_base + t.span.end,
                    Some(kind),
                ))
            }
            (true, Token::Comma) => {
                if tokens
                    .get(idx + 1)
                    .is_some_and(|t1| !t1.in_paren && t1.tok == Token::And)
                {
                    let is_and_if_clause = tokens
                        .get(idx + 2)
                        .is_some_and(|t2| !t2.in_paren && t2.is_word("if"))
                        && tokens.get(idx + 3).is_some_and(|t3| {
                            !t3.in_paren && t3.is_any_word(&["you", "it", "they"])
                        })
                        && tokens[idx + 4..]
                            .iter()
                            .any(|nt| !nt.in_paren && nt.tok == Token::Comma);
                    if is_and_if_clause {
                        let end_tok = &tokens[idx + 1];
                        Some((
                            token_base + t.span.start,
                            token_base + end_tok.span.end,
                            Some(ConjunctionKind::AndIfYouDo),
                        ))
                    } else {
                        // Split an independent passive-replacement redirect clause coordinated after
                        // a prohibition clause (`"neither player can send cards from the Deck to
                        // the GY, and any card that returns from the GY to the hand is banished instead"`).
                        let prev_has_prohibition =
                            tokens[..idx].iter().enumerate().any(|(pi, pt)| {
                                !pt.in_paren
                                    && (pt.is_word("cannot")
                                        || (pt.is_word("neither")
                                            && tokens
                                                .get(pi + 1)
                                                .is_some_and(|n| n.is_word("player"))))
                            });
                        let next_has_passive_instead = tokens[idx + 2..].windows(3).any(|w| {
                            !w[0].in_paren
                                && !w[1].in_paren
                                && !w[2].in_paren
                                && w[0].is_any_word(&["is", "are"])
                                && w[1].is_any_word(&["banished", "shuffled", "placed"])
                                && w[2].is_word("instead")
                        });
                        if prev_has_prohibition && next_has_passive_instead {
                            let end_tok = &tokens[idx + 1];
                            Some((
                                token_base + t.span.start,
                                token_base + end_tok.span.end,
                                Some(ConjunctionKind::Also),
                            ))
                        } else {
                            None
                        }
                    }
                } else if idx > 0
                    && tokens
                        .get(idx + 1)
                        .is_some_and(|t1| !t1.in_paren && t1.is_word("but"))
                {
                    // Split top-level clausal `, but ` / `, but if you do, ` into its own
                    // `ResolutionSubClause` (with `leading_conjunction: None` so `, but` is not
                    // mislabeled as an official PSCT conjunction) whenever the RHS introduces a
                    // finite action, delayed drawback, or prohibition clause, while keeping
                    // non-clausal quantity/exception phrases (`, but not more than ...`) unsplit (`B4-01`/`B4-14`).
                    let rhs_all = &tokens[idx + 2..];
                    let non_clausal_start = rhs_all.first().is_none_or(|rt| {
                        rt.in_paren
                            || rt.is_any_word(&[
                                "not",
                                "no",
                                "only",
                                "at",
                                "up",
                                "different",
                                "with",
                                "without",
                                "whose",
                                "other",
                                "except",
                                "lower",
                                "higher",
                                "greater",
                                "less",
                                "equal",
                            ])
                    }) || (rhs_all.len() >= 2
                        && !rhs_all[0].in_paren
                        && !rhs_all[1].in_paren
                        && ((rhs_all[0].is_any_word(&["a", "an"])
                            && rhs_all[1].is_any_word(&[
                                "different",
                                "other",
                                "lower",
                                "higher",
                                "greater",
                                "less",
                                "lesser",
                            ]))
                            || (rhs_all[0].is_word("the") && rhs_all[1].is_word("same"))));
                    if non_clausal_start {
                        None
                    } else {
                        let rhs_end = rhs_all
                            .iter()
                            .enumerate()
                            .position(|(ri, nt)| {
                                !nt.in_paren
                                    && (matches!(
                                        nt.tok,
                                        Token::Conjunction(_) | Token::Semicolon | Token::Period
                                    ) || (nt.tok == Token::Comma
                                        && rhs_all
                                            .get(ri + 1)
                                            .is_some_and(|n1| !n1.in_paren && n1.is_word("but"))))
                            })
                            .unwrap_or(rhs_all.len());
                        let rhs = &rhs_all[..rhs_end];
                        let is_finite_clause_token = |(ri, rt): (usize, &SpannedToken<'_>)| {
                            if rt.in_paren {
                                return false;
                            }
                            let preceded_by_det = ri > 0
                                && rhs[ri - 1].is_any_word(&[
                                    "the", "a", "an", "that", "this", "those", "your", "their",
                                    "its",
                                ]);
                            let is_prenominal_participle = preceded_by_det
                                && (rt.slice.ends_with("ed")
                                    || rt.slice.ends_with("en")
                                    || rt.is_any_word(&["sent", "set"]));
                            if is_prenominal_participle {
                                return false;
                            }
                            matches!(rt.tok, Token::ActionVerb(_))
                                || rt.is_any_word(&[
                                    "cannot",
                                    "can't",
                                    "neither",
                                    "is",
                                    "are",
                                    "becomes",
                                    "become",
                                    "loses",
                                    "gains",
                                    "takes",
                                    "halve",
                                    "halves",
                                    "halved",
                                    "double",
                                    "doubles",
                                    "doubled",
                                    "negated",
                                    "destroyed",
                                    "banished",
                                    "sent",
                                    "returned",
                                    "shuffled",
                                    "unaffected",
                                    "skip",
                                    "end",
                                    "shift",
                                    "give",
                                ])
                        };
                        let parenthetical_np_modifier = rhs
                            .iter()
                            .position(|nt| !nt.in_paren && nt.tok == Token::Comma)
                            .is_some_and(|c_idx| {
                                let before_c = &rhs[..c_idx];
                                let after_c = rhs.get(c_idx + 1);
                                !before_c.iter().enumerate().any(is_finite_clause_token)
                                    && !before_c.iter().any(|bt| {
                                        !bt.in_paren
                                            && bt.is_any_word(&[
                                                "if", "during", "until", "for", "while", "when",
                                                "unless", "after", "before", "at", "once",
                                            ])
                                    })
                                    && after_c.is_some_and(|at| {
                                        !at.in_paren
                                            && at.is_any_word(&[
                                                "from", "to", "into", "in", "on", "of", "with",
                                            ])
                                    })
                            });
                        let rhs_has_finite_clause = !parenthetical_np_modifier
                            && rhs.iter().enumerate().any(is_finite_clause_token);
                        if rhs_has_finite_clause {
                            Some((token_base + t.span.start, token_base + t.span.start, None))
                        } else {
                            None
                        }
                    }
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect();

    if matches.is_empty() {
        return ResolutionClause {
            span: res_span,
            sub_clauses: vec![default_sub_clause(res_span, None, res_span, raw_text)],
            starts_with_you_can,
            mentions_main_deck,
            is_modal_preamble: false,
            is_sequential_bullet_preamble: false,
            summary_label,
        };
    }

    let mut sub_clauses = Vec::with_capacity(matches.len() + 1);

    // First sub-clause before the first conjunction
    let first_end = matches[0].0;
    let first_span = Span::new(res_span.start, first_end);
    sub_clauses.push(default_sub_clause(first_span, None, first_span, raw_text));

    for (idx, &(c_abs_start, c_abs_end, maybe_kind)) in matches.iter().enumerate() {
        let next_abs_start = matches.get(idx + 1).map(|m| m.0).unwrap_or(res_span.end);
        let full_sub_span = Span::new(c_abs_start, next_abs_start);
        match maybe_kind {
            Some(kind) => {
                let conj_span = Span::new(c_abs_start, c_abs_end);
                let body_span = Span::new(c_abs_end, next_abs_start);
                sub_clauses.push(default_sub_clause(
                    full_sub_span,
                    Some(ConjunctionToken {
                        span: conj_span,
                        kind,
                    }),
                    body_span,
                    raw_text,
                ));
            }
            None => {
                sub_clauses.push(default_sub_clause(
                    full_sub_span,
                    None,
                    full_sub_span,
                    raw_text,
                ));
            }
        }
    }

    ResolutionClause {
        span: res_span,
        sub_clauses,
        starts_with_you_can,
        mentions_main_deck,
        is_modal_preamble: false,
        is_sequential_bullet_preamble: false,
        summary_label,
    }
}

fn default_sub_clause(
    span: Span,
    leading_conjunction: Option<ConjunctionToken>,
    body_span: Span,
    raw_text: &str,
) -> ResolutionSubClause {
    ResolutionSubClause {
        span,
        leading_conjunction,
        leaves: initial_leaves(body_span),
        queries: Vec::new(),
        visual_steps: Vec::new(),
        polarity: ClausePolarity::ActiveAction,
        passive_negate_scope: NegateScope::None,
        is_target_immune: false,
        is_destruction_immune: false,
        is_unaffected: false,
        is_unrespondable: false,
        is_negation_immune: false,
        is_self_lock: false,
        is_floodgate: false,
        is_tribute_removal: false,
        is_control_or_st_place_removal: false,
        is_hand_rip: false,
        is_direct_st_set: false,
        performs_extra_deck_summon: false,
        is_deck_search: false,
        is_grave_banish_recovery: false,
        is_non_targeting_opponent_choice: false,
        is_battle_indestructible: false,
        is_mutual_or_count_battle_prot: false,
        is_attack_target_immune: false,
        is_attack_lock: false,
        is_field_wide_attack_lock: false,
        is_optional_you_can_negate: false,
        is_battle_destroyed_negate: false,
        equips_self: false,
        is_defense_attack: false,
        is_banish_immune: false,
        is_battle_damage_calc_stat_aura: false,
        is_continuous_battle_rule_aura: false,
        is_continuous_field_modifier_aura: false,
        is_continuous_equip_subject_rule: false,
        starts_with_anaphoric_it_subject: false,
        is_extra_link_material_aura: false,
        is_dynamic_stat_scaling: false,
        has_inline_equip_stat_grant: false,
        is_hand_reveal_aura: false,
        is_field_group_destruction_replacement: false,
        is_continuation_if_you_do: false,
        is_resolve_negate_trigger: false,
        is_optional_you_can_treat: false,
        is_non_tuner_material_aura: false,
        is_fusion_substitute_aura: false,
        is_field_piercing_aura: false,
        is_max_field_limit_floodgate: false,
        is_physical_zone_lock: false,
        is_visual_zone_lock: false,
        is_control_switch_immune: false,
        is_cost_exemption_rule: false,
        has_lingering_zone_negate: false,
        is_field_activation_lock: false,
        references_prior_effect: false,
        is_damage_prevention: false,
        is_damage_prevention_self_battle: false,
        is_damage_prevention_player_effect: false,
        is_unreleasable: false,
        is_piercing: false,
        is_direct_attack: false,
        is_multi_attack: false,
        is_extra_attack_on_monsters: false,
        is_material_granted_effect: false,
        is_always_on_code_alias: false,
        is_extra_normal_summon: false,
        is_material_extension: false,
        ignores_summon_conditions: false,
        is_summon_lock: false,
        is_single_target_protection: false,
        is_activated_effects_only_negate: false,
        is_optional_you_can_change: false,
        is_each_monster_count_prot: false,
        is_parenthetical_only: false,
        is_hand_summon_rule_aura: false,
        is_gy_summon_cost_aura: false,
        is_xyz_level_treatment: false,
        is_gy_replacement_redirect: false,
        is_activation_prohibition: false,
        is_banish_prohibition: false,
        is_direct_summon_prohibition: false,
        is_material_lock: false,
        is_zone_select_eligibility_rule: false,
        prohibition_item_class: AffectedItemClass::Unspecified,
        selected_zone_count: 0,
        is_self_card_protection: false,
        is_self_attack_target_immune: false,
        is_linked_target_subject: false,
        is_linked_target_protection: false,
        excludes_damage_step: false,
        location_semantics: ClauseLocationSemantics::default(),
        summary_label: format_clause_summary_label(body_span.slice(raw_text), 28),
    }
}

fn enrich_resolution_semantics(
    resolution: &mut ResolutionClause,
    token_base: usize,
    res_tokens: &[SpannedToken<'_>],
    cond: Option<&ConditionClause>,
    cost: Option<&CostOrTargetClause>,
    is_activated: bool,
    sent_targets: bool,
) {
    let res_view = ClauseTokenView::from_tokens(res_tokens);
    resolution.is_modal_preamble = res_view.has_any_seq(&[
        &["1", "of", "these", "effects"],
        &["1", "of", "the", "following", "effects"],
        &["these", "effects", ",", "in", "sequence"],
        &["appropriate", "effect"],
        &["following", "effect"],
        &["following", "effects"],
        &["from", "this", "list"],
    ]);
    resolution.is_sequential_bullet_preamble = res_view.has_seq(&["in", "sequence"]);
    let res_mentions_main_deck = resolution.mentions_main_deck;
    let target_gy_or_banished = cost.is_some_and(|c| {
        c.target_zones
            .iter()
            .any(|z| matches!(z, DuelZone::GY | DuelZone::Banished))
    });

    let res_non_targeting_choice = is_activated
        && (res_view.has_any_seq(&[&["opponent", "controls"], &["all", "face-up"]])
            || res_view.has_word("choose"));

    let mut prev_sub_actor = ClauseActor::You;
    let mut prev_sub_was_plural_field_group = false;
    let mut sent_has_anaphoric_continuation_subject = false;
    let mut prior_sub_took_control_to_player = false;
    let mut prior_sub_summoned_to_player = false;
    for sub in &mut resolution.sub_clauses {
        let body_span = sub.body_span();
        let rel_body = Span::new(
            body_span.start.saturating_sub(token_base),
            body_span.end.saturating_sub(token_base),
        );
        let sub_tokens = slice_tokens_in_span(res_tokens, rel_body);
        let sub_chunk = crate::chunker::chunk_sub_clause_in_context(sub_tokens, res_tokens);
        let mut loc_sem = sub_chunk.resolve_location_semantics(sub_tokens, res_tokens, true);
        let sub_has_anaphoric_cont_subj = sub_chunk
            .subject
            .is_anaphoric_continuation_subject(sub_tokens);
        if sub_has_anaphoric_cont_subj {
            sent_has_anaphoric_continuation_subject = true;
            loc_sem.is_anaphoric_object = true;
        } else if sub_chunk.subject.head_span.is_none() && sent_has_anaphoric_continuation_subject {
            loc_sem.is_anaphoric_object = true;
        }
        if (loc_sem.actor == ClauseActor::You || prev_sub_actor == ClauseActor::Both)
            && prev_sub_actor != ClauseActor::You
            && crate::query::starts_with_third_person_verb(sub_tokens)
        {
            loc_sem.actor = prev_sub_actor;
        }
        prev_sub_actor = loc_sem.actor;
        let prior_sub_was_plural_field_group = prev_sub_was_plural_field_group;
        prev_sub_was_plural_field_group = loc_sem.is_plural_field_group;
        sub.is_parenthetical_only = !sub_tokens.is_empty()
            && sub_tokens.iter().all(|t| {
                t.in_paren || matches!(t.tok, Token::LParen | Token::RParen | Token::Period)
            });
        sub.location_semantics = loc_sem;
        let sub_view = ClauseTokenView::from_tokens(sub_tokens);
        let sub_has_cannot =
            sub_view.has_word("cannot") || sub_view.has_seq(&["neither", "player", "can"]);
        // When `"cannot"` or `Token::YouCanOnly` only appears after a subordinate `, but ` / `, and ` restriction,
        // the leading main clause of `sub_view` is an active mechanic rather than a prohibition.
        let main_view = match sub_tokens.iter().position(|t| {
            !t.in_paren
                && t.is_any_word(&["but", "and"])
                && sub_tokens[..sub_tokens.len()].iter().any(|u| {
                    u.span.start > t.span.start
                        && (u.is_word("cannot") || u.tok == Token::YouCanOnly)
                })
        }) {
            Some(pos)
                if sub_tokens[..pos]
                    .iter()
                    .any(|pt| !pt.in_paren && !matches!(pt.tok, Token::Comma)) =>
            {
                ClauseTokenView::from_tokens(&sub_tokens[..pos])
            }
            _ => ClauseTokenView::from_tokens(sub_tokens),
        };
        let main_has_cannot = sub_chunk.has_main_prohibition()
            || main_view.has_word("cannot")
            || main_view.has_seq(&["neither", "player", "can"])
            || (main_view.has_seq(&["you", "can", "only"])
                && !main_view.has_any_seq(&[
                    &["per", "turn"],
                    &["per", "duel"],
                    &["per", "chain"],
                ]));

        sub.is_unaffected = !sub.is_parenthetical_only
            && sub_view.has_seq(&["unaffected", "by"])
            && !sub_view.has_any_seq(&[
                &["except", "monsters", "that", "are", "unaffected"],
                &["this", "effect", "is", "unaffected"],
                &["these", "effects", "are", "unaffected"],
                &["that", "effect", "is", "unaffected"],
                &["you", "are", "unaffected"],
                &["your", "opponent", "is", "unaffected"],
                &["neither", "player", "is", "unaffected"],
                &["gy", "is", "unaffected"],
                &["graveyard", "is", "unaffected"],
            ]);
        let raw_target_immune = sub_view.has_any_seq(&[
            &["cannot", "be", "targeted"],
            &["opponent", "cannot", "target"],
            &["they", "cannot", "target"],
            &["neither", "player", "can", "target"],
        ]) || (!sub_view.has_seq(&["you", "cannot", "target"])
            && sub_view.has_any_seq(&[
                &["cannot", "target", "it", "with"],
                &["cannot", "target", "them", "with"],
                &["cannot", "target", "this", "with"],
                &["cannot", "target", "this", "card", "with"],
                &["cannot", "target", "that", "monster", "with"],
                &["can't", "target", "it", "with"],
                &["can't", "target", "them", "with"],
                &["nor", "target", "it"],
                &["nor", "target", "them"],
                &["nor", "target", "this"],
            ]));
        let has_for_attacks_target_clause =
            sub_view.has_any_seq(&[&["for", "attacks"], &["for", "an", "attack"]]);
        let has_effect_targeting_qualifier = if raw_target_immune && has_for_attacks_target_clause {
            // Check whether any `target` / `targeted` predicate in this sub-clause attaches an
            // effect-targeting qualifier (`with`/`by` + card/effect/spell/trap, or `or`/`nor` +
            // card/effect/spell/trap) within that targeting clause, so clauses like
            // `"cannot be destroyed by card effects, and cannot be targeted for attacks"` or
            // `"cannot target other monsters for attacks, except Effect Monsters"` do not
            // falsely set `is_target_immune`.
            sub_tokens.iter().enumerate().any(|(ti, tok)| {
                if tok.in_paren || !tok.is_any_word(&["target", "targeted"]) {
                    return false;
                }
                let mut tail_words: Vec<&str> = Vec::with_capacity(12);
                for u in &sub_tokens[ti + 1..] {
                    if u.in_paren {
                        continue;
                    }
                    if matches!(u.tok, Token::Semicolon | Token::Period)
                        || u.is_any_word(&[
                            "but",
                            "also",
                            "cannot",
                            "can't",
                            "destroyed",
                            "banished",
                            "tributed",
                            "affected",
                            "except",
                        ])
                    {
                        break;
                    }
                    if !matches!(u.tok, Token::Comma) {
                        tail_words.push(u.slice);
                    }
                }
                tail_words.iter().enumerate().any(|(wi, w)| {
                    if w.eq_ignore_ascii_case("by") || w.eq_ignore_ascii_case("with") {
                        tail_words[wi + 1..tail_words.len().min(wi + 6)]
                            .iter()
                            .any(|nw| {
                                nw.eq_ignore_ascii_case("effect")
                                    || nw.eq_ignore_ascii_case("effects")
                                    || nw.eq_ignore_ascii_case("card")
                                    || nw.eq_ignore_ascii_case("cards")
                                    || nw.eq_ignore_ascii_case("spell")
                                    || nw.eq_ignore_ascii_case("spells")
                                    || nw.eq_ignore_ascii_case("trap")
                                    || nw.eq_ignore_ascii_case("traps")
                            })
                    } else if w.eq_ignore_ascii_case("or") || w.eq_ignore_ascii_case("nor") {
                        tail_words[wi + 1..tail_words.len().min(wi + 4)]
                            .iter()
                            .any(|nw| {
                                nw.eq_ignore_ascii_case("effect")
                                    || nw.eq_ignore_ascii_case("effects")
                                    || nw.eq_ignore_ascii_case("card")
                                    || nw.eq_ignore_ascii_case("spell")
                                    || nw.eq_ignore_ascii_case("trap")
                            })
                    } else {
                        false
                    }
                })
            })
        } else {
            true
        };
        sub.is_target_immune = raw_target_immune && has_effect_targeting_qualifier;
        let paren_destroyed_immunity = sub_tokens.windows(3).enumerate().find_map(|(i, w)| {
            if w[0].in_paren
                || w[1].in_paren
                || w[2].in_paren
                || !w[0].is_any_word(&["cannot", "can't"])
                || !w[1].is_word("be")
                || !w[2].is_word("destroyed")
            {
                return None;
            }
            let tail = &sub_tokens[i + 3..];
            if !tail.first().is_some_and(|t| t.tok == Token::LParen) {
                return None;
            }
            let mut saw_paren = false;
            let mut has_effect = false;
            let mut has_battle = false;
            for pt in &tail[1..] {
                if !pt.in_paren {
                    break;
                }
                saw_paren = true;
                if pt.is_any_word(&["effect", "effects", "card"]) {
                    has_effect = true;
                }
                if pt.is_word("battle") {
                    has_battle = true;
                }
            }
            saw_paren.then_some((has_effect, has_battle))
        });
        sub.is_destruction_immune = paren_destroyed_immunity.is_some_and(|(eff, _)| eff)
            || sub_view.has_any_seq(&[
                &["cannot", "be", "destroyed", "by", "card"],
                &["cannot", "be", "destroyed", "by", "effects"],
                &["cannot", "be", "destroyed", "by", "your", "opponent's"],
                &["cannot", "be", "destroyed", "by", "an", "opponent's"],
                &["cannot", "be", "destroyed", "by", "spell"],
                &["cannot", "be", "destroyed", "by", "trap"],
                &["cannot", "be", "destroyed", "by", "monster"],
                &[
                    "cannot",
                    "be",
                    "destroyed",
                    "by",
                    "the",
                    "activated",
                    "effects",
                ],
                &["cannot", "be", "destroyed", ",", "except", "by", "battle"],
                &[
                    "cannot",
                    "be",
                    "destroyed",
                    ",",
                    "or",
                    "banished",
                    ",",
                    "by",
                    "card",
                    "effects",
                ],
                &["opponent", "cannot", "destroy"],
                &["neither", "player", "can", "destroy"],
            ])
            || (sub_has_cannot
                && sub_view.has_any_seq(&[
                    &["destroyed", "by", "battle", "or", "card", "effects"],
                    &["destroyed", "by", "battle", "or", "card", "effect"],
                    &["destroyed", "by", "battle", "or", "by", "card", "effects"],
                    &[
                        "destroyed",
                        "by",
                        "battle",
                        "or",
                        "your",
                        "opponent's",
                        "card",
                        "effects",
                    ],
                    &[
                        "destroyed",
                        "by",
                        "battle",
                        "or",
                        "by",
                        "your",
                        "opponent's",
                        "card",
                        "effects",
                    ],
                    &["destroyed", "by", "battle", "or", "monster", "effects"],
                    &["destroyed", "by", "battle", "or", "spell", "trap", "effect"],
                    &[
                        "destroyed",
                        "by",
                        "battle",
                        "or",
                        "spell",
                        "trap",
                        "effects",
                    ],
                ]))
            || (sub_view.has_seq(&["cannot", "be", "destroyed"])
                && !sub_view.has_any_seq(&[
                    &["cannot", "be", "destroyed", "by", "battle"],
                    &["cannot", "be", "destroyed", "by", "this", "battle"],
                    &["cannot", "be", "destroyed", "by", "that", "battle"],
                ])
                && !(sub_view.has_any_seq(&[
                    &["for", "that", "battle"],
                    &["during", "that", "battle"],
                    &["for", "this", "battle"],
                    &["during", "this", "battle"],
                ]) && !sub_view.has_any_word(&["effect", "effects"])))
            || (sub_view.has_any_seq(&[&["cannot", "be"], &["can't", "be"]])
                && sub_view.has_any_seq(&[
                    &["targeted", "or", "destroyed"],
                    &["targeted", ",", "or", "destroyed"],
                    &["targeted", ",", "destroyed"],
                    &["targeted", "by", "or", "destroyed"],
                    &["targeted", "by", ",", "or", "destroyed"],
                ])
                && !sub_view.has_any_seq(&[
                    &["or", "destroyed", "by", "battle"],
                    &["or", "destroyed", "by", "this", "battle"],
                    &["or", "destroyed", "by", "that", "battle"],
                ]))
            || (sub_view.has_seq(&["would", "be", "destroyed"])
                && sub_view.has_seq(&["is", "not", "destroyed"])
                && sub_view.has_any_word(&["effect", "effects"]));

        sub.is_negation_immune = ClauseTokenView::from_tokens_with_parens(sub_tokens)
            .has_seq(&["cannot", "be", "negated"]);
        let has_summon_response_timing = sub_view.has_any_seq(&[
            &["when", "normal", "summoned"],
            &["when", "special", "summoned"],
            &["when", "flip", "summoned"],
            &["when", "fusion", "summoned"],
            &["when", "synchro", "summoned"],
            &["when", "xyz", "summoned"],
            &["when", "pendulum", "summoned"],
            &["when", "link", "summoned"],
            &["when", "ritual", "summoned"],
            &["when", "summoned"],
            &["when", "a", "monster", "is"],
            &["when", "that", "monster", "is"],
            &["when", "this", "card", "is"],
            &["when", "it", "is"],
        ]);
        let has_when_summon_or_attack_decl = !sub_view
            .has_seq(&["until", "the", "end", "of", "the", "damage", "step"])
            && sub_tokens.iter().enumerate().any(|(wi, tok)| {
                if tok.in_paren || !tok.is_word("when") {
                    return false;
                }
                let mut saw_summon = false;
                let mut saw_declare = false;
                let mut saw_attack = false;
                for (offset, u) in sub_tokens[wi + 1..].iter().enumerate() {
                    if u.in_paren {
                        continue;
                    }
                    if matches!(u.tok, Token::Semicolon | Token::Period)
                        || u.is_any_word(&["cannot", "can't", "also", "but"])
                    {
                        break;
                    }
                    if u.tok == Token::Comma {
                        let next_v =
                            ClauseTokenView::from_tokens(&sub_tokens[wi + 1 + offset + 1..]);
                        if next_v.starts_with_seq(&["your", "opponent"])
                            || next_v.starts_with_seq(&["neither", "player"])
                            || next_v.starts_with_seq(&["cards", "and"])
                            || next_v.starts_with_seq(&["cards", "or"])
                            || next_v.starts_with_seq(&["other", "cards"])
                            || next_v.starts_with_seq(&["you", "cannot"])
                        {
                            break;
                        }
                    }
                    if matches!(
                        u.tok,
                        Token::ActionVerb(
                            ActionVerbToken::NormalSummon
                                | ActionVerbToken::SpecialSummon
                                | ActionVerbToken::ExtraSummon
                        )
                    ) || u.is_any_word(&["summon", "summons", "summoned", "summoning"])
                    {
                        saw_summon = true;
                    }
                    if u.is_any_word(&["declare", "declares", "declared"]) {
                        saw_declare = true;
                    }
                    if u.is_any_word(&["attack", "attacks"]) {
                        saw_attack = true;
                    }
                }
                saw_summon || (saw_declare && saw_attack)
            });
        let prohibits_card_or_effect_activation_by_tokens = {
            let mut matched = false;
            for (idx, t) in sub_tokens.iter().enumerate() {
                if t.in_paren {
                    continue;
                }
                if t.is_any_word(&["cannot", "can't", "can"]) {
                    let mut j = idx + 1;
                    while j < sub_tokens.len() && sub_tokens[j].in_paren {
                        j += 1;
                    }
                    if j < sub_tokens.len() && sub_tokens[j].is_word("activate") {
                        j += 1;
                        let mut steps = 0usize;
                        while j < sub_tokens.len() && steps < 4 {
                            if sub_tokens[j].in_paren {
                                j += 1;
                                continue;
                            }
                            let u = &sub_tokens[j];
                            if matches!(
                                u.tok,
                                Token::HeadCategory(
                                    HeadCategory::SpellOrTrap
                                        | HeadCategory::Spell
                                        | HeadCategory::Trap
                                        | HeadCategory::Card
                                )
                            ) {
                                matched = true;
                                break;
                            }
                            if u.is_any_word(&[
                                "a",
                                "an",
                                "any",
                                "other",
                                "face-down",
                                "set",
                                "normal",
                                "quick-play",
                                "continuous",
                                "counter",
                                "equip",
                                "field",
                                "ritual",
                            ]) || matches!(u.tok, Token::SubType(_))
                            {
                                j += 1;
                                steps += 1;
                                continue;
                            }
                            break;
                        }
                    }
                }
                if !matched
                    && matches!(
                        t.tok,
                        Token::HeadCategory(
                            HeadCategory::SpellOrTrap
                                | HeadCategory::Spell
                                | HeadCategory::Trap
                                | HeadCategory::Card
                        )
                    )
                {
                    let mut j = idx + 1;
                    let mut steps = 0usize;
                    while j < sub_tokens.len() && steps < 5 {
                        if sub_tokens[j].in_paren {
                            j += 1;
                            continue;
                        }
                        let u = &sub_tokens[j];
                        if u.is_any_word(&["cannot", "can't"]) {
                            let tail = ClauseTokenView::from_tokens(&sub_tokens[j..]);
                            if tail.starts_with_seq(&["cannot", "be", "activated"])
                                || tail.starts_with_seq(&["can't", "be", "activated"])
                                || tail.starts_with_seq(&["cannot", "activate"])
                                || tail.starts_with_seq(&["can't", "activate"])
                            {
                                matched = true;
                            }
                            break;
                        }
                        if u.is_any_word(&["or", "and", "effect", "effects"])
                            || matches!(u.tok, Token::Comma | Token::HeadCategory(_))
                        {
                            j += 1;
                            steps += 1;
                            continue;
                        }
                        break;
                    }
                }
                if matched {
                    break;
                }
            }
            matched
        };
        let prohibits_card_or_effect_activation = prohibits_card_or_effect_activation_by_tokens
            || sub_view.has_any_seq(&[
                &["cannot", "activate", "cards", "or", "effects"],
                &["cannot", "activate", "cards", "and", "effects"],
                &["cannot", "activate", "other", "cards", "or", "effects"],
                &["cannot", "activate", "other", "cards", "and", "effects"],
                &["cannot", "activate", "monster", "effects"],
                &["cannot", "activate", "a", "monster", "effect"],
                &["cannot", "activate", "a", "card", "or", "effect"],
                &["cannot", "activate", "spell", "trap"],
                &["cannot", "activate", "a", "spell", "trap"],
                &["cannot", "activate", "spells", "traps"],
                &["cannot", "activate", "spell", "or", "trap"],
                &["cannot", "activate", "spell", "cards"],
                &["cannot", "activate", "trap", "cards"],
                &["cannot", "activate", "spells"],
                &["cannot", "activate", "traps"],
                &["can", "activate", "cards", "or", "effects"],
                &["can", "activate", "cards", "and", "effects"],
                &["can", "activate", "monster", "effects"],
                &["can", "activate", "spell", "trap"],
                &["can", "activate", "a", "spell", "trap"],
                &["cards", "and", "effects", "cannot", "be", "activated"],
                &["cards", "or", "effects", "cannot", "be", "activated"],
                &["cards", "and", "effects", "cannot", "activate"],
                &["cards", "or", "effects", "cannot", "activate"],
                &["monster", "effects", "cannot", "be", "activated"],
                &["spell", "trap", "cards", "cannot", "be", "activated"],
                &["spells", "traps", "cannot", "be", "activated"],
                &["spells", "and", "traps", "cannot", "be", "activated"],
                &[
                    "other",
                    "cards",
                    "and",
                    "effects",
                    "cannot",
                    "be",
                    "activated",
                ],
                &[
                    "other",
                    "cards",
                    "or",
                    "effects",
                    "cannot",
                    "be",
                    "activated",
                ],
                &["other", "cards", "and", "effects", "cannot", "activate"],
                &["other", "cards", "or", "effects", "cannot", "activate"],
            ]);
        sub.is_unrespondable = sub_has_cannot
            && (sub_view.has_seq(&["in", "response", "to"])
                || (has_when_summon_or_attack_decl && prohibits_card_or_effect_activation)
                || sub_view.has_any_seq(&[
                    &[
                        "cannot", "activate", "cards", "or", "effects", "when", "that", "monster",
                        "is",
                    ],
                    &[
                        "cannot", "activate", "cards", "or", "effects", "when", "a", "monster",
                        "is",
                    ],
                    &[
                        "cannot", "activate", "cards", "or", "effects", "when", "this", "card",
                        "is",
                    ],
                    &[
                        "cannot", "activate", "cards", "or", "effects", "when", "it", "is",
                    ],
                    &["cards", "and", "effects", "cannot", "activate", "when"],
                    &["cards", "or", "effects", "cannot", "activate", "when"],
                    &[
                        "cards",
                        "and",
                        "effects",
                        "cannot",
                        "be",
                        "activated",
                        "when",
                    ],
                    &[
                        "cards",
                        "or",
                        "effects",
                        "cannot",
                        "be",
                        "activated",
                        "when",
                    ],
                    &[
                        "other", "cards", "and", "effects", "cannot", "activate", "when",
                    ],
                    &[
                        "other", "cards", "or", "effects", "cannot", "activate", "when",
                    ],
                ])
                || (has_summon_response_timing
                    && sub_view.has_any_seq(&[
                        &["cards", "and", "effects", "cannot", "be", "activated"],
                        &["cards", "or", "effects", "cannot", "be", "activated"],
                        &[
                            "other",
                            "cards",
                            "and",
                            "effects",
                            "cannot",
                            "be",
                            "activated",
                        ],
                        &[
                            "other",
                            "cards",
                            "or",
                            "effects",
                            "cannot",
                            "be",
                            "activated",
                        ],
                    ])));

        let has_non_opt_you_can_only = sub_tokens
            .iter()
            .any(|t| !t.in_paren && t.tok == Token::YouCanOnly)
            && !sub_tokens.iter().any(|t| {
                matches!(
                    t.tok,
                    Token::OncePerTurn | Token::OncePerDuel | Token::EffectPerTurn | Token::PerTurn
                )
            })
            && !sub_view.has_any_seq(&[
                &["per", "turn"],
                &["per", "duel"],
                &["per", "chain"],
                &["with", "this", "effect"],
            ])
            && (sub_view.has_any_word(&[
                "summon", "summons", "attack", "attacks", "activate", "material",
            ]) || sub_tokens.iter().any(|t| {
                !t.in_paren
                    && matches!(
                        t.tok,
                        Token::ActionVerb(
                            ActionVerbToken::SpecialSummon
                                | ActionVerbToken::NormalSummon
                                | ActionVerbToken::ExtraSummon
                        )
                    )
            }));

        let is_same_effect_opt_clause = sub_view.has_any_seq(&[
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
        let has_imperative_you_cannot = !is_same_effect_opt_clause
            && sub_tokens.windows(2).enumerate().any(|(i, w)| {
                !w[0].in_paren
                    && !w[1].in_paren
                    && w[0].is_word("you")
                    && w[1].is_any_word(&["cannot", "can't"])
                    && !i
                        .checked_sub(1)
                        .and_then(|p| sub_tokens.get(p))
                        .is_some_and(|prev| prev.is_word("if"))
            });
        let sub_takes_control_to_player = sub_view_takes_control_to_player(&sub_view);
        if sub_takes_control_to_player {
            prior_sub_took_control_to_player = true;
        }
        let sub_summons_to_player = !sub_has_cannot
            && sub.location_semantics.actor == ClauseActor::You
            && sub_view.has_verb(ActionVerbToken::SpecialSummon)
            && !sub_view.has_any_seq(&[
                &["to", "your", "opponent's", "field"],
                &["to", "their", "field"],
                &["to", "your", "opponent's", "side"],
                &["to", "their", "side"],
                &["to", "either", "field"],
                &["to", "your", "opponent's", "main", "monster", "zone"],
                &["to", "their", "main", "monster", "zone"],
            ]);
        if sub_summons_to_player {
            prior_sub_summoned_to_player = true;
        }
        let cost_targets_opponent =
            cost.is_some_and(|c| c.target_controller == TargetController::OpponentControl);
        let is_anaphoric_opp_attack_lock = cost_targets_opponent
            && !prior_sub_took_control_to_player
            && sub_view.has_any_seq(&[
                &["it", "cannot", "attack"],
                &["it", "cannot", "declare", "an", "attack"],
                &["they", "cannot", "attack"],
                &["they", "cannot", "declare", "an", "attack"],
            ]);
        let main_tail_tokens = sub_chunk.tokens_after_leading(sub_tokens);
        let main_tail_view = ClauseTokenView::from_tokens(main_tail_tokens);
        let is_anaphoric_player_activation_lock = (prior_sub_took_control_to_player
            || prior_sub_summoned_to_player)
            && sub_view.has_any_seq(&[
                &["it", "cannot", "activate"],
                &["it", "can't", "activate"],
                &["they", "cannot", "activate"],
                &["they", "can't", "activate"],
            ])
            && !sub_view.has_seq(&["monsters", "your", "opponent", "controls"])
            && !sub_view.has_seq(&["opponent's", "monsters"]);
        sub.is_self_lock = !is_same_effect_opt_clause
            && (has_imperative_you_cannot
                || has_non_opt_you_can_only
                || is_anaphoric_player_activation_lock
                || sub_view.has_seq(&["player", "who", "summoned", "it", "cannot"])
                || (!is_anaphoric_opp_attack_lock
                    && (sub_view.has_any_seq(&[
                        &["this", "card", "cannot", "attack"],
                        &["this", "card", "cannot", "declare", "an", "attack"],
                        &["it", "cannot", "attack"],
                        &["it", "cannot", "declare", "an", "attack"],
                        &["they", "cannot", "attack"],
                        &["they", "cannot", "declare", "an", "attack"],
                        &["your", "monsters", "cannot", "attack"],
                        &["your", "other", "monsters", "cannot", "attack"],
                        &["monsters", "you", "control", "cannot", "attack"],
                        &["other", "monsters", "you", "control", "cannot", "attack"],
                    ]) || sub_view.starts_with_seq(&["cannot", "attack"])
                        || sub_view.starts_with_seq(&["cannot", "declare", "an", "attack"]))
                    && !sub_view.has_seq(&["monsters", "your", "opponent", "controls"])
                    && !sub_view.has_seq(&["opponent's", "monsters"])));

        sub.is_banish_immune = sub_view
            .has_any_seq(&[&["cannot", "be", "banished"], &["can't", "be", "banished"]])
            || (sub_view.has_any_seq(&[&["cannot", "be"], &["can't", "be"]])
                && sub_view.has_any_seq(&[&["or", "banished"], &["and", "banished"]]));
        let is_anaphoric_continuation_unreleasable = sub_has_anaphoric_cont_subj
            || (sub_chunk.subject.head_span.is_none() && sent_has_anaphoric_continuation_subject);
        let has_passive_tribute_immunity = sub_view
            .has_any_seq(&[&["cannot", "be", "tributed"], &["can't", "be", "tributed"]])
            || (sub_has_cannot
                && sub_view.has_any_seq(&[&["or", "be", "tributed"], &["nor", "be", "tributed"]]));
        let is_attack_only_self_lock = sub.is_self_lock
            && sub_view.has_any_seq(&[
                &["cannot", "attack"],
                &["cannot", "declare", "an", "attack"],
            ])
            && !has_imperative_you_cannot;
        let has_coordinated_opp_cannot_tribute = {
            let mut non_paren = sub_tokens.iter().filter(|t| !t.in_paren).peekable();
            let mut saw_opp_cannot = false;
            let mut after_coord = false;
            let mut found = false;
            while let Some(t) = non_paren.next() {
                if !saw_opp_cannot {
                    if t.is_word("opponent")
                        && non_paren
                            .peek()
                            .is_some_and(|n| n.is_any_word(&["cannot", "can't"]))
                    {
                        non_paren.next();
                        saw_opp_cannot = true;
                    }
                    continue;
                }
                if matches!(t.tok, Token::Comma | Token::Or | Token::And) || t.is_word("nor") {
                    after_coord = true;
                    continue;
                }
                if after_coord
                    && t.is_word("tribute")
                    && non_paren
                        .peek()
                        .is_some_and(|n| n.is_any_word(&["this", "it", "them", "that"]))
                {
                    found = true;
                    break;
                }
                after_coord = false;
            }
            found
        };
        sub.is_unreleasable = (!sub.is_self_lock
            || sub.location_semantics.is_plural_field_group
            || (is_attack_only_self_lock && has_passive_tribute_immunity))
            && (!is_anaphoric_continuation_unreleasable
                || (is_attack_only_self_lock && has_passive_tribute_immunity))
            && (has_passive_tribute_immunity
                || has_coordinated_opp_cannot_tribute
                || sub_view.has_any_seq(&[
                    &["opponent", "cannot", "tribute", "this"],
                    &["opponent", "cannot", "tribute", "it"],
                    &["opponent", "cannot", "tribute", "them"],
                    &["opponent", "cannot", "tribute", "that"],
                    &["opponent", "can't", "tribute", "this"],
                    &["opponent", "can't", "tribute", "it"],
                    &["opponent", "can't", "tribute", "them"],
                    &["opponent", "can't", "tribute", "that"],
                ]));

        let is_continuous_plural_neither_activate = !is_activated
            && prior_sub_was_plural_field_group
            && sub_view.has_seq(&["neither", "player", "can", "activate", "their", "effects"]);
        sub.is_floodgate = !sub.is_unrespondable
            && ((sub_view.has_seq(&["neither", "player", "can"])
                && !sub_view.has_any_seq(&[
                    &["neither", "player", "can", "target"],
                    &["neither", "player", "can", "destroy"],
                    &["neither", "player", "can", "activate", "its", "effects"],
                    &["neither", "player", "can", "activate", "those"],
                    &["neither", "player", "can", "activate", "that"],
                    &["in", "response", "to"],
                    &["take", "any", "battle", "damage"],
                ])
                && (is_continuous_plural_neither_activate
                    || !sub_view
                        .has_seq(&["neither", "player", "can", "activate", "their", "effects"])))
                || (sub_has_cannot
                    && sub_view
                        .has_any_seq(&[&["any", "player", "who"], &["a", "player", "who"]]))
                || (sub_view.has_seq(&["that", "player", "cannot"])
                    && !sub_view.has_any_seq(&[
                        &["that", "player", "cannot", "target"],
                        &["that", "player", "cannot", "destroy"],
                    ])
                    && (sub_view.has_any_word(&[
                        "summon", "summons", "activate", "attack", "attacks", "add", "draw", "set",
                        "banish", "conduct", "declare",
                    ]) || sub_tokens.iter().any(|t| {
                        !t.in_paren
                            && matches!(
                                t.tok,
                                Token::ActionVerb(
                                    ActionVerbToken::NormalSummon
                                        | ActionVerbToken::SpecialSummon
                                        | ActionVerbToken::ExtraSummon
                                )
                            )
                    })))
                || sub_view.has_any_seq(&[
                    &["cards", "cannot", "be", "added"],
                    &["cards", "cannot", "be", "banished"],
                    &["in", "the", "gy", "cannot", "be", "banished"],
                    &["in", "either", "gy", "cannot", "be", "banished"],
                    &["in", "either", "player's", "gy", "cannot", "be", "banished"],
                    &["in", "the", "graveyards", "cannot", "be", "banished"],
                    &["in", "any", "gy", "cannot", "be", "banished"],
                    &["each", "player", "can", "only", "control", "1"],
                    &["each", "player", "can", "only", "special", "summon"],
                    &[
                        "each", "player", "can", "special", "summon", "a", "maximum", "of",
                    ],
                    &["must", "first", "be", "set"],
                    &["both", "players", "must", "set"],
                    &["cannot", "be", "activated", "until"],
                    &["monsters", "cannot", "activate", "their", "effects"],
                    &["monster", "effects", "cannot", "be", "activated"],
                    &["spells", "and", "traps", "cannot", "be", "activated"],
                    &["spell", "trap", "cards", "cannot", "be", "activated"],
                    &["spells", "traps", "cannot", "be", "activated"],
                    &["cards", "and", "effects", "cannot", "be", "activated"],
                ])
                || (sub_view.has_seq(&["cannot", "activate", "monster", "effects"])
                    && !(sub_view.has_seq(&["you", "cannot", "activate", "monster", "effects"])
                        && sub_view.has_any_seq(&[&["add", "1"], &["special", "summon"]])))
                || (sub_view.has_seq(&["cannot", "activate", "their", "effects"])
                    && !main_tail_view.has_self_ref()
                    && !sub_view.has_any_seq(&[
                        &["it", "cannot", "activate"],
                        &["they", "cannot", "activate"],
                        &["that", "monster", "cannot", "activate"],
                        &["those", "monsters", "cannot", "activate"],
                        &["monsters", "you", "control", "cannot", "activate"],
                        &["you", "cannot", "activate", "their", "effects"],
                    ]))
                || (sub_view.has_seq(&["cannot", "change", "their", "battle", "positions"])
                    && !main_tail_view.has_self_ref()
                    && !sub_view.has_seq(&["monsters", "you", "control"])
                    && !sub_view.has_any_seq(&[
                        &["they", "cannot", "change"],
                        &["but", "they", "cannot"],
                        &["those", "monsters", "cannot", "change"],
                    ]))
                || (sub_view.has_seq(&["monsters", "cannot", "be", "special", "summoned"])
                    && !main_tail_view.has_self_ref())
                || (sub_view.has_any_seq(&[
                    &["monsters", "cannot", "attack"],
                    &[
                        "monsters", "this", "card", "points", "to", "cannot", "attack",
                    ],
                ]) && !sub_view.has_any_seq(&[
                    &["your", "monsters", "cannot", "attack"],
                    &["other", "monsters", "cannot", "attack"],
                    &["monsters", "you", "control", "cannot", "attack"],
                    &["these", "monsters", "cannot"],
                    &["these", "2", "monsters", "cannot"],
                    &["those", "monsters", "cannot"],
                    &["but", "these"],
                    &["but", "those"],
                ]))
                || (!sub.location_semantics.has_restricted_sent_from_source
                    && !sub_view.has_seq(&[
                        "from", "the", "gy", "to", "the", "hand", "is", "banished", "instead",
                    ])
                    && !sub_view.has_seq(&["xyz", "material", "detached"])
                    && !crate::chunker::has_activated_spell_trap_redirect_subject(
                        sub_tokens, &sub_chunk,
                    )
                    && (crate::chunker::is_gy_to_banish_redirect_clause(sub_tokens)
                        || (sub_view.has_any_seq(&[
                            &["is", "banished", "instead"],
                            &["are", "banished", "instead"],
                        ]) && sub_view.has_zone(DuelZone::GY)
                            && !sub_view.has_self_ref())))
                || (sub_view.has_any_word(&["opponent", "opponent's"])
                    && sub_view.has_seq(&["cannot", "be", "used", "as", "material"]))
                || (sub_view.has_seq(&["opponent", "cannot"])
                    && !sub.is_unrespondable
                    && !sub_view.has_any_seq(&[
                        &["opponent", "cannot", "target"],
                        &["opponent", "cannot", "destroy"],
                    ])
                    && sub_view.has_any_seq(&[
                        &["opponent", "cannot", "activate"],
                        &["opponent", "cannot", "special", "summon"],
                        &["opponent", "cannot", "normal", "or", "special", "summon"],
                        &["opponent", "cannot", "normal", "summon"],
                        &["opponent", "cannot", "add"],
                        &["opponent", "cannot", "draw"],
                        &["opponent", "cannot", "set"],
                        &["opponent", "cannot", "banish"],
                        &["opponent", "cannot", "conduct"],
                        &["opponent", "cannot", "attack"],
                        &["opponent", "cannot", "declare", "an", "attack"],
                    ]))
                || sub_view.has_any_seq(&[
                    &[
                        "monsters", "your", "opponent", "controls", "cannot", "attack",
                    ],
                    &["opponent's", "monsters", "cannot", "attack"],
                ])
                || (!is_activated
                    && !sub_view.has_seq(&["currently", "controls"])
                    && !sub_view.has_seq(&["until", "the", "end", "of", "this", "turn"])
                    && sub_view.has_any_seq(&[
                        &[
                            "negate", "the", "effects", "of", "all", "face-up", "monsters",
                        ],
                        &["negate", "all", "spell"],
                        &["negate", "all", "trap"],
                        &["negate", "the", "activated", "effects", "of", "monsters"],
                    ])));

        if sub.is_floodgate
            && sub_view.has_seq(&["that", "player", "cannot"])
            && sub_view.has_any_seq(&[
                &["a", "player"],
                &["a", "player's"],
                &["either", "player"],
                &["either", "player's"],
                &["each", "player"],
                &["each", "player's"],
            ])
        {
            sub.location_semantics.actor = ClauseActor::Both;
        }

        sub.is_tribute_removal = (sub_view.has_any_seq(&[
            &["tributes", "from", "either", "side", "of", "the", "field"],
            &["opponent", "controls", "as", "material"],
        ]) || (sub_tokens
            .iter()
            .enumerate()
            .any(|(idx, _)| is_active_tribute_verb_at(sub_tokens, idx))
            && sub_view.has_word("tributing")
            && sub_view.has_any_seq(&[
                &["they", "control"],
                &["opponent", "controls"],
                &["either", "field"],
            ])))
            && !sub_view.has_any_seq(&[&["cannot", "tribute"], &["cannot", "use"]]);

        let cost_only_self_target =
            cost.is_some_and(|c| c.target_controller == TargetController::SelfControl);
        sub.is_control_or_st_place_removal = !main_has_cannot
            && (sub_view.has_any_seq(&[
                &["take", "control", "of"],
                &["gains", "control", "of"],
                &["gain", "control", "of"],
                &["switch", "control"],
                &["switches", "control"],
                &["exchange", "control"],
                &["exchanges", "control"],
                &["shift", "control"],
                &["shifts", "control"],
                &["change", "control"],
                &["changes", "control"],
            ]) || (sub_view.has_verb(ActionVerbToken::Place)
                && sub_view.has_zone(DuelZone::SpellTrapZone)
                && (sub_view.has_any_word(&["opponent", "opponent's"])
                    || sub_view.has_seq(&["on", "the", "field"])
                    || (sent_targets && !cost_only_self_target))));

        sub.is_direct_st_set = !main_has_cannot
            && sub_view.has_zone(DuelZone::Deck)
            && ((sub_view.has_verb(ActionVerbToken::Place)
                && (sub_view.has_any_zone(&[DuelZone::SpellTrapZone, DuelZone::Field])
                    || sub_view.has_any_seq(&[
                        &["field", "spell"],
                        &["continuous", "spell"],
                        &["continuous", "trap"],
                    ])))
                || (sub_view.has_verb(ActionVerbToken::Set)
                    && !sub_view.has_head(HeadCategory::Monster))
                || (sub_view.has_any_word(&["activate", "activates"])
                    && (sub_view.has_any_zone(&[DuelZone::SpellTrapZone, DuelZone::Field])
                        || sub_view.has_any_seq(&[
                            &["field", "spell"],
                            &["continuous", "spell"],
                            &["continuous", "trap"],
                            &["directly", "from", "your", "deck"],
                        ]))));

        sub.performs_extra_deck_summon = !main_has_cannot
            && sub_tokens.iter().enumerate().any(|(idx, t)| {
                !t.in_paren
                    && t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon)
                    && !crate::visualizer::is_negated_token_window(sub_tokens, idx)
                    && !crate::visualizer::is_passive_summon_noun(sub_tokens, idx)
            });

        sub.is_hand_rip = !main_has_cannot
            && ((sub_view.has_seq(&["opponent's", "hand"])
                && !sub_view.has_seq(&["to", "your", "opponent's", "hand"])
                && sub_view.has_any_word(&[
                    "discard", "discards", "banish", "banishes", "destroy", "destroys", "send",
                    "sends", "shuffle", "shuffles", "random",
                ]))
                || sub_view.has_any_seq(&[
                    &["opponent", "discards"],
                    &["each", "player", "discards"],
                    &["both", "players", "discard"],
                    &["discard", "all", "cards", "they", "drew"],
                ])
                || (sub_view.has_any_word(&["discard", "discards", "discarding"])
                    && sub_view.has_seq(&["their", "hand"])));

        if !main_has_cannot
            && sub_view.has_verb(ActionVerbToken::Add)
            && sub_view.has_seq(&["to", "your", "hand"])
            && !sub_view.has_seq(&["to", "your", "opponent's", "hand"])
        {
            let inferred_sources = sub_chunk.infer_source_zones(sub_tokens, &[]);
            let has_gy_or_ban = (inferred_sources.contains(&DuelZone::GY)
                || inferred_sources.contains(&DuelZone::Banished))
                && !sub_view.has_seq(&["number", "of", "cards", "banished"]);
            let has_deck = inferred_sources.contains(&DuelZone::Deck)
                || (res_mentions_main_deck
                    && !has_gy_or_ban
                    && !target_gy_or_banished
                    && !sub_view.has_zone(DuelZone::ExtraDeck));
            if has_deck {
                sub.is_deck_search = true;
            }
            if has_gy_or_ban || (target_gy_or_banished && !has_deck) {
                sub.is_grave_banish_recovery = true;
            }
        }

        sub.is_non_targeting_opponent_choice = res_non_targeting_choice;

        let has_battle_window_framing = sub_view.has_any_seq(&[
            &["for", "that", "battle"],
            &["during", "that", "battle"],
            &["for", "this", "battle"],
            &["during", "this", "battle"],
        ]);
        sub.is_battle_indestructible = paren_destroyed_immunity.is_some_and(|(_, bat)| bat)
            || sub_view.has_any_seq(&[
                &["cannot", "be", "destroyed", "by", "battle"],
                &["cannot", "be", "destroyed", "by", "that", "battle"],
                &["not", "destroyed", "by", "battle"],
                &["not", "destroyed", "by", "that", "battle"],
            ])
            || (sub_view.has_any_seq(&[&["cannot", "be"], &["can't", "be"]])
                && sub_view.has_any_seq(&[
                    &["or", "destroyed", "by", "battle"],
                    &["or", "be", "destroyed", "by", "battle"],
                    &["or", "destroyed", "by", "that", "battle"],
                    &["or", "be", "destroyed", "by", "that", "battle"],
                ]))
            || (has_battle_window_framing
                && sub_view.has_any_seq(&[
                    &["cannot", "be", "destroyed"],
                    &["can't", "be", "destroyed"],
                ])
                && !sub_view.has_any_word(&["effect", "effects"]))
            || (sub_view.has_seq(&["would", "be", "destroyed"])
                && sub_view.has_seq(&["is", "not", "destroyed"])
                && sub_view.has_word("battle"))
            || (sub_view.has_seq(&["neither", "can", "be", "destroyed"])
                && sub_view.has_word("battle"));
        let is_state_conditioned_battle_prot = sub.is_battle_indestructible
            && !is_activated
            && (sub_view.has_any_seq(&[
                &["this", "defense", "position", "card"],
                &["this", "attack", "position", "card"],
                &["this", "linked", "card"],
                &["this", "special", "summoned", "card"],
                &["while", "you", "control"],
            ]) || (!sub_view.has_word("while")
                && sub_view.has_seq(&["special", "summoned", "from", "the", "gy"]))
                || (sub_view.has_word("while")
                    && sub_view.has_any_word(&["material", "materials"])));
        let is_single_that_battle_prot = sub_view.has_any_seq(&[
            &["cannot", "be", "destroyed", "by", "that", "battle"],
            &["for", "that", "battle"],
            &["by", "that", "battle"],
        ]) && !sub_view.has_seq(&["this", "turn"]);
        let np_starts_with_singular_one = |range: crate::chunker::TokenRange| -> bool {
            let start = (range.start as usize).min(sub_tokens.len());
            let end = (range.end as usize).min(sub_tokens.len());
            if start >= end {
                return false;
            }
            sub_tokens[start..end]
                .iter()
                .enumerate()
                .take(3)
                .any(|(offset, t)| {
                    if t.in_paren || !matches!(t.tok, Token::Number(1)) {
                        return false;
                    }
                    let next_idx = start + offset + 1;
                    let is_plural_one = sub_tokens
                        .get(next_idx)
                        .is_some_and(|nt| !nt.in_paren && (nt.is_word("or") || nt.slice == "+"));
                    !is_plural_one
                })
        };
        sub.is_single_target_protection = !sub.location_semantics.is_plural_field_group
            && (is_single_that_battle_prot
                || sub_chunk
                    .subject
                    .head_span
                    .is_some_and(&np_starts_with_singular_one)
                || sub_chunk
                    .predicates
                    .iter()
                    .flat_map(|p| p.object.iter())
                    .next()
                    .is_some_and(|obj| np_starts_with_singular_one(obj.span)));
        sub.is_activated_effects_only_negate = (sub_view.has_any_seq(&[
            &["negate", "the", "activated", "effects"],
            &["activated", "effects", "are", "negated"],
            &["negate", "its", "activated", "effects"],
            &["negate", "their", "activated", "effects"],
            &["negate", "any", "monster", "effects", "activated"],
            &["negate", "any", "card", "effects", "activated"],
            &["negate", "any", "effects", "activated"],
        ])) && !sub_view.has_any_seq(&[
            &["on", "the", "field"],
            &["in", "the", "monster", "zone"],
            &["in", "the", "spell"],
        ]);
        sub.is_mutual_or_count_battle_prot =
            (sub_view.has_seq(&["neither", "can", "be", "destroyed"])
                && sub_view.has_word("battle"))
                || is_state_conditioned_battle_prot
                || ((sub.is_battle_indestructible || sub.is_destruction_immune)
                    && !is_single_that_battle_prot
                    && sub_view.has_any_seq(&[
                        &["the", "first", "time"],
                        &["once", "per", "turn"],
                        &["twice", "per", "turn"],
                        &["once", "each", "turn"],
                        &["each", "turn", "the", "first", "time"],
                    ]));
        sub.is_attack_target_immune = (sub_view
            .has_any_seq(&[&["cannot", "be", "attacked"], &["can't", "be", "attacked"]])
            || (sub_view.has_any_seq(&[&["for", "attacks"], &["for", "an", "attack"]])
                && (sub_view.has_any_seq(&[
                    &["cannot", "target"],
                    &["cannot", "be", "targeted"],
                    &["can't", "target"],
                    &["can't", "be", "targeted"],
                    &["can", "only", "target"],
                ]) || (main_has_cannot && sub_view.has_any_word(&["target", "targeted"]))))
            || (sub_view.has_seq(&["as", "an", "attack", "target"])
                && sub_view.has_any_seq(&[
                    &["cannot", "select"],
                    &["cannot", "choose"],
                    &["can't", "select"],
                    &["can't", "choose"],
                    &["can", "only", "select"],
                    &["can", "only", "choose"],
                ])))
            && !sub_view.has_seq(&["this", "card", "can", "only", "target"]);
        let has_non_must_attack_lock = sub.is_attack_target_immune
            || sub_view.has_any_seq(&[
                &["cannot", "attack"],
                &["can't", "attack"],
                &["cannot", "declare", "an", "attack"],
                &["cannot", "declare", "attacks"],
                &["can", "only", "attack"],
            ])
            || (sub_has_cannot
                && sub_view.has_any_seq(&[
                    &["nor", "declare", "an", "attack"],
                    &["nor", "declare", "attacks"],
                    &["nor", "attack"],
                    &["or", "declare", "an", "attack"],
                    &["or", "declare", "attacks"],
                ]))
            || sub_view.has_any_seq(&[
                &["cannot", "activate", "their", "effects", "or", "attack"],
                &["cannot", "activate", "its", "effects", "or", "attack"],
            ]);
        let has_ss_then_but_drawback = sub_tokens
            .iter()
            .position(|t| !t.in_paren && t.tok == Token::ActionVerb(ActionVerbToken::SpecialSummon))
            .is_some_and(|ss_idx| {
                sub_tokens[ss_idx + 1..]
                    .iter()
                    .any(|t| !t.in_paren && t.is_word("but"))
            });
        let has_filtered_declare_attack = sub_view.has_seq(&["except", "with"])
            || ((sub_view.has_seq(&["declare", "an", "attack", "with"])
                || sub_view.has_seq(&["declare", "attacks", "with"]))
                && !sub_view.has_any_seq(&[
                    &["declare", "an", "attack", "with", "it"],
                    &["declare", "an", "attack", "with", "them"],
                    &["declare", "an", "attack", "with", "that"],
                    &["declare", "an", "attack", "with", "those"],
                    &["declare", "attacks", "with", "it"],
                    &["declare", "attacks", "with", "them"],
                    &["declare", "attacks", "with", "that"],
                    &["declare", "attacks", "with", "those"],
                ]));
        let is_unfiltered_your_monsters_oath = !sub_tokens.iter().any(|t| t.is_word("except"))
            && sub_view.has_any_seq(&[
                &[
                    "your", "monsters", "cannot", "attack", "the", "turn", "you", "activate",
                ],
                &[
                    "your", "monsters", "cannot", "attack", "during", "the", "turn", "you",
                    "activate",
                ],
            ]);
        let np_is_this_card = |span: crate::chunker::TokenRange| -> bool {
            let start = span.start as usize;
            let end = (span.end as usize).min(sub_tokens.len());
            if start >= end {
                return false;
            }
            let slice = &sub_tokens[start..end];
            let has_this = slice.iter().any(|t| !t.in_paren && t.is_word("this"));
            let has_card_head = slice.iter().any(|t| {
                !t.in_paren
                    && matches!(
                        t.tok,
                        Token::HeadCategory(HeadCategory::Card | HeadCategory::Monster)
                    )
            });
            let has_points_to = slice.windows(2).any(|w| {
                !w[0].in_paren
                    && !w[1].in_paren
                    && w[0].is_any_word(&["points", "pointed"])
                    && w[1].is_word("to")
            });
            let has_other_or_except = slice
                .iter()
                .any(|t| !t.in_paren && t.is_any_word(&["other", "except"]));
            let has_plural_cards = slice
                .iter()
                .any(|t| !t.in_paren && t.is_any_word(&["cards", "monsters"]));
            has_this && has_card_head && !has_points_to && !has_other_or_except && !has_plural_cards
        };
        let main_tail_pre_cond_end = main_tail_tokens
            .iter()
            .position(|t| !t.in_paren && t.is_any_word(&["while", "if", "when", "unless"]))
            .unwrap_or(main_tail_tokens.len());
        let main_tail_pre_cond_view =
            ClauseTokenView::from_tokens(&main_tail_tokens[..main_tail_pre_cond_end]);
        sub.is_linked_target_subject = main_tail_pre_cond_view.has_any_seq(&[
            &["monsters", "this", "card", "points", "to"],
            &["monster", "this", "card", "points", "to"],
            &["monsters", "it", "points", "to"],
            &["monster", "it", "points", "to"],
            &["cards", "this", "card", "points", "to"],
            &["card", "this", "card", "points", "to"],
            &["linked", "to", "this", "card"],
            &["co-linked", "to", "this", "card"],
        ]) || main_tail_pre_cond_view
            .has_seq(&["this", "card", "points", "to"]);
        sub.is_control_switch_immune = sub_view.has_any_seq(&[
            &["control", "of", "this", "card", "cannot", "switch"],
            &["control", "of", "it", "cannot", "switch"],
            &[
                "control", "of", "this", "face-up", "card", "cannot", "switch",
            ],
            &["control", "of", "this", "monster", "cannot", "switch"],
            &["control", "cannot", "switch"],
            &["possession", "cannot", "switch"],
        ]) || ((sub_view.has_seq(&["control", "of"])
            || sub_view.has_seq(&["possession", "of"]))
            && sub_view.has_seq(&["cannot", "switch"]));
        sub.is_cost_exemption_rule = sub_view.has_any_seq(&[
            &["do", "not", "pay", "lp", "to", "activate"],
            &["don't", "pay", "lp", "to", "activate"],
            &["do", "not", "discard", "to", "activate"],
            &["don't", "discard", "to", "activate"],
            &["do", "not", "have", "to", "pay", "lp"],
            &["do", "not", "have", "to", "discard"],
            &["do", "not", "have", "to", "tribute"],
            &["without", "paying", "lp", "to", "activate"],
        ]);
        let has_protection_flag = sub.is_unaffected
            || sub.is_target_immune
            || sub.is_destruction_immune
            || sub.is_battle_indestructible
            || sub.is_attack_target_immune
            || (sub.is_banish_immune && !sub.is_floodgate)
            || sub.is_unreleasable
            || sub.is_control_switch_immune;
        sub.is_linked_target_protection = has_protection_flag && sub.is_linked_target_subject;
        let is_equip_subject_prefix = sub_view.starts_with_seq(&["the", "equipped", "monster"])
            || sub_view.starts_with_seq(&["a", "monster", "equipped", "with", "this", "card"]);
        let coordinates_self_and_linked = sub.is_linked_target_protection
            && (main_tail_view.starts_with_seq(&["this", "card", "and"])
                || main_tail_view.starts_with_seq(&["this", "linked", "card"])
                || main_tail_view.starts_with_seq(&["this", "co-linked", "card"])
                || main_tail_view.starts_with_seq(&["this", "face-up", "card", "and"])
                || main_tail_view.has_any_seq(&[
                    &["this", "card", "and", "monsters", "it", "points", "to"],
                    &[
                        "this", "card", "and", "monsters", "this", "card", "points", "to",
                    ],
                    &[
                        "this", "linked", "card", "and", "monsters", "it", "points", "to",
                    ],
                    &[
                        "this",
                        "co-linked",
                        "card",
                        "and",
                        "monsters",
                        "it",
                        "points",
                        "to",
                    ],
                ]));
        let is_subject_dropped_self_protection = !is_activated
            && !sub.is_linked_target_protection
            && !sub.location_semantics.is_plural_field_group
            && !sub.location_semantics.is_anaphoric_object
            && !is_equip_subject_prefix
            && sub_chunk.subject.head_span.is_none()
            && (main_tail_view.starts_with_seq(&["cannot", "be"])
                || main_tail_view.starts_with_seq(&["can't", "be"])
                || main_tail_view.starts_with_seq(&["is", "unaffected"])
                || main_tail_view.starts_with_seq(&["unaffected", "by"]));
        let leading_cond_tokens =
            &sub_tokens[..(sub_chunk.main_start as usize).min(sub_tokens.len())];
        let leading_cond_view = ClauseTokenView::from_tokens(leading_cond_tokens);
        let is_leading_self_card_anaphora = !is_activated
            && !sub.is_linked_target_protection
            && !sub.location_semantics.is_plural_field_group
            && !is_equip_subject_prefix
            && sub_chunk.leading_conditions.len() == 1
            && !leading_cond_view.has_seq(&["equipped", "to"])
            && (leading_cond_view.starts_with_seq(&["while", "this", "card"])
                || leading_cond_view.starts_with_seq(&["while", "this", "face-up", "card"])
                || leading_cond_view.starts_with_seq(&["while", "this", "monster"]))
            && main_tail_view.has_any_seq(&[
                &["target", "it"],
                &["select", "it"],
                &["destroy", "it"],
                &["it", "cannot", "be"],
                &["it", "can't", "be"],
                &["it", "is", "unaffected"],
            ]);
        sub.is_self_card_protection = has_protection_flag
            && !main_tail_view.has_any_seq(&[&["except", "this"], &["other", "than", "this"]])
            && (coordinates_self_and_linked
                || is_subject_dropped_self_protection
                || is_leading_self_card_anaphora
                || (!sub.is_linked_target_protection
                    && (main_tail_view.starts_with_seq(&["this", "card"])
                        || main_tail_view.has_any_seq(&[
                            &["target", "this", "card"],
                            &["select", "this", "card"],
                            &["destroy", "this", "card"],
                            &["this", "card", "cannot", "be"],
                            &["this", "card", "is", "unaffected"],
                            &["this", "face-up", "card", "cannot", "be"],
                            &["this", "face-up", "card", "is", "unaffected"],
                            &["this", "link", "summoned", "card", "is", "unaffected"],
                        ])
                        || sub_chunk.subject.head_span.is_some_and(&np_is_this_card)
                        || sub_chunk
                            .predicates
                            .iter()
                            .flat_map(|p| p.object.iter())
                            .next()
                            .is_some_and(|obj| np_is_this_card(obj.span)))));
        sub.is_self_attack_target_immune = sub.is_attack_target_immune
            && !sub.is_linked_target_protection
            && !main_tail_view.has_any_seq(&[
                &["except", "this"],
                &["other", "monsters"],
                &["this", "card", "or"],
            ])
            && (sub.is_self_card_protection
                || main_tail_view.has_any_seq(&[
                    &["target", "this", "card", "for", "attacks"],
                    &["target", "this", "card", "for", "an", "attack"],
                    &["select", "this", "card", "as", "an", "attack", "target"],
                    &["this", "card", "cannot", "be", "attacked"],
                    &["this", "card", "cannot", "be", "targeted", "for", "attacks"],
                    &[
                        "this", "card", "cannot", "be", "targeted", "for", "an", "attack",
                    ],
                ]));
        let is_player_uncond_declare_attack = !has_filtered_declare_attack
            && main_tail_view.has_any_seq(&[
                &["you", "cannot", "declare", "attacks"],
                &["you", "cannot", "declare", "an", "attack"],
                &["your", "opponent", "cannot", "declare", "attacks"],
                &["your", "opponent", "cannot", "declare", "an", "attack"],
                &["neither", "player", "can", "declare", "attacks"],
                &["neither", "player", "can", "declare", "an", "attack"],
                &["they", "cannot", "declare", "attacks"],
                &["they", "cannot", "declare", "an", "attack"],
            ]);
        let is_activated_single_attack_shield = is_activated
            && sub.is_attack_target_immune
            && sub_view.has_any_seq(&[
                &["target", "this", "card", "for", "attacks"],
                &["target", "this", "card", "for", "an", "attack"],
                &["target", "those", "monsters", "for", "attacks"],
                &["target", "those", "monsters", "for", "an", "attack"],
                &["target", "that", "monster", "for", "attacks"],
                &["target", "that", "monster", "for", "an", "attack"],
                &["target", "the", "targeted", "monster", "for", "attacks"],
                &[
                    "target", "the", "targeted", "monster", "for", "an", "attack",
                ],
            ]);
        let has_quoted_subject_cannot_attack = sub_tokens.windows(3).any(|w| {
            !w[0].in_paren
                && !w[1].in_paren
                && !w[2].in_paren
                && w[0].tok == Token::Quoted
                && w[1].is_word("cannot")
                && w[2].is_word("attack")
        });
        sub.is_attack_lock = has_non_must_attack_lock || sub_view.has_seq(&["must", "attack"]);
        sub.is_field_wide_attack_lock = (sub.is_attack_target_immune
            && !sub.location_semantics.is_anaphoric_object
            && !is_activated_single_attack_shield
            && !is_equip_subject_prefix)
            || has_quoted_subject_cannot_attack
            || sub_view.has_any_seq(&[
                &["can", "only", "declare", "attacks", "with"],
                &["can", "only", "declare", "an", "attack", "with"],
                &["opponent's", "monsters", "can", "only", "target"],
                &["must", "target", "that", "monster", "for", "an", "attack"],
            ])
            || (sub_view.has_seq(&["or", "attack"])
                && sub_view.has_seq(&["during", "the", "turn", "you", "activate"]))
            || (sub_view.has_any_seq(&[
                &["you", "cannot"],
                &["your", "opponent", "cannot"],
                &["neither", "player", "can"],
            ]) && sub_view.has_any_seq(&[
                &["or", "declare", "an", "attack"],
                &["or", "declare", "attacks"],
            ]))
            || (!is_unfiltered_your_monsters_oath
                && sub_view.has_any_seq(&[
                    &["monsters", "you", "control", "cannot", "attack"],
                    &[
                        "monsters", "your", "opponent", "controls", "cannot", "attack",
                    ],
                    &["your", "monsters", "cannot", "attack"],
                    &["your", "other", "monsters", "cannot", "attack"],
                    &["other", "monsters", "cannot", "attack"],
                    &["other", "monsters", "you", "control", "cannot", "attack"],
                    &["opponent's", "monsters", "cannot", "attack"],
                    &["neither", "player", "can", "attack"],
                    &["opponent", "cannot", "attack"],
                    &["nor", "attack"],
                    &["cannot", "activate", "their", "effects", "or", "attack"],
                    &["only", "this", "card", "can", "attack"],
                    &["only", "that", "monster", "can", "attack"],
                ]))
            || (main_tail_view.has_seq(&["you", "control", "cannot", "attack"])
                && !sub.location_semantics.is_anaphoric_object
                && !main_tail_view.starts_with_seq(&["this", "card"])
                && !main_tail_view.has_any_seq(&[
                    &["this", "card", "you", "control"],
                    &["this", "card", "cannot", "attack"],
                    &["that", "monster", "cannot", "attack"],
                    &["that", "target", "cannot", "attack"],
                ]))
            || (has_filtered_declare_attack
                && sub_view.has_any_seq(&[
                    &["neither", "player", "can", "declare", "attacks"],
                    &["neither", "player", "can", "declare", "an", "attack"],
                    &["your", "opponent", "cannot", "declare", "attacks"],
                    &["your", "opponent", "cannot", "declare", "an", "attack"],
                    &["you", "cannot", "declare", "attacks"],
                    &["you", "cannot", "declare", "an", "attack"],
                    &["nor", "declare", "an", "attack"],
                    &["nor", "declare", "attacks"],
                ]))
            || (!is_activated
                && sub_view.starts_with_seq(&["while"])
                && sub_view.has_any_seq(&[
                    &["your", "opponent", "cannot", "declare", "an", "attack"],
                    &["your", "opponent", "cannot", "declare", "attacks"],
                ]))
            || (sub_view.has_seq(&["cannot", "declare", "an", "attack", "during"])
                && sub_view.has_seq(&["next", "turn"]))
            || sub_tokens.windows(2).enumerate().any(|(must_idx, w)| {
                if w[0].in_paren
                    || w[1].in_paren
                    || !w[0].is_word("must")
                    || !w[1].is_word("attack")
                {
                    return false;
                }
                let mut subj_start = (sub_chunk.main_start as usize).min(must_idx);
                if let Some(split_pos) = sub_tokens[subj_start..must_idx].iter().rposition(|t| {
                    !t.in_paren && (t.is_word("but") || matches!(t.tok, Token::Conjunction(_)))
                }) {
                    subj_start += split_pos + 1;
                }
                let subj_tokens = &sub_tokens[subj_start..must_idx];
                if subj_tokens.is_empty() {
                    return false;
                }
                let subj_view = ClauseTokenView::from_tokens(subj_tokens);
                if subj_view.has_any_seq(&[
                    &["this", "card"],
                    &["this", "monster"],
                    &["that", "monster"],
                    &["that", "target"],
                    &["those", "monsters"],
                    &["these", "monsters"],
                    &["equipped", "monster"],
                ]) {
                    return false;
                }
                // Reject anaphoric single/bound subjects immediately preceding `"must attack"`
                // or opening the main subject (e.g. `"it must attack all monsters your opponent controls"`,
                // `"they cannot ... and must attack"`), while still allowing relative `"they control"`
                // inside plural subjects (`"each monster they control must attack"`).
                let first_non_paren = subj_tokens
                    .iter()
                    .find(|t| !t.in_paren && !matches!(t.tok, Token::Comma));
                let last_non_paren = subj_tokens
                    .iter()
                    .rev()
                    .find(|t| !t.in_paren && !matches!(t.tok, Token::Comma));
                if first_non_paren.is_some_and(|t| t.is_any_word(&["it", "they"]))
                    || last_non_paren.is_some_and(|t| t.is_any_word(&["it", "they"]))
                {
                    return false;
                }
                subj_view.has_seq(&["each", "monster"])
                    || subj_tokens.iter().enumerate().any(|(si, st)| {
                        if st.in_paren || !st.is_word("monsters") {
                            return false;
                        }
                        let win_start = si.saturating_sub(3);
                        !subj_tokens[win_start..si]
                            .iter()
                            .enumerate()
                            .any(|(offset, pt)| {
                                if pt.in_paren {
                                    return false;
                                }
                                let abs_idx = win_start + offset;
                                let is_stat_num = (matches!(pt.tok, Token::Number(_))
                                    || pt.is_any_word(&["1", "2"]))
                                    && abs_idx > 0
                                    && {
                                        let prev = &subj_tokens[abs_idx - 1];
                                        !prev.in_paren
                                            && (matches!(
                                                prev.tok,
                                                Token::LevelRankLinkKw(_) | Token::StatKw(_)
                                            ) || prev.is_any_word(&[
                                                "level", "rank", "link", "scale", "atk", "def",
                                                "rating",
                                            ]))
                                    };
                                if is_stat_num {
                                    return false;
                                }
                                pt.is_any_word(&[
                                    "that", "those", "these", "both", "1", "2", "a", "an",
                                ]) || matches!(pt.tok, Token::Number(_))
                            })
                    })
            })
            || (sub_view.has_seq(&["can", "only", "attack"])
                && !sub.location_semantics.is_anaphoric_object
                && !sub_view.has_any_seq(&[
                    &["it", "can", "only", "attack"],
                    &["this", "card", "can", "only", "attack"],
                    &["that", "monster", "can", "only", "attack"],
                ]))
            || (has_non_must_attack_lock
                && !is_unfiltered_your_monsters_oath
                && !is_player_uncond_declare_attack
                && !has_ss_then_but_drawback
                && !is_activated_single_attack_shield
                && main_tail_view.has_word("monsters")
                && (main_tail_view.starts_with_seq(&["monsters"])
                    || !sub.location_semantics.is_anaphoric_object)
                && !sub_view.starts_with_seq(&["cannot", "attack"])
                && !sub_view.has_any_seq(&[
                    &["it", "cannot", "attack"],
                    &["they", "cannot", "attack"],
                    &["this", "card", "cannot", "attack"],
                    &["this", "card", "can", "only", "attack"],
                    &["it", "can", "only", "attack"],
                    &["that", "monster", "can", "only", "attack"],
                    &["that", "face-up"],
                    &["that", "monster", "cannot", "attack"],
                    &["that", "target", "cannot", "attack"],
                    &["those", "monsters", "cannot", "attack"],
                    &["these", "monsters", "cannot", "attack"],
                    &["these", "2", "monsters", "cannot", "attack"],
                    &["both", "monsters", "cannot", "attack"],
                ]));
        sub.is_optional_you_can_negate = sub_view.has_seq(&["you", "can", "negate"]);
        sub.is_battle_destroyed_negate = sub_view.has_seq(&["destroyed", "by", "battle"])
            && sub_view.has_verb(ActionVerbToken::Negate);
        sub.equips_self = sub_view.has_any_seq(&[
            &["equip", "this", "card"],
            &["equip", "this", "monster"],
            &["equip", "it", "with", "this"],
            &["equip", "that", "target", "with", "this"],
        ]);
        sub.is_defense_attack = sub_view.has_any_seq(&[
            &["attack", "while", "in", "face-up", "defense", "position"],
            &["attack", "while", "in", "defense", "position"],
        ]);
        sub.is_optional_you_can_change = sub_view.has_seq(&["you", "can", "change"]);
        sub.is_each_monster_count_prot = sub.is_mutual_or_count_battle_prot
            && sub_view.has_seq(&["first", "time", "each"])
            && sub_view.has_seq(&["would", "be", "destroyed"]);
        sub.is_battle_damage_calc_stat_aura = (!is_activated
            && (sub_view.has_seq(&["during", "damage", "calculation"])
                || sub_view.has_seq(&["during", "the", "damage", "step"]))
            && (sub_view.has_word("battles")
                || sub_view.has_word("attacks")
                || sub_view.has_word("attacked"))
            && sub_view.has_any_word(&[
                "gains", "gain", "loses", "lose", "becomes", "become", "doubled", "halved",
            ]))
            || (sub_view.has_seq(&["during", "damage", "calculation", "only"])
                && (sub_view.has_word("battles") || sub_view.has_seq(&["attack", "this", "turn"]))
                && sub_view.has_any_word(&[
                    "gains", "gain", "loses", "lose", "becomes", "become", "doubled", "halved",
                ]))
            || (sub_view.has_word("apply")
                && sub_view.has_any_seq(&[
                    &["each", "card's", "def", "for", "damage", "calculation"],
                    &["each", "monster's", "def", "for", "damage", "calculation"],
                    &["each", "card's", "atk", "for", "damage", "calculation"],
                    &["each", "monster's", "atk", "for", "damage", "calculation"],
                ]))
            || (sub_view.has_seq(&["battles", "an", "opponent's", "monster"])
                && (sub_view.has_seq(&["effects", "are", "negated"])
                    || sub_view.has_seq(&["has", "its", "effects", "negated"]))
                && sub_view.has_any_seq(&[
                    &["during", "the", "damage", "step"],
                    &["until", "the", "end", "of", "the", "damage", "step"],
                    &["until", "the", "end", "of", "this", "turn"],
                ]));
        let is_effectively_activated =
            is_activated && !cond.is_some_and(|c| c.is_bullet_label_only && cost.is_none());
        sub.is_continuous_battle_rule_aura = !is_effectively_activated
            && (sub_view.has_seq(&["cannot", "destroy", "monsters", "by", "battle"])
                || (res_view.has_seq(&["battles", "an", "opponent's", "monster"])
                    && res_view.has_word("cannot")
                    && sub_view.has_any_seq(&[
                        &["effects", "are", "negated"],
                        &["has", "its", "effects", "negated"],
                    ]))
                || (sub_view.has_seq(&["additional", "attack", "each", "battle", "phase"])
                    && !sub_view.has_seq(&["this", "turn"]))
                || (sub_view.has_seq(&["you", "cannot", "declare", "an", "attack"])
                    && !sub_view.has_any_seq(&[
                        &["the", "turn", "you", "activate"],
                        &["the", "turn", "this"],
                        &["during", "the", "turn"],
                    ])));
        let is_continuous_monster_treatment_rule = (sub_view.has_word("becomes")
            && sub_view.has_seq(&["effect", "monster"]))
            || (sub_view.has_seq(&["equipped", "monster"]) && sub_view.has_seq(&["treated", "as"]))
            || (sub_view.has_seq(&["are", "treated", "as"])
                && sub_view.has_any_seq(&[&["fusion", "material"], &["fusion", "materials"]]))
            || sub_view.has_seq(&["in", "addition", "to", "your", "pendulum", "summon"])
            || (sub_view.has_verb(ActionVerbToken::Negate)
                && ((sub_view.has_seq(&["targets", "this", "card"])
                    && sub_view.has_word("spell"))
                    || sub_view.has_seq(&["effects", "that", "target", "this", "card"])));
        sub.is_continuous_field_modifier_aura =
            !is_effectively_activated && is_continuous_monster_treatment_rule;
        sub.is_continuous_equip_subject_rule = !is_effectively_activated
            && (sub_view.starts_with_seq(&["the", "equipped", "monster"])
                || sub_view.starts_with_seq(&["the", "equipped", "monster's"])
                || sub_view.starts_with_seq(&["a", "monster", "equipped", "with", "this", "card"]));
        sub.starts_with_anaphoric_it_subject = !is_effectively_activated
            && sub_tokens
                .iter()
                .find(|t| !t.in_paren)
                .is_some_and(|t| t.is_word("it"));
        sub.is_extra_link_material_aura = !is_effectively_activated
            && sub_view.has_seq(&["you", "can", "also", "use"])
            && !sub_view.has_word("fusion")
            && ((sub_view.has_seq(&["spell", "&", "trap", "zone"])
                && (sub_view.has_any_seq(&[
                    &["as", "link", "material"],
                    &["for", "its", "link", "summon"],
                    &["for", "a", "link", "summon"],
                ]) || res_view.has_seq(&["link", "summon"])))
                || sub_view.has_seq(&["equip", "spells", "you", "control"]));
        sub.is_dynamic_stat_scaling = sub_view.has_seq(&["for", "each"])
            && sub_view.has_any_word(&["atk", "def", "atk/def"])
            && sub_view.has_any_word(&["gain", "gains", "lose", "loses"]);
        sub.has_inline_equip_stat_grant = sub_view.has_any_seq(&[
            &["as", "an", "equip", "spell"],
            &["as", "a", "face-down", "equip", "spell"],
            &["as", "a", "face-up", "equip", "spell"],
            &["as", "equip", "spells"],
            &["as", "an", "equip", "card"],
            &["as", "a", "face-down", "equip", "card"],
            &["as", "a", "face-up", "equip", "card"],
            &["as", "equip", "cards"],
        ]) && sub_view.has_any_seq(&[
            &["that", "gives"],
            &["that", "each", "give"],
            &["that", "grants"],
            &["that", "makes"],
            &["that", "gains"],
            &["whose", "effect", "makes"],
            &["with", "the", "following", "effect"],
            &["with", "the", "following", "effects"],
            &["with", "this", "effect"],
            &["with", "these", "effects"],
        ]);
        sub.is_hand_reveal_aura = sub_view.has_any_seq(&[
            &["keep", "your", "hand", "revealed"],
            &["keep", "their", "hand", "revealed"],
            &["keep", "their", "hands", "revealed"],
            &["play", "with", "your", "hand", "revealed"],
            &["play", "with", "their", "hand", "revealed"],
            &["plays", "with", "their", "hand", "revealed"],
            &["play", "with", "their", "hands", "revealed"],
            &["plays", "with", "their", "hands", "revealed"],
            &["show", "their", "opponent", "their", "hand"],
            &["shows", "their", "opponent", "their", "hand"],
            &["show", "their", "hand", "to", "their", "opponent"],
            &["shows", "their", "hand", "to", "their", "opponent"],
            &["must", "remain", "revealed"],
        ]);
        if sub.is_hand_reveal_aura {
            let has_explicit_self_hand = sub_view.has_any_seq(&[
                &["keep", "your", "hand", "revealed"],
                &["play", "with", "your", "hand", "revealed"],
                &["your", "hand", "revealed"],
                &["you", "must", "keep", "your", "hand"],
            ]);
            let has_explicit_opp_hand = sub_view.has_any_word(&["opponent", "opponent's"]);
            let has_both_hands = sub_view.has_any_seq(&[
                &["both", "players"],
                &["each", "player"],
                &["their", "hands", "revealed"],
            ]) || (!has_explicit_self_hand
                && !has_explicit_opp_hand
                && sub_view.has_seq(&["must", "remain", "revealed"]));
            if has_both_hands {
                sub.location_semantics.actor = ClauseActor::Both;
            }
        }
        sub.is_field_group_destruction_replacement = slice_destruction_replacement_protasis(
            sub_tokens,
        )
        .is_some_and(|(protasis_start, would_idx)| {
            destruction_replacement_protasis_is_field_group(&sub_tokens[protasis_start..would_idx])
        });
        sub.is_continuation_if_you_do = sub_view.starts_with_seq(&["if", "you", "do"])
            || sub_view.starts_with_seq(&["if", "you", "did"]);
        sub.is_resolve_negate_trigger = (sub_view.has_word("first")
            && (sub_view.has_verb(ActionVerbToken::Negate) || sub_view.has_word("negated"))
            && sub_view.has_any_seq(&[
                &["that", "resolves"],
                &["effect", "resolves"],
                &["card", "resolves"],
            ]))
            || sub_view.has_seq(&["negate", "the", "activated", "effect"])
            || (sub_view.has_seq(&["during", "the", "battle", "phase", "only"])
                && sub_view.has_word("negated")
                && !sub_view.has_word("cannot"));
        sub.is_optional_you_can_treat = sub_view.has_any_seq(&[
            &["you", "can", "treat"],
            &["can", "treat", "it", "as"],
            &["can", "be", "treated", "as", "a", "tuner"],
            &["can", "be", "treated", "as", "a", "non-tuner"],
        ]);
        sub.is_non_tuner_material_aura = !is_activated
            && !main_has_cannot
            && (sub_view.has_seq(&["synchro", "material"])
                || sub_view.has_seq(&["synchro", "summon"]))
            && sub_view.has_seq(&["as", "a", "non-tuner"])
            && (sub_view.has_self_ref() || sub_view.has_seq(&["you", "control"]))
            && !sub_view.has_any_zone(&[DuelZone::Hand, DuelZone::GY, DuelZone::Banished]);
        sub.is_fusion_substitute_aura = !is_activated
            && !main_has_cannot
            && !sub.location_semantics.has_event_trigger_if_prefix
            && sub_view.has_any_seq(&[
                &["substitute", "for", "any", "1", "fusion"],
                &["substitute", "this", "card", "for", "any", "1", "fusion"],
                &["substitute", "it", "for", "any", "1", "fusion"],
            ]);
        sub.is_field_piercing_aura = !main_has_cannot
            && sub_view.has_word("piercing")
            && !sub_view.has_seq(&["if", "this", "card", "attacks"])
            && (sub_view.has_seq(&["monster", "you", "control", "attacks"])
                || sub_view.has_seq(&["monsters", "you", "control", "attacks"])
                || sub_view.has_seq(&["if", "your", "monster", "attacks"])
                || (sub_view.has_seq(&["if", "your"])
                    && sub_view.has_seq(&["monster", "attacks"])));
        sub.is_max_field_limit_floodgate = !is_activated
            && ((sub_view.has_seq(&["maximum", "number", "of", "cards"])
                && sub_view.has_seq(&["on", "the", "field"]))
                || sub_view.has_any_seq(&[
                    &[
                        "each", "player", "can", "only", "control", "1", "monster", "of", "each",
                    ],
                    &["neither", "player", "can", "control", "more", "than"],
                ]));
        sub.is_physical_zone_lock = !is_activated
            && sub_view.has_any_seq(&[
                &["unused", "zones", "in", "this", "card's", "column"],
                &["unused", "zone", "in", "this", "card's", "column"],
                &["monster", "card", "zones", "cannot", "be", "used"],
                &["main", "monster", "zones", "cannot", "be", "used"],
                &["monster", "zones", "cannot", "be", "used"],
                &["spell", "&", "trap", "zones", "cannot", "be", "used"],
                &["must", "use", "their", "leftmost"],
                &["must", "use", "their", "rightmost"],
            ]);
        let has_zone_cannot_be_used = sub_tokens.windows(3).enumerate().any(|(ci, w)| {
            if w[0].in_paren
                || w[1].in_paren
                || w[2].in_paren
                || !w[0].is_any_word(&["cannot", "can't"])
                || !w[1].is_word("be")
                || !w[2].is_word("used")
            {
                return false;
            }
            let after_used = &sub_tokens[ci + 3..];
            let followed_by_material = after_used
                .iter()
                .filter(|t| !t.in_paren)
                .take(4)
                .any(|t| t.is_any_word(&["material", "materials", "tribute"]));
            if followed_by_material {
                return false;
            }
            sub_tokens[..ci].iter().any(|t| {
                !t.in_paren
                    && (matches!(
                        t.tok,
                        Token::Zone(DuelZone::MonsterZone | DuelZone::SpellTrapZone)
                    ) || t.is_any_word(&["zone", "zones"]))
            })
        });
        sub.is_visual_zone_lock = sub.is_physical_zone_lock || has_zone_cannot_be_used;
        sub.has_lingering_zone_negate = sub_view.has_any_seq(&[
            &["cards", "in", "your", "pendulum", "zones", "are", "negated"],
            &["cards", "in", "the", "pendulum", "zones", "are", "negated"],
            &["cards", "in", "your", "pendulum", "zone", "are", "negated"],
            &["effects", "in", "this", "column", "are", "negated"],
            &[
                "effects", "in", "this", "card's", "column", "are", "negated",
            ],
            &["effects", "in", "that", "column", "are", "negated"],
        ]) || (sub_view.has_any_seq(&[
            &["in", "this", "column"],
            &["in", "this", "card's", "column"],
            &["in", "that", "column"],
        ]) && ((sub_view.has_word("negated")
            && sub_view.has_any_word(&["spell", "trap"]))
            || (!is_activated && sub_view.has_verb(ActionVerbToken::Negate))));
        sub.is_summon_lock = sub_has_cannot
            && (sub_view.has_verb(ActionVerbToken::SpecialSummon)
                || sub_view.has_verb(ActionVerbToken::NormalSummon)
                || sub_view.has_verb(ActionVerbToken::ExtraSummon)
                || sub_view.has_any_word(&["summon", "summoned"]));
        let is_anaphoric_that_battle_or_negate_followup = is_single_that_battle_prot
            || (!is_activated
                && (sub_view.starts_with_seq(&["their", "effects", "are", "negated"])
                    || sub_view.starts_with_seq(&["its", "effects", "are", "negated"])
                    || sub_view.starts_with_seq(&["negate", "their", "effects"])
                    || sub_view.starts_with_seq(&["negate", "its", "effects"])
                    || (sub_view.starts_with_seq(&["that", "monster's", "effects"])
                        && sub_view.has_word("negated"))));
        if is_anaphoric_that_battle_or_negate_followup {
            sub.is_resolve_negate_trigger = true;
        }
        let off_field_activation_scope = sub_view.has_any_seq(&[
            &["in", "the", "gy"],
            &["in", "your", "gy"],
            &["in", "their", "gy"],
            &["in", "either", "gy"],
            &["in", "the", "graveyard"],
            &["in", "your", "hand"],
            &["in", "the", "hand"],
            &["in", "their", "hand"],
            &["from", "the", "hand"],
            &["from", "your", "hand"],
            &["that", "are", "banished"],
            &["in", "response", "to"],
            &["this", "turn"],
            &["for", "the", "rest", "of", "this", "turn"],
            &["those", "monsters'"],
            &["that", "monster's"],
        ]) && !sub_view
            .has_seq(&["special", "summoned", "from", "your", "hand"])
            && !sub_view.has_seq(&["special", "summoned", "from", "the", "hand"]);
        let is_xyz_material_summon_lock = sub.is_summon_lock
            && sub_view.has_seq(&["xyz", "summon"])
            && ((sub_view.has_word("using")
                && (sub_view.has_seq(&["as", "xyz", "material"])
                    || sub_view.has_seq(&["as", "xyz", "materials"])
                    || sub_view.has_seq(&["as", "material"])
                    || sub_view.has_seq(&["as", "materials"])))
                || (sub_view.has_seq(&["uses", "only"])
                    && (sub_view.has_seq(&["as", "material"])
                        || sub_view.has_seq(&["as", "materials"]))));
        sub.is_field_activation_lock = (sub_has_cannot || sub_view.has_seq(&["nor", "activate"]))
            && !sub.is_unrespondable
            && !sub.is_negation_immune
            && !sub_view.has_any_seq(&[&["those", "monsters'"], &["that", "monster's"]])
            && (is_xyz_material_summon_lock
                || sub_view.has_any_seq(&[
                    &["nor", "activate", "the", "pendulum", "effect"],
                    &["cannot", "activate", "the", "pendulum", "effect"],
                    &["cannot", "activate", "pendulum", "effects"],
                ])
                || sub_view.has_any_seq(&[
                    &[
                        "cannot", "activate", "the", "effects", "of", "monsters", "on", "the",
                        "field",
                    ],
                    &[
                        "cannot", "activate", "monster", "effects", "on", "the", "field",
                    ],
                    &[
                        "cannot", "activate", "effects", "of", "monsters", "on", "the", "field",
                    ],
                    &["in", "your", "pendulum", "zones", "cannot", "activate"],
                    &["in", "the", "pendulum", "zones", "cannot", "activate"],
                    &["on", "the", "field", "cannot", "activate"],
                    &[
                        "cards", "your", "opponent", "controls", "cannot", "activate",
                    ],
                ])
                || (main_tail_view.has_seq(&[
                    "neither", "player", "can", "activate", "the", "effects", "of",
                ]) && (main_tail_view.has_seq(&["on", "the", "field"])
                    || main_tail_view.has_seq(&["that", "point", "to", "this", "card"])
                    || main_tail_view.has_seq(&["this", "card", "points", "to"])))
                || (!is_activated
                    && sub_view.has_word("while")
                    && sub_view.has_seq(&["on", "the", "field"])
                    && main_tail_view.has_any_seq(&[
                        &["cannot", "activate", "the", "effects", "of", "monsters"],
                        &["cannot", "activate", "effects", "of", "monsters"],
                    ])
                    && main_tail_view.has_seq(&["summoned", "that", "turn"]))
                || (!is_activated
                    && !off_field_activation_scope
                    && main_tail_view.has_any_seq(&[
                        &["cannot", "activate", "the", "effects", "of"],
                        &["cannot", "activate", "the", "effect", "of"],
                        &["cannot", "activate", "effects", "of"],
                    ])
                    && main_tail_view.has_any_seq(&[
                        &["on", "the", "field"],
                        &["you", "control"],
                        &["opponent", "controls"],
                        &["face-up"],
                        &["face-down"],
                        &["attack", "position"],
                        &["defense", "position"],
                        &["your", "monsters"],
                        &["opponent's", "monsters"],
                        &["monster", "zone"],
                        &["pendulum", "zone"],
                        &["same", "column"],
                    ])
                    && sub_tokens.iter().any(|t| {
                        !t.in_paren && t.tok == Token::HeadCategory(HeadCategory::Monster)
                    }))
                || (!sub_view.has_any_seq(&[
                    &["in", "the", "gy"],
                    &["in", "your", "gy"],
                    &["in", "their", "gy"],
                    &["in", "either", "gy"],
                    &["in", "the", "graveyard"],
                    &["in", "your", "hand"],
                    &["in", "the", "hand"],
                    &["in", "their", "hand"],
                    &["in", "response", "to"],
                ]) && main_tail_view.has_any_seq(&[
                    &["cannot", "activate", "the", "effects", "of"],
                    &["cannot", "activate", "the", "effect", "of"],
                    &["cannot", "activate", "effects", "of"],
                ]) && main_tail_view.has_any_seq(&[
                    &["special", "summoned", "from"],
                    &["special", "summoned", "monster"],
                    &["special", "summoned", "monsters"],
                ]))
                || ((sub_view.has_seq(&["cannot", "activate"])
                    || sub_view.has_seq(&["neither", "player", "can", "activate"]))
                    && (sub.location_semantics.explicit_prohibition_zones_mask
                        & (crate::types::duel_zone_mask_bit(DuelZone::Field)
                            | crate::types::duel_zone_mask_bit(DuelZone::MonsterZone)
                            | crate::types::duel_zone_mask_bit(DuelZone::SpellTrapZone)))
                        != 0));
        sub.references_prior_effect = sub_view.has_any_seq(&[
            &["by", "this", "effect"],
            &["with", "this", "effect"],
            &["this", "token"],
            &["this", "token's"],
            &["these", "tokens"],
            &["these", "tokens'"],
            &["this", "damage"],
            &["if", "you", "call", "it", "right"],
            &["if", "you", "call", "it", "wrong"],
        ]);
        sub.is_damage_prevention = (sub_view.has_any_seq(&[
            &["no", "battle", "damage"],
            &["no", "effect", "damage"],
            &["takes", "no", "damage"],
            &["take", "no", "damage"],
            &["takes", "no", "battle", "damage"],
            &["takes", "no", "effect", "damage"],
            &["take", "no", "battle", "damage"],
            &["take", "no", "effect", "damage"],
            &["0", "battle", "damage"],
            &["reduce", "the", "battle", "damage"],
            &["battle", "damage", "you", "take", "from"],
        ]) && sub_view
            .has_any_word(&["no", "0", "half", "halved", "becomes", "reduce", "reduced"]))
            || (sub_view.has_word("damage")
                && sub_view.has_any_seq(&[
                    &["neither", "player", "takes", "any"],
                    &["cannot", "take", "battle", "damage"],
                    &["cannot", "take", "effect", "damage"],
                    &["prevent", "all", "battle", "damage"],
                ]));
        sub.is_damage_prevention_self_battle = sub.is_damage_prevention
            && sub_view.has_any_seq(&[
                &["battles", "involving", "this"],
                &["attacks", "involving", "this"],
                &["battle", "involving", "this"],
                &["attack", "involving", "this"],
            ]);
        sub.is_damage_prevention_player_effect = sub.is_damage_prevention
            && ((!sub_view.has_word("battle") && sub_view.has_seq(&["effect", "damage"]))
                || sub_view.has_seq(&["battle", "or", "effect", "damage"]));
        sub.is_piercing = !sub_view.has_seq(&["cannot", "inflict", "piercing"])
            && (sub_view.has_word("piercing")
                || sub_view.has_seq(&["inflict", "the", "difference", "as", "battle", "damage"]));
        let direct_atk_pos = sub_tokens.iter().enumerate().find_map(|(idx, t)| {
            (!t.in_paren && t.is_any_word(&["directly", "direct"])).then_some(idx)
        });
        sub.is_direct_attack = direct_atk_pos
            .is_some_and(|idx| !crate::visualizer::is_negated_token_window(sub_tokens, idx))
            && sub_view.has_any_seq(&[
                &["attack", "directly"],
                &["attacks", "directly"],
                &["attack", "your", "opponent", "directly"],
                &["opponent's", "life", "points", "directly"],
                &["opponent's", "lp", "directly"],
                &["direct", "attack"],
                &["direct", "attacks"],
            ]);
        sub.is_multi_attack = !sub_view.has_any_seq(&[
            &["cannot", "make", "a", "second", "attack"],
            &["cannot", "attack", "twice"],
        ]) && (sub_view.has_any_seq(&[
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
        ]) || (sub_view.has_any_word(&["attack", "attacks"])
            && sub_view.has_seq(&["once", "again"])));
        sub.is_extra_attack_on_monsters = sub.is_multi_attack
            && sub_view.has_any_seq(&[
                &["attacks", "on", "monsters"],
                &["attack", "on", "monsters"],
            ]);
        sub.is_material_granted_effect = !is_activated
            && crate::chunker::is_affirmative_material_granted_effect(sub_tokens, &sub_chunk);
        sub.is_always_on_code_alias = !is_activated
            && sub.location_semantics.while_presence_zones_mask == 0
            && sub_view.has_any_seq(&[
                &["name", "is", "also", "treated", "as"],
                &["name", "is", "always", "treated", "as"],
            ]);
        sub.excludes_damage_step =
            view_excludes_damage_step(&ClauseTokenView::from_tokens_with_parens(sub_tokens));
        let has_active_resolved_normal_summon_verb =
            sub_tokens.iter().enumerate().any(|(idx, t)| {
                if t.in_paren
                    || t.tok != Token::ActionVerb(ActionVerbToken::NormalSummon)
                    || crate::visualizer::is_negated_token_window(sub_tokens, idx)
                    || crate::visualizer::is_passive_summon_noun(sub_tokens, idx)
                {
                    return false;
                }
                // Reject nominal/prepositional references like `"for this card's Tribute Summon"`,
                // `"for its Tribute Summon"`, `"for a Tribute Summon"`, `"by Tributing"` (`B3-09`).
                let prev = idx.checked_sub(1).and_then(|pi| sub_tokens.get(pi));
                if prev.is_some_and(|p| {
                    p.is_any_word(&[
                        "for", "of", "from", "with", "as", "by", "after", "before", "during",
                        "its", "their", "this", "that", "a", "an", "the",
                    ]) || p.slice.ends_with("'s")
                        || p.slice.ends_with("s'")
                }) {
                    let is_conduct_or_perform = idx >= 2
                        && sub_tokens[idx - 2].is_any_word(&["conduct", "perform"])
                        && prev.is_some_and(|p| p.is_any_word(&["a", "the", "1"]));
                    if !is_conduct_or_perform {
                        return false;
                    }
                }
                // Also reject when governed by `"for ..."` within a short NP window (e.g.
                // `"for this card's Tribute Summon"`).
                let lookback_start = idx.saturating_sub(5);
                let governed_by_for = sub_tokens[lookback_start..idx]
                    .iter()
                    .any(|pt| !pt.in_paren && pt.is_any_word(&["for", "tributed"]))
                    && !sub_tokens[lookback_start..idx].iter().any(|pt| {
                        !pt.in_paren
                            && matches!(
                                pt.tok,
                                Token::Comma
                                    | Token::Semicolon
                                    | Token::Colon
                                    | Token::Conjunction(_)
                            )
                    });
                !governed_by_for
            });
        let is_effect_resolved_normal_summon = (is_activated
            || sub_view.has_seq(&["immediately", "after", "this", "effect", "resolves"]))
            && has_active_resolved_normal_summon_verb
            && !sub_view.has_any_seq(&[
                &["when", "this", "card", "is", "normal"],
                &["when", "this", "card", "is", "tribute"],
                &["if", "this", "card", "is", "normal"],
                &["if", "this", "card", "is", "tribute"],
                &["if", "you", "tribute", "summon"],
                &["if", "you", "normal", "summon"],
                &["when", "you", "tribute", "summon"],
                &["when", "you", "normal", "summon"],
                &["without", "tributing"],
                &["to", "have", "it", "become"],
                &["for", "a", "tribute", "summon"],
                &["for", "the", "tribute", "summon"],
                &["for", "this", "card's", "tribute", "summon"],
                &["for", "its", "tribute", "summon"],
                &["by", "tributing"],
                &["this", "tribute", "summoned"],
                &["this", "normal", "summoned"],
                &["a", "tribute", "summoned"],
                &["a", "tribute", "summon"],
            ]);
        sub.is_extra_normal_summon = !main_has_cannot
            && (sub_view.has_any_seq(&[
                &["in", "addition", "to", "your", "normal"],
                &["in", "addition", "to", "their", "normal"],
                &["additional", "normal", "summon"],
                &["normal", "summon", "1", "more"],
                &["conduct", "2", "normal", "summons"],
                &["conduct", "up", "to", "2", "normal", "summons"],
                &["up", "to", "2", "normal", "summons"],
                &["up", "to", "3", "normal", "summons"],
            ]) || is_effect_resolved_normal_summon);
        let main_pred_tokens = &sub_tokens[(sub_chunk.main_start as usize).min(sub_tokens.len())..];
        let is_fusion_material_permission = sub_view.has_word("can")
            && sub_view.has_word("use")
            && !sub_view.has_seq(&["can", "only"])
            && sub_view.has_any_seq(&[
                &["as", "fusion", "material"],
                &["as", "fusion", "materials"],
            ])
            && !main_pred_tokens.iter().any(|t| {
                !t.in_paren
                    && (t.tok == Token::YouCanOnly
                        || matches!(
                            t.tok,
                            Token::ActionVerb(
                                ActionVerbToken::ExtraSummon | ActionVerbToken::SpecialSummon
                            )
                        ))
            });
        let is_xyz_level_treatment = !main_has_cannot
            && !sub_has_cannot
            && (sub_view.has_seq(&["xyz", "summon"]) || sub_view.has_seq(&["xyz", "summoning"]))
            && sub_view.has_word("treat")
            && sub_view.has_word("as")
            && sub_tokens
                .iter()
                .any(|t| !t.in_paren && matches!(t.tok, Token::LevelRankLinkKw(_)));
        sub.is_xyz_level_treatment = is_xyz_level_treatment;
        sub.is_material_extension = !main_has_cannot
            && !sub_has_cannot
            && (is_fusion_material_permission
                || is_xyz_level_treatment
                || (sub_view.has_word("can")
                    && sub_view.has_word("use")
                    && !sub_view.has_seq(&["can", "only"])
                    && sub_view.has_any_seq(&[
                        &["as", "material"],
                        &["as", "the", "entire", "material"],
                        &["as", "link", "material"],
                        &["as", "synchro", "material"],
                        &["for", "its", "link", "summon"],
                        &["for", "a", "link", "summon"],
                    ]))
                || sub_view.has_any_seq(&[
                    &["can", "be", "used"],
                    &["discard", "monsters", "as", "material"],
                    &["discard", "1", "monster", "as", "material"],
                    &["used", "as", "material"],
                    &["used", "as", "synchro", "material"],
                    &["used", "as", "a", "synchro", "material"],
                    &["used", "as", "fusion", "material"],
                    &["used", "as", "xyz", "material"],
                    &["used", "as", "link", "material"],
                    &["as", "material", "to", "link", "summon"],
                    &["used", "for", "the", "xyz", "summon"],
                    &["used", "for", "an", "xyz", "summon"],
                    &["used", "for", "a", "synchro", "summon"],
                    &["used", "for", "a", "fusion", "summon"],
                    &["used", "for", "a", "ritual", "summon"],
                    &["used", "for", "a", "link", "summon"],
                    &["for", "the", "xyz", "summon"],
                    &["for", "an", "xyz", "summon"],
                    &["as", "a", "tuner"],
                    &["as", "a", "non-tuner"],
                    &["use", "monsters", "from", "your"],
                    &["use", "monsters", "in", "your"],
                    &["use", "1", "monster", "your", "opponent", "controls"],
                    &["use", "cards", "in", "your"],
                    &["also", "banish", "monsters", "from"],
                    &["substitute", "for", "any", "1", "fusion"],
                    &["substitute", "this", "card", "for", "any", "1"],
                    &["substitute", "it", "for", "any", "1"],
                    &["entire", "requirement"],
                    &["entire", "tribute"],
                    &["treated", "as", "2", "tributes"],
                ]));
        sub.ignores_summon_conditions = sub_view.has_any_seq(&[
            &["ignoring", "its", "summoning", "conditions"],
            &["ignoring", "their", "summoning", "conditions"],
            &["ignoring", "the", "summoning", "conditions"],
        ]);
        sub.is_hand_summon_rule_aura = !is_effectively_activated
            && sub_view.has_verb(ActionVerbToken::NormalSummon)
            && sub_view.has_any_seq(&[&["from", "their", "hand"], &["from", "the", "hand"]])
            && sub_view.has_seq(&["must", "tribute", "summon"]);
        sub.is_gy_summon_cost_aura = !is_effectively_activated
            && sub.is_summon_lock
            && (sub.location_semantics.explicit_prohibition_zones_mask
                & crate::types::duel_zone_mask_bit(DuelZone::GY))
                != 0
            && sub_view.has_word("unless")
            && sub_view.has_verb(ActionVerbToken::Tribute);
        sub.is_gy_replacement_redirect = (sub_view.has_any_seq(&[
            &["instead", "of", "going", "to"],
            &["instead", "of", "being", "sent", "to"],
        ]) && sub_view.has_zone(DuelZone::GY))
            || has_gy_to_hand_banish_redirect(sub_tokens, &sub_view)
            || has_active_instead_of_sending_to_gy(sub_tokens, &sub_view)
            || has_conditional_gy_send_redirect(sub_tokens, &sub_view, &sub_chunk, is_activated);
        sub.is_banish_prohibition = sub_view.has_any_seq(&[
            &["cannot", "banish"],
            &["can't", "banish"],
            &["cannot", "be", "banished"],
            &["can't", "be", "banished"],
            &["neither", "player", "can", "banish"],
        ]);
        sub.is_activation_prohibition = !sub.is_unrespondable
            && !sub.is_negation_immune
            && (sub_view.has_any_seq(&[
                &["cannot", "activate"],
                &["can't", "activate"],
                &["neither", "player", "can", "activate"],
                &["cannot", "be", "activated"],
                &["can't", "be", "activated"],
                &["must", "first", "be", "set"],
                &["both", "players", "must", "set"],
                &["nor", "activate"],
            ]) || (sub_has_cannot
                && sub_view.has_any_seq(&[&["or", "activate"], &["or", "be", "activated"]])));
        sub.is_zone_select_eligibility_rule = sub_view.has_any_seq(&[
            &["cannot", "select", "a", "zone"],
            &["cannot", "choose", "a", "zone"],
        ]);
        let (is_direct_summon, proh_item_class) = infer_prohibition_predicate_semantics(sub_tokens);
        sub.is_direct_summon_prohibition = is_direct_summon;
        sub.is_material_lock = sub_has_cannot
            && sub_view.has_any_seq(&[
                &["cannot", "be", "used", "as", "material"],
                &["cannot", "be", "used", "as", "a", "material"],
                &["cannot", "be", "used", "as", "fusion", "material"],
                &["cannot", "be", "used", "as", "synchro", "material"],
                &["cannot", "be", "used", "as", "xyz", "material"],
                &["cannot", "be", "used", "as", "link", "material"],
                &["cannot", "be", "used", "as", "a", "fusion", "material"],
                &["cannot", "be", "used", "as", "a", "synchro", "material"],
                &["cannot", "be", "used", "as", "an", "xyz", "material"],
                &["cannot", "be", "used", "as", "a", "link", "material"],
                &["or", "used", "as", "material"],
                &["nor", "used", "as", "material"],
                &["or", "used", "as", "fusion", "material"],
                &["or", "used", "as", "synchro", "material"],
                &["or", "used", "as", "xyz", "material"],
                &["or", "used", "as", "link", "material"],
                &["or", "used", "as", "a", "fusion", "material"],
                &["or", "used", "as", "a", "synchro", "material"],
                &["or", "used", "as", "an", "xyz", "material"],
                &["or", "used", "as", "a", "link", "material"],
                &["used", "as", "material", "for", "a", "fusion"],
                &["used", "as", "material", "for", "a", "synchro"],
                &["used", "as", "material", "for", "an", "xyz"],
                &["used", "as", "material", "for", "a", "link"],
                &["cannot", "use", "it", "as", "material"],
                &["cannot", "use", "this", "card", "as", "material"],
                &["cannot", "use", "that", "monster", "as", "material"],
                &["cannot", "use", "them", "as", "material"],
                &["cannot", "use", "them", "as", "materials"],
                &["nor", "use", "them", "as", "materials"],
                &["nor", "use", "them", "as", "material"],
                &["or", "use", "them", "as", "materials"],
                &["or", "use", "them", "as", "material"],
                &["use", "them", "as", "materials", "for"],
                &["use", "it", "as", "material"],
                &["use", "it", "as", "materials"],
            ]);
        sub.prohibition_item_class = proh_item_class;
        sub.selected_zone_count = extract_selected_zone_count(sub_tokens);

        let opponent_after_but = match sub_view
            .words()
            .iter()
            .position(|w| w.eq_ignore_ascii_case("but"))
        {
            Some(b_idx) => sub_view.words()[b_idx + 1..].iter().any(|w| {
                w.eq_ignore_ascii_case("opponent") || w.eq_ignore_ascii_case("opponent's")
            }),
            None => sub_view.has_any_word(&["opponent", "opponent's"]),
        };

        let has_anaphoric_self_negate_phrase = sub_view.has_any_seq(&[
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
        ]) && !(sub_view.has_seq(&["as", "well", "as"])
            && sub_view.has_any_seq(&[&["on", "the", "field"], &["same", "original", "name"]]));

        let has_but_negate_drawback =
            !opponent_after_but && sub_view.has_word("but") && has_anaphoric_self_negate_phrase;

        let has_opp_battle_dmg_drawback = sub_view.has_any_seq(&[
            &["battle", "damage", "your", "opponent", "takes"],
            &["damage", "your", "opponent", "takes"],
        ]) && sub_view
            .has_any_word(&["halved", "half", "0", "no"]);

        let is_self_negate_drawback_candidate = has_but_negate_drawback
            || (!opponent_after_but && has_anaphoric_self_negate_phrase)
            || has_opp_battle_dmg_drawback;

        if is_self_negate_drawback_candidate {
            sub.polarity = ClausePolarity::SelfSummonDrawback;
        } else if sub.is_unrespondable {
            sub.polarity = ClausePolarity::Unrespondable;
        } else if sub.is_unaffected
            || sub.is_target_immune
            || sub.is_destruction_immune
            || sub.is_battle_indestructible
            || sub.is_attack_target_immune
            || sub.is_damage_prevention
            || (sub.is_banish_immune && !sub.is_floodgate)
            || sub.is_unreleasable
            || sub.is_negation_immune
            || sub.is_control_switch_immune
        {
            sub.polarity = ClausePolarity::Protection;
        } else if sub.is_floodgate || sub.is_self_lock || main_has_cannot {
            let is_trailing_but_self_lock_drawback = !sub.is_floodgate
                && !sub_chunk.has_main_prohibition()
                && !sub_view.starts_with_seq(&["but"])
                && sub_chunk
                    .predicates
                    .first()
                    .is_some_and(|p| p.verb.polarity == crate::chunker::VerbPolarity::Affirmative)
                && sub_view.has_word("but")
                && (sub.is_self_lock
                    || sub_view.has_any_seq(&[
                        &["neither", "player", "can", "activate", "those"],
                        &["neither", "player", "can", "activate", "that"],
                        &["neither", "player", "can", "activate", "its"],
                        &["neither", "player", "can", "activate", "their"],
                        &["it", "cannot", "attack", "directly"],
                        &["they", "cannot", "attack", "directly"],
                        &["cannot", "change", "their", "battle", "position"],
                        &["cannot", "change", "their", "battle", "positions"],
                        &["cannot", "change", "its", "battle", "position"],
                    ]));
            let is_or_else_active_move = sub_view.has_seq(&["or", "else"])
                && sub_chunk
                    .predicates
                    .iter()
                    .any(|p| p.verb.polarity == crate::chunker::VerbPolarity::Affirmative);
            let is_unless_active_move = sub_tokens
                .iter()
                .position(|t| !t.in_paren && t.is_word("unless"))
                .is_some_and(|u_idx| {
                    let before_v = ClauseTokenView::from_tokens(&sub_tokens[..u_idx]);
                    let has_attack_or_self_summon_prohib = before_v.has_any_seq(&[
                        &["cannot", "declare", "an", "attack"],
                        &["cannot", "declare", "attacks"],
                        &["cannot", "attack"],
                        &["cannot", "be", "normal", "summoned"],
                        &["cannot", "be", "special", "summoned"],
                        &["cannot", "be", "tribute", "summoned"],
                        &["cannot", "be", "summoned"],
                        &["cannot", "be", "set"],
                    ]);
                    if !has_attack_or_self_summon_prohib {
                        return false;
                    }
                    let after = &sub_tokens[u_idx + 1..];
                    after.iter().enumerate().any(|(rel, t)| {
                        if t.in_paren
                            || !matches!(
                                t.tok,
                                Token::ActionVerb(
                                    ActionVerbToken::Send
                                        | ActionVerbToken::Banish
                                        | ActionVerbToken::Tribute
                                        | ActionVerbToken::Discard
                                        | ActionVerbToken::Destroy
                                        | ActionVerbToken::Return
                                        | ActionVerbToken::Shuffle
                                        | ActionVerbToken::Detach
                                ) | Token::HeadCategory(HeadCategory::Tribute)
                            )
                        {
                            return false;
                        }
                        let is_passive_or_adj = after[..rel]
                            .iter()
                            .rev()
                            .filter(|pt| !pt.in_paren)
                            .find(|pt| !pt.is_any_word(&["not", "also", "first", "previously"]))
                            .is_some_and(|prev| {
                                prev.is_any_word(&[
                                    "was", "were", "is", "are", "been", "be", "being", "a", "an",
                                    "the", "your", "their", "its",
                                ])
                            });
                        !is_passive_or_adj
                    })
                });
            if is_or_else_active_move || is_unless_active_move {
                sub.is_floodgate = false;
                sub.polarity = ClausePolarity::ActiveAction;
            } else {
                sub.polarity = if is_trailing_but_self_lock_drawback {
                    ClausePolarity::SelfSummonDrawback
                } else {
                    ClausePolarity::Prohibition
                };
            }
        }

        if (has_predicate_passive_negated(sub_tokens, &sub_view)
            || sub_view.has_verb(ActionVerbToken::Negate))
            && !sub_view.has_any_seq(&[
                &["cannot", "be", "negated"],
                &["are", "not", "negated"],
                &["not", "negated"],
                &["negate", "this", "effect"],
                &["negate", "this", "card's", "effect"],
                &["this", "effect", "is", "negated"],
                &["this", "card's", "effect", "is", "negated"],
                &[
                    "if",
                    "a",
                    "card",
                    "or",
                    "effect",
                    "activation",
                    "is",
                    "negated",
                ],
            ])
        {
            sub.passive_negate_scope = resolve_negate_scope(&sub_view, cond, cost);
        }
    }

    // Shared leading temporal framing & collective trailing parenthetical duration propagation
    // across coordinated `Also` / `And` sub-clauses (B2-05 / B2-06):
    // - Forward: `"until the end of this turn, their ATK is halved, also their effects are negated"`
    //   (`Forbidden Droplet`, `Number 68: Sanaphond`, `Galaxy Satellite Dragon`, `Marincess Marbled Rock`)
    // - Backward: `"gain 1 Level, also, they become DARK (these effects last until the End Phase)"`
    //   (`Darklon`)
    if resolution.sub_clauses.len() >= 2 {
        let mut active_leading_temp = false;
        let mut active_leading_single_battle = false;
        let mut active_leading_until_snap = false;
        for idx in 0..resolution.sub_clauses.len() {
            let sub = &mut resolution.sub_clauses[idx];
            let sub_toks = slice_tokens_in_span(res_tokens, sub.span);
            let sub_v = ClauseTokenView::from_tokens(sub_toks);
            let starts_with_shared_duration = sub_v.starts_with_seq(&["until"])
                || sub_v.starts_with_seq(&["for", "the", "rest", "of", "this", "turn"])
                || sub_v.starts_with_seq(&["for", "the", "rest", "of", "the", "turn"])
                || sub_v.starts_with_seq(&["for", "that", "battle"])
                || sub_v.starts_with_seq(&["during", "that", "battle"])
                || sub_v.starts_with_seq(&["this", "turn"])
                || (sub_v.has_any_seq(&[
                    &["and", "until", "the", "end", "of"],
                    &["and", "until", "the", "end", "phase"],
                    &["and", "for", "the", "rest", "of", "this", "turn"],
                    &["and", "for", "that", "battle"],
                ]) && sub.location_semantics.has_temporary_duration);

            if starts_with_shared_duration
                && sub.location_semantics.has_temporary_duration
                && !sub.location_semantics.has_rest_of_duel_duration
            {
                active_leading_temp = true;
                active_leading_single_battle = sub.location_semantics.has_single_battle_duration;
                active_leading_until_snap = sub.location_semantics.has_until_end_snapshot_duration;
                continue;
            }

            if active_leading_temp {
                let is_also_or_and = sub.leading_conjunction.as_ref().is_some_and(|c| {
                    matches!(c.kind, ConjunctionKind::Also | ConjunctionKind::And)
                });
                let is_instant_non_modifier = !sub.is_floodgate
                    && !sub.is_self_lock
                    && sub.polarity == ClausePolarity::ActiveAction
                    && sub_v.has_any_word(&[
                        "draw", "draws", "add", "adds", "destroy", "destroys", "banish",
                        "banishes", "send", "sends", "inflict", "inflicts", "recover", "recovers",
                        "tribute", "tributes", "discard", "discards",
                    ])
                    && !sub_v.has_any_word(&[
                        "negated",
                        "negate",
                        "halved",
                        "doubled",
                        "cannot",
                        "unaffected",
                        "atk",
                        "def",
                        "level",
                        "rank",
                        "type",
                        "attribute",
                        "battle",
                        "damage",
                    ]);
                if is_also_or_and
                    && !sub.location_semantics.has_rest_of_duel_duration
                    && !is_instant_non_modifier
                {
                    if !sub.location_semantics.has_temporary_duration {
                        sub.location_semantics.has_temporary_duration = true;
                    }
                    if active_leading_single_battle {
                        sub.location_semantics.has_single_battle_duration = true;
                    }
                    if active_leading_until_snap
                        && !sub_v.has_seq(&["for", "the", "rest", "of", "this", "turn"])
                    {
                        sub.location_semantics.has_until_end_snapshot_duration = true;
                    }
                } else if !is_also_or_and {
                    active_leading_temp = false;
                    active_leading_single_battle = false;
                    active_leading_until_snap = false;
                }
            }
        }

        // Backward collective parenthetical duration (`(these effects last until ...)`).
        let last_idx = resolution.sub_clauses.len() - 1;
        let last_toks = slice_tokens_in_span(res_tokens, resolution.sub_clauses[last_idx].span);
        let last_paren_v = ClauseTokenView::from_tokens_with_parens(last_toks);
        let has_collective_paren_duration = last_toks.iter().any(|t| t.in_paren)
            && last_paren_v.has_any_seq(&[
                &["these", "effects", "last", "until"],
                &["both", "effects", "last", "until"],
                &["these", "changes", "last", "until"],
            ]);
        if has_collective_paren_duration
            && resolution.sub_clauses[last_idx]
                .location_semantics
                .has_temporary_duration
        {
            let snap = resolution.sub_clauses[last_idx]
                .location_semantics
                .has_until_end_snapshot_duration;
            let sb = resolution.sub_clauses[last_idx]
                .location_semantics
                .has_single_battle_duration;
            for idx in (0..last_idx).rev() {
                let next_is_also_or_and = resolution.sub_clauses[idx + 1]
                    .leading_conjunction
                    .as_ref()
                    .is_some_and(|c| {
                        matches!(c.kind, ConjunctionKind::Also | ConjunctionKind::And)
                    });
                if !next_is_also_or_and {
                    break;
                }
                let prev = &mut resolution.sub_clauses[idx];
                if !prev.location_semantics.has_rest_of_duel_duration {
                    prev.location_semantics.has_temporary_duration = true;
                    if snap {
                        prev.location_semantics.has_until_end_snapshot_duration = true;
                    }
                    if sb {
                        prev.location_semantics.has_single_battle_duration = true;
                    }
                }
            }
        }
    }
}

pub(crate) fn has_predicate_passive_negated(
    tokens: &[SpannedToken<'_>],
    view: &ClauseTokenView<'_>,
) -> bool {
    if view.has_any_seq(&[
        &["has", "its", "effects", "negated"],
        &["have", "their", "effects", "negated"],
        &["with", "its", "effects", "negated"],
        &["with", "their", "effects", "negated"],
    ]) {
        return true;
    }
    tokens.iter().enumerate().any(|(idx, t)| {
        if t.in_paren
            || !t.is_word("negated")
            || crate::visualizer::is_negated_token_window(tokens, idx)
        {
            return false;
        }
        if tokens.get(idx + 1).is_some_and(|n| {
            !n.in_paren
                && (matches!(n.tok, Token::HeadCategory(_))
                    || n.is_any_word(&[
                        "effect",
                        "effects",
                        "activation",
                        "activations",
                        "summon",
                        "attack",
                    ]))
        }) {
            return false;
        }
        let aux_idx = if idx >= 1
            && tokens[idx - 1].is_any_word(&["is", "are", "be", "been", "was", "were"])
        {
            Some(idx - 1)
        } else if idx >= 2
            && tokens[idx - 1].is_word("also")
            && tokens[idx - 2].is_any_word(&["is", "are", "be", "been", "was", "were"])
        {
            Some(idx - 2)
        } else {
            None
        };
        let Some(a_idx) = aux_idx else {
            return false;
        };
        !(a_idx >= 1
            && tokens[a_idx - 1].tok == Token::That
            && !(a_idx >= 2 && tokens[a_idx - 2].tok == Token::Or))
    })
}

pub(crate) fn resolve_negate_scope(
    sub_view: &ClauseTokenView<'_>,
    cond: Option<&ConditionClause>,
    cost: Option<&CostOrTargetClause>,
) -> NegateScope {
    if sub_view.has_any_seq(&[
        &["negate", "the", "attack"],
        &["negate", "that", "attack"],
        &["negate", "its", "attack"],
        &["attack", "is", "negated"],
        &["attacks", "are", "negated"],
    ]) && !sub_view.has_any_word(&["effect", "effects", "activation"])
    {
        return NegateScope::Attack;
    }

    if (sub_view.has_any_word(&["summon", "summons"])
        || sub_view.has_verb(ActionVerbToken::SpecialSummon)
        || sub_view.has_verb(ActionVerbToken::NormalSummon)
        || sub_view.has_verb(ActionVerbToken::ExtraSummon))
        && !sub_view.has_any_word(&[
            "effect",
            "effects",
            "activation",
            "activations",
            "card",
            "cards",
            "spell",
            "trap",
        ])
    {
        return NegateScope::Summon;
    }

    // Bound scope-keyword scanning before count/condition qualifiers (`up to`, `for each`, `equal to`, `if you control`)
    // so count qualifiers like `"up to the number of other Continuous Traps you control"` do not pollute the negated target scope (`DC-E5`).
    let words = sub_view.words();
    let qual_bound = (0..words.len())
        .find(|&i| {
            let rem = &words[i..];
            (rem.len() >= 2
                && ((rem[0].eq_ignore_ascii_case("up") && rem[1].eq_ignore_ascii_case("to"))
                    || (rem[0].eq_ignore_ascii_case("for") && rem[1].eq_ignore_ascii_case("each"))
                    || (rem[0].eq_ignore_ascii_case("equal") && rem[1].eq_ignore_ascii_case("to"))))
                || (rem.len() >= 3
                    && (rem[0].eq_ignore_ascii_case("if") || rem[0].eq_ignore_ascii_case("while"))
                    && rem[1].eq_ignore_ascii_case("you")
                    && rem[2].eq_ignore_ascii_case("control"))
        })
        .unwrap_or(words.len());
    let scoped_words = &words[..qual_bound];
    let scoped_has_word =
        |target: &str| scoped_words.iter().any(|w| w.eq_ignore_ascii_case(target));
    let scoped_has_seq = |seq: &[&str]| {
        !seq.is_empty()
            && scoped_words.len() >= seq.len()
            && scoped_words.windows(seq.len()).any(|win| {
                win.iter()
                    .zip(seq.iter())
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
            })
    };

    if scoped_has_seq(&["all", "face-up", "cards"])
        || (scoped_has_seq(&["effects", "of", "face-up", "cards"])
            && !scoped_has_word("monster")
            && !scoped_has_word("monsters")
            && !scoped_has_word("spell")
            && !scoped_has_word("trap"))
    {
        return NegateScope::BoardCardEffects;
    }

    let sub_has_st = ["spell", "spells", "trap", "traps"]
        .iter()
        .any(|w| scoped_has_word(w))
        || scoped_has_seq(&["equip", "card"])
        || scoped_has_seq(&["equip", "cards"])
        || scoped_has_seq(&["field", "card"])
        || scoped_has_seq(&["field", "cards"])
        || scoped_has_seq(&["pendulum", "zone"])
        || scoped_has_seq(&["pendulum", "zones"]);
    let sub_has_mon = scoped_has_word("monster") || scoped_has_word("monsters");
    let sub_has_any_card = sub_view.has_unqualified_card_or_effect()
        || (!sub_has_st
            && !sub_has_mon
            && ["card", "cards", "card's"]
                .iter()
                .any(|w| scoped_has_word(w))
            && !sub_view.has_self_ref())
        || sub_view.has_any_seq(&[
            &["of", "cards", "with", "the", "same", "original", "name"],
            &["negate", "the", "first", "effect"],
            &["negate", "the", "second", "effect"],
        ]);

    if (sub_has_st && sub_has_mon) || sub_has_any_card {
        NegateScope::OmniCardOrEffect
    } else if sub_has_st && !sub_has_mon {
        NegateScope::SpellTrapCardOrEffect
    } else if sub_has_mon && !sub_has_st {
        NegateScope::MonsterEffect
    } else {
        let cond_class = cond.map(|c| c.context_item_class).unwrap_or_default();
        let cost_class = cost.map(|c| c.target_item_class).unwrap_or_default();
        let declares_name = cost.map(|c| c.declares_card_name).unwrap_or(false);

        if declares_name || cond_class == AffectedItemClass::AnyCard {
            NegateScope::OmniCardOrEffect
        } else if cost_class == AffectedItemClass::AnyCard {
            NegateScope::BoardCardEffects
        } else if (cond_class == AffectedItemClass::SpellTrap
            || cost_class == AffectedItemClass::SpellTrap)
            && cond_class != AffectedItemClass::Monster
            && cost_class != AffectedItemClass::Monster
        {
            NegateScope::SpellTrapCardOrEffect
        } else {
            NegateScope::MonsterEffect
        }
    }
}

pub(crate) fn sub_view_takes_control_to_player(view: &ClauseTokenView<'_>) -> bool {
    view.has_any_seq(&[&["take", "control", "of"], &["gain", "control", "of"]])
        && !view.has_any_word(&["switch", "give"])
        && !view.has_any_seq(&[
            &["opponent", "takes", "control"],
            &["opponent", "gains", "control"],
            &["opponent", "can", "take", "control"],
            &["opponent", "can", "gain", "control"],
            &["takes", "control", "of", "this", "card"],
        ])
}

#[inline]
fn next_non_paren(tokens: &[SpannedToken<'_>], from: usize) -> Option<usize> {
    let mut i = from;
    while i < tokens.len() {
        if !tokens[i].in_paren {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn has_gy_to_hand_banish_redirect(tokens: &[SpannedToken<'_>], view: &ClauseTokenView<'_>) -> bool {
    if !view.has_zone(DuelZone::GY) || !view.has_zone(DuelZone::Hand) || !view.has_word("banished")
    {
        return false;
    }
    let mut i = 0usize;
    while let Some(from_idx) = next_non_paren(tokens, i) {
        i = from_idx + 1;
        if !tokens[from_idx].is_word("from") {
            continue;
        }
        // Look up to 3 non-paren tokens after `from` for `DuelZone::GY`
        let mut gy_idx = None;
        let mut cur = from_idx + 1;
        for _ in 0..3 {
            let Some(n) = next_non_paren(tokens, cur) else {
                break;
            };
            if tokens[n].tok == Token::Zone(DuelZone::GY) {
                gy_idx = Some(n);
                break;
            }
            cur = n + 1;
        }
        let Some(gy_idx) = gy_idx else {
            continue;
        };
        let Some(to_idx) = next_non_paren(tokens, gy_idx + 1) else {
            continue;
        };
        if !tokens[to_idx].is_word("to") {
            continue;
        }
        // Look up to 3 non-paren tokens after `to` for `DuelZone::Hand`
        let mut hand_idx = None;
        cur = to_idx + 1;
        for _ in 0..3 {
            let Some(n) = next_non_paren(tokens, cur) else {
                break;
            };
            if tokens[n].tok == Token::Zone(DuelZone::Hand) {
                hand_idx = Some(n);
                break;
            }
            cur = n + 1;
        }
        let Some(hand_idx) = hand_idx else {
            continue;
        };
        // Look up to 3 non-paren tokens after `Hand` for `is/are banished instead`
        cur = hand_idx + 1;
        for _ in 0..3 {
            let Some(c) = next_non_paren(tokens, cur) else {
                break;
            };
            if tokens[c].is_any_word(&["is", "are"]) {
                if let Some(b) = next_non_paren(tokens, c + 1) {
                    if tokens[b].is_word("banished") {
                        if let Some(ins) = next_non_paren(tokens, b + 1) {
                            if tokens[ins].is_word("instead") {
                                return true;
                            }
                        }
                    }
                }
            }
            cur = c + 1;
        }
    }
    false
}

fn has_active_instead_of_sending_to_gy(
    tokens: &[SpannedToken<'_>],
    view: &ClauseTokenView<'_>,
) -> bool {
    if !view.has_zone(DuelZone::GY)
        || !view.has_seq(&["instead", "of", "sending"])
        || view.has_any_seq(&[
            &["after", "activation"],
            &["after", "its", "activation"],
            &["after", "it", "resolves"],
            &["after", "this", "card", "resolves"],
        ])
    {
        return false;
    }
    let mut i = 0usize;
    while let Some(ins_idx) = next_non_paren(tokens, i) {
        i = ins_idx + 1;
        if !tokens[ins_idx].is_word("instead") {
            continue;
        }
        let Some(of_idx) = next_non_paren(tokens, ins_idx + 1) else {
            break;
        };
        if !tokens[of_idx].is_word("of") {
            continue;
        }
        let Some(send_idx) = next_non_paren(tokens, of_idx + 1) else {
            break;
        };
        if !tokens[send_idx].is_word("sending") {
            continue;
        }
        // Require at least 1 object token after `sending`, then look up to 4 non-paren tokens for `to ... GY`
        let Some(first_obj) = next_non_paren(tokens, send_idx + 1) else {
            break;
        };
        let mut cur = first_obj;
        for step in 0..5 {
            let Some(n) = next_non_paren(tokens, cur) else {
                break;
            };
            if step > 0 && tokens[n].is_word("to") {
                let mut gy_cur = n + 1;
                for _ in 0..3 {
                    let Some(g) = next_non_paren(tokens, gy_cur) else {
                        break;
                    };
                    if tokens[g].tok == Token::Zone(DuelZone::GY) {
                        return true;
                    }
                    gy_cur = g + 1;
                }
            }
            if matches!(
                tokens[n].tok,
                Token::Comma
                    | Token::Period
                    | Token::Colon
                    | Token::Semicolon
                    | Token::Conjunction(_)
            ) {
                break;
            }
            cur = n + 1;
        }
    }
    false
}

/// Detects non-activated conditional-protasis GY-send replacement redirects such as:
/// - `Archlord Kristya`: `"If this face-up card would be sent from the field to the GY, place it on top of the Deck, instead."`
/// - `Destiny HERO - Departed`: `"If a card effect would send this card to the Graveyard from the hand or Deck, banish it instead."`
///
/// Strictly excludes activated triggers (`is_activated`), cost substitutions (`"to activate"`,
/// `"by detaching"`, `"instead of"`), destruction replacements (`"would be destroyed"`), and
/// GY-to-hand redirects (`Blizzard`). Zero heap allocations.
fn has_conditional_gy_send_redirect(
    tokens: &[SpannedToken<'_>],
    view: &ClauseTokenView<'_>,
    sub_chunk: &crate::chunker::ChunkedSubClause,
    is_activated: bool,
) -> bool {
    if is_activated
        || !view.has_zone(DuelZone::GY)
        || !view.has_word("would")
        || !view.has_word("instead")
    {
        return false;
    }
    let protasis_end = (sub_chunk.main_start as usize).min(tokens.len());
    if protasis_end == 0 || protasis_end >= tokens.len() {
        return false;
    }
    let protasis = &tokens[..protasis_end];
    let tail = &tokens[protasis_end..];

    let tail_view = ClauseTokenView::from_tokens(tail);
    if !tail_view.has_word("instead") || tail_view.has_seq(&["instead", "of"]) {
        return false;
    }
    let redirects_to_deck_or_banished = tail_view.has_zone(DuelZone::Deck)
        || tail_view.has_zone(DuelZone::Banished)
        || tail_view.has_any_word(&["banish", "banished"]);
    if !redirects_to_deck_or_banished {
        return false;
    }

    let prot_view = ClauseTokenView::from_tokens(protasis);
    if !prot_view.has_zone(DuelZone::GY)
        || !prot_view.has_any_word(&["if", "when"])
        || prot_view.has_any_seq(&[
            &["to", "activate"],
            &["by", "detaching"],
            &["would", "discard"],
            &["would", "tribute"],
            &["would", "be", "destroyed"],
        ])
    {
        return false;
    }

    // Bounded token-window scan in `protasis` for `would be sent ... to ... GY`
    // or `would send ... to ... GY` with zero heap allocation.
    let mut i = 0usize;
    while let Some(w_idx) = next_non_paren(protasis, i) {
        i = w_idx + 1;
        if !protasis[w_idx].is_word("would") {
            continue;
        }
        let Some(after_w) = next_non_paren(protasis, w_idx + 1) else {
            break;
        };
        let scan_start = if protasis[after_w].is_word("send") {
            after_w + 1
        } else if protasis[after_w].is_word("be") {
            let Some(sent_idx) = next_non_paren(protasis, after_w + 1) else {
                break;
            };
            if protasis[sent_idx].is_word("sent") {
                sent_idx + 1
            } else {
                continue;
            }
        } else {
            continue;
        };
        let mut cur = scan_start;
        for _ in 0..8 {
            let Some(n) = next_non_paren(protasis, cur) else {
                break;
            };
            if matches!(
                protasis[n].tok,
                Token::Comma | Token::Period | Token::Colon | Token::Semicolon
            ) {
                break;
            }
            if protasis[n].is_word("to") {
                let mut gy_cur = n + 1;
                for _ in 0..4 {
                    let Some(g) = next_non_paren(protasis, gy_cur) else {
                        break;
                    };
                    if protasis[g].tok == Token::Zone(DuelZone::GY) {
                        return true;
                    }
                    if matches!(
                        protasis[g].tok,
                        Token::Comma | Token::Period | Token::Colon | Token::Semicolon
                    ) {
                        break;
                    }
                    gy_cur = g + 1;
                }
            }
            cur = n + 1;
        }
    }
    false
}

pub(crate) fn slice_destruction_replacement_protasis(
    tokens: &[SpannedToken<'_>],
) -> Option<(usize, usize)> {
    let would_idx = tokens.windows(3).position(|w| {
        !w[0].in_paren
            && !w[1].in_paren
            && !w[2].in_paren
            && w[0].is_word("would")
            && w[1].is_word("be")
            && w[2].is_word("destroyed")
    })?;
    let protasis_start = tokens[..would_idx]
        .iter()
        .rposition(|t| !t.in_paren && t.is_any_word(&["if", "when"]))
        .unwrap_or(0);
    Some((protasis_start, would_idx))
}

fn protasis_has_plural_head(protasis: &[SpannedToken<'_>]) -> bool {
    for (idx, t) in protasis.iter().enumerate() {
        if t.in_paren {
            continue;
        }
        if matches!(
            t.tok,
            Token::HeadCategory(
                HeadCategory::Card
                    | HeadCategory::Monster
                    | HeadCategory::Spell
                    | HeadCategory::Trap
                    | HeadCategory::SpellOrTrap
                    | HeadCategory::Tuner
            )
        ) {
            if t.is_plural_head() {
                return true;
            }
            if protasis
                .get(idx + 1)
                .is_some_and(|p| p.in_paren && p.tok == Token::LParen)
                && protasis
                    .get(idx + 2)
                    .is_some_and(|p| p.in_paren && p.slice.eq_ignore_ascii_case("s"))
                && protasis
                    .get(idx + 3)
                    .is_some_and(|p| p.in_paren && p.tok == Token::RParen)
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn destruction_replacement_protasis_is_self_or_equip(
    protasis: &[SpannedToken<'_>],
) -> bool {
    let first_non_paren = protasis.iter().position(|t| !t.in_paren);
    let subj_start = match first_non_paren {
        Some(idx) if protasis[idx].is_any_word(&["if", "when"]) => idx + 1,
        Some(idx) => idx,
        None => return false,
    };
    let subj = &protasis[subj_start..];
    let subj_view = ClauseTokenView::from_tokens(subj);
    let has_group_excl = subj_view.has_any_word(&["other", "another", "except"])
        || subj_view.has_any_seq(&[
            &["or", "a"],
            &["or", "an"],
            &["or", "1"],
            &["or", "your"],
            &["and", "a"],
            &["and", "an"],
            &["and", "your"],
        ])
        || protasis_has_plural_head(subj);
    if has_group_excl {
        return false;
    }
    if subj_view.starts_with_seq(&["the", "equipped", "monster"])
        || subj_view.starts_with_seq(&["the", "equipped", "card"])
        || subj_view.has_seq(&["equipped", "with", "this", "card"])
    {
        return true;
    }
    subj_view.starts_with_seq(&["this"])
        && subj.iter().any(|t| {
            !t.in_paren
                && matches!(
                    t.tok,
                    Token::HeadCategory(HeadCategory::Card | HeadCategory::Monster)
                )
        })
}

pub(crate) fn destruction_replacement_protasis_is_field_group(
    protasis: &[SpannedToken<'_>],
) -> bool {
    if destruction_replacement_protasis_is_self_or_equip(protasis) {
        return false;
    }
    let pv = ClauseTokenView::from_tokens(protasis);
    let has_explicit_field_zone = protasis.iter().any(|t| {
        !t.in_paren
            && matches!(
                t.tok,
                Token::Zone(DuelZone::MonsterZone | DuelZone::SpellTrapZone | DuelZone::Field)
            )
    });
    let has_subject_det = pv.has_any_seq(&[
        &["if", "a"],
        &["if", "an"],
        &["if", "your"],
        &["if", "another"],
        &["if", "other"],
        &["if", "1"],
        &["if", "any"],
        &["when", "a"],
        &["when", "an"],
        &["when", "your"],
        &["when", "another"],
        &["when", "other"],
        &["when", "1"],
        &["when", "any"],
    ]);
    protasis_has_plural_head(protasis)
        || has_explicit_field_zone
        || pv.has_any_seq(&[&["you", "control"], &["on", "the", "field"]])
        || has_subject_det
}

#[cfg(test)]
mod tests {
    use crate::compile_card_text;
    use crate::types::{Block, CardType, ParsedSentence};

    fn all_sentences(blocks: &[Block]) -> Vec<&ParsedSentence> {
        let mut out = Vec::new();
        for b in blocks {
            if let Block::NumberedEffect {
                sentences,
                trailing_sentences,
                ..
            } = b
            {
                out.extend(sentences.iter());
                out.extend(trailing_sentences.iter());
            }
        }
        out
    }

    #[test]
    fn self_attached_activates_from_hand_rejects_non_self_hand_mentions() {
        // Negative control: Myutant ST-46 (#8200556) Tributes itself on field, then banishes
        // another card from hand or face-up field. Must NOT mark activates_from_hand or
        // activates_from_hand_self.
        let myutant = compile_card_text(
            "If this card is Normal or Special Summoned: You can add 1 \"Myutant\" Spell/Trap from your Deck to your hand. You can Tribute this card, then banish 1 card from your hand or face-up field; Special Summon 1 monster from your hand or Deck, based on the banished card.\n● Monster: \"Myutant Beast\"\n● Spell: \"Myutant Mist\"\n● Trap: \"Myutant Arsenal\"\nYou can only use each effect of \"Myutant ST-46\" once per turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        for s in all_sentences(&myutant.monster_blocks) {
            if let Some(cond) = &s.condition {
                assert!(
                    !cond.activates_from_hand && !cond.self_in_hand,
                    "Myutant ST-46 condition must not claim Hand activation: {cond:?}"
                );
            }
            if let Some(cost) = &s.cost_or_target {
                assert!(
                    !cost.activates_from_hand_self,
                    "Myutant ST-46 cost must not claim Hand self-activation: {cost:?}"
                );
            }
        }

        // Negative control: unrelated hand mention in condition ("If you have a monster in your hand:")
        let non_self_cond = compile_card_text(
            "If you have a \"Hero\" monster in your hand: You can draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let cond = all_sentences(&non_self_cond.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("expected condition");
        assert!(
            !cond.activates_from_hand && !cond.self_in_hand,
            "Unanchored 'in your hand' for another card must not set activates_from_hand"
        );

        // Positive controls: genuine self-attached hand-trap / hand-origin conditions and costs
        let veiler = compile_card_text(
            "During your opponent's Main Phase (Quick Effect): You can send this card from your hand to the GY, then target 1 Effect Monster your opponent controls; negate the effects of that face-up monster your opponent controls, until the end of this turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let veiler_cost = all_sentences(&veiler.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("Effect Veiler cost");
        assert!(
            veiler_cost.activates_from_hand_self,
            "Effect Veiler 'send this card from your hand to the GY' must set activates_from_hand_self"
        );

        let hand_cond_doc = compile_card_text(
            "If a monster is Special Summoned while this card is in your hand (Quick Effect): You can Special Summon this card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let hand_cond = all_sentences(&hand_cond_doc.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("hand trigger condition");
        assert!(hand_cond.self_in_hand);
        assert!(hand_cond.activates_from_hand);
    }

    #[test]
    fn self_in_banished_distinguished_from_self_in_gy() {
        // Dual trigger: Despian Tragedy (#36577931) — both GY and Banished
        let tragedy = compile_card_text(
            "If this card is sent to the GY, or banished, by a card effect: You can add 1 \"Despia\" monster from your Deck to your hand, except \"Despian Tragedy\". You can banish this card from your GY, then target 1 \"Branded\" Spell/Trap in your GY; Set it to your field. You can only use 1 \"Despian Tragedy\" effect per turn, and only once that turn.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let tragedy_cond = all_sentences(&tragedy.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("Despian Tragedy condition");
        assert!(tragedy_cond.self_in_gy);
        assert!(tragedy_cond.self_in_banished);
        assert!(tragedy_cond.is_gy_or_banished_self);

        // Banished-only triggers: Nemeses Keystone, Snopios, Floowandereeze & Toccan
        for (name, text) in [
            (
                "Nemeses Keystone",
                "During the End Phase, if this card is currently banished, and was banished this turn: You can add this card to your hand.",
            ),
            (
                "Snopios, Shade of the Ghoti",
                "If this card is banished: You can banish 1 Fish monster from your GY; add this card to your hand.",
            ),
            (
                "Floowandereeze & Toccan",
                "If a Winged Beast monster is Normal Summoned to your field while this card is banished: You can add this card to your hand.",
            ),
        ] {
            let doc = compile_card_text(text, Some(CardType::MONSTER | CardType::EFFECT), None);
            let cond = all_sentences(&doc.monster_blocks)[0]
                .condition
                .as_ref()
                .unwrap_or_else(|| panic!("{name} condition"));
            assert!(
                cond.self_in_banished,
                "{name} must set self_in_banished == true"
            );
            assert!(
                !cond.self_in_gy,
                "{name} must NOT set self_in_gy == true"
            );
            assert!(cond.is_gy_or_banished_self);
        }
    }

    #[test]
    fn bare_destroyed_trigger_does_not_force_gy_self_origin() {
        // Duelittle Chimera (#37880706): bare "If this card is destroyed by battle or card effect:"
        let chimera = compile_card_text(
            "2 FIRE monsters\nAll FIRE monsters on the field gain 500 ATK/DEF, also all WATER monsters on the field lose 400 ATK/DEF. If this card is destroyed by battle or card effect: You can target 1 FIRE monster in your GY; add it to your hand. You can only use this effect of \"Duelittle Chimera\" once per turn.",
            Some(CardType::MONSTER | CardType::LINK | CardType::EFFECT),
            None,
        );
        let chimera_trig = all_sentences(&chimera.monster_blocks)
            .into_iter()
            .find_map(|s| s.condition.as_ref())
            .expect("Duelittle Chimera trigger condition");
        assert!(
            !chimera_trig.self_in_gy && !chimera_trig.is_gy_or_banished_self,
            "Bare 'destroyed by battle or card effect' must not set self_in_gy or is_gy_or_banished_self: {chimera_trig:?}"
        );

        // Performapal Parrotrio (#56675280): Pendulum monster destroyed by battle goes to face-up Extra Deck, not GY
        let parrotrio = compile_card_text(
            "[ Pendulum Effect ]\nOnce per turn, if you control a \"Performapal\", \"Magician\", or \"Odd-Eyes\" card in your other Pendulum Zone, except \"Performapal Parrotrio\": You can make this card's Pendulum Scale become 7 until the end of this turn.\n----------------------------------------\n[ Monster Effect ]\nWhen this card is destroyed by battle: You can Special Summon 1 \"Performapal\" monster from your Deck, except a Pendulum Monster.",
            Some(CardType::MONSTER | CardType::PENDULUM | CardType::EFFECT),
            None,
        );
        let parrotrio_trig = all_sentences(&parrotrio.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("Performapal Parrotrio trigger condition");
        assert!(
            !parrotrio_trig.self_in_gy && !parrotrio_trig.is_gy_or_banished_self,
            "Pendulum bare 'destroyed by battle' must not set self_in_gy or is_gy_or_banished_self: {parrotrio_trig:?}"
        );

        // Positive control: explicit "destroyed and sent to the GY" MUST set self_in_gy
        let destroyed_to_gy = compile_card_text(
            "If this card is destroyed by battle or card effect and sent to the GY: You can draw 1 card.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let gy_trig = all_sentences(&destroyed_to_gy.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("destroyed-and-sent-to-GY condition");
        assert!(gy_trig.self_in_gy);
        assert!(gy_trig.is_gy_or_banished_self);
    }

    #[test]
    fn test_disjunctive_alt_targets_and_controller_zone_precision() {
        use crate::compile_card_text;
        use crate::types::{CardType, TargetController};
        use crate::visualizer::DuelZone;

        // 1. Disjunctive conditional alternative target branches (Pass D1 defect #2):
        //    Big Welcome Labrynth, RESCUE!, Breath of the Tistina must parse both branches
        //    and merge controllers to `Either` without leaking `"if you control"` guards.
        for (name, ct, text, expected_zones) in [
            (
                "Big Welcome Labrynth",
                CardType::TRAP,
                "Special Summon 1 \"Labrynth\" monster from your hand, Deck, or GY, then return 1 monster you control to the hand. You can banish this card from your GY, then target 1 Fiend monster you control, or, if you control a Level 8 or higher Fiend monster, you can target 1 card your opponent controls instead; return that card to the hand.",
                vec![DuelZone::MonsterZone, DuelZone::Field],
            ),
            (
                "RESCUE!",
                CardType::SPELL | CardType::QUICKPLAY,
                "Target 1 \"Rescue-ACE\" monster in your GY, or if you control \"Rescue-ACE Hydrant\", you can target 1 monster in your opponent's GY instead; Special Summon it to your field.",
                vec![DuelZone::GY],
            ),
            (
                "Breath of the Tistina",
                CardType::SPELL | CardType::CONTINUOUS,
                "During your Main Phase, you can Normal Summon 1 \"Tistina\" monster, in addition to your Normal Summon/Set. You can target 1 face-up monster you control, or if you control a LIGHT \"Tistina\" monster, you can target 1 face-up monster on the field instead; change it to face-down Defense Position, then add 1 \"Tistina\" card from your Deck to your hand, except \"Breath of the Tistina\".",
                vec![DuelZone::MonsterZone],
            ),
        ] {
            let doc = compile_card_text(text, Some(ct), None);
            let cost = all_sentences(&doc.monster_blocks)
                .into_iter()
                .find_map(|s| s.cost_or_target.as_ref().filter(|c| c.targets))
                .unwrap_or_else(|| panic!("{name} must have a targeting clause"));
            assert_eq!(
                cost.target_controller,
                TargetController::Either,
                "{name} must merge disjunctive target branch controllers to Either"
            );
            for z in expected_zones {
                assert!(
                    cost.target_zones.contains(&z),
                    "{name} target_zones {:?} must include {z:?}",
                    cost.target_zones
                );
            }
        }

        // 2. Link-pointed relative clause (`Backup Operator`), condition-anchored `SelfControl`
        //    (`ZS - Vanish Sage`), predicative banished targets (`Gravity Balance`), and
        //    elliptical count-if truncation (`Mudora the Sword Oracle`).
        let backup = compile_card_text(
            "You can target 1 face-up monster a Link Monster you control points to; Special Summon this card from your hand, and if you do, return that monster to the hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let backup_cost = all_sentences(&backup.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("Backup Operator cost");
        assert_eq!(backup_cost.target_controller, TargetController::Either);

        let vanish_sage = compile_card_text(
            "If a monster(s) you control is banished by card effect (except during the Damage Step): You can banish this card from your field or GY, then target 1 of those banished monsters; Special Summon it to your field.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let vs_cost = all_sentences(&vanish_sage.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("ZS - Vanish Sage cost");
        assert_eq!(vs_cost.target_controller, TargetController::SelfControl);

        let gravity = compile_card_text(
            "Target 2 of your EARTH monsters that are banished or in your GY; Special Summon both in Defense Position.",
            Some(CardType::TRAP),
            None,
        );
        let gb_cost = all_sentences(&gravity.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("Gravity Balance cost");
        assert!(gb_cost.target_zones.contains(&DuelZone::Banished));
        assert!(gb_cost.target_zones.contains(&DuelZone::GY));

        let mudora = compile_card_text(
            "(Quick Effect): You can banish this card from your field or GY, then target up to 3 cards in any GY(s), or up to 5 if \"Exchange of the Spirit\" is on your field or in your GY; shuffle them into the Deck.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let mudora_cost = all_sentences(&mudora.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("Mudora cost");
        assert_eq!(mudora_cost.target_zones, vec![DuelZone::GY]);

        // 3. Condition-anchored controller precision: Kycoo, Fallin' Cheatah, Clown Crew Finale.
        let kycoo = compile_card_text(
            "When this card inflicts battle damage to your opponent: You can target up to 2 monsters in their GY; banish those targets.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert_eq!(
            all_sentences(&kycoo.monster_blocks)[0]
                .cost_or_target
                .as_ref()
                .expect("Kycoo cost")
                .target_controller,
            TargetController::OpponentControl
        );

        let cheatah = compile_card_text(
            "If a monster(s) is Special Summoned to your opponent's field, while this card is in your Monster Zone: Target 1 of them; give control of this card to that monster's controller.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        assert_eq!(
            all_sentences(&cheatah.monster_blocks)[0]
                .cost_or_target
                .as_ref()
                .expect("Fallin' Cheatah cost")
                .target_controller,
            TargetController::OpponentControl
        );

        let clown_crew = compile_card_text(
            "If you control a Tribute Summoned monster: Discard any number of cards, then target that many face-up cards on the field; destroy them.",
            Some(CardType::TRAP),
            None,
        );
        assert_ne!(
            all_sentences(&clown_crew.monster_blocks)[0]
                .cost_or_target
                .as_ref()
                .expect("Clown Crew Finale cost")
                .target_controller,
            TargetController::SelfControl
        );

        // 4. Compound self+other cost isolation (`A.I.dle Reborn`) & prior-location GY source (`Latency`).
        let aidle = compile_card_text(
            "When an attack is declared involving 2 monsters: You can banish this card from your GY and 1 card from your hand, then target 1 of your \"A.I.\" Spells/Traps that is banished or in your GY; add it to your hand.",
            Some(CardType::SPELL | CardType::QUICKPLAY),
            None,
        );
        let aidle_cost = all_sentences(&aidle.monster_blocks)[0]
            .cost_or_target
            .as_ref()
            .expect("A.I.dle Reborn cost");
        assert!(aidle_cost.banishes_self_from_gy);
        assert!(!aidle_cost.activates_from_hand_self);

        let latency = compile_card_text(
            "If this card is added from your GY to your hand by a card effect: You can Special Summon this card from your hand.",
            Some(CardType::MONSTER | CardType::EFFECT),
            None,
        );
        let lat_cond = all_sentences(&latency.monster_blocks)[0]
            .condition
            .as_ref()
            .expect("Latency condition");
        assert!(!lat_cond.self_in_gy);
    }
}
