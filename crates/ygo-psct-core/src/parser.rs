use crate::lexer::{
    format_clause_summary_label, is_active_tribute_verb_at, slice_tokens_in_span,
    split_outer_trivia, tokenize_psct, ActionVerbToken, ClauseTokenView, HeadCategory,
    SpannedToken, Token,
};
use crate::types::{
    AffectedItemClass, AnnotatedSpan, ClauseActor, ClauseLocationSemantics, ClausePolarity,
    ConditionClause, ConjunctionKind, ConjunctionToken, CostOrTargetClause, EntitySpan,
    NegateScope, OptScope, ParsedSentence, ResolutionClause, ResolutionSubClause, Span,
    TargetController, TriggerKind,
};
use crate::visualizer::DuelZone;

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
    let tokens = slice_tokens_in_span(all_tokens, content_span);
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
        is_trap_set_turn_activation: false,
        is_quick_effect_continuation: false,
        is_conditional_name_alias: false,
        starts_with_activate_this_card: false,
        is_otherwise_fallback: false,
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

    // Use the last top-level colon before `semi_abs` (excluding `either:` / `OR:`)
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
        })
        .map(|(_, t)| token_base + t.span.start);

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

    let cost_or_target = match semi_abs {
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
        _ => None,
    };

    let res_span = Span::new(cursor_abs, content_span.end);
    let rel_res = Span::new(
        res_span.start.saturating_sub(token_base),
        res_span.end.saturating_sub(token_base),
    );
    let res_tokens = slice_tokens_in_span(tokens, rel_res);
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
    let opt_scope = parse_sentence_opt_scope(tokens, &sent_view);
    let is_quick = condition.as_ref().is_some_and(|c| c.is_quick_effect)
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
    let is_trap_set_turn_activation = sent_view.has_any_seq(&[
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
        ]));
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
        is_trap_set_turn_activation,
        is_quick_effect_continuation,
        is_conditional_name_alias,
        starts_with_activate_this_card,
        is_otherwise_fallback,
    }
}

fn parse_sentence_opt_scope(
    tokens: &[SpannedToken<'_>],
    sent_view: &ClauseTokenView<'_>,
) -> OptScope {
    let full_view = ClauseTokenView::from_tokens_with_parens(tokens);
    if tokens.iter().any(|t| t.tok == Token::OncePerDuel)
        || full_view.has_seq(&["once", "per", "duel"])
    {
        return OptScope::OncePerDuel;
    }
    let has_turn_limit = tokens.iter().any(|t| {
        matches!(
            t.tok,
            Token::OncePerTurn | Token::PerTurn | Token::EffectPerTurn
        )
    }) || full_view.has_seq(&["per", "turn"]);
    if has_turn_limit {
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
    let is_bullet_label_only = cond_tokens.len() <= 3
        && !view.has_any_word(&[
            "when", "if", "once", "during", "while", "after", "before", "flip",
        ]);
    let activates_from_hand =
        view.has_any_seq(&[&["in", "your", "hand"], &["from", "your", "hand"]]);
    let is_on_summon = has_self_summon_trigger(&view);
    let self_attach = analyze_self_condition_attachment(&view, is_on_summon, is_bullet_label_only);
    let is_gy_or_banished_self = self_attach.is_gy_or_banished_self;
    let self_in_hand = self_attach.self_in_hand;
    let self_in_gy = self_attach.self_in_gy;
    let self_in_banished = self_attach.self_in_banished;
    let self_on_field = self_attach.self_on_field;
    let is_trap_gy_fast_condition = compute_is_trap_gy_fast_condition(&view);

    let is_opponent_trigger =
        view.has_any_seq(&[&["when", "your", "opponent"], &["if", "your", "opponent"]]);
    let is_card_activation_window =
        view.starts_with_seq(&["when", "this", "card", "is", "activated"])
            || view.starts_with_seq(&["when", "you", "activate", "this", "card"]);

    let can_miss_timing_when = !is_card_activation_window
        && view.starts_with_after_opt(&["when"])
        && !view.has_any_seq(&[
            &["is", "activated"],
            &["activates", "a"],
            &["activates", "its"],
            &["would", "be"],
            &["declares", "an", "attack"],
            &["attack", "is", "declared"],
        ]);

    let is_gy_or_banish_event = is_gy_or_banished_self
        || (view.has_any_seq(&[
            &["sent", "to", "the", "gy"],
            &["sent", "to", "the", "graveyard"],
            &["is", "banished"],
            &["currently", "banished"],
        ]) && !view.has_seq(&["each", "time"]));

    let full_view = ClauseTokenView::from_tokens_with_parens(cond_tokens);
    let has_non_battle_phase_restriction = full_view.has_any_seq(&[
        &["main", "phase"],
        &["standby", "phase"],
        &["end", "phase"],
        &["draw", "phase"],
    ]) && !full_view.has_any_seq(&[
        &["battle", "phase"],
        &["damage", "step"],
        &["damage", "calculation"],
    ]);
    let explicit_dmg_step_exclusion = view_excludes_damage_step(&full_view);
    let excludes_damage_step = explicit_dmg_step_exclusion || has_non_battle_phase_restriction;
    let is_damage_step_window = full_view
        .has_any_seq(&[&["damage", "step"], &["damage", "calculation"]])
        && !excludes_damage_step;

    let is_battle_or_damage_event = (view.has_any_seq(&[
        &["declares", "an", "attack"],
        &["attack", "is", "declared"],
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

    let has_non_main_phase = view.has_any_word(&["standby", "end", "battle", "draw", "damage"]);
    let has_trigger_conj =
        view.has_any_word(&["if", "when", "whenever", "after"]) || view.has_seq(&["each", "time"]);
    let is_opp_turn_quick = view.has_seq(&["during", "your", "opponent's"])
        && !view.has_seq(&["except", "during", "your", "opponent's"])
        && !is_on_summon
        && !is_gy_or_banish_event
        && !view.has_any_word(&["if", "whenever", "after"])
        && !view.has_seq(&["each", "time"])
        && !view.has_any_seq(&[
            &["opponent's", "standby", "phase"],
            &["opponent's", "end", "phase"],
            &["opponent's", "draw", "phase"],
            &["declares", "an", "attack"],
            &["attack", "is", "declared"],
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
    let is_ignition_phase = (view.has_seq(&["during", "your", "main", "phase"])
        || (view.starts_with_seq(&["once", "per", "turn"]) && !has_trigger_conj)
        || (starts_with_state_guard && !view.has_any_word(&["when", "whenever", "after"])))
        && !has_non_main_phase
        && !is_battle_or_damage_event
        && !has_present_trigger_event(&view);

    let trigger_kind = if is_on_summon {
        TriggerKind::OnSummon
    } else if is_gy_or_banish_event {
        TriggerKind::GyOrBanishEvent
    } else if is_card_activation_window {
        TriggerKind::ActivationResponse
    } else if is_ignition_phase {
        TriggerKind::PhaseEvent
    } else if is_battle_or_damage_event {
        TriggerKind::BattleOrDamageEvent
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

    let opt_scope = if cond_tokens.iter().any(|t| t.tok == Token::OncePerTurn)
        || view.has_seq(&["once", "per", "turn"])
    {
        OptScope::SoftOncePerTurn
    } else {
        OptScope::None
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
        is_trap_gy_fast_condition,
        is_opponent_trigger,
        is_card_activation_window,
        is_damage_step_window,
        excludes_damage_step,
        context_item_class,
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
struct SelfConditionAttachment {
    is_gy_or_banished_self: bool,
    self_in_hand: bool,
    self_in_gy: bool,
    self_in_banished: bool,
    self_on_field: bool,
}

#[inline]
fn word_eq_any(w: &str, list: &[&str]) -> bool {
    list.iter().any(|cand| w.eq_ignore_ascii_case(cand))
}

fn clause_after_coord_has_new_subject_predicate(words: &[&str]) -> bool {
    if words.is_empty() {
        return false;
    }
    let first = words[0];
    if word_eq_any(first, &["you", "there", "they", "either", "neither"]) {
        return true;
    }
    if !word_eq_any(
        first,
        &[
            "a", "an", "the", "your", "another", "other", "no", "any", "all", "each", "both", "1",
            "2", "3",
        ],
    ) {
        return false;
    }
    for &w in words.iter().skip(1).take(10) {
        if w == ","
            || word_eq_any(
                w,
                &[
                    "if", "when", "while", "during", "except", "unless", "until", "and", "or",
                ],
            )
        {
            break;
        }
        if word_eq_any(
            w,
            &[
                "is",
                "are",
                "was",
                "were",
                "has",
                "have",
                "control",
                "controls",
                "activates",
                "declares",
                "inflicts",
                "leaves",
            ],
        ) {
            return true;
        }
    }
    false
}

fn analyze_self_condition_attachment(
    view: &ClauseTokenView<'_>,
    is_on_summon: bool,
    is_bullet_label_only: bool,
) -> SelfConditionAttachment {
    let mut out = SelfConditionAttachment::default();
    let words = view.words();

    if is_bullet_label_only {
        if words
            .iter()
            .any(|w| word_eq_any(w, &["gy", "gys", "graveyard", "graveyards"]))
        {
            out.self_in_gy = true;
            out.is_gy_or_banished_self = true;
        }
        if words
            .iter()
            .any(|w| word_eq_any(w, &["banished", "banishment"]))
        {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if words.iter().any(|w| w.eq_ignore_ascii_case("hand")) {
            out.self_in_hand = true;
        }
        if words.iter().any(|w| word_eq_any(w, &["field", "zone"])) {
            out.self_on_field = true;
        }
        return out;
    }

    // 1. Fixed idiomatic / subjectless self-location clauses (`this is the only card in your hand`, `while in your GY`, `if/when sent from the field to the GY`)
    if view.has_seq(&["this", "is", "the", "only", "card", "in", "your", "hand"]) {
        out.self_in_hand = true;
    }
    if view.has_seq(&["this", "card", "is", "destroyed"]) {
        out.is_gy_or_banished_self = true;
    }
    if view.has_any_seq(&[
        &["in", "your", "gy", "is", "this", "card"],
        &["in", "the", "gy", "is", "this", "card"],
        &["in", "your", "gy", ",", "including", "this", "card"],
        &["in", "your", "gy", ",", "except", "this", "card"],
        &["in", "your", "gy", "other", "than", "this", "card"],
    ]) {
        out.self_in_gy = true;
        out.is_gy_or_banished_self = true;
    }
    if view.has_any_seq(&[
        &["control", "this", "card"],
        &["control", "this", "monster"],
        &["controls", "this", "card"],
        &["controls", "this", "monster"],
    ]) {
        out.self_on_field = true;
    }

    // `have/has this card ... in your/the GY/hand` (e.g., Daidara-Bocchi: `if you have this card, and 2 or more Zombie monsters ..., in your GY`)
    for (idx, &w) in words.iter().enumerate() {
        if word_eq_any(w, &["have", "has"])
            && words.get(idx + 1..idx + 3).is_some_and(|p| {
                p[0].eq_ignore_ascii_case("this") && word_eq_any(p[1], &["card", "monster"])
            })
        {
            for (k, &kw) in words[idx + 3..].iter().enumerate() {
                if word_eq_any(kw, &["if", "when", "while", "during", "except"]) {
                    break;
                }
                if kw.eq_ignore_ascii_case("in") {
                    for &zw in words[idx + 3 + k + 1..].iter().take(4) {
                        if word_eq_any(zw, &["gy", "gys", "graveyard", "graveyards"]) {
                            out.self_in_gy = true;
                            out.is_gy_or_banished_self = true;
                        } else if zw.eq_ignore_ascii_case("banishment") {
                            out.self_in_banished = true;
                            out.is_gy_or_banished_self = true;
                        } else if zw.eq_ignore_ascii_case("hand") {
                            out.self_in_hand = true;
                        }
                    }
                }
            }
        }
    }

    for (idx, &w) in words.iter().enumerate() {
        if w.eq_ignore_ascii_case("while") {
            let tail = &words[idx + 1..];
            if tail.len() >= 3
                && tail[0].eq_ignore_ascii_case("in")
                && word_eq_any(tail[1], &["your", "the", "either"])
            {
                if word_eq_any(tail[2], &["gy", "gys", "graveyard", "graveyards"]) {
                    out.self_in_gy = true;
                    out.is_gy_or_banished_self = true;
                } else if tail[2].eq_ignore_ascii_case("banishment") {
                    out.self_in_banished = true;
                    out.is_gy_or_banished_self = true;
                } else if tail[2].eq_ignore_ascii_case("hand") {
                    out.self_in_hand = true;
                }
            } else if tail
                .first()
                .is_some_and(|t0| t0.eq_ignore_ascii_case("banished"))
                || (tail.len() >= 2
                    && tail[0].eq_ignore_ascii_case("currently")
                    && tail[1].eq_ignore_ascii_case("banished"))
            {
                out.self_in_banished = true;
                out.is_gy_or_banished_self = true;
            } else if (tail.len() >= 4
                && tail[0].eq_ignore_ascii_case("face-up")
                && tail[1].eq_ignore_ascii_case("on")
                && tail[2].eq_ignore_ascii_case("the")
                && tail[3].eq_ignore_ascii_case("field"))
                || (tail.len() >= 3
                    && tail[0].eq_ignore_ascii_case("on")
                    && tail[1].eq_ignore_ascii_case("the")
                    && tail[2].eq_ignore_ascii_case("field"))
                || (tail.len() >= 2
                    && tail[0].eq_ignore_ascii_case("equipped")
                    && tail[1].eq_ignore_ascii_case("to"))
            {
                out.self_on_field = true;
            }
        }
        if word_eq_any(w, &["if", "when", ","]) {
            let tail = &words[idx + 1..];
            let sent_offset = if tail
                .first()
                .is_some_and(|t0| t0.eq_ignore_ascii_case("sent"))
            {
                Some(0usize)
            } else if tail.len() >= 3
                && tail[0].eq_ignore_ascii_case("destroyed")
                && tail[1].eq_ignore_ascii_case("and")
                && tail[2].eq_ignore_ascii_case("sent")
            {
                Some(2usize)
            } else {
                None
            };
            if let Some(off) = sent_offset {
                let sent_tail = &tail[off..];
                if sent_tail.len() >= 6
                    && sent_tail[1].eq_ignore_ascii_case("from")
                    && sent_tail[2].eq_ignore_ascii_case("the")
                    && sent_tail[3].eq_ignore_ascii_case("field")
                    && sent_tail[4].eq_ignore_ascii_case("to")
                    && word_eq_any(sent_tail[5], &["the", "your"])
                    && sent_tail
                        .get(6)
                        .is_some_and(|z| word_eq_any(z, &["gy", "graveyard"]))
                {
                    out.self_in_gy = true;
                    out.is_gy_or_banished_self = true;
                }
            }
        }
    }

    // 2. Grammatical attachment for each non-oblique `this [qualifier*] (card|monster|card's)` NP
    let mut saw_subject_self = false;
    let mut i = 0;
    while i < words.len() {
        let is_itself = words[i].eq_ignore_ascii_case("itself");
        let is_coref_it = saw_subject_self
            && words[i].eq_ignore_ascii_case("it")
            && words
                .get(i + 1)
                .is_some_and(|nx| word_eq_any(nx, &["is", "was", "would", "has", "had"]));

        if !words[i].eq_ignore_ascii_case("this") && !is_coref_it && !is_itself {
            i += 1;
            continue;
        }

        let mut j = i + 1;
        let mut np_mod_banished = false;
        let mut np_mod_equipped = false;

        if !is_coref_it && !is_itself {
            if i > 0 {
                let prev = words[i - 1];
                let is_self_event_of = prev.eq_ignore_ascii_case("of")
                    && i >= 2
                    && word_eq_any(
                        words[i - 2],
                        &[
                            "activation",
                            "summon",
                            "effect",
                            "effects",
                            "owner",
                            "possession",
                        ],
                    );
                if !is_self_event_of
                    && word_eq_any(
                        prev,
                        &[
                            "except", "than", "with", "to", "as", "from", "by", "of", "into",
                            "onto", "under",
                        ],
                    )
                {
                    i += 1;
                    continue;
                }
            }

            while j < words.len() {
                let w = words[j];
                if word_eq_any(
                    w,
                    &[
                        "card",
                        "cards",
                        "card's",
                        "monster",
                        "monsters",
                        "monster's",
                        "spell",
                        "spells",
                        "trap",
                        "traps",
                    ],
                ) {
                    break;
                }
                if w.eq_ignore_ascii_case("banished") {
                    np_mod_banished = true;
                    j += 1;
                    continue;
                }
                if w.eq_ignore_ascii_case("equipped") {
                    np_mod_equipped = true;
                    j += 1;
                    continue;
                }
                if w == ","
                    || w == "\""
                    || word_eq_any(
                        w,
                        &[
                            "set",
                            "face-up",
                            "face-down",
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
                            "effect",
                            "tuner",
                            "continuous",
                            "equip",
                            "field",
                            "quick-play",
                            "counter",
                            "gemini",
                            "spirit",
                            "union",
                            "toon",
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
                            "or",
                            "and",
                        ],
                    )
                {
                    j += 1;
                    continue;
                }
                break;
            }

            if j >= words.len()
                || !word_eq_any(
                    words[j],
                    &[
                        "card",
                        "cards",
                        "card's",
                        "monster",
                        "monsters",
                        "monster's",
                        "spell",
                        "spells",
                        "trap",
                        "traps",
                    ],
                )
            {
                i += 1;
                continue;
            }
            if words[j].ends_with("'s")
                && words
                    .get(j + 1)
                    .is_some_and(|nx| word_eq_any(nx, &["activation", "summon", "effect"]))
            {
                j += 1;
            }
            saw_subject_self = true;
        } else {
            j = i;
        }

        if np_mod_banished {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if np_mod_equipped {
            out.self_on_field = true;
        }

        // If `this card` is the direct object of an active movement verb (`sends/sending/discards/tributes/detaches this card ... to [your/the] GY` or `banishes/banishing this card`),
        // bind the destination/origin zone to `this card`.
        let preceded_by_active_send = i > 0
            && word_eq_any(
                words[i - 1],
                &[
                    "send",
                    "sends",
                    "sent",
                    "sending",
                    "discard",
                    "discards",
                    "discarded",
                    "discarding",
                    "tribute",
                    "tributes",
                    "tributed",
                    "tributing",
                    "detach",
                    "detaches",
                    "detached",
                    "detaching",
                    "use",
                    "uses",
                    "used",
                    "using",
                ],
            );
        let preceded_by_active_banish = i > 0
            && word_eq_any(
                words[i - 1],
                &["banish", "banishes", "banished", "banishing"],
            );
        if preceded_by_active_banish {
            out.self_in_banished = true;
            out.is_gy_or_banished_self = true;
        }
        if preceded_by_active_send || preceded_by_active_banish {
            for (t_idx, &tw) in words[j + 1..].iter().take(12).enumerate() {
                if word_eq_any(tw, &["if", "when", "while", "during", "except"]) {
                    break;
                }
                if word_eq_any(tw, &["to", "from"]) {
                    for &zw in words[j + 1 + t_idx + 1..].iter().take(4) {
                        if word_eq_any(zw, &["gy", "gys", "graveyard", "graveyards"]) {
                            out.is_gy_or_banished_self = true;
                            if tw.eq_ignore_ascii_case("to") {
                                out.self_in_gy = true;
                            }
                        } else if zw.eq_ignore_ascii_case("banishment") {
                            out.is_gy_or_banished_self = true;
                            if tw.eq_ignore_ascii_case("to") {
                                out.self_in_banished = true;
                            }
                        }
                    }
                }
            }
        }

        let mut m = j + 1;
        let mut post_np_hand = false;
        let mut post_np_gy = false;
        let mut post_np_banished = false;
        let mut post_np_field = false;

        // Scan optional post-nominal modifiers (`you control`, `in your Pendulum Zone`, `in the Spell & Trap Zone`, `, while ...,`)
        // before `this card`'s own verb / copula.
        while m < words.len() {
            let w = words[m];
            if word_eq_any(
                w,
                &[
                    "is", "are", "was", "were", "has", "had", "can", "cannot", "would", "points",
                    "destroys", "battles", "attacks", "attacked", "battled", "inflicts", "leaves",
                ],
            ) {
                break;
            }
            if w == "," {
                if words
                    .get(m + 1)
                    .is_some_and(|nx| word_eq_any(nx, &["is", "are", "was", "were", "would"]))
                {
                    m += 1;
                    break;
                }
                if words.get(m + 1).is_some_and(|nx| {
                    word_eq_any(nx, &["while", "equipped", "face-up", "set", "not"])
                }) {
                    if let Some(close_rel) = words[m + 1..].iter().position(|&cw| cw == ",") {
                        let after_close = m + 1 + close_rel + 1;
                        if words.get(after_close).is_some_and(|aw| {
                            word_eq_any(aw, &["is", "are", "was", "were", "would"])
                        }) {
                            m = after_close;
                            break;
                        }
                    }
                }
                break;
            }
            if word_eq_any(
                w,
                &[
                    "if", "when", "while", "whenever", "during", "except", "unless", "until",
                    "before", "after",
                ],
            ) {
                break;
            }
            if word_eq_any(w, &["and", "or"])
                && clause_after_coord_has_new_subject_predicate(&words[m + 1..])
            {
                // Keep scanning if `this card and <NP> are/were ...` forms a joint plural subject
                let is_joint_plural_subject = w.eq_ignore_ascii_case("and")
                    && words[m + 1..]
                        .iter()
                        .take(8)
                        .any(|jw| word_eq_any(jw, &["are", "were"]));
                if !is_joint_plural_subject {
                    break;
                }
            }
            if w.eq_ignore_ascii_case("control")
                || w.eq_ignore_ascii_case("controls")
                || (w.eq_ignore_ascii_case("on")
                    && words.get(m + 1..m + 3).is_some_and(|p| {
                        p[0].eq_ignore_ascii_case("the") && p[1].eq_ignore_ascii_case("field")
                    }))
            {
                post_np_field = true;
            } else if w.eq_ignore_ascii_case("in") {
                let tail = &words[m + 1..];
                for &zw in tail.iter().take(5) {
                    if zw == ","
                        || word_eq_any(zw, &["is", "was", "if", "when", "while", "and", "with"])
                    {
                        break;
                    }
                    if zw.eq_ignore_ascii_case("hand") {
                        post_np_hand = true;
                    } else if word_eq_any(zw, &["gy", "gys", "graveyard", "graveyards"]) {
                        post_np_gy = true;
                    } else if zw.eq_ignore_ascii_case("banishment") {
                        post_np_banished = true;
                    } else if word_eq_any(zw, &["zone", "zones", "field"]) {
                        post_np_field = true;
                    }
                }
            }
            m += 1;
        }

        // Case A: Active finite verb on `this card` (`this card points to`, `this card destroys`, `this card battles`, `this card leaves`)
        // Bounds `this card`'s relative/subordinate clause immediately so outer matrix predicates never attach to `this card`.
        if let Some(&verb) = words.get(m) {
            if word_eq_any(
                verb,
                &[
                    "points", "destroys", "battles", "attacks", "attacked", "battled", "inflicts",
                ],
            ) {
                out.self_on_field = true;
                i = m + 1;
                continue;
            }
            if verb.eq_ignore_ascii_case("leaves") {
                i = m + 1;
                continue;
            }
            if word_eq_any(verb, &["has", "had"])
                && !words
                    .get(m + 1)
                    .is_some_and(|nx| word_eq_any(nx, &["been", "left"]))
            {
                out.self_on_field = true;
                i = m + 1;
                continue;
            }
        }

        // Case B: Copula / passive auxiliary VP on `this card` (`is ...`, `was ...`, `would be ...`, `has been ...`)
        if words
            .get(m)
            .is_some_and(|v| word_eq_any(v, &["is", "are", "was", "were", "would", "has", "had"]))
        {
            let mut vp_end = m + 1;
            while vp_end < words.len() {
                let w = words[vp_end];
                if word_eq_any(
                    w,
                    &[
                        "if", "when", "whenever", "once", "except", "unless", "until", "before",
                        "after",
                    ],
                ) || (w.eq_ignore_ascii_case("because")
                    && !words
                        .get(vp_end + 1)
                        .is_some_and(|nx| nx.eq_ignore_ascii_case("of")))
                {
                    break;
                }
                if word_eq_any(w, &["while", "during"])
                    && clause_after_coord_has_new_subject_predicate(&words[vp_end + 1..])
                {
                    break;
                }
                if w == "," {
                    let mut after_comma = &words[vp_end + 1..];
                    if after_comma
                        .first()
                        .is_some_and(|c| word_eq_any(c, &["and", "or", "and/or"]))
                    {
                        after_comma = &after_comma[1..];
                    }
                    if after_comma.first().is_some_and(|nx| {
                        word_eq_any(nx, &["if", "when", "while", "during", "except"])
                    }) || clause_after_coord_has_new_subject_predicate(after_comma)
                    {
                        break;
                    }
                }
                if word_eq_any(w, &["and", "or"])
                    && clause_after_coord_has_new_subject_predicate(&words[vp_end + 1..])
                {
                    break;
                }
                vp_end += 1;
            }

            let vp = &words[m..vp_end];
            let mut vp_moves_or_destroys_self =
                vp.iter().any(|w| word_eq_any(w, &["destroyed", "left"]));

            for (v_idx, &vw) in vp.iter().enumerate() {
                if word_eq_any(
                    vw,
                    &[
                        "sent",
                        "discarded",
                        "tributed",
                        "detached",
                        "summoned",
                        "added",
                        "returned",
                        "shuffled",
                        "placed",
                        "set",
                    ],
                ) {
                    vp_moves_or_destroys_self = true;
                    let after_verb = &vp[v_idx + 1..];
                    for (t_idx, &tw) in after_verb.iter().enumerate() {
                        if word_eq_any(tw, &["to", "from"]) {
                            for &zw in after_verb[t_idx + 1..].iter().take(4) {
                                if word_eq_any(zw, &["gy", "gys", "graveyard", "graveyards"]) {
                                    out.is_gy_or_banished_self = true;
                                    if tw.eq_ignore_ascii_case("to") {
                                        out.self_in_gy = true;
                                    }
                                } else if zw.eq_ignore_ascii_case("banishment") {
                                    out.is_gy_or_banished_self = true;
                                    if tw.eq_ignore_ascii_case("to") {
                                        out.self_in_banished = true;
                                    }
                                }
                            }
                        }
                    }
                } else if vw.eq_ignore_ascii_case("banished") {
                    let banished_by_self = vp[..v_idx]
                        .last()
                        .is_some_and(|p| word_eq_any(p, &["a", "an", "the", "1", "2", "3"]));
                    if !banished_by_self {
                        out.self_in_banished = true;
                        out.is_gy_or_banished_self = true;
                        vp_moves_or_destroys_self = true;
                    }
                } else if vw.eq_ignore_ascii_case("in") {
                    let prev_from = v_idx > 0 && vp[v_idx - 1].eq_ignore_ascii_case("from");
                    let copula_in = v_idx > 0
                        && word_eq_any(
                            vp[v_idx - 1],
                            &["is", "are", "was", "were", "currently", "still", "now"],
                        );
                    if !prev_from && (copula_in || !vp_moves_or_destroys_self) {
                        for &zw in vp[v_idx + 1..].iter().take(12) {
                            if zw.eq_ignore_ascii_case("hand") {
                                out.self_in_hand = true;
                            } else if word_eq_any(zw, &["gy", "gys", "graveyard", "graveyards"]) {
                                out.self_in_gy = true;
                                out.is_gy_or_banished_self = true;
                            } else if zw.eq_ignore_ascii_case("banishment") {
                                out.self_in_banished = true;
                                out.is_gy_or_banished_self = true;
                            } else if word_eq_any(zw, &["zone", "zones"]) {
                                out.self_on_field = true;
                            }
                        }
                    }
                } else if !vp_moves_or_destroys_self
                    && (vw.eq_ignore_ascii_case("equipped")
                        || (vw.eq_ignore_ascii_case("on")
                            && vp.get(v_idx + 1..v_idx + 3).is_some_and(|p| {
                                p[0].eq_ignore_ascii_case("the")
                                    && p[1].eq_ignore_ascii_case("field")
                            })))
                {
                    out.self_on_field = true;
                }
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
                if post_np_field && !out.self_in_hand && !out.self_in_gy && !out.self_in_banished {
                    out.self_on_field = true;
                }
            }

            i = vp_end;
            continue;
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

        i = m;
    }

    if is_on_summon {
        out.self_in_gy = false;
        out.self_in_banished = false;
        out.self_in_hand = false;
    }
    if out.self_in_gy || out.self_in_banished || out.self_in_hand || out.is_gy_or_banished_self {
        out.self_on_field = false;
    }
    out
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

fn view_excludes_damage_step(view: &ClauseTokenView<'_>) -> bool {
    let words = view.words();
    for (idx, w) in words.iter().enumerate() {
        if w.eq_ignore_ascii_case("damage")
            && words
                .get(idx + 1)
                .is_some_and(|n| n.eq_ignore_ascii_case("step"))
        {
            let start = idx.saturating_sub(8);
            if words[start..idx]
                .iter()
                .any(|pw| pw.eq_ignore_ascii_case("except") || pw.eq_ignore_ascii_case("not"))
            {
                return true;
            }
        }
    }
    false
}

fn build_cost_or_target_clause(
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
    let initial_chunk = crate::chunker::chunk_sub_clause_in_context(target_slice, cost_tokens);
    let top_target = initial_chunk.top_level_action_tokens(target_slice);
    let qual_bound = top_target
        .iter()
        .enumerate()
        .position(|(idx, t)| {
            !t.in_paren
                && ((t.tok == Token::UpToKw
                    && top_target.get(idx + 1).is_some_and(|n| n.is_word("the"))
                    && top_target.get(idx + 2).is_some_and(|n| n.is_word("number")))
                    || (t.is_word("equal")
                        && top_target.get(idx + 1).is_some_and(|n| n.is_word("to")))
                    || (t.is_word("for")
                        && top_target.get(idx + 1).is_some_and(|n| n.is_word("each")))
                    || (t.is_word("if")
                        && top_target.get(idx + 1).is_some_and(|n| n.is_word("you"))
                        && top_target
                            .get(idx + 2)
                            .is_some_and(|n| n.is_word("control"))))
        })
        .unwrap_or(top_target.len());
    let bounded_target = &top_target[..qual_bound];
    let target_view = ClauseTokenView::from_tokens(bounded_target);
    let owned_target_chunk;
    let target_chunk = if bounded_target.len() == target_slice.len() {
        &initial_chunk
    } else {
        owned_target_chunk =
            crate::chunker::chunk_sub_clause_in_context(bounded_target, cost_tokens);
        &owned_target_chunk
    };

    let mut target_zones = Vec::new();
    if targets {
        target_zones = target_chunk.infer_source_zones(bounded_target, &[DuelZone::Field]);
    }

    let target_sem = target_chunk.resolve_location_semantics(bounded_target, cost_tokens, true);
    let target_controller = match target_sem.explicit_from_controller {
        TargetController::SelfCard => TargetController::SelfControl,
        other => other,
    };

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
    let activates_from_hand_self = view.has_seq(&["discard", "this", "card"])
        || (view.has_self_ref()
            && view.has_any_seq(&[&["from", "your", "hand"], &["in", "your", "hand"]]));
    let banishes_self_from_gy = view.has_any_seq(&[
        &["banish", "this", "card", "from", "your", "gy"],
        &["banish", "this", "card", "from", "the", "gy"],
        &["banish", "this", "card", "from", "your", "graveyard"],
    ]);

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
        summary_label: format_clause_summary_label(cost_str, 32),
        queries: Vec::new(),
        visual_steps: Vec::new(),
    }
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

    let matches: Vec<(usize, usize, ConjunctionKind)> = tokens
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
                Some((token_base + t.span.start, token_base + t.span.end, kind))
            }
            (true, Token::Comma) => {
                if tokens
                    .get(idx + 1)
                    .is_some_and(|t1| !t1.in_paren && t1.tok == Token::And)
                    && tokens
                        .get(idx + 2)
                        .is_some_and(|t2| !t2.in_paren && t2.is_word("if"))
                    && tokens
                        .get(idx + 3)
                        .is_some_and(|t3| !t3.in_paren && t3.is_any_word(&["you", "it", "they"]))
                    && tokens[idx + 4..]
                        .iter()
                        .any(|nt| !nt.in_paren && nt.tok == Token::Comma)
                {
                    let end_tok = &tokens[idx + 1];
                    Some((
                        token_base + t.span.start,
                        token_base + end_tok.span.end,
                        ConjunctionKind::AndIfYouDo,
                    ))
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

    for (idx, &(c_abs_start, c_abs_end, kind)) in matches.iter().enumerate() {
        let next_abs_start = matches.get(idx + 1).map(|m| m.0).unwrap_or(res_span.end);
        let full_sub_span = Span::new(c_abs_start, next_abs_start);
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
        is_self_lock: false,
        is_floodgate: false,
        is_tribute_removal: false,
        is_control_or_st_place_removal: false,
        is_hand_rip: false,
        is_direct_st_set: false,
        is_quick_extra_summon: false,
        is_deck_search: false,
        is_grave_banish_recovery: false,
        is_non_targeting_opponent_choice: false,
        is_battle_indestructible: false,
        is_attack_target_immune: false,
        is_damage_prevention: false,
        is_piercing: false,
        is_direct_attack: false,
        is_multi_attack: false,
        is_extra_normal_summon: false,
        is_material_extension: false,
        ignores_summon_conditions: false,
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
    for sub in &mut resolution.sub_clauses {
        let body_span = sub.body_span();
        let rel_body = Span::new(
            body_span.start.saturating_sub(token_base),
            body_span.end.saturating_sub(token_base),
        );
        let sub_tokens = slice_tokens_in_span(res_tokens, rel_body);
        let sub_chunk = crate::chunker::chunk_sub_clause_in_context(sub_tokens, res_tokens);
        let mut loc_sem = sub_chunk.resolve_location_semantics(sub_tokens, res_tokens, true);
        if (loc_sem.actor == ClauseActor::You || prev_sub_actor == ClauseActor::Both)
            && prev_sub_actor != ClauseActor::You
            && crate::query::starts_with_third_person_verb(sub_tokens)
        {
            loc_sem.actor = prev_sub_actor;
        }
        prev_sub_actor = loc_sem.actor;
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
            Some(pos) if pos > 0 => ClauseTokenView::from_tokens(&sub_tokens[..pos]),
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

        sub.is_unaffected = sub_view.has_seq(&["unaffected", "by"])
            && !sub_view.has_seq(&["except", "monsters", "that", "are", "unaffected"]);
        sub.is_target_immune = sub_view.has_any_seq(&[
            &["cannot", "be", "targeted"],
            &["opponent", "cannot", "target"],
            &["neither", "player", "can", "target"],
        ]);
        sub.is_destruction_immune = sub_view.has_any_seq(&[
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
        ]) || (sub_has_cannot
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
            || (sub_view.has_seq(&["monsters", "you", "control", "cannot", "be", "destroyed"])
                && !sub_view.has_any_seq(&[
                    &[
                        "monsters",
                        "you",
                        "control",
                        "cannot",
                        "be",
                        "destroyed",
                        "by",
                        "battle",
                    ],
                    &[
                        "monsters",
                        "you",
                        "control",
                        "cannot",
                        "be",
                        "destroyed",
                        "by",
                        "this",
                        "battle",
                    ],
                ]))
            || (sub_view.has_seq(&["would", "be", "destroyed"])
                && sub_view.has_seq(&["is", "not", "destroyed"])
                && sub_view.has_any_word(&["effect", "effects"]));

        sub.is_unrespondable = (sub_has_cannot
            && (sub_view.has_seq(&["in", "response", "to"])
                || sub_view.has_seq(&[
                    "cannot", "activate", "cards", "or", "effects", "when", "that", "monster", "is",
                ])))
            || sub_view.has_seq(&["cannot", "be", "negated"]);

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
            && sub_view.has_any_word(&[
                "summon", "summons", "attack", "attacks", "activate", "material",
            ]);

        sub.is_self_lock = sub_view.has_seq(&["you", "cannot"])
            || has_non_opt_you_can_only
            || ((sub_view.has_any_seq(&[
                &["this", "card", "cannot", "attack"],
                &["this", "card", "cannot", "declare", "an", "attack"],
                &["it", "cannot", "attack"],
                &["it", "cannot", "declare", "an", "attack"],
                &["they", "cannot", "attack"],
                &["they", "cannot", "declare", "an", "attack"],
                &["your", "monsters", "cannot", "attack"],
                &["monsters", "you", "control", "cannot", "attack"],
            ]) || sub_view.starts_with_seq(&["cannot", "attack"])
                || sub_view.starts_with_seq(&["cannot", "declare", "an", "attack"]))
                && !sub_view.has_seq(&["monsters", "your", "opponent", "controls"])
                && !sub_view.has_seq(&["opponent's", "monsters"]));

        sub.is_floodgate = (sub_view.has_seq(&["neither", "player", "can"])
            && !sub_view.has_any_seq(&[
                &["neither", "player", "can", "target"],
                &["neither", "player", "can", "destroy"],
                &["in", "response", "to"],
                &["take", "any", "battle", "damage"],
            ]))
            || sub_view.has_any_seq(&[
                &["cards", "cannot", "be", "added"],
                &["cannot", "be", "banished"],
                &["each", "player", "can", "only", "control", "1"],
                &["each", "player", "can", "only", "special", "summon"],
                &["must", "first", "be", "set"],
                &["both", "players", "must", "set"],
                &["cannot", "be", "activated", "until"],
                &["to", "the", "gy", "is", "banished", "instead"],
                &["to", "the", "graveyard", "is", "banished", "instead"],
                &["to", "your", "gy", "is", "banished", "instead"],
                &[
                    "to",
                    "your",
                    "opponent's",
                    "gy",
                    "is",
                    "banished",
                    "instead",
                ],
                &["monsters", "cannot", "activate", "their", "effects"],
                &["monster", "effects", "cannot", "be", "activated"],
                &["spells", "and", "traps", "cannot", "be", "activated"],
                &["spell/trap", "cards", "cannot", "be", "activated"],
                &["cards", "and", "effects", "cannot", "be", "activated"],
                &["cannot", "activate", "monster", "effects"],
                &["player", "who", "summoned", "it", "cannot"],
            ])
            || (sub_view.has_seq(&["cannot", "activate", "their", "effects"])
                && !sub_view.has_self_ref()
                && !sub_view.has_any_seq(&[
                    &["it", "cannot", "activate"],
                    &["they", "cannot", "activate"],
                    &["that", "monster", "cannot", "activate"],
                    &["those", "monsters", "cannot", "activate"],
                    &["monsters", "you", "control", "cannot", "activate"],
                ]))
            || (sub_view.has_seq(&["cannot", "change", "their", "battle", "positions"])
                && !sub_view.has_self_ref()
                && !sub_view.has_seq(&["monsters", "you", "control"]))
            || (sub_view.has_seq(&["monsters", "cannot", "be", "special", "summoned"])
                && !sub_view.has_self_ref())
            || (sub_view.has_any_seq(&[
                &["monsters", "cannot", "attack"],
                &[
                    "monsters", "this", "card", "points", "to", "cannot", "attack",
                ],
            ]) && !sub_view.has_any_seq(&[
                &["your", "monsters", "cannot", "attack"],
                &["other", "monsters", "cannot", "attack"],
                &["monsters", "you", "control", "cannot", "attack"],
            ]))
            || (sub_view.has_any_seq(&[
                &["is", "banished", "instead"],
                &["are", "banished", "instead"],
            ]) && sub_view.has_zone(DuelZone::GY)
                && !sub_view.has_self_ref())
            || (sub_view.has_any_word(&["opponent", "opponent's"])
                && sub_view.has_seq(&["cannot", "be", "used", "as", "material"]))
            || (sub_view.has_seq(&["opponent", "cannot"])
                && !sub_view.has_any_seq(&[
                    &["opponent", "cannot", "target"],
                    &["opponent", "cannot", "destroy"],
                    &["in", "response", "to"],
                    &[
                        "cannot", "activate", "cards", "or", "effects", "when", "that", "monster",
                        "is",
                    ],
                ])
                && sub_view.has_any_seq(&[
                    &["opponent", "cannot", "activate"],
                    &["opponent", "cannot", "special", "summon"],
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
                ]));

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

        sub.is_quick_extra_summon = !main_has_cannot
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

        sub.is_battle_indestructible = sub_view.has_any_seq(&[
            &["cannot", "be", "destroyed", "by", "battle"],
            &["cannot", "be", "destroyed", "by", "that", "battle"],
            &["not", "destroyed", "by", "battle"],
            &["not", "destroyed", "by", "that", "battle"],
        ]) || (sub_view.has_seq(&["would", "be", "destroyed"])
            && sub_view.has_seq(&["is", "not", "destroyed"])
            && sub_view.has_word("battle"))
            || (sub_view.has_seq(&["neither", "can", "be", "destroyed"])
                && sub_view.has_word("battle"));
        sub.is_attack_target_immune = sub_view
            .has_any_seq(&[&["for", "attacks"], &["for", "an", "attack"]])
            && (sub_view.has_any_seq(&[
                &["cannot", "target"],
                &["cannot", "be", "targeted"],
                &["can't", "target"],
                &["can't", "be", "targeted"],
            ]) || (main_has_cannot && sub_view.has_any_word(&["target", "targeted"])));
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
        sub.is_extra_normal_summon = !main_has_cannot
            && (sub_view.has_any_seq(&[
                &["in", "addition", "to", "your", "normal"],
                &["additional", "normal", "summon"],
                &["normal", "summon", "1", "more"],
                &["conduct", "2", "normal", "summons"],
                &["up", "to", "2", "normal", "summons"],
                &["up", "to", "3", "normal", "summons"],
            ]) || (sub_view.has_verb(ActionVerbToken::NormalSummon)
                && !sub_view.has_any_seq(&[
                    &["when", "this", "card", "is", "normal"],
                    &["when", "this", "card", "is", "tribute"],
                    &["if", "this", "card", "is", "normal"],
                    &["if", "this", "card", "is", "tribute"],
                    &["this", "tribute", "summoned"],
                    &["this", "normal", "summoned"],
                    &["a", "tribute", "summoned"],
                    &["a", "tribute", "summon"],
                    &["for", "a", "tribute", "summon"],
                ])));
        sub.is_material_extension = !main_has_cannot
            && !sub_has_cannot
            && sub_view.has_any_seq(&[
                &["used", "as", "material"],
                &["used", "as", "synchro", "material"],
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
            ]);
        sub.ignores_summon_conditions = sub_view.has_any_seq(&[
            &["ignoring", "its", "summoning", "conditions"],
            &["ignoring", "their", "summoning", "conditions"],
            &["ignoring", "the", "summoning", "conditions"],
        ]);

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
        ]);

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
        {
            sub.polarity = ClausePolarity::Protection;
        } else if sub.is_floodgate || sub.is_self_lock || main_has_cannot {
            sub.polarity = ClausePolarity::Prohibition;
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
        || scoped_has_seq(&["field", "cards"]);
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
