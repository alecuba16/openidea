//! Debug console: the REPL input history and the output-line accumulator
//! of the Debug tool window's console. React reference:
//! src/features/debugger/state.ts (`ConsoleLine`:130, `MAX_CONSOLE_LINES`
//! :210, `appendConsoleLines`:851, `trimConsole`:895), the evaluate flow in
//! src/features/debugger/ui/DebugConsole.tsx (`submit`:341-367:
//! `> expr` on the "input" category, the result on "result", errors on
//! "stderr") and the expression history in
//! src/features/debugger/ui/expressionHistory.ts (`pushHistory`:26,
//! MAX 50, most recent first, duplicates move to the front).
//!
//! Shared-use decision: the run console owns the ANSI renderer in
//! run/console.rs (`AnsiStream`, `Span`, `SpanStyle`, `ConsoleLine`,
//! `ConsoleModel`). This file DOES NOT touch it and does not need a
//! refactor to reuse it: the public surface today is exactly
//! - `run::console::Span` / `SpanStyle` (styled runs, palette slots),
//! - `run::console::AnsiStream::parse(&mut self, &str) -> Vec<Span>`,
//! - `run::console::MAX_LINES` / `MAX_LINE_LENGTH` (50_000 / 8_000).
//! The debug categories (stdout/stderr/system from DAP output events,
//! input/result from the REPL) are debugger-specific, so this module keeps
//! its own `DebugCategory` and its own line buffer built from the shared
//! `Span` type, while the run console's `ConsoleModel` stays untouched
//! (it is keyed on `ide_run::OutputChunk`, a run-side type). If rhino
//! prefers one shared line model over two, that refactor is run-owned and
//! rides a rhino ruling; today's surface suffices.
//!
//! C6 assumption: the console is per session; the caller supplies the
//! session id. A `session.console()`-shaped placement on C6's session
//! state is what the tool-window drain will read — rhino arbitrates the
//! exact name once session.rs lands.
//!
//! The evaluate fetch itself lives in variables.rs (`VariablesFetcher::evaluate`,
//! ops/debug.rs `debug_evaluate_in`, context "repl"); this module only
//! models what the console shows around it: the echoed input line, the
//! result line, the error line, and the input history the up/down keys
//! walk (DebugConsole.tsx:392-396).

use crate::run::console::{AnsiStream, Span, SpanStyle, MAX_LINE_LENGTH, MAX_LINES};

/// Where a console line came from: the debuggee's stdout/stderr, the IDE's
/// own system messages, the echoed REPL input (`>` prefix) or an evaluate
/// result (state.ts `ConsoleLine.category`, DebugConsole.tsx:341-367).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugCategory {
    Stdout,
    Stderr,
    System,
    Input,
    Result,
}

impl DebugCategory {
    /// The reference's category strings (state.ts `appendConsole` callers:
    /// "stdout"/"stderr"/"system"; DebugConsole.tsx:363-367 "input"/
    /// "result"/"stderr").
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "stdout" => Some(Self::Stdout),
            "stderr" => Some(Self::Stderr),
            "system" => Some(Self::System),
            "input" => Some(Self::Input),
            "result" => Some(Self::Result),
            _ => None,
        }
    }
}

/// One debug console line: monotonic id (stable across trims, state.ts
/// `lineSeq`), category, styled spans and the plain text for copy/find.
/// Reuses the run console's `Span`; `continues` marks a MAX_LINE_LENGTH
/// split, the same honesty rule as run's `ConsoleLine`; `cr` is a pending
/// carriage-return overwrite (state.ts `ConsoleLine.cr`:135), `open`
/// whether streamed text may still append (closed by `\n`, another
/// category or a `continues` break).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DebugLine {
    pub id: u64,
    pub category: DebugCategory,
    pub spans: Vec<Span>,
    /// Plain text without escape sequences.
    pub text: String,
    pub continues: bool,
    cr: bool,
    open: bool,
}

/// Reference cap: expressionHistory.ts `MAX = 50` (:12).
pub const HISTORY_MAX: usize = 50;

/// The REPL input history, expressionHistory.ts `pushHistory`:26 — most
/// recent first, duplicates move to the front, blank input never lands,
/// capped at 50 entries. In-memory this round; TS persists to localStorage
/// (the settings/persistence lane owns the port's storage later).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpressionHistory {
    entries: Vec<String>,
}

impl ExpressionHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// expressionHistory.ts:26 — trim, dedupe by move-to-front, cap at 50.
    pub fn push(&mut self, expression: &str) {
        let e = expression.trim();
        if e.is_empty() {
            return;
        }
        self.entries.retain(|h| h != e);
        self.entries.insert(0, e.to_string());
        self.entries.truncate(HISTORY_MAX);
    }

    /// Most recent first, for the Browse History popup (DebugConsole.tsx:372).
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// The up/down walk: `pos` -1 is the fresh input, 0 the most recent
    /// (DebugConsole.tsx:392-396). None walks past the oldest entry.
    pub fn at(&self, pos: i64) -> Option<&str> {
        if pos < 0 {
            return None;
        }
        self.entries.get(pos as usize).map(String::as_str)
    }
}

/// The debug console's line buffer: raw debuggee output folded into
/// `DebugLine`s through the shared `AnsiStream` (one parser per category,
/// a colour can span output events — state.ts `ansiStreams`:227), REPL
/// echoes and results appended whole, capped at `MAX_LINES` dropping from
/// the front with `dropped` counting every drop (state.ts `trimConsole`
/// :895, `consoleDropped`:147).
pub struct DebugConsoleModel {
    lines: Vec<DebugLine>,
    pub dropped: usize,
    next_id: u64,
    max_lines: usize,
    streams: [AnsiStream; 3],
}

impl Default for DebugConsoleModel {
    fn default() -> Self {
        Self::new(MAX_LINES)
    }
}

impl DebugConsoleModel {
    pub fn new(max_lines: usize) -> Self {
        Self { lines: Vec::new(), dropped: 0, next_id: 1, max_lines, streams: Default::default() }
    }

    /// Whole-message append: REPL input echo, evaluate result, error.
    /// DebugConsole.tsx:363-367 appends these as single lines with a
    /// trailing newline; blank input never reaches here (submit's trim
    /// gate, :355).
    pub fn push_line(&mut self, category: DebugCategory, text: &str) {
        if text.is_empty() {
            return;
        }
        // A trailing newline is the separator, not content.
        let text = text.strip_suffix('\n').unwrap_or(text);
        let mut rest = text;
        loop {
            let (head, tail) = rest.split_at_checked(MAX_LINE_LENGTH).unwrap_or((rest, ""));
            if !head.is_empty() {
                let id = self.next_id;
                self.next_id += 1;
                let mut stream = AnsiStream::default();
                let mut line_spans = stream.parse(head);
                if line_spans.is_empty() {
                    line_spans.push(plain_span(head));
                }
                self.lines.push(DebugLine {
                    id,
                    category,
                    spans: line_spans,
                    text: head.to_string(),
                    continues: !tail.is_empty(),
                    cr: false,
                    open: tail.is_empty(),
                });
            }
            if tail.is_empty() {
                break;
            }
            rest = tail;
        }
        self.trim();
    }

    /// Streamed debuggee output: ANSI-parsed with style carried across
    /// chunks per category, `\n` closes lines, `\r` overwrites the open
    /// line (progress bars), the same semantics run's ConsoleModel feeds
    /// on, kept here because the reference's debug console is its own
    /// buffer (state.ts `appendConsoleLines`:851).
    pub fn append_output(&mut self, category: DebugCategory, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let slot = match category {
            DebugCategory::Stdout => 0,
            DebugCategory::Stderr => 1,
            _ => 2,
        };
        for span in self.streams[slot].parse(raw) {
            let mut rest = span.text.as_str();
            loop {
                let (segment, tail) = match rest.split_once('\n') {
                    Some((segment, tail)) => (segment, Some(tail)),
                    None => (rest, None),
                };
                self.append_segment(category, segment, &span.style);
                match tail {
                    Some(t) => {
                        self.close_open(category);
                        rest = t;
                    }
                    None => break,
                }
            }
        }
        self.trim();
    }

    /// Pieces after `\r` overwrite the open line (state.ts `line.cr`:868).
    fn append_segment(&mut self, category: DebugCategory, text: &str, style: &SpanStyle) {
        if text.is_empty() {
            return;
        }
        for (i, piece) in text.split('\r').enumerate() {
            if i > 0 {
                if let Some(open) = self.lines.last_mut() {
                    if open.cr {
                        open.spans.clear();
                        open.text.clear();
                        open.cr = false;
                    }
                }
            }
            if piece.is_empty() {
                if let Some(open) = self.lines.last_mut() {
                    if open.is_open(category) {
                        open.cr = true;
                    }
                }
                continue;
            }
            let mut rest = piece;
            loop {
                let (head, tail) = rest.split_at_checked(MAX_LINE_LENGTH).unwrap_or((rest, ""));
                if !head.is_empty() {
                    let line = self.ensure_open(category);
                    if line.spans.last().is_some_and(|p| p.style == *style) {
                        line.spans.last_mut().unwrap().text.push_str(head);
                    } else {
                        line.spans.push(Span { text: head.to_string(), style: *style });
                    }
                    line.text.push_str(head);
                }
                if tail.is_empty() {
                    break;
                }
                if let Some(open) = self.lines.last_mut() {
                    open.continues = true;
                }
                self.close_open(category);
                rest = tail;
            }
        }
    }

    /// The open line: the last line is open while it matches the category
    /// and no `\n` or category switch closed it (state.ts:853's
    /// `last.category === category && !last.text.endsWith("\n")`).
    fn ensure_open(&mut self, category: DebugCategory) -> &mut DebugLine {
        if self.lines.last().is_none_or(|l| !l.is_open(category)) {
            let id = self.next_id;
            self.next_id += 1;
            self.lines.push(DebugLine {
                id,
                category,
                spans: Vec::new(),
                text: String::new(),
                continues: false,
                cr: false,
                open: true,
            });
        }
        self.lines.last_mut().unwrap()
    }

    fn close_open(&mut self, category: DebugCategory) {
        if let Some(open) = self.lines.last_mut() {
            if open.category == category {
                open.open = false;
                open.cr = false;
            }
        }
    }

    /// Empties the buffer; stream parsers keep their state (store.ts:1984
    /// clearConsole's shape).
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    fn trim(&mut self) {
        if self.lines.len() > self.max_lines {
            let cut = self.lines.len() - self.max_lines;
            self.lines.drain(..cut);
            self.dropped += cut;
        }
    }

    pub fn lines(&self) -> &[DebugLine] {
        &self.lines
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

impl DebugLine {
    /// Whether streamed text of `category` may still append to this line.
    fn is_open(&self, category: DebugCategory) -> bool {
        self.category == category && self.open
    }
}

fn plain_span(text: &str) -> Span {
    Span { text: text.to_string(), style: SpanStyle::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_dedupes_by_move_to_front_and_caps() {
        let mut h = ExpressionHistory::new();
        h.push("a");
        h.push("b");
        h.push("a");
        assert_eq!(h.entries(), &["a".to_string(), "b".to_string()]);
        for i in 0..60 {
            h.push(&format!("e{i}"));
        }
        assert!(h.entries().len() <= HISTORY_MAX);
        assert_eq!(h.entries()[0], "e59", "most recent first");
        h.push("   ");
        assert_eq!(h.entries()[0], "e59", "blank input never lands");
        assert_eq!(h.at(-1), None);
        assert_eq!(h.at(0), Some("e59"));
        assert_eq!(h.at(usize::MAX as i64), None);
    }

    #[test]
    fn repl_lines_append_whole_with_categories() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        c.push_line(DebugCategory::Input, "> 1 + 1\n");
        c.push_line(DebugCategory::Result, "2\n");
        c.push_line(DebugCategory::Stderr, "not paused\n");
        let texts: Vec<(&str, DebugCategory)> =
            c.lines().iter().map(|l| (l.text.as_str(), l.category)).collect();
        assert_eq!(
            texts,
            vec![("> 1 + 1", DebugCategory::Input), ("2", DebugCategory::Result), ("not paused", DebugCategory::Stderr)]
        );
        let ids: Vec<u64> = c.lines().iter().map(|l| l.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn streamed_output_splits_on_newlines_and_carries_style() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        c.append_output(DebugCategory::Stdout, "hel");
        c.append_output(DebugCategory::Stdout, "lo\n");
        c.append_output(DebugCategory::Stdout, "\x1b[31mred\x1b[0m plain\n");
        let texts: Vec<&str> = c.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["hello", "red plain"]);
        assert_eq!(c.lines()[1].spans.len(), 2, "SGR spans survive the category stream");
    }

    #[test]
    fn carriage_return_overwrites_the_open_line() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        c.append_output(DebugCategory::Stdout, "Downloading 10%");
        c.append_output(DebugCategory::Stdout, "\rDownloading 90%\n");
        assert_eq!(c.len(), 1);
        assert_eq!(c.lines()[0].text, "Downloading 90%");
    }

    #[test]
    fn categories_do_not_share_an_open_line() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        c.append_output(DebugCategory::Stdout, "out-partial ");
        c.append_output(DebugCategory::Stderr, "err-partial ");
        c.append_output(DebugCategory::Stdout, "out-end\n");
        c.append_output(DebugCategory::Stderr, "err-end\n");
        let texts: Vec<(&str, DebugCategory)> =
            c.lines().iter().map(|l| (l.text.as_str(), l.category)).collect();
        assert_eq!(
            texts,
            vec![
                ("out-partial ", DebugCategory::Stdout),
                ("err-partial ", DebugCategory::Stderr),
                ("out-end", DebugCategory::Stdout),
                ("err-end", DebugCategory::Stderr),
            ]
        );
    }

    #[test]
    fn trim_drops_from_the_front_and_counts() {
        let mut c = DebugConsoleModel::new(3);
        for i in 0..6 {
            c.push_line(DebugCategory::System, &format!("{i}\n"));
        }
        assert_eq!(c.len(), 3);
        assert_eq!(c.dropped, 3);
        assert_eq!(c.lines()[0].text, "3", "the oldest fell off");
        assert_eq!(c.lines()[0].id, 4, "ids stay stable across the trim");
    }

    #[test]
    fn very_long_repl_lines_split_with_continues() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        let blob: String = "x".repeat(MAX_LINE_LENGTH + 10);
        c.push_line(DebugCategory::Result, &blob);
        assert_eq!(c.len(), 2);
        assert!(c.lines()[0].continues);
        assert_eq!(c.lines()[1].text.len(), 10);
    }

    #[test]
    fn clear_empties_and_stream_style_survives() {
        let mut c = DebugConsoleModel::new(MAX_LINES);
        c.append_output(DebugCategory::Stdout, "\x1b[1mbold ");
        c.clear();
        assert!(c.is_empty());
        c.append_output(DebugCategory::Stdout, "still\n");
        assert!(c.lines()[0].spans[0].style.bold, "style carried across clear, ansiStreams:227");
    }

    #[test]
    fn category_names_round_trip() {
        for (name, want) in [
            ("stdout", DebugCategory::Stdout),
            ("stderr", DebugCategory::Stderr),
            ("system", DebugCategory::System),
            ("input", DebugCategory::Input),
            ("result", DebugCategory::Result),
        ] {
            assert_eq!(DebugCategory::from_name(name), Some(want));
        }
        assert_eq!(DebugCategory::from_name("watch"), None);
    }
}