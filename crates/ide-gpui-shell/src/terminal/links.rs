//! URL detection over terminal rows, the port of links.ts URL half
//! (FILE_RE file links are a follow-up lane). One span per `https?://` or
//! `file://` match with trailing punctuation trimmed (links.ts:13,21-37).

/// A detected URL span in a row's text, cell columns [start, end).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlSpan {
    pub start: usize,
    pub end: usize,
    pub url: String,
}

/// Strips trailing punctuation that is almost never part of a URL (keeps
/// balanced parens) — links.ts:21-37 `trimUrl`.
pub fn trim_url(url: &str) -> &str {
    let mut out = url;
    loop {
        let Some(last) = out.chars().last() else { return out };
        if ".,;:!?'\"".contains(last) {
            out = &out[..out.len() - last.len_utf8()];
            continue;
        }
        if last == ')' || last == ']' {
            let open = if last == ')' { '(' } else { '[' };
            let opens = out.matches(open).count();
            let closes = out.matches(last).count();
            if closes > opens {
                out = &out[..out.len() - last.len_utf8()];
                continue;
            }
        }
        return out;
    }
}

/// Whether a char can start a scheme word boundary before the match.
fn is_word_like(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '~' | '-')
}

/// All URL spans in `text` (links.ts:13 URL_RE, `\b(?:https?|file)://…`,
/// stop chars whitespace, `<`, `>`, `"`, `'`, backtick).
pub fn find_url_spans(text: &str) -> Vec<UrlSpan> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let Some(match_len) = url_at(&chars, i) else {
            i += 1;
            continue;
        };
        // \b: a word char immediately before the scheme means mid-word, skip.
        if i > 0 && is_word_like(chars[i - 1]) {
            i += 1;
            continue;
        }
        let matched: String = chars[i..i + match_len].iter().collect();
        let trimmed = trim_url(&matched);
        let trim_len = matched.chars().count() - trimmed.chars().count();
        spans.push(UrlSpan { start: i, end: i + match_len - trim_len, url: trimmed.to_string() });
        i += match_len;
    }
    spans
}

/// Length of a URL match starting exactly at `idx`, or None.
fn url_at(chars: &[char], idx: usize) -> Option<usize> {
    for scheme in ["https", "http", "file"] {
        let sc: Vec<char> = scheme.chars().collect();
        if chars.len() >= idx + sc.len() + 3 && chars[idx..idx + sc.len()] == sc[..] {
            let after = &chars[idx + sc.len()..];
            if after[0] == ':' && after[1] == '/' && after[2] == '/' {
                let mut len = sc.len() + 3;
                while idx + len < chars.len() && !matches!(chars[idx + len], ' ' | '\t' | '<' | '>' | '"' | '\'' | '`')
                {
                    len += 1;
                }
                return Some(len);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Option<UrlSpan> {
        find_url_spans(text).into_iter().next()
    }

    #[test]
    fn finds_plain_urls() {
        let span = one("see https://example.com/x?y=1 now").unwrap();
        assert_eq!((span.start, span.end), (4, 29));
        assert_eq!(span.url, "https://example.com/x?y=1");
        assert!(find_url_spans("no url here").is_empty());
    }

    #[test]
    fn trims_trailing_punctuation_and_unbalanced_parens() {
        assert_eq!(one("go https://example.com/a.").unwrap().url, "https://example.com/a");
        assert_eq!(one("go https://example.com/a,;").unwrap().url, "https://example.com/a");
        // Balanced parens stay (the classic wiki-style URL).
        assert_eq!(
            one("go https://en.wikipedia.org/wiki/Foo_(bar)").unwrap().url,
            "https://en.wikipedia.org/wiki/Foo_(bar)"
        );
        // Unbalanced trailing ')' is stripped.
        assert_eq!(one("go (https://example.com/a)").unwrap().url, "https://example.com/a");
    }

    #[test]
    fn stops_at_quotes_and_whitespace() {
        assert_eq!(one("<a href=\"https://example.com/x\">").unwrap().url, "https://example.com/x");
        assert_eq!(one("x https://a.example y").unwrap().url, "https://a.example");
    }

    #[test]
    fn word_boundary_before_the_scheme() {
        // `\b`: a letter run into the scheme is not a URL.
        assert!(one("xhttps://example.com").is_none());
        // But a `(` or `=` before is fine.
        assert!(one("(https://example.com)").is_some());
    }

    #[test]
    fn http_and_file_schemes_both_match() {
        assert_eq!(one("http://a.example").unwrap().url, "http://a.example");
        assert_eq!(one("file:///src/A.kt").unwrap().url, "file:///src/A.kt");
    }

    #[test]
    fn two_urls_on_one_line() {
        let spans = find_url_spans("a https://x.example b http://y.example c");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].url, "https://x.example");
        assert_eq!(spans[1].url, "http://y.example");
    }
}
