use crate::types::Span;

/// Per-byte protection flags for a string slice.
/// Any byte inside `"..."` or `(...)` is marked protected so top-level splitters
/// (`.`, `:`, `;`, conjunctions) never split inside card/archetype names or reminder text.
#[derive(Debug, Clone)]
pub struct ProtectionMap {
    in_quote: Vec<bool>,
    in_paren: Vec<bool>,
    quoted_spans: Vec<QuotedRegion>,
}

/// A matched `"..."` region within the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotedRegion {
    /// Span including the surrounding double quotes `"..."`.
    pub outer: Span,
    /// Span strictly inside the double quotes.
    pub inner: Span,
}

impl ProtectionMap {
    /// Builds a protection map over `text` (or a slice of `text`).
    /// Unclosed quotes or parentheses on a line gracefully fall back to literal characters.
    pub fn build(text: &str) -> Self {
        let len = text.len();
        let bytes = text.as_bytes();
        let mut in_quote = vec![false; len];
        let mut in_paren = vec![false; len];
        let mut quoted_spans = Vec::new();

        let mut i = 0;
        while i < len {
            let b = bytes[i];
            if b == b'"' {
                if let Some(close) = find_closing_quote(bytes, i + 1) {
                    for flag in &mut in_quote[i..=close] {
                        *flag = true;
                    }
                    quoted_spans.push(QuotedRegion {
                        outer: Span::new(i, close + 1),
                        inner: Span::new(i + 1, close),
                    });
                    i = close + 1;
                    continue;
                }
            } else if b == b'(' {
                if let Some(close) = find_closing_paren(bytes, i + 1) {
                    for flag in &mut in_paren[i..=close] {
                        *flag = true;
                    }
                    // Also record any quoted regions inside the parentheses (e.g., `(except "Frog the Jam")`)
                    let mut j = i + 1;
                    while j < close {
                        if bytes[j] == b'"' {
                            if let Some(q_close) = find_closing_quote_bounded(bytes, j + 1, close) {
                                for flag in &mut in_quote[j..=q_close] {
                                    *flag = true;
                                }
                                quoted_spans.push(QuotedRegion {
                                    outer: Span::new(j, q_close + 1),
                                    inner: Span::new(j + 1, q_close),
                                });
                                j = q_close + 1;
                                continue;
                            }
                        }
                        j += 1;
                    }
                    i = close + 1;
                    continue;
                }
            }
            i += 1;
        }

        Self {
            in_quote,
            in_paren,
            quoted_spans,
        }
    }

    /// Returns true if byte offset `idx` (relative to the slice passed to `build`)
    /// is inside a quoted string `"..."` or parenthesized group `(...)`.
    #[inline]
    pub fn is_protected(&self, idx: usize) -> bool {
        self.in_quote.get(idx).copied().unwrap_or(false)
            || self.in_paren.get(idx).copied().unwrap_or(false)
    }

    /// Returns true if byte offset `idx` is inside a quoted string `"..."`.
    #[inline]
    pub fn is_in_quote(&self, idx: usize) -> bool {
        self.in_quote.get(idx).copied().unwrap_or(false)
    }

    /// Returns true if byte offset `idx` is inside parentheses `(...)`.
    #[inline]
    pub fn is_in_paren(&self, idx: usize) -> bool {
        self.in_paren.get(idx).copied().unwrap_or(false)
    }

    /// Returns all matched `"..."` regions in order of appearance.
    #[inline]
    pub fn quoted_regions(&self) -> &[QuotedRegion] {
        &self.quoted_spans
    }
}

fn find_closing_quote(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            return None;
        }
        if bytes[i] == b'"' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_closing_quote_bounded(bytes: &[u8], start: usize, limit: usize) -> Option<usize> {
    let mut i = start;
    while i < limit && i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            return None;
        }
        if bytes[i] == b'"' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_closing_paren(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' || b == b'\r' {
            return None;
        }
        if b == b'"' {
            if let Some(q_close) = find_closing_quote(bytes, i + 1) {
                i = q_close + 1;
                continue;
            }
        } else if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Finds the first top-level (unprotected) occurrence of `needle_byte` (such as `b':'` or `b';'`)
/// within `slice`, returning its byte offset relative to `slice`.
pub fn find_top_level_byte(slice: &str, map: &ProtectionMap, needle_byte: u8) -> Option<usize> {
    let bytes = slice.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == needle_byte && !map.is_protected(idx) {
            return Some(idx);
        }
    }
    None
}

/// Splits `slice` into leading whitespace, trimmed content, and trailing whitespace spans,
/// all with offsets adjusted by `base_offset`.
pub fn split_outer_trivia(slice: &str, base_offset: usize) -> (Span, Span, Span) {
    let total_len = slice.len();
    let trimmed_start = slice.trim_start();
    let leading_len = total_len - trimmed_start.len();
    let trimmed_both = trimmed_start.trim_end();
    let content_len = trimmed_both.len();

    let lead = Span::new(base_offset, base_offset + leading_len);
    let content = Span::new(
        base_offset + leading_len,
        base_offset + leading_len + content_len,
    );
    let trail = Span::new(
        base_offset + leading_len + content_len,
        base_offset + total_len,
    );
    (lead, content, trail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_punctuation_inside_quotes_and_parens() {
        let text = r#"If "D.D. Crow" or "Number 39: Utopia" is in your GY (Quick Effect): Target 1 "B.E.S. Big Core"; destroy it."#;
        let map = ProtectionMap::build(text);

        // The colon in "Number 39: Utopia" must be protected
        let utopia_colon = text.find("39:").unwrap() + 2;
        assert!(map.is_protected(utopia_colon));

        // The top-level colon after (Quick Effect) must NOT be protected
        let top_colon = find_top_level_byte(text, &map, b':').unwrap();
        assert_eq!(&text[top_colon..top_colon + 1], ":");
        assert!(top_colon > utopia_colon);

        // The top-level semicolon must NOT be protected
        let top_semi = find_top_level_byte(text, &map, b';').unwrap();
        assert_eq!(&text[top_semi..top_semi + 1], ";");
    }
}
