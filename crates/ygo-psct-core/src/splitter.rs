use crate::lexer::{find_top_level_byte, ProtectionMap};
use crate::parser::parse_sentence;
use crate::types::{
    AnnotatedSpan, Block, CardType, EntitySpan, ModalBullet, ParsedSentence, RestrictionKind, Span,
};

/// Splits raw card text into `(pendulum_blocks, monster_blocks)` in Pass 1.
pub fn split_card_text(raw_text: &str, card_type: Option<CardType>) -> (Vec<Block>, Vec<Block>) {
    if raw_text.is_empty() {
        return (Vec::new(), Vec::new());
    }

    if let Some((pend_span, monster_span)) = detect_pendulum_split(raw_text) {
        let pend_blocks = split_section(raw_text, pend_span, card_type, true);
        let monster_blocks = split_section(raw_text, monster_span, card_type, false);
        (pend_blocks, monster_blocks)
    } else {
        let monster_blocks =
            split_section(raw_text, Span::new(0, raw_text.len()), card_type, false);
        (Vec::new(), monster_blocks)
    }
}

/// Detects `[ Pendulum Effect ]` ... `[ Monster Effect ]` / `[ Flavor Text ]` sections,
/// returning contiguous `(pendulum_span, monster_span)` covering `0..raw_text.len()`.
fn detect_pendulum_split(raw_text: &str) -> Option<(Span, Span)> {
    let lower = raw_text.to_ascii_lowercase();
    let has_pend_header =
        lower.contains("[ pendulum effect ]") || lower.contains("[pendulum effect]");

    if let Some(monster_idx) = lower
        .find("[ monster effect ]")
        .or_else(|| lower.find("[monster effect]"))
        .or_else(|| lower.find("[ flavor text ]"))
        .or_else(|| lower.find("[flavor text]"))
    {
        // Include any preceding "---..." divider line at the start of the monster section
        let before = &raw_text[..monster_idx];
        let split_at = find_divider_start_before(before).unwrap_or(monster_idx);
        if split_at > 0 {
            return Some((Span::new(0, split_at), Span::new(split_at, raw_text.len())));
        }
    } else if has_pend_header {
        // Fallback: split on "----" divider line if present
        if let Some(div_idx) = raw_text.find("----") {
            let line_start = raw_text[..div_idx]
                .rfind('\n')
                .map(|i| i + 1)
                .unwrap_or(div_idx);
            if line_start > 0 {
                return Some((
                    Span::new(0, line_start),
                    Span::new(line_start, raw_text.len()),
                ));
            }
        }
    }
    None
}

fn find_divider_start_before(before: &str) -> Option<usize> {
    let trimmed = before.trim_end_matches([' ', '\t', '\r', '\n']);
    let last_line_start = trimmed.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let last_line = trimmed[last_line_start..].trim();
    if last_line.starts_with("---") {
        Some(last_line_start)
    } else {
        None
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

        if is_section_header_or_divider(trimmed) {
            blocks.push(Block::HeaderMarker {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
            });
            continue;
        }

        if trimmed.starts_with('*') {
            blocks.push(Block::FlavorOrReminder {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
            });
            continue;
        }

        if is_normal_monster {
            blocks.push(Block::FlavorOrReminder {
                span: line_span,
                leaves: vec![AnnotatedSpan {
                    span: line_span,
                    entity: EntitySpan::PlainText,
                }],
            });
            seen_content_line = true;
            continue;
        }

        // First content line of an Extra Deck monster (or heuristic material line)
        if !is_pendulum_box && !seen_content_line && is_material_line(trimmed, card_type) {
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

                        if is_parenthetical_reminder(sent_str) || sent_str.starts_with('*') {
                            blocks.push(Block::FlavorOrReminder {
                                span: sent_span,
                                leaves: vec![AnnotatedSpan {
                                    span: sent_span,
                                    entity: EntitySpan::PlainText,
                                }],
                            });
                            continue;
                        }

                        if is_summon_condition(sent_str) {
                            blocks.push(Block::SummonCondition {
                                span: sent_span,
                                leaves: vec![AnnotatedSpan {
                                    span: sent_span,
                                    entity: EntitySpan::PlainText,
                                }],
                            });
                            continue;
                        }

                        if let Some(kind) = classify_restriction_sentence(sent_str) {
                            blocks.push(Block::RestrictionBlock {
                                span: sent_span,
                                kind,
                                leaves: vec![AnnotatedSpan {
                                    span: sent_span,
                                    entity: EntitySpan::PlainText,
                                }],
                            });
                            continue;
                        }

                        if is_inherent_summon(sent_str) {
                            blocks.push(Block::InherentSummon {
                                span: sent_span,
                                leaves: vec![AnnotatedSpan {
                                    span: sent_span,
                                    entity: EntitySpan::PlainText,
                                }],
                                visual_steps: Vec::new(),
                            });
                            continue;
                        }

                        let parsed = parse_sentence(raw_text, sent_span);
                        if should_attach_as_continuation(sent_str, &blocks) {
                            attach_continuation_to_blocks(&mut blocks, parsed);
                        } else {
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

    blocks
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

fn is_section_header_or_divider(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower == "[ pendulum effect ]"
        || lower == "[pendulum effect]"
        || lower == "[ monster effect ]"
        || lower == "[monster effect]"
        || lower == "[ flavor text ]"
        || lower == "[flavor text]"
        || trimmed.starts_with("----")
}

fn is_material_line(trimmed: &str, card_type: Option<CardType>) -> bool {
    let is_extra = card_type.map(|ct| ct.is_extra_deck()).unwrap_or(false);
    let map = ProtectionMap::build(trimmed);

    // Material lines never contain top-level `:` or `;`
    if find_top_level_byte(trimmed, &map, b':').is_some()
        || find_top_level_byte(trimmed, &map, b';').is_some()
    {
        return false;
    }

    // Check for top-level " + "
    let bytes = trimmed.as_bytes();
    let mut has_top_level_plus = false;
    for i in 0..bytes.len().saturating_sub(2) {
        if &bytes[i..i + 3] == b" + " && !map.is_protected(i + 1) {
            has_top_level_plus = true;
            break;
        }
    }
    if has_top_level_plus && !trimmed.ends_with('.') {
        return true;
    }

    if is_extra && !trimmed.ends_with('.') {
        return true;
    }

    // Heuristic for when card_type is not supplied (e.g. Xyz/Link material line like "2 Level 4 monsters" or "2+ Effect Monsters")
    if !trimmed.ends_with('.') {
        let lower = trimmed.to_ascii_lowercase();
        let starts_with_count = lower
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false);
        if starts_with_count
            && (lower.contains("monster") || lower.contains("token") || lower.contains("card"))
        {
            return true;
        }
    }

    false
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

/// Splits a physical line into non-bullet sentence runs and `●` bullet segments.
fn split_line_into_segments(raw_text: &str, line_span: Span) -> Vec<LineSegment> {
    let line_str = line_span.slice(raw_text);
    let base = line_span.start;

    if !line_str.contains('●') {
        return vec![LineSegment::Sentences(split_sentences_in_range(
            raw_text, line_span,
        ))];
    }

    let map = ProtectionMap::build(line_str);
    let mut bullet_positions = Vec::new();
    for (byte_idx, ch) in line_str.char_indices() {
        if ch == '●' && !map.is_protected(byte_idx) {
            bullet_positions.push(byte_idx);
        }
    }

    if bullet_positions.is_empty() {
        return vec![LineSegment::Sentences(split_sentences_in_range(
            raw_text, line_span,
        ))];
    }

    let mut segments = Vec::new();
    let first_bullet = bullet_positions[0];

    // Check if there is non-whitespace text before the first `●` on this line
    let prefix_str = &line_str[..first_bullet];
    let first_bullet_lead_start = if prefix_str.trim().is_empty() {
        0
    } else {
        let pre_span = Span::new(base, base + first_bullet);
        segments.push(LineSegment::Sentences(split_sentences_in_range(
            raw_text, pre_span,
        )));
        first_bullet
    };

    for (idx, &b_pos) in bullet_positions.iter().enumerate() {
        let seg_start = if idx == 0 {
            first_bullet_lead_start
        } else {
            b_pos
        };
        let seg_end = bullet_positions
            .get(idx + 1)
            .copied()
            .unwrap_or(line_str.len());

        let after_bullet = b_pos + '●'.len_utf8();
        // Include a single space after `●` in marker_span if present
        let marker_end = if line_str[after_bullet..seg_end].starts_with(' ') {
            after_bullet + 1
        } else {
            after_bullet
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
            // If only whitespace remains until the end of `slice`, attach trailing whitespace to this sentence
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
    // Don't split on ellipsis `...`
    if idx + 1 < bytes.len() && bytes[idx + 1] == b'.' {
        return false;
    }
    if idx > 0 && bytes[idx - 1] == b'.' {
        return false;
    }
    // Next byte (if any) must be whitespace, newline, quote, or opening paren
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

fn is_summon_condition(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("cannot be normal summoned")
        || lower.starts_with("cannot be special summoned")
        || lower.starts_with("must be special summoned")
        || lower.starts_with("must be fusion summoned")
        || lower.starts_with("must be synchro summoned")
        || lower.starts_with("must be ritual summoned")
        || lower.starts_with("must be xyz summoned")
        || lower.starts_with("must be link summoned")
        || lower.starts_with("must be pendulum summoned")
        || lower.starts_with("must first be special summoned")
        || lower.starts_with("must first be fusion summoned")
        || lower.starts_with("must first be synchro summoned")
        || lower.starts_with("must first be ritual summoned")
        || lower.starts_with("must first be xyz summoned")
        || lower.starts_with("must first be link summoned")
}

fn classify_restriction_sentence(trimmed: &str) -> Option<RestrictionKind> {
    let lower = trimmed.to_ascii_lowercase();
    let is_opt_use_prefix = lower.starts_with("you can only use this effect of ")
        || lower.starts_with("you can only use each effect of ")
        || lower.starts_with("you can only use each of the following effects of ")
        || lower.starts_with("you can only use the following effect of ")
        || lower.starts_with("you can only use 1 of the following effects of ")
        || lower.starts_with("you can only use 1 ")
        || lower.starts_with("you can only use the ");
    if is_opt_use_prefix && lower.contains("once per duel") {
        return Some(RestrictionKind::OncePerDuel);
    }
    if is_opt_use_prefix || lower.starts_with("you can only gain this effect once per turn") {
        return Some(RestrictionKind::HardOncePerTurnUse);
    }
    if lower.starts_with("you can only activate 1 ") || lower.starts_with("you can only activate ")
    {
        if lower.contains("once per duel") {
            return Some(RestrictionKind::OncePerDuel);
        }
        return Some(RestrictionKind::HardOncePerTurnActivate);
    }
    if lower.starts_with("you can only special summon ")
        && (lower.contains("once per turn") || lower.contains("once per duel"))
    {
        return Some(RestrictionKind::OtherRestriction);
    }
    let map = ProtectionMap::build(trimmed);
    let has_clause_sep = find_top_level_byte(trimmed, &map, b':').is_some()
        || find_top_level_byte(trimmed, &map, b';').is_some();
    if !has_clause_sep
        && ((lower.starts_with("you cannot ")
            && (lower.contains("the turn you activate")
                || lower.contains("the turn you special summon")
                || lower.contains("during the turn you")))
            || lower.starts_with("cannot attack the turn ")
            || lower.starts_with("this card cannot attack the turn "))
    {
        return Some(RestrictionKind::OtherRestriction);
    }
    None
}

fn is_inherent_summon(trimmed: &str) -> bool {
    let map = ProtectionMap::build(trimmed);
    // Inherent summons NEVER have a top-level `:` or `;` (they do not start a Chain)
    if find_top_level_byte(trimmed, &map, b':').is_some()
        || find_top_level_byte(trimmed, &map, b';').is_some()
    {
        return false;
    }

    let lower = trimmed.to_ascii_lowercase();
    lower.contains("you can special summon this card")
        || lower.contains("you can normal summon this card without tributing")
        || lower.contains("you can normal summon/set this card without tributing")
}

/// Checks whether `sent_str` is a continuation sentence that belongs to the
/// immediately preceding `Block::NumberedEffect` rather than starting a new `① ② ③` effect.
fn should_attach_as_continuation(sent_str: &str, blocks: &[Block]) -> bool {
    // Find the last non-trivia block
    let last_non_trivia = blocks
        .iter()
        .rev()
        .find(|b| !matches!(b, Block::TriviaGap { .. }));
    let Some(Block::NumberedEffect { bullets, .. }) = last_non_trivia else {
        return false;
    };
    if !bullets.is_empty() {
        return false;
    }

    let lower = sent_str.to_ascii_lowercase();
    const CONTINUATION_PREFIXES: &[&str] = &[
        "if you do",
        "if you did",
        "if it is",
        "if they are",
        "their effects are negated",
        "its effects are negated",
        "it cannot attack",
        "they cannot attack",
        "this card cannot attack",
        "also, after that",
        "also, ",
        "for the rest of this turn",
        "until the end of this turn",
        "until the end of the next turn",
        "destroy it during the end phase",
        "banish it when it leaves the field",
        "shuffle it into the deck during the end phase",
        "these tokens cannot",
        "this token cannot",
        "it is treated as a",
    ];

    CONTINUATION_PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn attach_continuation_to_blocks(blocks: &mut Vec<Block>, mut parsed: ParsedSentence) {
    // If there is a TriviaGap immediately before, fold it into `parsed.leading_trivia`
    if let Some(&Block::TriviaGap { span: gap_span }) = blocks.last() {
        blocks.pop();
        parsed.leading_trivia = Span::new(gap_span.start, parsed.leading_trivia.end);
        parsed.span = Span::new(gap_span.start, parsed.span.end);
    }

    if let Some(Block::NumberedEffect {
        span, sentences, ..
    }) = blocks.last_mut()
    {
        span.end = parsed.span.end;
        sentences.push(parsed);
    }
}

fn attach_bullet_to_blocks(
    blocks: &mut Vec<Block>,
    effect_index: &mut u8,
    mut full_span: Span,
    mut marker_span: Span,
    parsed: ParsedSentence,
) {
    // Fold any preceding TriviaGap into the bullet's leading trivia so the parent effect span stays contiguous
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
