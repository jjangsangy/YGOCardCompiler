use crate::lexer::{split_outer_trivia, tokenize_psct, SpannedToken, Token};
use crate::types::{
    AnnotatedSpan, ConditionClause, ConjunctionKind, ConjunctionToken, CostOrTargetClause,
    EntitySpan, ParsedSentence, ResolutionClause, ResolutionSubClause, Span,
};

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
        return ParsedSentence {
            span: sentence_span,
            leading_trivia,
            condition: None,
            cost_or_target: None,
            resolution: ResolutionClause {
                span: content_span,
                sub_clauses: Vec::new(),
            },
            trailing_trivia,
        };
    }

    let content_str = content_span.slice(raw_text);
    let base = content_span.start;
    let tokens = tokenize_psct(content_str);

    let colon_rel = tokens
        .iter()
        .find(|t| !t.in_paren && t.tok == Token::Colon)
        .map(|t| t.span.start);
    let semi_rel = tokens
        .iter()
        .find(|t| !t.in_paren && t.tok == Token::Semicolon)
        .map(|t| t.span.start);

    // A colon is only a valid Condition separator if it precedes any semicolon
    let valid_colon_rel = match (colon_rel, semi_rel) {
        (Some(c), Some(s)) if c < s => Some(c),
        (Some(c), None) => Some(c),
        _ => None,
    };

    let mut cursor_rel = 0usize;

    let condition = match valid_colon_rel {
        Some(c_rel) => {
            let clause_span = Span::new(base, base + c_rel);
            let colon_span = Span::new(base + c_rel, base + c_rel + 1);
            let is_quick_effect = has_quick_effect_token(&tokens, 0, c_rel);
            cursor_rel = c_rel + 1;
            Some(ConditionClause {
                span: clause_span,
                colon_span,
                leaves: initial_leaves(clause_span),
                is_quick_effect,
                queries: Vec::new(),
                visual_steps: Vec::new(),
            })
        }
        None => None,
    };

    let cost_or_target = match semi_rel {
        Some(s_rel) if s_rel >= cursor_rel => {
            let clause_span = Span::new(base + cursor_rel, base + s_rel);
            let semicolon_span = Span::new(base + s_rel, base + s_rel + 1);
            let is_quick_effect = has_quick_effect_token(&tokens, cursor_rel, s_rel);
            let targets = has_target_token(&tokens, cursor_rel, s_rel);
            cursor_rel = s_rel + 1;
            Some(CostOrTargetClause {
                span: clause_span,
                semicolon_span,
                leaves: initial_leaves(clause_span),
                is_quick_effect,
                targets,
                queries: Vec::new(),
                visual_steps: Vec::new(),
            })
        }
        _ => None,
    };

    let res_span = Span::new(base + cursor_rel, content_span.end);
    let resolution = parse_resolution_clause(raw_text, res_span);

    ParsedSentence {
        span: sentence_span,
        leading_trivia,
        condition,
        cost_or_target,
        resolution,
        trailing_trivia,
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

fn has_quick_effect_token(tokens: &[SpannedToken<'_>], start: usize, end: usize) -> bool {
    tokens.iter().any(|t| {
        t.span.start >= start
            && t.span.end <= end
            && matches!(t.tok, Token::QuickEffectMarker | Token::DuringEitherPlayers)
    })
}

fn has_target_token(tokens: &[SpannedToken<'_>], start: usize, end: usize) -> bool {
    tokens.iter().any(|t| {
        !t.in_paren
            && t.span.start >= start
            && t.span.end <= end
            && t.slice.eq_ignore_ascii_case("target")
    })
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
        };
    }

    let res_str = res_span.slice(raw_text);
    let len = res_str.len();
    let tokens = tokenize_psct(res_str);

    let matches: Vec<(usize, usize, ConjunctionKind)> = tokens
        .iter()
        .filter_map(|t| match (!t.in_paren, t.tok) {
            (true, Token::Conjunction(kind)) => Some((t.span.start, t.span.end, kind)),
            _ => None,
        })
        .collect();

    let base = res_span.start;
    if matches.is_empty() {
        return ResolutionClause {
            span: res_span,
            sub_clauses: vec![ResolutionSubClause {
                span: res_span,
                leading_conjunction: None,
                leaves: initial_leaves(res_span),
                queries: Vec::new(),
                visual_steps: Vec::new(),
            }],
        };
    }

    let mut sub_clauses = Vec::with_capacity(matches.len() + 1);

    // First sub-clause before the first conjunction
    let first_end = matches[0].0;
    let first_span = Span::new(base, base + first_end);
    sub_clauses.push(ResolutionSubClause {
        span: first_span,
        leading_conjunction: None,
        leaves: initial_leaves(first_span),
        queries: Vec::new(),
        visual_steps: Vec::new(),
    });

    for (idx, &(c_start, c_end, kind)) in matches.iter().enumerate() {
        let next_start = matches.get(idx + 1).map(|m| m.0).unwrap_or(len);
        let full_sub_span = Span::new(base + c_start, base + next_start);
        let conj_span = Span::new(base + c_start, base + c_end);
        let body_span = Span::new(base + c_end, base + next_start);

        sub_clauses.push(ResolutionSubClause {
            span: full_sub_span,
            leading_conjunction: Some(ConjunctionToken {
                span: conj_span,
                kind,
            }),
            leaves: initial_leaves(body_span),
            queries: Vec::new(),
            visual_steps: Vec::new(),
        });
    }

    ResolutionClause {
        span: res_span,
        sub_clauses,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_condition_cost_and_conjunctions_losslessly() {
        let text = r#"If this card is Normal or Special Summoned: You can discard 1 card; destroy 1 card on the field, and if you do, draw 1 card, then banish 1 card from your GY."#;
        let sent = parse_sentence(text, Span::new(0, text.len()));
        assert!(sent.condition.is_some());
        assert!(sent.cost_or_target.is_some());
        assert_eq!(sent.resolution.sub_clauses.len(), 3);
        assert_eq!(sent.resolution.sub_clauses[0].leading_conjunction, None);
        assert_eq!(
            sent.resolution.sub_clauses[1]
                .leading_conjunction
                .as_ref()
                .unwrap()
                .kind,
            ConjunctionKind::AndIfYouDo
        );
        assert_eq!(
            sent.resolution.sub_clauses[2]
                .leading_conjunction
                .as_ref()
                .unwrap()
                .kind,
            ConjunctionKind::Then
        );

        // Verify lossless leaf reconstruction
        let mut leaves = Vec::new();
        sent.collect_leaf_spans(&mut leaves);
        let reconstructed: String = leaves.iter().map(|s| s.slice(text)).collect();
        assert_eq!(reconstructed, text);
    }

    #[test]
    fn parses_rokket_loader_and_clause_queries_across_condition_cost_and_resolution() {
        use crate::compile_card_text;
        use crate::db::CardIndex;
        use crate::lexer::LevelKind;
        use crate::query::{CardCategoryFilter, CardQuery, CmpOp};
        use crate::types::{Attribute, Block, Race};

        let index = CardIndex::builtin_demo_index();
        let rokket_loader_text = "If this card is Normal or Special Summoned: You can add 1 Level 7 DARK Dragon monster from your Deck to your hand, also you cannot Special Summon from the Extra Deck for the rest of this turn, except DARK monsters. You can target 1 face-up monster on the field and declare 1 Attribute; that monster becomes that Attribute until the end of this turn. You can only use each effect of \"Rokket Loader\" once per turn.";
        let doc = compile_card_text(rokket_loader_text, None, Some(&index));
        assert_eq!(doc.reconstruct(), rokket_loader_text);

        let Block::NumberedEffect { sentences, .. } = &doc.monster_blocks[0] else {
            panic!("Expected NumberedEffect on Rokket Loader");
        };
        let sent = &sentences[0];
        assert_eq!(sent.resolution.sub_clauses.len(), 2);
        let expected_lv7_dark_dragon = CardQuery::And(vec![
            CardQuery::LevelRankLink {
                kind: LevelKind::Level,
                op: CmpOp::Eq,
                value: 7,
            },
            CardQuery::Attribute(Attribute::DARK.bits()),
            CardQuery::Race(Race::DRAGON.bits()),
            CardQuery::Category(CardCategoryFilter::Monster),
        ]);
        assert!(
            sent.all_queries().contains(&&expected_lv7_dark_dragon),
            "Rokket Loader parsed sentence must include Level 7 DARK Dragon monster query"
        );
    }
}
