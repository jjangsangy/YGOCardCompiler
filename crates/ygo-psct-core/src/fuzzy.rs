use rapidfuzz::distance::osa;

#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub spaced: String,
    pub tokens: Vec<String>, // primary normalized words + any joined compound tokens (e.g. "sp", "blueeyes")
    pub initials: String,
    pub word_count: i32,
    pub centrality: i32,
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
        let tokens = spaced
            .split_ascii_whitespace()
            .map(|w| (w.to_string(), osa::BatchComparator::new(w.bytes())))
            .collect();
        Self { spaced, tokens }
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

impl SearchEntry {
    pub fn new(name: &str, mentions_count: usize) -> Self {
        let spaced = normalize_spaced(name);
        let mut tokens: Vec<String> = spaced.split_ascii_whitespace().map(String::from).collect();
        let word_count = tokens.len() as i32;
        let initials: String = tokens.iter().filter_map(|w| w.chars().next()).collect();

        // Also index joined compounds (e.g. "S:P" -> "sp", "D/D/D" -> "ddd", "Blue-Eyes" -> "blueeyes", "Evil★Twin" -> "eviltwin")
        for raw_chunk in name.split_whitespace() {
            let joined: String = raw_chunk
                .chars()
                .filter_map(fold_char)
                .filter(|&c| c != ' ')
                .collect();
            if joined.len() >= 2 && !tokens.contains(&joined) {
                tokens.push(joined);
            }
        }

        let centrality = ((mentions_count as f32 + 1.0).ln() * 12.0).min(50.0) as i32;
        Self {
            spaced,
            tokens,
            initials,
            word_count,
            centrality,
        }
    }

    pub fn score(&self, query: &PreparedQuery) -> Option<i32> {
        if query.is_empty() {
            return Some(self.centrality);
        }
        if self.spaced == query.spaced {
            return Some(10_000 + self.centrality);
        }
        if query.tokens.len() == 1 && query.spaced.len() >= 3 && self.initials == query.spaced {
            return Some(5_000 - self.word_count * 10 + self.centrality);
        }

        let mut total = 0i32;
        for (qt, comp) in &query.tokens {
            let qlen = qt.len();
            let max_dist = if qlen <= 2 {
                0
            } else if qlen <= 5 {
                1
            } else {
                2
            };
            let mut best = 0i32;

            for cw in &self.tokens {
                if cw == qt {
                    best = 300;
                    break;
                } else if cw.starts_with(qt.as_str()) {
                    best = best.max(240 - (cw.len() - qlen) as i32 * 4);
                } else if max_dist > 0 && cw.len().abs_diff(qlen) <= max_dist {
                    if let Some(d) = comp.distance_with_args(
                        cw.bytes(),
                        &osa::Args::default().score_cutoff(max_dist),
                    ) {
                        best = best.max(300 - (d as i32) * 95);
                    }
                }
            }
            if best == 0 {
                return None;
            }
            total += best;
        }

        let extra_words = (self.word_count - query.tokens.len() as i32).max(0);
        let prefix_bonus = if self.spaced.starts_with(&query.spaced) {
            90
        } else {
            0
        };
        let number_sub_bonus =
            if self.spaced.starts_with("number ") && self.spaced.ends_with(&query.spaced) {
                110
            } else {
                0
            };
        Some(
            total + prefix_bonus + number_sub_bonus - extra_words * 18 - (self.spaced.len() as i32)
                + self.centrality,
        )
    }
}

/// Scores a raw card name against a `PreparedQuery` without precomputed centrality.
pub fn score_name(name: &str, query: &PreparedQuery) -> Option<i32> {
    SearchEntry::new(name, 0).score(query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CardIndex;
    use std::path::Path;

    const TORTURE_QUERIES: &[(&str, &str)] = &[
        // Exact / ambiguous base
        ("dark magician", "Dark Magician"),
        ("utopia", "Number 39: Utopia"),
        // Missing / joined punctuation
        ("sp little knight", "S:P Little Knight"),
        ("dd crow", "D.D. Crow"),
        ("ddd wave high king caesar", "D/D/D Wave High King Caesar"),
        ("blue eyes white dragon", "Blue-Eyes White Dragon"),
        ("blueeyes white dragon", "Blue-Eyes White Dragon"),
        ("magicians rod", "Magician's Rod"),
        ("magician's souls", "Magicians' Souls"),
        ("evil twin ki sikil", "Evil★Twin Ki-sikil"),
        ("eviltwin kisikil", "Evil★Twin Ki-sikil"),
        ("maliss p march hare", "Maliss <P> March Hare"),
        ("k9 00 lupis", "K9-ØØ Lupis"),
        // Typos & transpositions
        ("barone de fluer", "Baronne de Fleur"),
        ("tearlament kitkalos", "Tearlaments Kitkallos"),
        ("solem judgement", "Solemn Judgment"),
        ("infinte impermanance", "Infinite Impermanence"),
        ("pot of prospertiy", "Pot of Prosperity"),
        // Incomplete / dropped / reordered / initialisms
        ("ash blos", "Ash Blossom & Joyous Spring"),
        ("chaos max", "Blue-Eyes Chaos MAX Dragon"),
        ("aa zeus", "Divine Arsenal AA-ZEUS - Sky Thunder"),
        ("blue eyes dragon", "Blue-Eyes White Dragon"),
        ("fleur baronne", "Baronne de Fleur"),
        ("bewd", "Blue-Eyes White Dragon"),
        ("dmg", "Dark Magician Girl"),
    ];

    #[test]
    fn torture_queries_rank_top_1_on_candidate_set() {
        let candidate_names = [
            "Dark Magician",
            "Dark Magician Girl",
            "Toon Dark Magician",
            "Skilled Dark Magician",
            "Number 39: Utopia",
            "Number 39: Utopia Double",
            "Number 39: Utopia Rising",
            "Number S39: Utopia the Lightning",
            "S:P Little Knight",
            "I:P Masquerena",
            "D.D. Crow",
            "D.D. Warrior Lady",
            "D/D/D Wave High King Caesar",
            "D/D/D Wave King Caesar",
            "Blue-Eyes White Dragon",
            "Blue-Eyes Alternative White Dragon",
            "Blue-Eyes Jet Dragon",
            "Blue-Eyes Chaos MAX Dragon",
            "Magician's Rod",
            "Magicians' Souls",
            "Evil★Twin Ki-sikil",
            "Evil★Twin Lil-la",
            "Evil★Twins Ki-sikil & Lil-la",
            "Maliss <P> March Hare",
            "Maliss <P> White Rabbit",
            "K9-ØØ Lupis",
            "Baronne de Fleur",
            "Chevalier de Fleur",
            "Tearlaments Kitkallos",
            "Tearlaments Reinoheart",
            "Solemn Judgment",
            "Solemn Warning",
            "Infinite Impermanence",
            "Pot of Prosperity",
            "Pot of Desires",
            "Ash Blossom & Joyous Spring",
            "Divine Arsenal AA-ZEUS - Sky Thunder",
        ];

        let entries: Vec<(&str, SearchEntry)> = candidate_names
            .iter()
            .map(|&name| {
                let mentions = match name {
                    "Dark Magician" => 40,
                    "Blue-Eyes White Dragon" => 35,
                    "Number 39: Utopia" => 20,
                    _ => 0,
                };
                (name, SearchEntry::new(name, mentions))
            })
            .collect();

        for &(query_str, expected_top) in TORTURE_QUERIES {
            let pq = PreparedQuery::new(query_str);
            let mut scored: Vec<(i32, &str)> = entries
                .iter()
                .filter_map(|(name, entry)| entry.score(&pq).map(|s| (s, *name)))
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            assert!(
                !scored.is_empty(),
                "Query '{query_str}' returned no matches"
            );
            assert_eq!(
                scored[0].1,
                expected_top,
                "Query '{query_str}' expected Top-1 '{expected_top}', got '{}' (top 3: {:?})",
                scored[0].1,
                &scored[..scored.len().min(3)]
            );
        }
    }

    #[test]
    fn torture_queries_rank_top_1_against_full_14k_corpus() {
        let bin_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/public/data/cards-index.bin");
        if !bin_path.exists() {
            return;
        }
        let bytes = std::fs::read(&bin_path).expect("read cards-index.bin");
        let index = CardIndex::from_bincode_bytes(&bytes).expect("decode cards-index.bin");

        for &(query_str, expected_top) in TORTURE_QUERIES {
            let (total, results) = index.search_cards_by_name(query_str, None, 5);
            assert!(total > 0, "Query '{query_str}' returned 0 results");
            assert_eq!(
                results[0].name, expected_top,
                "Full corpus query '{query_str}' expected Top-1 '{expected_top}', got '{}'",
                results[0].name
            );
        }

        // Verify description-only words do NOT match cards whose names do not match
        let (_, excavate_hits) = index.search_cards_by_name("excavate", None, 20);
        assert!(
            !excavate_hits.iter().any(|c| c.name == "Pot of Prosperity"),
            "Description-only word 'excavate' must not match 'Pot of Prosperity' in name-only search"
        );
    }
}
