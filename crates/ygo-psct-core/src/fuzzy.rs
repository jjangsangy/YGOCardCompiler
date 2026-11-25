use rapidfuzz::distance::osa;

const MAX_INLINE_TOKENS: usize = 16;

/// Coarse fuzzy-matching tier ordered best-to-worst (`ExactName` < `FuzzyDist2`).
///
/// Contains no name-length, extra-word, or centrality micro-penalties so that cards
/// within the same tier sort strictly by the active `CardSortField` (e.g. `Popularity`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchTier {
    /// Normalized full card name equals normalized query (or query is empty).
    ExactName,
    /// Every query token matches an exact word or joined compound token (`cw == qt`).
    ExactTokens,
    /// Every query token matches with distance 0 (exact or prefix; at least one prefix, zero typos).
    PrefixTokens,
    /// Single-token 3+ character initialism match (`entry.initials() == query.spaced`)
    /// when the card did not already match `ExactTokens` or `PrefixTokens`.
    Initialism,
    /// All query tokens matched with worst token OSA edit distance == 1 (none distance 2).
    FuzzyDist1,
    /// All query tokens matched with worst token OSA edit distance == 2.
    FuzzyDist2,
}

#[derive(Debug, Clone)]
pub struct SearchEntry {
    buf: String,
    spaced_len: u16,
    initials_end: u16,
    token_ranges: [(u16, u16); MAX_INLINE_TOKENS],
    token_count: u8,
    pub word_count: i32,
    pub centrality: i32,
}

#[inline]
const fn max_dist_for_len(qlen: usize) -> usize {
    if qlen <= 2 {
        0
    } else if qlen <= 5 {
        1
    } else {
        2
    }
}

pub fn fold_char(c: char) -> Option<char> {
    match c {
        '\'' | '\u{2019}' => None, // elide apostrophes so Magician's == Magicians' == magicians
        'Ø' | 'ø' => Some('0'),
        'ú' | 'ü' | 'Ü' => Some('u'),
        'ä' => Some('a'),
        'ñ' => Some('n'),
        'é' => Some('e'),
        c if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
        _ => Some(' '),
    }
}

pub fn normalize_spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().filter_map(fold_char) {
        if c == ' ' {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

pub struct PreparedQuery {
    pub spaced: String,
    pub tokens: Vec<(String, osa::BatchComparator<u8>)>,
}

impl PreparedQuery {
    pub fn new(raw_query: &str) -> Self {
        let spaced = normalize_spaced(raw_query);
        let mut tokens: Vec<(String, osa::BatchComparator<u8>)> = spaced
            .split_ascii_whitespace()
            .map(|w| (w.to_string(), osa::BatchComparator::new(w.bytes())))
            .collect();
        // Evaluate cheap exact/prefix tokens (`qlen <= 2`, `max_dist == 0`) before fuzzy OSA tokens (`max_dist > 0`).
        tokens.sort_by_key(|(w, _)| max_dist_for_len(w.len()));
        Self { spaced, tokens }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

impl SearchEntry {
    pub fn new(name: &str, mentions_count: usize) -> Self {
        let mut buf = String::with_capacity(name.len() + 16);
        for c in name.chars().filter_map(fold_char) {
            if c == ' ' {
                if !buf.is_empty() && !buf.ends_with(' ') {
                    buf.push(' ');
                }
            } else {
                buf.push(c);
            }
        }
        if buf.ends_with(' ') {
            buf.pop();
        }
        let spaced_len = buf.len() as u16;

        let mut token_ranges = [(0u16, 0u16); MAX_INLINE_TOKENS];
        let mut token_count = 0usize;
        let bytes = buf.as_bytes();
        let n = spaced_len as usize;
        let mut i = 0usize;
        while i < n {
            while i < n && bytes[i] == b' ' {
                i += 1;
            }
            if i >= n {
                break;
            }
            let start = i;
            while i < n && bytes[i] != b' ' {
                i += 1;
            }
            if token_count < MAX_INLINE_TOKENS {
                token_ranges[token_count] = (start as u16, i as u16);
                token_count += 1;
            }
        }
        let word_count = token_count as i32;

        for &(start, _) in &token_ranges[..token_count] {
            buf.push(buf.as_bytes()[start as usize] as char);
        }
        let initials_end = buf.len() as u16;

        // Also index joined compounds (e.g. "S:P" -> "sp", "D/D/D" -> "ddd", "Blue-Eyes" -> "blueeyes", "Evil★Twin" -> "eviltwin")
        for raw_chunk in name.split_whitespace() {
            if token_count >= MAX_INLINE_TOKENS {
                break;
            }
            let start = buf.len();
            let mut had_space_after_char = false;
            let mut saw_compound_join = false;
            for c in raw_chunk.chars().filter_map(fold_char) {
                if c == ' ' {
                    if buf.len() > start {
                        had_space_after_char = true;
                    }
                } else {
                    if had_space_after_char {
                        saw_compound_join = true;
                    }
                    buf.push(c);
                }
            }
            let end = buf.len();
            let cand = &buf[start..end];
            if !saw_compound_join
                || cand.len() < 2
                || token_ranges[..token_count]
                    .iter()
                    .any(|&(s, e)| &buf[s as usize..e as usize] == cand)
            {
                buf.truncate(start);
            } else {
                token_ranges[token_count] = (start as u16, end as u16);
                token_count += 1;
            }
        }

        let centrality = ((mentions_count as f32 + 1.0).ln() * 12.0).min(50.0) as i32;
        Self {
            buf,
            spaced_len,
            initials_end,
            token_ranges,
            token_count: token_count as u8,
            word_count,
            centrality,
        }
    }

    #[inline]
    pub fn spaced(&self) -> &str {
        &self.buf[..self.spaced_len as usize]
    }

    #[inline]
    pub fn initials(&self) -> &str {
        &self.buf[self.spaced_len as usize..self.initials_end as usize]
    }

    #[inline]
    pub fn tokens(&self) -> impl Iterator<Item = &str> + '_ {
        self.token_ranges[..self.token_count as usize]
            .iter()
            .map(move |&(s, e)| &self.buf[s as usize..e as usize])
    }

    /// Classifies `self` into a coarse `MatchTier` against `query` with zero heap allocations.
    pub fn match_tier(&self, query: &PreparedQuery) -> Option<MatchTier> {
        if query.is_empty() || self.spaced() == query.spaced {
            return Some(MatchTier::ExactName);
        }

        let is_initialism =
            query.tokens.len() == 1 && query.spaced.len() >= 3 && self.initials() == query.spaced;
        let token_slice = &self.token_ranges[..self.token_count as usize];

        // Per-token quality: 0 = exact, 1 = prefix, 2 = OSA dist 1, 3 = OSA dist 2, u8::MAX = no match.
        let mut worst: u8 = 0;
        for (qt, comp) in &query.tokens {
            let qlen = qt.len();
            let max_dist = if is_initialism {
                // Initialism already outranks FuzzyDist1/FuzzyDist2, so OSA checks are unnecessary.
                0
            } else {
                max_dist_for_len(qlen)
            };
            let mut best: u8 = u8::MAX;

            for &(start, end) in token_slice {
                let cw = &self.buf[start as usize..end as usize];
                if cw == qt {
                    best = 0;
                    break;
                } else if best > 1 && cw.starts_with(qt.as_str()) {
                    best = 1;
                } else if max_dist > 0 && best > 2 {
                    let cutoff = if best == 3 { 1 } else { max_dist };
                    if cw.len().abs_diff(qlen) <= cutoff {
                        if let Some(d) = comp.distance_with_args(
                            cw.bytes(),
                            &osa::Args::default().score_cutoff(cutoff),
                        ) {
                            let quality = match d {
                                0 => 0,
                                1 => 2,
                                _ => 3,
                            };
                            if quality < best {
                                best = quality;
                            }
                        }
                    }
                }
            }

            if best == u8::MAX {
                return if is_initialism {
                    Some(MatchTier::Initialism)
                } else {
                    None
                };
            }
            if best > worst {
                worst = best;
            }
        }

        Some(match worst {
            0 => MatchTier::ExactTokens,
            1 => MatchTier::PrefixTokens,
            2 => MatchTier::FuzzyDist1,
            _ => MatchTier::FuzzyDist2,
        })
    }

    pub fn score(&self, query: &PreparedQuery) -> Option<i32> {
        if query.is_empty() {
            return Some(self.centrality);
        }
        let spaced = self.spaced();
        if spaced == query.spaced {
            return Some(10_000 + self.centrality);
        }
        if query.tokens.len() == 1 && query.spaced.len() >= 3 && self.initials() == query.spaced {
            return Some(5_000 - self.word_count * 10 + self.centrality);
        }

        let token_slice = &self.token_ranges[..self.token_count as usize];
        let mut total = 0i32;
        for (qt, comp) in &query.tokens {
            let qlen = qt.len();
            let max_dist = max_dist_for_len(qlen);
            let mut best = 0i32;

            for &(start, end) in token_slice {
                let cw = &self.buf[start as usize..end as usize];
                if cw == qt {
                    best = 300;
                    break;
                } else if cw.starts_with(qt.as_str()) {
                    best = best.max(240 - (cw.len() - qlen) as i32 * 4);
                } else if max_dist > 0 && best < 205 {
                    let cutoff = if best >= 110 { 1 } else { max_dist };
                    if cw.len().abs_diff(qlen) <= cutoff {
                        if let Some(d) = comp.distance_with_args(
                            cw.bytes(),
                            &osa::Args::default().score_cutoff(cutoff),
                        ) {
                            best = best.max(300 - (d as i32) * 95);
                        }
                    }
                }
            }
            if best == 0 {
                return None;
            }
            total += best;
        }

        let extra_words = (self.word_count - query.tokens.len() as i32).max(0);
        let prefix_bonus = if spaced.starts_with(&query.spaced) {
            90
        } else {
            0
        };
        let number_sub_bonus = if spaced.starts_with("number ") && spaced.ends_with(&query.spaced) {
            110
        } else {
            0
        };
        Some(
            total + prefix_bonus + number_sub_bonus - extra_words * 18 - (spaced.len() as i32)
                + self.centrality,
        )
    }
}

/// Scores a raw card name against a `PreparedQuery` without precomputed centrality.
pub fn score_name(name: &str, query: &PreparedQuery) -> Option<i32> {
    SearchEntry::new(name, 0).score(query)
}

/// Classifies a raw card name into a coarse `MatchTier` against a `PreparedQuery`.
pub fn match_tier_name(name: &str, query: &PreparedQuery) -> Option<MatchTier> {
    SearchEntry::new(name, 0).match_tier(query)
}
