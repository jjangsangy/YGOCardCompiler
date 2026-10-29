use crate::db::CardIndex;
use crate::lexer::ProtectionMap;
use crate::query::extract_queries_from_clause;
use crate::types::{AnnotatedSpan, Block, CardDocument, EntitySpan, ParsedSentence, Span};
use aho_corasick::{AhoCorasick, MatchKind};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Entry stored in the `AhoCorasick` gazetteer automaton.
#[derive(Debug, Clone)]
pub struct GazetteerEntry {
    pub canonical_name: String,
    pub card_id: Option<u32>,
    pub setcode: Option<u16>,
    pub is_counter: bool,
}

/// Closed-world Named Entity Recognizer using `aho-corasick` (`MatchKind::LeftmostLongest`)
/// combined with PSCT contextual token lookahead.
#[derive(Debug, Clone)]
pub struct NerEngine {
    automaton: OnceLock<AhoCorasick>,
    counter_automaton: AhoCorasick,
    counter_entry_indices: Vec<usize>,
    entries: Vec<GazetteerEntry>,
    lower_lookup: HashMap<String, usize>,
}

impl Default for NerEngine {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl NerEngine {
    /// Builds a `LeftmostLongest` Aho-Corasick automaton from gazetteer entries.
    pub fn new(entries: Vec<GazetteerEntry>) -> Self {
        let mut lower_lookup: HashMap<String, usize> = HashMap::with_capacity(entries.len() + 16);
        for (idx, entry) in entries.iter().enumerate() {
            lower_lookup.insert(entry.canonical_name.to_ascii_lowercase(), idx);
        }
        Self::from_entries_and_lookup(entries, lower_lookup)
    }

    /// Builds a `NerEngine` reusing a precomputed lowercase lookup map to avoid
    /// redundant String allocations when loading `cards-index.bin` snapshots.
    pub fn from_entries_and_lookup(
        mut entries: Vec<GazetteerEntry>,
        mut lower_lookup: HashMap<String, usize>,
    ) -> Self {
        // Ensure standard unquoted counters are always present in the gazetteer
        const BUILTIN_COUNTERS: &[&str] = &[
            "Spell Counter",
            "Predator Counter",
            "Kaiju Counter",
            "Bushido Counter",
            "A-Counter",
            "Venom Counter",
            "Cloudian Counter",
            "Black Feather Counter",
            "Clock Counter",
            "Signal Counter",
        ];

        for &counter in BUILTIN_COUNTERS {
            let key = counter.to_ascii_lowercase();
            lower_lookup.entry(key).or_insert_with(|| {
                let idx = entries.len();
                entries.push(GazetteerEntry {
                    canonical_name: counter.to_string(),
                    card_id: None,
                    setcode: None,
                    is_counter: true,
                });
                idx
            });
        }

        let mut counter_patterns: Vec<&str> = Vec::new();
        let mut counter_entry_indices: Vec<usize> = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            if entry.is_counter {
                counter_patterns.push(entry.canonical_name.as_str());
                counter_entry_indices.push(idx);
            }
        }
        let counter_automaton = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostLongest)
            .ascii_case_insensitive(true)
            .build(&counter_patterns)
            .expect("Failed to build counter Aho-Corasick automaton");

        Self {
            automaton: OnceLock::new(),
            counter_automaton,
            counter_entry_indices,
            entries,
            lower_lookup,
        }
    }

    fn full_automaton(&self) -> &AhoCorasick {
        self.automaton.get_or_init(|| {
            let patterns: Vec<&str> = self
                .entries
                .iter()
                .map(|e| e.canonical_name.as_str())
                .collect();
            AhoCorasick::builder()
                .match_kind(MatchKind::LeftmostLongest)
                .ascii_case_insensitive(true)
                .build(&patterns)
                .expect("Failed to build Aho-Corasick LeftmostLongest automaton")
        })
    }

    /// Runs `LeftmostLongest` matching over `text` and returns `(Span, &GazetteerEntry)` matches
    /// that fall on word boundaries.
    pub fn find_longest_matches<'a>(&'a self, text: &str) -> Vec<(Span, &'a GazetteerEntry)> {
        if self.entries.is_empty() {
            return Vec::new();
        }
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        for mat in self.full_automaton().find_iter(text) {
            let start = mat.start();
            let end = mat.end();
            let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                let entry = &self.entries[mat.pattern().as_usize()];
                out.push((Span::new(start, end), entry));
            }
        }
        out
    }

    /// Runs `LeftmostLongest` matching strictly for unquoted Counter entities.
    pub fn find_counter_matches<'a>(&'a self, text: &str) -> Vec<(Span, &'a GazetteerEntry)> {
        if self.counter_entry_indices.is_empty() {
            return Vec::new();
        }
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        for mat in self.counter_automaton.find_iter(text) {
            let start = mat.start();
            let end = mat.end();
            let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if before_ok && after_ok {
                let entry_idx = self.counter_entry_indices[mat.pattern().as_usize()];
                let entry = &self.entries[entry_idx];
                out.push((Span::new(start, end), entry));
            }
        }
        out
    }

    pub fn lookup_exact(&self, name: &str) -> Option<&GazetteerEntry> {
        let idx = self.lower_lookup.get(&name.to_ascii_lowercase())?;
        self.entries.get(*idx)
    }
}

/// Runs Pass 3 (NER & Requirement Query Extraction) across all blocks of a `CardDocument`.
pub fn annotate_document(doc: &mut CardDocument, index: Option<&CardIndex>) {
    let raw_text = doc.raw_text.clone();
    let default_ner;
    let ner = match index {
        Some(idx) => idx.ner(),
        None => {
            default_ner = NerEngine::default();
            &default_ner
        }
    };

    for block in doc
        .pendulum_blocks
        .iter_mut()
        .chain(doc.monster_blocks.iter_mut())
    {
        annotate_block(&raw_text, block, ner, index);
    }
}

fn annotate_block(raw_text: &str, block: &mut Block, ner: &NerEngine, index: Option<&CardIndex>) {
    match block {
        Block::MaterialLine {
            span,
            leaves,
            query,
        } => {
            *leaves = annotate_clause_span(raw_text, *span, ner, index);
            if let Some(idx) = index {
                let extracted = extract_queries_from_clause(span.slice(raw_text), idx);
                *query = extracted.into_iter().map(|(_, q)| q).next();
            }
        }
        Block::SummonCondition { span, leaves }
        | Block::InherentSummon { span, leaves, .. }
        | Block::RestrictionBlock { span, leaves, .. }
        | Block::FlavorOrReminder { span, leaves } => {
            *leaves = annotate_clause_span(raw_text, *span, ner, index);
        }
        Block::NumberedEffect {
            sentences, bullets, ..
        } => {
            for sent in sentences {
                annotate_sentence(raw_text, sent, ner, index);
            }
            for bullet in bullets {
                annotate_sentence(raw_text, &mut bullet.sentence, ner, index);
            }
        }
        Block::HeaderMarker { .. } | Block::TriviaGap { .. } => {}
    }
}

fn annotate_sentence(
    raw_text: &str,
    sent: &mut ParsedSentence,
    ner: &NerEngine,
    index: Option<&CardIndex>,
) {
    if let Some(cond) = &mut sent.condition {
        cond.leaves = annotate_clause_span(raw_text, cond.span, ner, index);
    }
    if let Some(cost) = &mut sent.cost_or_target {
        cost.leaves = annotate_clause_span(raw_text, cost.span, ner, index);
    }
    for sub in &mut sent.resolution.sub_clauses {
        sub.leaves = annotate_clause_span(raw_text, get_sub_body_span(sub), ner, index);
        if let Some(idx) = index {
            let body_span = get_sub_body_span(sub);
            if !body_span.is_empty() {
                let extracted = extract_queries_from_clause(body_span.slice(raw_text), idx);
                sub.queries = extracted.into_iter().map(|(_, q)| q).collect();
            }
        }
    }
}

fn get_sub_body_span(sub: &crate::types::ResolutionSubClause) -> Span {
    if let Some(conj) = &sub.leading_conjunction {
        Span::new(conj.span.end, sub.span.end)
    } else {
        sub.span
    }
}

/// Partitions `clause_span` into contiguous, non-overlapping `AnnotatedSpan` leaves.
/// Every byte in `clause_span` is preserved in order.
pub fn annotate_clause_span(
    raw_text: &str,
    clause_span: Span,
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> Vec<AnnotatedSpan> {
    if clause_span.is_empty() {
        return Vec::new();
    }

    let slice = clause_span.slice(raw_text);
    let base = clause_span.start;
    let map = ProtectionMap::build(slice);

    let mut tagged_regions: Vec<(usize, usize, EntitySpan)> = Vec::new();

    // 1. Identify `(Quick Effect)` markers
    let lower = slice.to_ascii_lowercase();
    if let Some(qe_pos) = lower.find("(quick effect)") {
        let qe_end = qe_pos + "(quick effect)".len();
        tagged_regions.push((qe_pos, qe_end, EntitySpan::QuickEffectMarker));
    }

    // 2. Disambiguate every quoted `"..."` region using LeftmostLongest + contextual lookahead
    for q in map.quoted_regions() {
        let inner_str = q.inner.slice(slice);
        if inner_str.is_empty() {
            continue;
        }
        let after_quote = &slice[q.outer.end..];
        let before_quote = &slice[..q.outer.start];
        let entity = classify_quoted_entity(inner_str, before_quote, after_quote, ner, index);
        tagged_regions.push((q.outer.start, q.outer.end, entity));
    }

    // 3. Scan unprotected regions for unquoted Counter names
    for (m_span, entry) in ner.find_counter_matches(slice) {
        let overlaps = tagged_regions
            .iter()
            .any(|&(s, e, _)| m_span.start < e && m_span.end > s);
        if overlaps {
            continue;
        }
        tagged_regions.push((
            m_span.start,
            m_span.end,
            EntitySpan::Counter {
                name: entry.canonical_name.clone(),
            },
        ));
    }

    tagged_regions.sort_by_key(|r| r.0);

    // Emit contiguous AnnotatedSpan leaves covering `0..slice.len()`
    let mut leaves = Vec::with_capacity(tagged_regions.len() * 2 + 1);
    let mut cursor = 0usize;

    for (r_start, r_end, entity) in tagged_regions {
        if r_start < cursor {
            continue;
        }
        if cursor < r_start {
            leaves.push(AnnotatedSpan {
                span: Span::new(base + cursor, base + r_start),
                entity: EntitySpan::PlainText,
            });
        }
        leaves.push(AnnotatedSpan {
            span: Span::new(base + r_start, base + r_end),
            entity,
        });
        cursor = r_end;
    }

    if cursor < slice.len() {
        leaves.push(AnnotatedSpan {
            span: Span::new(base + cursor, base + slice.len()),
            entity: EntitySpan::PlainText,
        });
    }

    leaves
}

pub(crate) fn is_token_entity_name(lower_inner: &str) -> bool {
    lower_inner.ends_with(" token") || lower_inner.ends_with(" tokens")
}

pub(crate) fn is_counter_entity_name(lower_inner: &str) -> bool {
    lower_inner.ends_with(" counter")
        || lower_inner.ends_with(" counters")
        || lower_inner.ends_with("-counter")
}

pub(crate) fn is_preceded_by_card_mention_marker(before_quote: &str) -> bool {
    let before_lower = before_quote.trim_end().to_ascii_lowercase();
    before_lower.ends_with("mentions")
        || before_lower.ends_with("lists the card")
        || before_lower.ends_with("named")
        || before_lower.ends_with("treated as")
}

/// Disambiguates a quoted entity `"X"` using `LeftmostLongest` gazetteer lookup and
/// contextual lookahead (`monster`, `Spell/Trap`, `card`, `Token`, `Counter`, `mentions`).
fn classify_quoted_entity(
    inner: &str,
    before_quote: &str,
    after_quote: &str,
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> EntitySpan {
    let trimmed_inner = inner.trim();
    let lower_inner = trimmed_inner.to_ascii_lowercase();

    // 1. Token check (`"Kuriboh Token"`, `"Mecha Phantom Beast Token"`)
    if is_token_entity_name(&lower_inner) {
        return EntitySpan::Token {
            name: trimmed_inner.to_string(),
        };
    }

    // 2. Counter check (`"Predator Counter"`, `"A-Counter"`)
    if is_counter_entity_name(&lower_inner) {
        return EntitySpan::Counter {
            name: trimmed_inner.to_string(),
        };
    }

    // 3. Lookahead after closing quote: does a category noun (`monster`, `Spell/Trap`, `card`, `Tuner`, etc.)
    // immediately follow `"X"` (or follow a conjoined `"X" or "Y" monster` list)?
    if !is_preceded_by_card_mention_marker(before_quote) {
        if let Some(category_suffix) = detect_archetype_category_suffix(after_quote) {
            let setcode = index
                .and_then(|idx| idx.lookup_archetype_setcode(trimmed_inner))
                .or_else(|| ner.lookup_exact(trimmed_inner).and_then(|e| e.setcode));
            return EntitySpan::Archetype {
                name: trimmed_inner.to_string(),
                setcode,
                category_suffix,
            };
        }
    }

    // 4. Resolve as a specific Card via exact lookup / LeftmostLongest automaton / CardIndex
    let resolved_id = index
        .and_then(|idx| idx.lookup_card_id_by_name(trimmed_inner))
        .or_else(|| ner.lookup_exact(trimmed_inner).and_then(|e| e.card_id))
        .or_else(|| {
            // Try LeftmostLongest automaton match covering the full inner text
            let matches = ner.find_longest_matches(trimmed_inner);
            matches
                .into_iter()
                .find(|(sp, _)| sp.start == 0 && sp.end == trimmed_inner.len())
                .and_then(|(_, e)| e.card_id)
        })
        .unwrap_or(0);

    EntitySpan::Card {
        id: resolved_id,
        name: trimmed_inner.to_string(),
    }
}

/// Checks whether the text immediately after a closing quote `"` starts with an archetype
/// category classifier (`monster`, `monsters`, `Spell/Trap`, `card`, `Tuner`, `Fusion Monster`, etc.),
/// or ` or "Y" <classifier>`.
pub(crate) fn detect_archetype_category_suffix(after_quote: &str) -> Option<String> {
    let trimmed = after_quote.trim_start();
    if trimmed.is_empty() {
        return None;
    }

    // Direct suffix check
    if let Some(cat) = match_leading_category_noun(trimmed) {
        return Some(cat.to_string());
    }

    // Conjoined archetype check: e.g., `"Elemental HERO" or "Neo-Spacian" monster`
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("or \"") || lower.starts_with("and/or \"") {
        if let Some(first_q) = trimmed.find('"') {
            if let Some(second_q_rel) = trimmed[first_q + 1..].find('"') {
                let after_second = trimmed[first_q + 1 + second_q_rel + 1..].trim_start();
                if let Some(cat) = match_leading_category_noun(after_second) {
                    return Some(cat.to_string());
                }
            }
        }
    }

    None
}

fn match_leading_category_noun(s: &str) -> Option<&'static str> {
    let lower = s.to_ascii_lowercase();
    // Ordered longest first
    const CATEGORY_SUFFIXES: &[(&str, &str)] = &[
        ("pendulum monsters", "Pendulum Monsters"),
        ("pendulum monster", "Pendulum Monster"),
        ("synchro monsters", "Synchro Monsters"),
        ("synchro monster", "Synchro Monster"),
        ("fusion monsters", "Fusion Monsters"),
        ("fusion monster", "Fusion Monster"),
        ("ritual monsters", "Ritual Monsters"),
        ("ritual monster", "Ritual Monster"),
        ("normal monsters", "Normal Monsters"),
        ("normal monster", "Normal Monster"),
        ("effect monsters", "Effect Monsters"),
        ("effect monster", "Effect Monster"),
        ("link monsters", "Link Monsters"),
        ("link monster", "Link Monster"),
        ("xyz monsters", "Xyz Monsters"),
        ("xyz monster", "Xyz Monster"),
        ("flip monsters", "Flip Monsters"),
        ("flip monster", "Flip Monster"),
        ("toon monsters", "Toon Monsters"),
        ("toon monster", "Toon Monster"),
        ("ritual spells", "Ritual Spells"),
        ("ritual spell", "Ritual Spell"),
        ("quick-play spells", "Quick-Play Spells"),
        ("quick-play spell", "Quick-Play Spell"),
        ("continuous spells", "Continuous Spells"),
        ("continuous spell", "Continuous Spell"),
        ("continuous traps", "Continuous Traps"),
        ("continuous trap", "Continuous Trap"),
        ("counter traps", "Counter Traps"),
        ("counter trap", "Counter Trap"),
        ("equip spells", "Equip Spells"),
        ("equip spell", "Equip Spell"),
        ("field spells", "Field Spells"),
        ("field spell", "Field Spell"),
        ("spells/traps", "Spells/Traps"),
        ("spell/trap", "Spell/Trap"),
        ("spell or trap", "Spell or Trap"),
        ("monster cards", "Monster Cards"),
        ("monster card", "Monster Card"),
        ("spell cards", "Spell Cards"),
        ("spell card", "Spell Card"),
        ("trap cards", "Trap Cards"),
        ("trap card", "Trap Card"),
        ("non-tuners", "non-Tuners"),
        ("non-tuner", "non-Tuner"),
        ("monsters", "monsters"),
        ("monster", "monster"),
        ("tuners", "Tuners"),
        ("tuner", "Tuner"),
        ("spells", "Spells"),
        ("spell", "Spell"),
        ("traps", "Traps"),
        ("trap", "Trap"),
        ("cards", "cards"),
        ("card", "card"),
    ];

    for &(prefix, canonical) in CATEGORY_SUFFIXES {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let next_byte = rest.as_bytes().first().copied();
            let boundary_ok = match next_byte {
                None => true,
                Some(b) => !b.is_ascii_alphanumeric() && b != b'-',
            };
            // Also check for `(s)` suffix like `monster(s)` or `card(s)`
            if boundary_ok || rest.starts_with("(s)") {
                return Some(canonical);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_match_prefers_toon_dark_magician_girl() {
        let ner = NerEngine::new(vec![
            GazetteerEntry {
                canonical_name: "Toon".to_string(),
                card_id: None,
                setcode: Some(0x62),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Dark Magician".to_string(),
                card_id: Some(46986414),
                setcode: Some(0x10a2),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Dark Magician Girl".to_string(),
                card_id: Some(38033121),
                setcode: Some(0x20a2),
                is_counter: false,
            },
            GazetteerEntry {
                canonical_name: "Toon Dark Magician Girl".to_string(),
                card_id: Some(90960358),
                setcode: Some(0x62),
                is_counter: false,
            },
        ]);

        let hits =
            ner.find_longest_matches("Special Summon 1 Toon Dark Magician Girl from your hand");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1.canonical_name, "Toon Dark Magician Girl");
        assert_eq!(hits[0].1.card_id, Some(90960358));
    }

    #[test]
    fn disambiguates_eye_of_timaeus_archetype_vs_card() {
        let ner = NerEngine::new(vec![GazetteerEntry {
            canonical_name: "Dark Magician".to_string(),
            card_id: Some(46986414),
            setcode: Some(0x10a2),
            is_counter: false,
        }]);

        let timaeus = r#"Target 1 "Dark Magician" monster you control"#;
        let leaves = annotate_clause_span(timaeus, Span::new(0, timaeus.len()), &ner, None);
        let entities: Vec<_> = leaves
            .iter()
            .filter(|l| !matches!(l.entity, EntitySpan::PlainText))
            .collect();
        assert_eq!(entities.len(), 1);
        assert!(matches!(
            &entities[0].entity,
            EntitySpan::Archetype { name, .. } if name == "Dark Magician"
        ));

        let circle = r#"Add 1 "Dark Magician" from your Deck to your hand"#;
        let leaves2 = annotate_clause_span(circle, Span::new(0, circle.len()), &ner, None);
        let entities2: Vec<_> = leaves2
            .iter()
            .filter(|l| !matches!(l.entity, EntitySpan::PlainText))
            .collect();
        assert_eq!(entities2.len(), 1);
        assert!(matches!(
            &entities2[0].entity,
            EntitySpan::Card { id: 46986414, name } if name == "Dark Magician"
        ));
    }
}
