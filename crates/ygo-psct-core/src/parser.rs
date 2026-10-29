use crate::lexer::{find_top_level_byte, split_outer_trivia, ProtectionMap};
use crate::types::{
    AnnotatedSpan, ConditionClause, ConjunctionKind, ConjunctionToken, CostOrTargetClause,
    EntitySpan, ParsedSentence, ResolutionClause, ResolutionSubClause, Span,
};

/// Parses a single sentence slice `raw_text[sentence_span.start..sentence_span.end]`
/// into its PSCT Condition (`:`), Cost/Target (`;`), and Resolution sub-clauses.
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
    let map = ProtectionMap::build(content_str);

    let colon_rel = find_top_level_byte(content_str, &map, b':');
    let semi_rel = find_top_level_byte(content_str, &map, b';');

    // A colon is only a valid Condition separator if it precedes any semicolon
    let valid_colon_rel = match (colon_rel, semi_rel) {
        (Some(c), Some(s)) if c < s => Some(c),
        (Some(c), None) => Some(c),
        _ => None,
    };

    let mut cursor_rel = 0usize;

    let condition = if let Some(c_rel) = valid_colon_rel {
        let clause_span = Span::new(base, base + c_rel);
        let colon_span = Span::new(base + c_rel, base + c_rel + 1);
        let clause_text = &content_str[..c_rel];
        let is_quick_effect = contains_quick_effect_marker(clause_text);
        cursor_rel = c_rel + 1;
        Some(ConditionClause {
            span: clause_span,
            colon_span,
            leaves: initial_leaves(clause_span),
            is_quick_effect,
            visual_steps: Vec::new(),
        })
    } else {
        None
    };

    let cost_or_target = if let Some(s_rel) = semi_rel {
        if s_rel >= cursor_rel {
            let clause_span = Span::new(base + cursor_rel, base + s_rel);
            let semicolon_span = Span::new(base + s_rel, base + s_rel + 1);
            let clause_text = &content_str[cursor_rel..s_rel];
            let is_quick_effect = contains_quick_effect_marker(clause_text);
            let targets = contains_target_keyword(clause_text);
            cursor_rel = s_rel + 1;
            Some(CostOrTargetClause {
                span: clause_span,
                semicolon_span,
                leaves: initial_leaves(clause_span),
                is_quick_effect,
                targets,
                visual_steps: Vec::new(),
            })
        } else {
            None
        }
    } else {
        None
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
    if span.is_empty() {
        Vec::new()
    } else {
        vec![AnnotatedSpan {
            span,
            entity: EntitySpan::PlainText,
        }]
    }
}

fn contains_quick_effect_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("(quick effect)") || lower.contains("during either player's")
}

fn contains_target_keyword(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("target ")
}

/// Splits a resolution clause at top-level PSCT conjunctions:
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
    let map = ProtectionMap::build(res_str);
    let lower = res_str.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let len = bytes.len();

    // Ordered from longest/most-specific to shortest so ", also, after that" wins over ", also"
    const PATTERNS: &[(&str, ConjunctionKind)] = &[
        (", and if you do, ", ConjunctionKind::AndIfYouDo),
        (", and if you do,", ConjunctionKind::AndIfYouDo),
        (", also, after that, ", ConjunctionKind::AlsoAfterThat),
        (", also, after that,", ConjunctionKind::AlsoAfterThat),
        (", then, ", ConjunctionKind::Then),
        (", then ", ConjunctionKind::Then),
        (", also, ", ConjunctionKind::Also),
        (", also ", ConjunctionKind::Also),
    ];

    let mut matches: Vec<(usize, usize, ConjunctionKind)> = Vec::new();
    let mut i = 0usize;
    while i < len {
        if bytes[i] == b',' && !map.is_protected(i) {
            let mut matched = None;
            for &(pat, kind) in PATTERNS {
                if lower[i..].starts_with(pat) {
                    let pat_end = i + pat.len();
                    // Verify no byte of the conjunction is protected
                    if !(i..pat_end).any(|idx| map.is_protected(idx)) {
                        matched = Some((i, pat_end, kind));
                        break;
                    }
                }
            }
            if let Some((m_start, m_end, kind)) = matched {
                matches.push((m_start, m_end, kind));
                i = m_end;
                continue;
            }
        }
        i += 1;
    }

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
}
