//! todo.highlight (features/todo/highlight.ts): TODO keywords inside
//! comments coloured with the info token, the keyword itself bold, over
//! the open document. The TS paints visible ranges off the syntax tree;
//! the port reuses the tool window's lexical heuristic (todo.ts
//! looksLikeComment, no tree needed) and rescans on open and every edit
//! batch. The per-pattern color settings (TodoSettings.patterns) have no
//! port settings surface yet, so every keyword paints the --info token,
//! the TS `var(--info)` fallback color.

use std::ops::Range;

use gpui_kit::component::input::TextDecoration;
use gpui_kit::gpui::{FontWeight, HighlightStyle};

use crate::theme::IslandsTheme;

/// The shipped enabled keywords (todo.ts DEFAULT_PATTERNS).
pub const KEYWORDS: [&str; 4] = ["TODO", "FIXME", "HACK", "XXX"];

/// One highlight the scan found: the keyword span and the comment's rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoMark {
    /// UTF-8 byte span of the keyword.
    pub keyword: Range<usize>,
    /// UTF-8 byte span of the keyword through the comment line's end.
    pub rest: Range<usize>,
}

/// todo.ts buildTodoQuery's word-bound rule, one entry per line: a keyword
/// hit only counts when non-word characters (or the line's ends) surround
/// it, and the prefix before it reads as a comment (looksLikeComment).
/// Byte offsets, one pass over the text; pure, unit-tested below.
pub fn marks(text: &str) -> Vec<TodoMark> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut line_start = 0usize;
    for line in text.split_inclusive('\n') {
        let line_end = line_start + line.len();
        let trimmed = line.trim_end_matches(['\n', '\r']);
        for keyword in KEYWORDS {
            let mut search = 0usize;
            while let Some(found) = trimmed[search..].find(keyword) {
                let idx = search + found;
                search = idx + keyword.len();
                let at = line_start + idx;
                let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
                let before_ok = at == line_start || !is_word(bytes[at - 1]);
                let after = at + keyword.len();
                let after_ok = after >= line_end || !is_word(bytes[after]);
                if before_ok && after_ok && crate::todo::looks_like_comment(&line[..idx]) {
                    out.push(TodoMark {
                        keyword: at..after,
                        // highlight.ts: the decoration runs to the comment
                        // line's end, the keyword itself carries the bold mark.
                        rest: at..line_start + trimmed.len(),
                    });
                }
            }
        }
        line_start = line_end;
    }
    out
}

/// The marks as kit text decorations: the comment tail in --info, the
/// keyword bold on top (the same style pair the TS's two marks paint).
pub fn decorations(text: &str, theme: &IslandsTheme) -> Vec<TextDecoration> {
    marks(text)
        .into_iter()
        .flat_map(|mark| {
            let tail = TextDecoration::new(
                mark.rest.clone(),
                HighlightStyle { color: Some(theme.palette.info), ..Default::default() },
            );
            let head = TextDecoration::new(
                mark.keyword,
                HighlightStyle {
                    color: Some(theme.palette.info),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            );
            // Overlap is fine: the kit merges per-property
            // (decorations.rs:951), the head's bold wins on the keyword.
            [tail, head]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_word_bounded_keywords_in_comments_only() {
        let text = "// TODO fix me\nlet todo = 1; // TODOX none\n# HACK here\n/* FIXME: x */\nTODO bare\n";
        let found = marks(text);
        let spans: Vec<Range<usize>> = found.iter().map(|m| m.keyword.clone()).collect();
        // The TODO in the comment, the HACK, the FIXME; not the identifier
        // (no comment prefix), not TODOX (word char after), not the bare
        // TODO line (no comment marker).
        assert_eq!(spans.len(), 3, "{spans:?}");
        assert_eq!(&text[spans[0].clone()], "TODO");
        assert_eq!(&text[spans[1].clone()], "HACK");
        assert_eq!(&text[spans[2].clone()], "FIXME");
    }

    #[test]
    fn rest_runs_to_the_comment_lines_end() {
        let text = "// TODO fix me\nlet x = 2;\n";
        let found = marks(text);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].rest.clone()], "TODO fix me");
    }
}
