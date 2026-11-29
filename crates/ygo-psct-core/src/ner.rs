use crate::archetype::with_ascii_lowercase;
use crate::db::CardIndex;
use crate::lexer::{
    is_replacement_effect_quote, slice_tokens_in_span, tokenize_psct, ActionVerbToken,
    HeadCategory, SpannedToken, SubTypeToken, Token,
};
use crate::query::{
    classify_deck_origin_token, contains_ignore_ascii_case, is_np_followed_by_mentions_clause,
    is_np_prohibited_or_effect_reference, parse_headless_monster_bullet_np, CardCategoryFilter,
    CardQuery, NPItem,
};
use crate::types::{AnnotatedSpan, Block, CardDocument, EntitySpan, ParsedSentence, Span};
use aho_corasick::{AhoCorasick, MatchKind};
use std::collections::HashMap;
use std::sync::OnceLock;
use winnow::combinator::{alt, opt, repeat};
use winnow::error::{ContextError, ErrMode};
use winnow::prelude::*;
use winnow::token::any;

/// Entry stored in the `AhoCorasick` gazetteer automaton.
#[derive(Debug, Clone)]
pub struct GazetteerEntry {
    pub canonical_name: String,
    pub card_id: Option<u32>,
    pub setcode: Option<u16>,
    pub is_counter: bool,
}

/// Closed-world Named Entity Recognizer using `aho-corasick` (`MatchKind::LeftmostLongest`)
/// combined with `logos` + `winnow` contextual token lookahead.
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

/// Complete table of named official & anime Counters from ProjectIgnis `strings.conf`.
const BUILTIN_COUNTERS: &[&str] = &[
    "Spell Counter",
    "Wedge Counter",
    "Bushido Counter",
    "Psychic Counter",
    "Shine Counter",
    "Crystal Counter",
    "Morph Counter",
    "Venom Counter",
    "Genex Counter",
    "Thunder Counter",
    "Greed Counter",
    "A-Counter",
    "Worm Counter",
    "Black Feather Counter",
    "Hyper Venom Counter",
    "Karakuri Counter",
    "Chaos Counter",
    "Ice Counter",
    "Spellstone Counter",
    "Nut Counter",
    "Flower Counter",
    "Fog Counter",
    "Payback Counter",
    "Clock Counter",
    "D Counter",
    "Junk Counter",
    "Gate Counter",
    "Plant Counter",
    "Guard Counter",
    "Dragonic Counter",
    "Ocean Counter",
    "String Counter",
    "Chronicle Counter",
    "You Got It Boss! Counter",
    "Shark Counter",
    "Pumpkin Counter",
    "Hi-Five the Sky Counter",
    "Destiny Counter",
    "Rising Sun Counter",
    "Balloon Counter",
    "Yosen Counter",
    "Symphonic Counter",
    "Performage Counter",
    "Kaiju Counter",
    "Cubic Counter",
    "Zushin Counter",
    "Predator Counter",
    "Defect Counter",
    "Scale Counter",
    "Patrol Counter",
    "Athlete Counter",
    "Borrel Counter",
    "Summon Counter",
    "Signal Counter",
    "Venemy Counter",
    "Fire Fist Counter",
    "Phantasm Counter",
    "Otoshidamashi Counter",
    "Emperor's Key Counter",
    "Piece Counter",
    "G Golem Counter",
    "Resonance Counter",
    "Access Counter",
    "Schoolwork Counter",
    "Burnup Counter",
    "Bunny Ear Counter",
    "Deranged Counter",
    "Cloudian Counter",
    "Hammer Counter",
    "Maiden Counter",
    "Speed Counter",
    "Plasma Counter",
    "Sacred Beast Counter",
    "Earthbound Immortal Counter",
    "Crest Counter",
    "Battle Buffer Counter",
    "Full Moon Counter",
    "Medal Counter",
    "Gearspring Counter",
    "Protection Counter",
    "Des Counter",
    "Chain Counter",
    "Scab Counter",
    "Aura Counter",
    "Hallucination Counter",
    "Gear Counter",
    "Thorn Counter",
    "Turn Counter",
    "Shield Counter",
    "Prey Counter",
    "Vaccine Counter",
    "Life Star Counter",
    "Beacon Counter",
    "Disturbance Counter",
    "Charge Counter",
    "Trickstar Counter",
    "Hydradrive Counter",
    "E.C. Counter",
    "C Counter",
];

impl NerEngine {
    /// Builds a `LeftmostLongest` Aho-Corasick automaton from gazetteer entries.
    pub fn new(entries: Vec<GazetteerEntry>) -> Self {
        let mut lower_lookup: HashMap<String, usize> =
            HashMap::with_capacity(entries.len() + BUILTIN_COUNTERS.len());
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
        static BUILTIN_COUNTER_AUTOMATON: OnceLock<AhoCorasick> = OnceLock::new();

        let had_custom_counters = entries.iter().any(|e| e.is_counter);
        let mut all_builtin_inserted = !had_custom_counters;
        let mut counter_entry_indices: Vec<usize> = if all_builtin_inserted {
            Vec::with_capacity(BUILTIN_COUNTERS.len())
        } else {
            Vec::new()
        };

        for &counter in BUILTIN_COUNTERS {
            let key = counter.to_ascii_lowercase();
            let mut inserted = false;
            let idx = *lower_lookup.entry(key).or_insert_with(|| {
                inserted = true;
                let idx = entries.len();
                entries.push(GazetteerEntry {
                    canonical_name: counter.to_string(),
                    card_id: None,
                    setcode: None,
                    is_counter: true,
                });
                idx
            });
            if inserted && all_builtin_inserted {
                counter_entry_indices.push(idx);
            } else {
                all_builtin_inserted = false;
            }
        }

        let counter_automaton =
            if all_builtin_inserted && counter_entry_indices.len() == BUILTIN_COUNTERS.len() {
                BUILTIN_COUNTER_AUTOMATON
                    .get_or_init(|| {
                        AhoCorasick::builder()
                            .match_kind(MatchKind::LeftmostLongest)
                            .ascii_case_insensitive(true)
                            .build(BUILTIN_COUNTERS)
                            .expect("Failed to build counter Aho-Corasick automaton")
                    })
                    .clone()
            } else {
                counter_entry_indices.clear();
                let mut counter_patterns: Vec<&str> = Vec::new();
                for (idx, entry) in entries.iter().enumerate() {
                    if entry.is_counter {
                        counter_patterns.push(entry.canonical_name.as_str());
                        counter_entry_indices.push(idx);
                    }
                }
                AhoCorasick::builder()
                    .match_kind(MatchKind::LeftmostLongest)
                    .ascii_case_insensitive(true)
                    .build(&counter_patterns)
                    .expect("Failed to build counter Aho-Corasick automaton")
            };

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

    /// Runs `LeftmostLongest` matching strictly for unquoted Counter entities,
    /// including plural suffixes (`Spell Counters`, `Predator Counter(s)`).
    pub fn find_counter_matches<'a>(&'a self, text: &str) -> Vec<(Span, &'a GazetteerEntry)> {
        if self.counter_entry_indices.is_empty() || !contains_ignore_ascii_case(text, "counter") {
            return Vec::new();
        }
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        for mat in self.counter_automaton.find_iter(text) {
            let start = mat.start();
            let mut end = mat.end();
            let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            if !before_ok {
                continue;
            }
            // Allow optional plural `s` (`Spell Counters`) or `(s)` (`Spell Counter(s)`)
            if bytes[end..].starts_with(b"(s)") {
                end += 3;
            } else if matches!(bytes.get(end), Some(b's' | b'S')) {
                end += 1;
            }
            let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if after_ok {
                let entry_idx = self.counter_entry_indices[mat.pattern().as_usize()];
                let entry = &self.entries[entry_idx];
                out.push((Span::new(start, end), entry));
            }
        }
        out
    }

    /// Returns `true` if the full `AhoCorasick` substring automaton has been initialized.
    #[inline]
    pub fn is_automaton_initialized(&self) -> bool {
        self.automaton.get().is_some()
    }

    pub fn lookup_exact(&self, name: &str) -> Option<&GazetteerEntry> {
        let idx = with_ascii_lowercase(name, |lower| self.lower_lookup.get(lower).copied())?;
        self.entries.get(idx)
    }
}

/// Runs Pass 3 (NER & Requirement Query Extraction) across all blocks of a `CardDocument`.
pub fn annotate_document(doc: &mut CardDocument, index: Option<&CardIndex>) {
    let all_tokens = tokenize_psct(&doc.raw_text);
    annotate_blocks_with_tokens(
        &doc.raw_text,
        &mut doc.pendulum_blocks,
        &mut doc.monster_blocks,
        &all_tokens,
        index,
    );
}

/// Runs Pass 3 (NER & Requirement Query Extraction) using the pre-tokenized `all_tokens` slice (`DC-G15`),
/// sharing a single reusable token and quote buffer across all clauses.
pub fn annotate_blocks_with_tokens<'a>(
    raw_text: &'a str,
    pendulum_blocks: &mut [Block],
    monster_blocks: &mut [Block],
    all_tokens: &[SpannedToken<'a>],
    index: Option<&CardIndex>,
) {
    static DEFAULT_NER: OnceLock<NerEngine> = OnceLock::new();
    let ner = match index {
        Some(idx) => idx.ner(),
        None => DEFAULT_NER.get_or_init(NerEngine::default),
    };

    let mut clause_tokens = Vec::with_capacity(64);
    let mut quoted_regions = Vec::with_capacity(8);

    for block in pendulum_blocks.iter_mut().chain(monster_blocks.iter_mut()) {
        annotate_block_with_tokens(
            raw_text,
            all_tokens,
            block,
            ner,
            index,
            &mut clause_tokens,
            &mut quoted_regions,
        );
    }
}

fn annotate_block_with_tokens<'a>(
    raw_text: &'a str,
    all_tokens: &[SpannedToken<'a>],
    block: &mut Block,
    ner: &NerEngine,
    index: Option<&CardIndex>,
    clause_tokens: &mut Vec<SpannedToken<'a>>,
    quoted_regions: &mut Vec<crate::lexer::QuotedRegion>,
) {
    match block {
        Block::MaterialLine {
            span,
            leaves,
            query,
            ..
        } => {
            crate::lexer::populate_relative_clause_tokens_and_quotes(
                raw_text,
                all_tokens,
                *span,
                clause_tokens,
                quoted_regions,
            );
            *leaves = annotate_clause_span_with_tokens(
                raw_text,
                *span,
                clause_tokens,
                quoted_regions,
                ner,
                index,
            );
            if let Some(idx) = index {
                *query = crate::query::extract_material_line_query_with_tokens(
                    span.slice(raw_text),
                    clause_tokens,
                    quoted_regions,
                    idx,
                );
            }
        }
        Block::SummonCondition { span, leaves, .. }
        | Block::InherentSummon { span, leaves, .. }
        | Block::RestrictionBlock { span, leaves, .. } => {
            crate::lexer::populate_relative_clause_tokens_and_quotes(
                raw_text,
                all_tokens,
                *span,
                clause_tokens,
                quoted_regions,
            );
            *leaves = annotate_clause_span_with_tokens(
                raw_text,
                *span,
                clause_tokens,
                quoted_regions,
                ner,
                index,
            );
        }
        Block::FlavorOrReminder { span, leaves, .. } => {
            if span.slice(raw_text).trim_start().starts_with('(') {
                crate::lexer::populate_relative_clause_tokens_and_quotes(
                    raw_text,
                    all_tokens,
                    *span,
                    clause_tokens,
                    quoted_regions,
                );
                *leaves = annotate_clause_span_with_tokens(
                    raw_text,
                    *span,
                    clause_tokens,
                    quoted_regions,
                    ner,
                    index,
                );
            } else if !span.is_empty() {
                *leaves = vec![AnnotatedSpan {
                    span: *span,
                    entity: EntitySpan::PlainText,
                }];
            }
        }
        Block::NumberedEffect {
            sentences,
            bullets,
            trailing_sentences,
            ..
        } => {
            let bullet_intro_prefix = crate::query::select_bullet_intro_sentence(
                raw_text,
                sentences,
                bullets.first().map(|b| b.span.start),
            );
            for sent in sentences {
                annotate_sentence_with_tokens(
                    raw_text,
                    all_tokens,
                    sent,
                    "",
                    ner,
                    index,
                    clause_tokens,
                    quoted_regions,
                );
            }
            for bullet in bullets {
                for sent in bullet.all_sentences_mut() {
                    annotate_sentence_with_tokens(
                        raw_text,
                        all_tokens,
                        sent,
                        bullet_intro_prefix,
                        ner,
                        index,
                        clause_tokens,
                        quoted_regions,
                    );
                }
            }
            for sent in trailing_sentences {
                annotate_sentence_with_tokens(
                    raw_text,
                    all_tokens,
                    sent,
                    "",
                    ner,
                    index,
                    clause_tokens,
                    quoted_regions,
                );
            }
        }
        Block::HeaderMarker { .. } | Block::TriviaGap { .. } => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn annotate_sentence_with_tokens<'a>(
    raw_text: &'a str,
    all_tokens: &[SpannedToken<'a>],
    sent: &mut ParsedSentence,
    bullet_intro_prefix: &str,
    ner: &NerEngine,
    index: Option<&CardIndex>,
    clause_tokens: &mut Vec<SpannedToken<'a>>,
    quoted_regions: &mut Vec<crate::lexer::QuotedRegion>,
) {
    if let Some(cond) = &mut sent.condition {
        crate::lexer::populate_relative_clause_tokens_and_quotes(
            raw_text,
            all_tokens,
            cond.span,
            clause_tokens,
            quoted_regions,
        );
        cond.leaves = annotate_clause_span_with_tokens(
            raw_text,
            cond.span,
            clause_tokens,
            quoted_regions,
            ner,
            index,
        );
        if let Some(idx) = index {
            if !cond.span.is_empty() {
                let extracted = crate::query::extract_queries_from_clause_with_tokens(
                    cond.span.slice(raw_text),
                    clause_tokens,
                    quoted_regions,
                    "",
                    idx,
                );
                cond.queries = extracted.into_iter().map(|(_, q)| q).collect();
            }
        }
    }
    if let Some(cost) = &mut sent.cost_or_target {
        crate::lexer::populate_relative_clause_tokens_and_quotes(
            raw_text,
            all_tokens,
            cost.span,
            clause_tokens,
            quoted_regions,
        );
        cost.leaves = annotate_clause_span_with_tokens(
            raw_text,
            cost.span,
            clause_tokens,
            quoted_regions,
            ner,
            index,
        );
        if let Some(idx) = index {
            if !cost.span.is_empty() {
                let prefix_end = cost.span.start.clamp(sent.span.start, raw_text.len());
                let local_prefix = &raw_text[sent.span.start..prefix_end];
                let sentence_prefix = if bullet_intro_prefix.is_empty() {
                    std::borrow::Cow::Borrowed(local_prefix)
                } else {
                    std::borrow::Cow::Owned(format!("{bullet_intro_prefix} {local_prefix}"))
                };
                let extracted = crate::query::extract_queries_from_clause_with_tokens_and_role(
                    cost.span.slice(raw_text),
                    clause_tokens,
                    quoted_regions,
                    &sentence_prefix,
                    true,
                    idx,
                );
                cost.queries = extracted.into_iter().map(|(_, q)| q).collect();
            }
        }
    }
    for sub in &mut sent.resolution.sub_clauses {
        let body_span = get_sub_body_span(sub);
        crate::lexer::populate_relative_clause_tokens_and_quotes(
            raw_text,
            all_tokens,
            body_span,
            clause_tokens,
            quoted_regions,
        );
        sub.leaves = annotate_clause_span_with_tokens(
            raw_text,
            body_span,
            clause_tokens,
            quoted_regions,
            ner,
            index,
        );
        if let Some(idx) = index {
            if !body_span.is_empty() {
                let prefix_end = body_span.start.clamp(sent.span.start, raw_text.len());
                let local_prefix = &raw_text[sent.span.start..prefix_end];
                let sentence_prefix = if bullet_intro_prefix.is_empty() {
                    std::borrow::Cow::Borrowed(local_prefix)
                } else {
                    std::borrow::Cow::Owned(format!("{bullet_intro_prefix} {local_prefix}"))
                };
                let extracted = crate::query::extract_queries_from_clause_with_tokens(
                    body_span.slice(raw_text),
                    clause_tokens,
                    quoted_regions,
                    &sentence_prefix,
                    idx,
                );
                sub.queries = extracted.into_iter().map(|(_, q)| q).collect();
            }
        }
    }
}

fn get_sub_body_span(sub: &crate::types::ResolutionSubClause) -> Span {
    match &sub.leading_conjunction {
        Some(conj) => Span::new(conj.span.end, sub.span.end),
        None => sub.span,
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
    let all_tokens = tokenize_psct(slice);
    let mut tokens = Vec::with_capacity(all_tokens.len());
    let mut quoted_regions = Vec::new();
    crate::lexer::populate_relative_clause_tokens_and_quotes(
        slice,
        &all_tokens,
        Span::new(0, slice.len()),
        &mut tokens,
        &mut quoted_regions,
    );
    annotate_clause_span_with_tokens(raw_text, clause_span, &tokens, &quoted_regions, ner, index)
}

pub fn annotate_clause_span_with_tokens(
    raw_text: &str,
    clause_span: Span,
    tokens: &[SpannedToken<'_>],
    quoted_regions: &[crate::lexer::QuotedRegion],
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> Vec<AnnotatedSpan> {
    if clause_span.is_empty() {
        return Vec::new();
    }

    let slice = clause_span.slice(raw_text);
    let base = clause_span.start;

    let mut tagged_regions: Vec<(usize, usize, EntitySpan)> = Vec::new();

    // 1. Identify `(Quick Effect)` markers via the `logos` token stream
    for tok in tokens {
        if tok.tok == Token::QuickEffectMarker {
            tagged_regions.push((tok.span.start, tok.span.end, EntitySpan::QuickEffectMarker));
        }
    }

    // 2. Disambiguate every quoted `"..."` region using `LeftmostLongest` + `winnow` lookahead
    for q in quoted_regions {
        let inner_str = q.inner.slice(slice);
        if inner_str.is_empty() {
            continue;
        }
        let before_quote = &slice[..q.outer.start];
        let after_quote = &slice[q.outer.end..];
        let has_quote_parity_mismatch = tokens.iter().any(|t| {
            (t.span.start < q.outer.start && t.span.end > q.outer.start)
                || (t.span.start < q.outer.end && t.span.end > q.outer.end)
        });
        let entity = if has_quote_parity_mismatch {
            let before_toks = tokenize_psct(before_quote);
            let after_toks = tokenize_psct(after_quote);
            classify_quoted_entity_with_tokens(
                inner_str,
                before_quote,
                &before_toks,
                &after_toks,
                ner,
                index,
            )
        } else {
            let before_tokens = slice_tokens_in_span(tokens, Span::new(0, q.outer.start));
            let after_tokens = slice_tokens_in_span(tokens, Span::new(q.outer.end, slice.len()));
            classify_quoted_entity_with_tokens(
                inner_str,
                before_quote,
                before_tokens,
                after_tokens,
                ner,
                index,
            )
        };
        tagged_regions.push((q.outer.start, q.outer.end, entity));
    }

    // 3. Scan unprotected regions for unquoted Counter names
    for (m_span, entry) in ner.find_counter_matches(slice) {
        let overlaps = tagged_regions
            .iter()
            .any(|&(s, e, _)| m_span.start < e && m_span.end > s);
        if !overlaps {
            tagged_regions.push((
                m_span.start,
                m_span.end,
                EntitySpan::Counter {
                    name: entry.canonical_name.clone(),
                },
            ));
        }
    }

    // 4. Emit `EntitySpan::Requirement` for unquoted `CardRequirementNP` spans when `index` resolves matching cards
    if let Some(idx) = index {
        let (_, _, is_pre_semicolon) =
            crate::query::enclosing_quote_aware_clause_bounds(raw_text, clause_span);
        let sent_prefix =
            crate::query::enclosing_quote_aware_sentence_prefix(raw_text, clause_span.start);
        let mut clause_nps = crate::query::scan_clause_nps_with_sentence_context(
            tokens,
            sent_prefix,
            is_pre_semicolon,
        );
        let (bullet_scope, bullet_is_headless_monster) =
            if crate::query::is_offset_in_bullet_line(raw_text, clause_span.start) {
                crate::query::find_bullet_intro_context_in_raw_text_with_tokens(
                    raw_text,
                    clause_span.start,
                    tokens,
                )
            } else {
                (crate::query::DeckZoneScope::Any, false)
            };
        if clause_nps.is_empty() && bullet_is_headless_monster {
            if let Some(mut bullet_np) = parse_headless_monster_bullet_np(tokens) {
                bullet_np.zone_scope = bullet_scope;
                clause_nps.push(bullet_np);
            }
        } else if bullet_scope != crate::query::DeckZoneScope::Any {
            for np in &mut clause_nps {
                if np.zone_scope == crate::query::DeckZoneScope::Any && !np.has_explicit_zone {
                    np.zone_scope = bullet_scope;
                }
            }
        }
        for np in clause_nps {
            if is_np_followed_by_mentions_clause(&np, tokens)
                || is_np_prohibited_or_effect_reference(&np, tokens)
            {
                continue;
            }
            let has_quoted = np
                .items
                .iter()
                .any(|item| matches!(item, NPItem::Quoted(..)));
            if has_quoted || !np.has_constraining_filter() {
                continue;
            }
            let r_start = np.span.start;
            let r_end = np.span.end;
            let is_own_non_quoted = |s: usize, e: usize| {
                np.items.iter().any(|item| {
                    matches!(item, NPItem::NonQuoted(_, q_span) if q_span.start == s && q_span.end == e)
                })
            };
            let overlaps = tagged_regions
                .iter()
                .any(|&(s, e, _)| r_start < e && r_end > s && !is_own_non_quoted(s, e));
            if overlaps {
                continue;
            }
            let has_non_quoted = np
                .items
                .iter()
                .any(|item| matches!(item, NPItem::NonQuoted(..)));
            if let Some((label, query)) = np.build_unquoted_query(idx) {
                if (!has_non_quoted || crate::query::query_has_specific_anchor(&query))
                    && idx.has_any_match(&query)
                {
                    tagged_regions.retain(|&(s, e, _)| {
                        !(r_start < e && r_end > s && is_own_non_quoted(s, e))
                    });
                    tagged_regions.push((r_start, r_end, EntitySpan::Requirement { label, query }));
                }
            }
        }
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
    lower_inner.ends_with(" token")
        || lower_inner.ends_with(" tokens")
        || lower_inner.ends_with(" token(s)")
}

pub(crate) fn is_counter_entity_name(lower_inner: &str) -> bool {
    lower_inner.ends_with(" counter")
        || lower_inner.ends_with(" counters")
        || lower_inner.ends_with(" counter(s)")
        || lower_inner.ends_with("-counter")
        || lower_inner.ends_with("-counters")
}

fn normalize_token_or_counter_name(name: &str) -> String {
    match name.strip_suffix("(s)") {
        Some(stripped) => stripped.to_string(),
        None => {
            let lower = name.to_ascii_lowercase();
            match lower.ends_with(" tokens")
                || lower.ends_with(" counters")
                || lower.ends_with("-counters")
            {
                true => name[..name.len() - 1].to_string(),
                false => name.to_string(),
            }
        }
    }
}

/// Checks whether `tokens` (before a quote) ends with a card-mention marker (`mentions`, `[specifically] lists [the card]`, `named`),
/// including conjoined card-mention lists such as `lists the card "Dark Magician" or "Dark Magician Girl"`.
pub(crate) fn is_preceded_by_card_mention_marker_tokens(tokens: &[SpannedToken<'_>]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let mut idx = tokens.len();
    // Walk backwards past any conjoined `"Card Name" or` / `,` list
    while idx >= 2 {
        let last = tokens[idx - 1].tok;
        let prev = tokens[idx - 2].tok;
        if matches!(last, Token::Or | Token::And | Token::AndOr | Token::Comma)
            && prev == Token::Quoted
        {
            idx -= 2;
            if idx > 0 && tokens[idx - 1].tok == Token::Comma {
                idx -= 1;
            }
        } else {
            break;
        }
    }
    idx > 0 && tokens[idx - 1].tok == Token::MentionsMarker
}

/// Disambiguates a quoted entity `"X"` using `LeftmostLongest` gazetteer lookup and
/// `winnow` contextual token lookahead.
fn classify_quoted_entity_with_tokens(
    inner: &str,
    before_quote: &str,
    before_tokens: &[SpannedToken<'_>],
    after_tokens: &[SpannedToken<'_>],
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> EntitySpan {
    let trimmed_inner = inner.trim();
    let lower_inner = trimmed_inner.to_ascii_lowercase();

    // Replacement effect sentences (e.g. `● Heads: "Your opponent must banish 1 monster they control".`
    // or `the activated effect becomes "Destroy 1 Spell/Trap your opponent controls"`)
    if lower_inner.starts_with("your opponent ")
        || lower_inner.starts_with("you must ")
        || lower_inner.starts_with("both players ")
        || lower_inner.starts_with("each player ")
        || lower_inner.starts_with("neither player ")
        || is_replacement_effect_quote(before_quote.as_bytes(), before_quote.len())
    {
        return EntitySpan::PlainText;
    }

    // 1. Token check (`"Kuriboh Token"`, `"Mecha Phantom Beast Token"`, `"Shinobird Token(s)"`)
    if is_token_entity_name(&lower_inner) {
        return EntitySpan::Token {
            name: normalize_token_or_counter_name(trimmed_inner),
        };
    }

    let resolved_card = resolve_card_entity(trimmed_inner, ner, index);

    if resolved_card.is_none()
        && ner.lookup_exact(trimmed_inner).is_none()
        && (lower_inner.starts_with("destroy ")
            || lower_inner.starts_with("draw ")
            || lower_inner.starts_with("discard ")
            || lower_inner.starts_with("send ")
            || lower_inner.starts_with("banish ")
            || lower_inner.starts_with("return ")
            || lower_inner.starts_with("special summon "))
    {
        return EntitySpan::PlainText;
    }

    // 2. Counter check (`"Predator Counter"`, `"A-Counter"`, `"Spell Counters"`)
    if resolved_card.is_none() && is_counter_entity_name(&lower_inner) {
        return EntitySpan::Counter {
            name: normalize_token_or_counter_name(trimmed_inner),
        };
    }

    // 3. Lookahead/context check via `winnow` grammar:
    //    Note: if `before_quote` is a card-mention marker (`lists the card "Elemental HERO Neos" in its text`)
    //    and `trimmed_inner` resolves to a known card, it MUST be classified as `EntitySpan::Card` (Step 4),
    //    not `EntitySpan::Archetype`!
    if let Some(category_suffix) = detect_archetype_context_with_tokens(
        trimmed_inner,
        before_quote,
        before_tokens,
        after_tokens,
        resolved_card.is_some(),
    ) {
        let setcode = index
            .and_then(|idx| idx.lookup_archetype_setcode(trimmed_inner))
            .or_else(|| ner.lookup_exact(trimmed_inner).and_then(|e| e.setcode));
        if resolved_card.is_none() || setcode.is_some() {
            return EntitySpan::Archetype {
                name: trimmed_inner.to_string(),
                setcode,
                category_suffix,
            };
        }
    }

    // 4. Resolve as a specific Card via exact lookup / depluralized lookup / LeftmostLongest automaton / CardIndex
    if let Some((resolved_id, canonical_name)) = resolved_card {
        return EntitySpan::Card {
            id: resolved_id,
            name: canonical_name,
        };
    }

    // 5. Fallback: if no specific card matched in the index/gazetteer, treat as an archetype/name-pattern
    let setcode = index
        .and_then(|idx| idx.lookup_archetype_setcode(trimmed_inner))
        .or_else(|| ner.lookup_exact(trimmed_inner).and_then(|e| e.setcode));
    if setcode.is_some() || index.is_some() {
        return EntitySpan::Archetype {
            name: trimmed_inner.to_string(),
            setcode,
            category_suffix: match setcode.is_some() {
                true => "card".to_string(),
                false => String::new(),
            },
        };
    }

    EntitySpan::Card {
        id: 0,
        name: trimmed_inner.to_string(),
    }
}

#[doc(hidden)]
pub fn lookup_single_card_id(
    candidate: &str,
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> Option<u32> {
    index
        .and_then(|idx| idx.lookup_card_id_by_name(candidate))
        .or_else(|| ner.lookup_exact(candidate).and_then(|e| e.card_id))
}

fn resolve_card_entity(
    trimmed_inner: &str,
    ner: &NerEngine,
    index: Option<&CardIndex>,
) -> Option<(u32, String)> {
    if let Some(id) = lookup_single_card_id(trimmed_inner, ner, index) {
        return Some((id, trimmed_inner.to_string()));
    }
    if trimmed_inner.contains("(s)") {
        let deplural = trimmed_inner.replace("(s)", "");
        if let Some(id) = lookup_single_card_id(&deplural, ner, index) {
            return Some((id, deplural));
        }
    }
    if let Some(stem) = trimmed_inner
        .strip_suffix("ies")
        .or_else(|| trimmed_inner.strip_suffix("IES"))
    {
        let singular = format!("{stem}y");
        if let Some(id) = lookup_single_card_id(&singular, ner, index) {
            return Some((id, singular));
        }
    }
    if let Some(singular) = trimmed_inner
        .strip_suffix('s')
        .or_else(|| trimmed_inner.strip_suffix('S'))
    {
        if let Some(id) = lookup_single_card_id(singular, ner, index) {
            return Some((id, singular.to_string()));
        }
    }
    None
}

/// Detects whether a quoted string `"X"` is used in an archetype or name-pattern context,
/// returning its canonical category suffix (`"monster"`, `"monsters"`, `"Spell/Trap"`, `"card"`, etc.).
pub(crate) fn detect_archetype_context_with_card_check(
    inner: &str,
    before_quote: &str,
    after_quote: &str,
    is_known_card: bool,
) -> Option<String> {
    let before_tokens = tokenize_psct(before_quote);
    let after_tokens = tokenize_psct(after_quote);
    detect_archetype_context_with_tokens(
        inner,
        before_quote,
        &before_tokens,
        &after_tokens,
        is_known_card,
    )
}

pub(crate) fn detect_archetype_context_with_tokens(
    inner: &str,
    before_quote: &str,
    before_tokens: &[SpannedToken<'_>],
    after_tokens: &[SpannedToken<'_>],
    is_known_card: bool,
) -> Option<String> {
    // 1. Post-nominal `"Fur Hire"` (e.g., `1 monster "Fur Hire"`, `cards "Fur Hire"`)
    if inner.eq_ignore_ascii_case("fur hire") {
        if let Some(last_tok) = before_tokens.last() {
            if let Token::HeadCategory(cat) = last_tok.tok {
                let suffix = match last_tok.is_plural_head() {
                    true => cat.canonical_plural(),
                    false => cat.canonical_singular(),
                };
                return Some(suffix.to_string());
            }
        }
    }

    let preceded_by_mention = is_preceded_by_card_mention_marker_tokens(before_tokens);
    if !preceded_by_mention {
        if let Some(cat) = detect_archetype_category_suffix_tokens(after_tokens, is_known_card) {
            return Some(cat);
        }
        if has_name_containment_suffix_tokens(after_tokens, is_known_card) {
            return Some(infer_category_from_before_tokens(before_tokens));
        }
        if let Some(cat) = detect_parenthetical_archetype_list(
            before_quote,
            before_tokens,
            after_tokens,
            is_known_card,
        ) {
            return Some(cat);
        }
        if !is_known_card
            && !is_token_entity_name(&inner.to_ascii_lowercase())
            && !is_counter_entity_name(&inner.to_ascii_lowercase())
            && !after_tokens
                .first()
                .is_some_and(|nt| matches!(nt.tok, Token::HeadCategory(_) | Token::InItsText))
            && crate::query::is_tokens_prefix_active_summon_direct_object(before_tokens)
        {
            return Some("monster".to_string());
        }
    }

    // Text-mention category phrases like `mentions "Union monster" in its text` (only when NOT a known card)
    if !is_known_card
        && matches!(
            after_tokens.first(),
            Some(SpannedToken {
                tok: Token::InItsText,
                ..
            })
        )
    {
        return Some(infer_category_from_before_tokens(before_tokens));
    }

    None
}

/// Detects parenthetical post-head archetype lists such as Draco Awakening (`66092596`):
/// `1 monster from your Deck to your hand ("True Draco", "True King", "Dracoslayer" Pendulum, or "Dracoverlord" Pendulum)`
fn detect_parenthetical_archetype_list(
    before_quote: &str,
    before_tokens: &[SpannedToken<'_>],
    after_tokens: &[SpannedToken<'_>],
    is_known_card: bool,
) -> Option<String> {
    let open_paren_pos = before_quote.rfind('(')?;
    if before_quote[open_paren_pos + 1..].contains(')') {
        return None;
    }
    let inside_before_tokens = slice_tokens_in_span(
        before_tokens,
        Span::new(open_paren_pos + 1, before_quote.len()),
    );
    if inside_before_tokens.iter().any(|t| {
        !matches!(
            t.tok,
            Token::Quoted
                | Token::Comma
                | Token::Or
                | Token::And
                | Token::AndOr
                | Token::Slash
                | Token::SubType(_)
        )
    }) {
        return None;
    }

    let mut slice = after_tokens;
    let _ = repeat::<_, _, (), _, _>(0.., |i: &mut &[SpannedToken<'_>]| {
        parse_conjoined_quoted_step(i, is_known_card)
    })
    .parse_next(&mut slice);
    if !matches!(slice.first().map(|t| t.tok), Some(Token::RParen)) {
        return None;
    }

    let paren_has_subtype = inside_before_tokens
        .iter()
        .chain(after_tokens.iter())
        .take_while(|t| t.tok != Token::RParen)
        .any(|t| matches!(t.tok, Token::SubType(_)));
    if is_known_card && !paren_has_subtype {
        return None;
    }

    let before_paren_tokens = slice_tokens_in_span(before_tokens, Span::new(0, open_paren_pos));
    for tok in before_paren_tokens.iter().rev() {
        if matches!(
            tok.tok,
            Token::Colon | Token::Semicolon | Token::Period | Token::Conjunction(_)
        ) {
            break;
        }
        if let Token::HeadCategory(cat) = tok.tok {
            let suffix = match tok.is_plural_head() {
                true => cat.canonical_plural(),
                false => cat.canonical_singular(),
            };
            return Some(suffix.to_string());
        }
    }
    None
}

// =============================================================================
// WINNOW COMBINATORS FOR ARCHETYPE SUFFIX & CONJOINED QUOTE LISTS
// =============================================================================

/// Consumes one conjoined quoted archetype element:
/// `,? (and/or | or | and | / | through | ,) Number(1..=9)? Quoted Pendulum?`
fn parse_conjoined_quoted_step<'a>(
    input: &mut &[SpannedToken<'a>],
    is_known_card: bool,
) -> ModalResult<()> {
    let _ = opt(any.verify(|t: &SpannedToken<'a>| t.tok == Token::Comma)).parse_next(input)?;
    let _ = opt(any.verify(|t: &SpannedToken<'a>| {
        matches!(
            t.tok,
            Token::Or | Token::And | Token::AndOr | Token::Slash | Token::Through
        )
    }))
    .parse_next(input)?;
    if !is_known_card {
        let _ = opt(any.verify(|t: &SpannedToken<'a>| matches!(t.tok, Token::Number(1..=9))))
            .parse_next(input)?;
    }
    let _ = any
        .verify(|t: &SpannedToken<'a>| t.tok == Token::Quoted)
        .parse_next(input)?;
    if input
        .first()
        .is_some_and(|t| t.tok == Token::SubType(SubTypeToken::Pendulum))
        && !input
            .get(1)
            .is_some_and(|next| matches!(next.tok, Token::HeadCategory(_)))
    {
        *input = &input[1..];
    }
    Ok(())
}

/// Consumes one modifier between a quoted archetype and its head category noun
/// (`Dragon`, `Xyz`, `Warrior`, `Beast`, `or EARTH Fairy`, `and/or Spellcaster`, `or Level 10`,
/// `Ritual, Fusion, Synchro, Xyz, or Link`, `Normal, Quick-Play, or Field`, etc.).
fn parse_post_quote_modifier<'a>(
    input: &mut &[SpannedToken<'a>],
    allow_leading_connector: bool,
) -> ModalResult<(Option<SubTypeToken>, bool)> {
    let mut had_conn = false;
    // Allow leading connector (`,`, `or`, `and`, `and/or`) ONLY if followed by a modifier or head noun
    if allow_leading_connector {
        let conn_opt = opt((
            opt(any.verify(|t: &SpannedToken<'a>| t.tok == Token::Comma)),
            opt(any.verify(|t: &SpannedToken<'a>| {
                matches!(t.tok, Token::Or | Token::And | Token::AndOr | Token::Slash)
            })),
        ))
        .parse_next(input)?;
        if let Some((c, o)) = conn_opt {
            had_conn = c.is_some() || o.is_some();
        }
    }

    if crate::query::is_non_quoted_at(input, 0) {
        *input = &input[2..];
        return Ok((None, had_conn));
    }

    let st = alt((
        crate::query::parse_level_mod.map(|_| None),
        any.verify_map(|t: SpannedToken<'a>| {
            if classify_deck_origin_token(&t).is_some() {
                return Some(None);
            }
            match t.tok {
                Token::Attribute(_)
                | Token::NonAttribute(_)
                | Token::Race(_)
                | Token::NonRace(_)
                | Token::NonSubType(_) => Some(None),
                Token::SubType(st) => Some(Some(st)),
                _ => None,
            }
        }),
    ))
    .parse_next(input)?;
    Ok((st, had_conn))
}

fn parse_archetype_tail<'a>(
    input: &mut &[SpannedToken<'a>],
    is_known_card: bool,
) -> ModalResult<&'static str> {
    repeat::<_, _, (), _, _>(0.., |i: &mut &[SpannedToken<'a>]| {
        parse_conjoined_quoted_step(i, is_known_card)
    })
    .parse_next(input)?;

    let mut subtypes: Vec<SubTypeToken> = Vec::new();
    let mut seen_modifier = false;
    let mut separated_by_connector = false;
    loop {
        let checkpoint = *input;
        // Stop immediately if we've reached the head category noun (unless it's a `Tuner`/`non-Tuner` pre-modifier before a SubType/HeadCategory)
        if let Some(first) = input.first() {
            if let Token::HeadCategory(head_cat) = first.tok {
                if matches!(head_cat, HeadCategory::Tuner | HeadCategory::NonTuner)
                    && !first.slice.to_ascii_lowercase().contains("monster")
                    && input.get(1).is_some_and(|next| {
                        matches!(
                            next.tok,
                            Token::SubType(_) | Token::NonSubType(_) | Token::HeadCategory(_)
                        )
                    })
                {
                    let _ = any.parse_next(input)?;
                    seen_modifier = true;
                    continue;
                }
                let is_plural = first.is_plural_head();
                let _ = any.parse_next(input)?;
                return Ok(format_canonical_category_suffix(
                    &subtypes, head_cat, is_plural,
                ));
            }
        }
        let allow_leading_connector = !is_known_card || seen_modifier;
        match parse_post_quote_modifier(input, allow_leading_connector) {
            Ok((st_opt, had_conn)) => {
                if !seen_modifier && had_conn {
                    separated_by_connector = true;
                }
                if !separated_by_connector {
                    if let Some(st) = st_opt {
                        subtypes.push(st);
                    }
                }
                seen_modifier = true;
            }
            Err(_) => {
                *input = checkpoint;
                break;
            }
        }
    }

    // Standalone `"Dracoslayer" Pendulum` (where `Pendulum` is the last subtype with no following `Monster` token)
    if subtypes.as_slice() == [SubTypeToken::Pendulum] {
        return Ok("Pendulum Monster");
    }

    Err(ErrMode::Backtrack(ContextError::new()))
}

const fn format_canonical_category_suffix(
    subtypes: &[SubTypeToken],
    head_cat: HeadCategory,
    is_plural: bool,
) -> &'static str {
    let single_sub = match subtypes {
        [only] => Some(*only),
        _ => None,
    };
    match (single_sub, head_cat, is_plural) {
        (Some(SubTypeToken::Normal), HeadCategory::SpellOrTrap, false) => "Normal Spell/Trap",
        (Some(SubTypeToken::Normal), HeadCategory::SpellOrTrap, true) => "Normal Spells/Traps",
        (Some(SubTypeToken::Continuous), HeadCategory::SpellOrTrap, false) => {
            "Continuous Spell/Trap"
        }
        (Some(SubTypeToken::Continuous), HeadCategory::SpellOrTrap, true) => {
            "Continuous Spells/Traps"
        }
        (_, HeadCategory::SpellOrTrap, false) => "Spell/Trap",
        (_, HeadCategory::SpellOrTrap, true) => "Spells/Traps",
        (_, HeadCategory::Tuner, false) => "Tuner",
        (_, HeadCategory::Tuner, true) => "Tuners",
        (_, HeadCategory::NonTuner, false) => "non-Tuner",
        (_, HeadCategory::NonTuner, true) => "non-Tuners",
        (Some(SubTypeToken::Pendulum), HeadCategory::Monster, false) => "Pendulum Monster",
        (Some(SubTypeToken::Pendulum), HeadCategory::Monster, true) => "Pendulum Monsters",
        (Some(SubTypeToken::Synchro), HeadCategory::Monster, false) => "Synchro Monster",
        (Some(SubTypeToken::Synchro), HeadCategory::Monster, true) => "Synchro Monsters",
        (Some(SubTypeToken::Fusion), HeadCategory::Monster, false) => "Fusion Monster",
        (Some(SubTypeToken::Fusion), HeadCategory::Monster, true) => "Fusion Monsters",
        (Some(SubTypeToken::Ritual), HeadCategory::Monster, false) => "Ritual Monster",
        (Some(SubTypeToken::Ritual), HeadCategory::Monster, true) => "Ritual Monsters",
        (Some(SubTypeToken::Normal), HeadCategory::Monster, false) => "Normal Monster",
        (Some(SubTypeToken::Normal), HeadCategory::Monster, true) => "Normal Monsters",
        (Some(SubTypeToken::Effect), HeadCategory::Monster, false) => "Effect Monster",
        (Some(SubTypeToken::Effect), HeadCategory::Monster, true) => "Effect Monsters",
        (Some(SubTypeToken::Link), HeadCategory::Monster, false) => "Link Monster",
        (Some(SubTypeToken::Link), HeadCategory::Monster, true) => "Link Monsters",
        (Some(SubTypeToken::Xyz), HeadCategory::Monster, false) => "Xyz Monster",
        (Some(SubTypeToken::Xyz), HeadCategory::Monster, true) => "Xyz Monsters",
        (Some(SubTypeToken::Flip), HeadCategory::Monster, false) => "Flip Monster",
        (Some(SubTypeToken::Flip), HeadCategory::Monster, true) => "Flip Monsters",
        (Some(SubTypeToken::Toon), HeadCategory::Monster, false) => "Toon Monster",
        (Some(SubTypeToken::Toon), HeadCategory::Monster, true) => "Toon Monsters",
        (Some(SubTypeToken::Normal), HeadCategory::Spell, false) => "Normal Spell",
        (Some(SubTypeToken::Normal), HeadCategory::Spell, true) => "Normal Spells",
        (Some(SubTypeToken::Ritual), HeadCategory::Spell, false) => "Ritual Spell",
        (Some(SubTypeToken::Ritual), HeadCategory::Spell, true) => "Ritual Spells",
        (Some(SubTypeToken::QuickPlay), HeadCategory::Spell, false) => "Quick-Play Spell",
        (Some(SubTypeToken::QuickPlay), HeadCategory::Spell, true) => "Quick-Play Spells",
        (Some(SubTypeToken::Continuous), HeadCategory::Spell, false) => "Continuous Spell",
        (Some(SubTypeToken::Continuous), HeadCategory::Spell, true) => "Continuous Spells",
        (Some(SubTypeToken::Equip), HeadCategory::Spell, false) => "Equip Spell",
        (Some(SubTypeToken::Equip), HeadCategory::Spell, true) => "Equip Spells",
        (Some(SubTypeToken::Field), HeadCategory::Spell, false) => "Field Spell",
        (Some(SubTypeToken::Field), HeadCategory::Spell, true) => "Field Spells",
        (Some(SubTypeToken::Normal), HeadCategory::Trap, false) => "Normal Trap",
        (Some(SubTypeToken::Normal), HeadCategory::Trap, true) => "Normal Traps",
        (Some(SubTypeToken::Continuous), HeadCategory::Trap, false) => "Continuous Trap",
        (Some(SubTypeToken::Continuous), HeadCategory::Trap, true) => "Continuous Traps",
        (Some(SubTypeToken::Counter), HeadCategory::Trap, false) => "Counter Trap",
        (Some(SubTypeToken::Counter), HeadCategory::Trap, true) => "Counter Traps",
        (_, head, false) => head.canonical_singular(),
        (_, head, true) => head.canonical_plural(),
    }
}

/// Checks whether the text immediately after a closing quote `"` starts with an archetype
/// category noun phrase (`monster`, `Dragon Xyz Monster`, `Warrior monster`, `Spell/Trap`, etc.)
/// or a conjoined list of quoted archetypes (`"A", "B", and/or "C" <classifier>`) using `winnow`.
#[doc(hidden)]
pub fn detect_archetype_category_suffix(after_quote: &str, is_known_card: bool) -> Option<String> {
    let tokens = tokenize_psct(after_quote);
    detect_archetype_category_suffix_tokens(&tokens, is_known_card)
}

fn detect_archetype_category_suffix_tokens(
    tokens: &[SpannedToken<'_>],
    is_known_card: bool,
) -> Option<String> {
    if tokens.is_empty() {
        return None;
    }
    let mut slice = tokens;
    parse_archetype_tail(&mut slice, is_known_card)
        .ok()
        .map(str::to_string)
}

fn has_name_containment_suffix_tokens(tokens: &[SpannedToken<'_>], is_known_card: bool) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let mut slice = tokens;
    let _ = repeat::<_, _, (), _, _>(0.., |i: &mut &[SpannedToken<'_>]| {
        parse_conjoined_quoted_step(i, is_known_card)
    })
    .parse_next(&mut slice);
    matches!(
        slice.first(),
        Some(SpannedToken {
            tok: Token::InItsName,
            ..
        })
    )
}

fn infer_category_from_before_tokens(tokens: &[SpannedToken<'_>]) -> String {
    for (idx, tok) in tokens.iter().enumerate().rev() {
        if let Token::HeadCategory(cat) = tok.tok {
            if idx > 0 {
                if let Token::SubType(st) = tokens[idx - 1].tok {
                    return format_canonical_category_suffix(&[st], cat, tok.is_plural_head())
                        .to_string();
                }
            }
            let suffix = match tok.is_plural_head() {
                true => cat.canonical_plural(),
                false => cat.canonical_singular(),
            };
            return suffix.to_string();
        }
    }
    "card".to_string()
}

/// Returns `true` when `q` is a bare specific Extra Deck monster category filter
/// (`FusionMonster`, `SynchroMonster`, `XyzMonster`, or `LinkMonster`), optionally
/// intersected with generic `Monster` / `ExtraDeckMonster` categories.
pub fn is_bare_extra_deck_monster_category_query(q: &CardQuery) -> bool {
    let is_specific_ed = |cat: &CardCategoryFilter| {
        matches!(
            cat,
            CardCategoryFilter::FusionMonster
                | CardCategoryFilter::SynchroMonster
                | CardCategoryFilter::XyzMonster
                | CardCategoryFilter::LinkMonster
        )
    };
    match q {
        CardQuery::Category(cat) => is_specific_ed(cat),
        CardQuery::And(items) => {
            items
                .iter()
                .any(|it| matches!(it, CardQuery::Category(c) if is_specific_ed(c)))
                && items.iter().all(|it| {
                    matches!(
                        it,
                        CardQuery::Category(c)
                            if is_specific_ed(c)
                                || matches!(
                                    c,
                                    CardCategoryFilter::Monster
                                        | CardCategoryFilter::ExtraDeckMonster
                                )
                    )
                })
        }
        _ => false,
    }
}

fn query_mentions_archetype_name(q: &CardQuery, target_name: &str) -> bool {
    match q {
        CardQuery::Archetype { name, .. } => name.eq_ignore_ascii_case(target_name),
        CardQuery::And(children) | CardQuery::Or(children) => children
            .iter()
            .any(|c| query_mentions_archetype_name(c, target_name)),
        CardQuery::Except(base, _) => query_mentions_archetype_name(base, target_name),
        _ => false,
    }
}

fn extract_matching_archetype_setcode(q: &CardQuery, target_name: &str) -> Option<u16> {
    match q {
        CardQuery::Archetype { name, setcode } if name.eq_ignore_ascii_case(target_name) => {
            *setcode
        }
        CardQuery::And(children) | CardQuery::Or(children) => children
            .iter()
            .find_map(|c| extract_matching_archetype_setcode(c, target_name)),
        CardQuery::Except(base, _) => extract_matching_archetype_setcode(base, target_name),
        _ => None,
    }
}

/// Annotates `text` for a `VisualStep` subject slice, upgrading `EntitySpan::Card` leaves
/// back to `EntitySpan::Archetype` when `step_query` compiled that quoted name as an archetype
/// (e.g., `"Code Talker"` shortened from `"1 \"Code Talker\" monster"`), and suppressing
/// redundant clickable bare Extra Deck category leaves directly governed by an
/// `ActionVerbToken::ExtraSummon` verb when `step_query` is `None`.
pub fn annotate_step_subject_leaves(
    text: &str,
    step_query: Option<&CardQuery>,
    index: &CardIndex,
) -> Vec<AnnotatedSpan> {
    let mut leaves = annotate_clause_span(text, Span::new(0, text.len()), index.ner(), Some(index));
    if let Some(sq) = step_query {
        for leaf in &mut leaves {
            if let EntitySpan::Card { ref name, .. } = leaf.entity {
                if query_mentions_archetype_name(sq, name) {
                    let setcode = extract_matching_archetype_setcode(sq, name)
                        .or_else(|| index.lookup_archetype_setcode(name));
                    leaf.entity = EntitySpan::Archetype {
                        name: name.clone(),
                        setcode,
                        category_suffix: "card".to_string(),
                    };
                }
            }
        }
    } else {
        let mut cached_toks: Option<Vec<SpannedToken<'_>>> = None;
        for leaf in &mut leaves {
            let is_bare_extra_summon_cat = matches!(
                &leaf.entity,
                EntitySpan::Requirement { query, .. }
                    if is_bare_extra_deck_monster_category_query(query)
            );
            if is_bare_extra_summon_cat {
                let toks = cached_toks.get_or_insert_with(|| tokenize_psct(text));
                let cut = toks.partition_point(|t| t.span.end <= leaf.span.start);
                let mut pre = toks[..cut].iter().rev();
                let prev = loop {
                    match pre.next() {
                        Some(t)
                            if matches!(t.tok, Token::Number(_))
                                || (t.tok == Token::Word
                                    && (t.slice.eq_ignore_ascii_case("a")
                                        || t.slice.eq_ignore_ascii_case("an")
                                        || t.slice.eq_ignore_ascii_case("the"))) =>
                        {
                            continue;
                        }
                        other => break other,
                    }
                };
                if prev.is_some_and(|t| t.tok == Token::ActionVerb(ActionVerbToken::ExtraSummon)) {
                    leaf.entity = EntitySpan::PlainText;
                }
            }
        }
    }
    leaves
}
