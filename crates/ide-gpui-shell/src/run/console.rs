//! Run console line model: streamed `OutputChunk`s folded into styled lines
//! and capped, the pure half of the run tool window. React reference:
//! src/features/run/console.ts `ConsoleModel` + src/ui/ansi.ts `AnsiStream`.
//!
//! What the reference does:
//! - console.ts: one open line per stream, `\r` overwrites it (progress
//!   bars), lines capped at `MAX_LINES` dropping from the front with `dropped`
//!   counting every drop.
//! - ui/ansi.ts: one stateful parser per stream turns SGR escapes into
//!   styled spans, style carried across chunks, other escapes dropped;
//!   erase-line / cursor-to-column become `\r`.
//!
//! Spans carry `AnsiSlot`s, not colors: the pane maps them to the theme's
//! `--terminal-ansi-*` palette entries (terminal grid.rs's mapping).

use crate::terminal::AnsiSlot;
use ide_run::OutputChunk;
use std::sync::{Arc, Mutex};
use vte::Params;

/// Reference cap: src/features/run/console.ts:24 `MAX_LINES = 50_000`.
pub const MAX_LINES: usize = 50_000;
/// Reference cap on one line: src/features/run/console.ts:26
/// `MAX_LINE_LENGTH = 8_000` (a minified blob cannot stall rendering).
pub const MAX_LINE_LENGTH: usize = 8_000;

/// Where a line came from; the tag the console paints it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Stdout,
    Stderr,
    System,
}

impl LineKind {
    fn from_chunk(chunk: &OutputChunk) -> Self {
        match chunk {
            OutputChunk::Stdout { .. } => LineKind::Stdout,
            OutputChunk::Stderr { .. } => LineKind::Stderr,
            OutputChunk::System { .. } => LineKind::System,
        }
    }
}

/// SGR style in effect for a span (reference ui/ansi.ts `SpanStyle`).
/// `fg`/`bg` are palette slots; the pane resolves them through the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpanStyle {
    pub fg: Option<AnsiSlot>,
    pub bg: Option<AnsiSlot>,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

/// One styled run of text (reference ui/ansi.ts `Span`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub style: SpanStyle,
}

/// One console line: monotonic id (stable across trimming, the reference's
/// `ConsoleLine.id`), source tag, styled spans and the plain text (no
/// escapes) for copy/find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub id: u64,
    pub kind: LineKind,
    pub spans: Vec<Span>,
    /// Plain text without escape sequences (console.ts `ConsoleLine.text`).
    pub text: String,
    /// Split off a line longer than `MAX_LINE_LENGTH`; the continuation
    /// follows with no line break, the reference's `continues`.
    pub continues: bool,
}

/// One stream's ANSI state: a vte parser that keeps the current SGR style
/// across chunks and emits spans, dropping every escape that is not SGR
/// (reference ui/ansi.ts `AnsiStream`; it also carries an incomplete final
/// escape, vte's parser state does that for us).
#[derive(Default)]
pub struct AnsiStream {
    parser: vte::Parser,
    style: SpanStyle,
    spans: Vec<Span>,
}

impl AnsiStream {
    /// Feeds raw chunk text, returning the spans with escapes resolved.
    /// `\n` and `\r` stay in the text: the model splits lines and handles
    /// overwrites, the parser only strips and styles.
    pub fn parse(&mut self, text: &str) -> Vec<Span> {
        let mut parser = std::mem::take(&mut self.parser);
        parser.advance(self, text.as_bytes());
        self.parser = parser;
        std::mem::take(&mut self.spans)
    }

    fn push_str(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut()
            && last.style == self.style
        {
            last.text.push_str(s);
        } else {
            self.spans.push(Span { text: s.to_string(), style: self.style });
        }
    }

    /// The SGR set the reference implements (terminal grid.rs:549 keeps the
    /// same table for the PTY grid).
    fn sgr(&mut self, params: &Params) {
        let mut iter = params.iter().peekable();
        while let Some(p) = iter.next() {
            match p.first().copied().unwrap_or(0) {
                0 => self.style = SpanStyle::default(),
                1 => self.style.bold = true,
                2 => self.style.dim = true,
                3 => self.style.italic = true,
                4 => self.style.underline = true,
                7 => self.style.reverse = true,
                22 => self.style.bold = false,
                23 => self.style.italic = false,
                24 => self.style.underline = false,
                27 => self.style.reverse = false,
                39 => self.style.fg = None,
                49 => self.style.bg = None,
                code @ 30..=37 => self.style.fg = Some(AnsiSlot::ALL[(code - 30) as usize]),
                code @ 90..=97 => self.style.fg = Some(AnsiSlot::ALL[(code - 90 + 8) as usize]),
                code @ 40..=47 => self.style.bg = Some(AnsiSlot::ALL[(code - 40) as usize]),
                code @ 100..=107 => self.style.bg = Some(AnsiSlot::ALL[(code - 100 + 8) as usize]),
                // 38/48 ; 5 ; n and ; 2 ; r ; g ; b, mapped to the nearest of
                // the 16 palette slots: the pane renders palette entries only.
                38 => {
                    if let Some(slot) = extended_color(&mut iter) {
                        self.style.fg = Some(slot);
                    }
                }
                48 => {
                    if let Some(slot) = extended_color(&mut iter) {
                        self.style.bg = Some(slot);
                    }
                }
                _ => {}
            }
        }
    }
}

/// 38/48 ; 5 ; n (256-color) and ; 2 ; r ; g ; b (truecolor) to the nearest
/// palette slot (terminal grid.rs:592, copied because it is private there).
fn extended_color<'a, I>(params: &mut std::iter::Peekable<I>) -> Option<AnsiSlot>
where
    I: Iterator<Item = &'a [u16]>,
{
    let mut next = || params.next().and_then(|p| p.first().copied());
    match next()? {
        5 => next().map(nearest_ansi_256),
        2 => {
            let r = next()? as f32;
            let g = next()? as f32;
            let b = next()? as f32;
            Some(nearest_ansi_rgb(r / 255.0, g / 255.0, b / 255.0))
        }
        _ => None,
    }
}

impl vte::Perform for AnsiStream {
    fn print(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.push_str(c.encode_utf8(&mut buf));
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            // \n and \r pass through: the model splits lines and overwrites.
            b'\n' | b'\r' | b'\t' => {
                let mut buf = [0u8; 1];
                buf[0] = byte;
                self.push_str(std::str::from_utf8(&buf).unwrap_or(""));
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, _intermediates: &[u8], _ignore: bool, action: char) {
        let first = params.iter().next().and_then(|p| p.first().copied()).unwrap_or(0);
        match action {
            'm' => self.sgr(params),
            // Erase-line / cursor-to-column become `\r` (ui/ansi.ts:84-88).
            'K' if first == 1 || first == 2 => self.push_str("\r"),
            'G' if first == 0 || first == 1 => self.push_str("\r"),
            _ => {}
        }
    }

    fn hook(&mut self, _params: &Params, _intermediates: &[u8], _ignore: bool, _action: char) {}
    fn osc_dispatch(&mut self, _params: &[&[u8]], _bell_terminated: bool) {}
    fn esc_dispatch(&mut self, _intermediates: &[u8], _ignore: bool, _byte: u8) {}
}

/// Nearest palette slot for a 256-color index (terminal grid.rs:806).
fn nearest_ansi_256(n: u16) -> AnsiSlot {
    match n {
        0..=15 => AnsiSlot::ALL[n as usize],
        16..=231 => {
            // Cube: xterm's channel ladder per 0-5 level.
            let i = n - 16;
            let level = |v: u16| [0.0, 95.0, 135.0, 175.0, 215.0, 255.0][v as usize] / 255.0;
            nearest_ansi_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        _ => {
            // Greyscale ramp 232-255: 8..=238 over 26 steps.
            let g = (n - 232) as f32 / 23.0;
            if g < 0.15 {
                AnsiSlot::Black
            } else if g > 0.85 {
                AnsiSlot::BrightWhite
            } else if g > 0.55 {
                AnsiSlot::White
            } else {
                AnsiSlot::BrightBlack
            }
        }
    }
}

/// Nearest palette slot for a truecolor triple (terminal grid.rs:823).
fn nearest_ansi_rgb(r: f32, g: f32, b: f32) -> AnsiSlot {
    let (r, g, b) = (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let bright = r.max(g).max(b) > 0.7;
    let bright_offset = if bright { 8 } else { 0 };
    let slot = if r >= g && r >= b {
        if g.min(b) > r * 0.5 { AnsiSlot::White.index() } else { AnsiSlot::Red.index() }
    } else if g >= r && g >= b {
        if r.min(b) > g * 0.5 { AnsiSlot::White.index() } else { AnsiSlot::Green.index() }
    } else if r > 0.4 && g > 0.4 {
        AnsiSlot::Magenta.index()
    } else {
        AnsiSlot::Blue.index()
    };
    AnsiSlot::ALL[slot + bright_offset]
}

/// The open line being written: not in `lines` until it closes.
struct OpenLine {
    id: u64,
    kind: LineKind,
    spans: Vec<Span>,
    text: String,
    continues: bool,
}

/// Pending output the pane has not folded in yet: the op's Channel pushes
/// here from the host runtime, the pane drains it on the UI side (the
/// terminal session.rs `OutputQueue` pattern). The Notify wakes the pane's
/// drain task on the first push (no idle tick); `notify_one`'s stored
/// permit means a push racing the drain's take cannot be missed.
#[derive(Default)]
pub struct OutputQueue {
    chunks: Mutex<Vec<OutputChunk>>,
    notify: tokio::sync::Notify,
}

impl OutputQueue {
    pub fn push(&self, chunk: OutputChunk) {
        self.chunks.lock().unwrap().push(chunk);
        self.notify.notify_one();
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<OutputChunk> {
        std::mem::take(&mut *self.chunks.lock().unwrap())
    }

    /// The drain task's wake signal: fires after the first push.
    pub async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// The run console's line buffer. The host streams `OutputChunk`s; each
/// carries raw text with no line guarantees, so one `AnsiStream` per kind
/// strips and styles it, the model splits on `\n`, and a `\r` overwrites
/// the open line (progress bars), capping the buffer at `max_lines` dropping
/// from the front and counting drops.
///
/// Trim is honest: `dropped` reports how many complete lines fell off, the
/// UI can show "N lines dropped" instead of pretending nothing was lost.
pub struct ConsoleModel {
    lines: Vec<ConsoleLine>,
    /// Total lines ever dropped from the front (the reference's `dropped`).
    pub dropped: usize,
    next_id: u64,
    max_lines: usize,
    /// The line being written; streams do not share one (console.ts:63).
    open: Option<OpenLine>,
    /// A `\r` was seen: the next text overwrites the open line.
    pending_cr: bool,
    /// One parser per stream kind, style carried across chunks.
    streams: [AnsiStream; 3],
}

impl Default for ConsoleModel {
    fn default() -> Self {
        Self::new(MAX_LINES)
    }
}

impl ConsoleModel {
    pub fn new(max_lines: usize) -> Self {
        Self {
            lines: Vec::new(),
            dropped: 0,
            next_id: 1,
            max_lines,
            open: None,
            pending_cr: false,
            streams: Default::default(),
        }
    }

    /// Folds one chunk in: kind switch closes the open line, the stream
    /// parser strips escapes into spans, `\n` closes lines, `\r` overwrites
    /// the open one (console.ts `append` + `appendSegment`).
    pub fn feed(&mut self, chunk: OutputChunk) {
        let kind = LineKind::from_chunk(&chunk);
        let text = match chunk {
            OutputChunk::Stdout { text } | OutputChunk::Stderr { text } | OutputChunk::System { text } => text,
        };
        // Streams don't share a line; system messages always start fresh.
        if self.open.as_ref().is_some_and(|o| o.kind != kind || kind == LineKind::System) {
            if self.open.as_ref().is_some_and(|o| o.text.is_empty()) {
                if let Some(open) = &mut self.open {
                    open.kind = kind;
                }
            } else {
                self.close_line();
            }
        }
        for span in self.streams[Self::slot(kind)].parse(&text) {
            let mut rest = span.text.as_str();
            loop {
                let (segment, tail) = match rest.split_once('\n') {
                    Some((segment, tail)) => (segment, Some(tail)),
                    None => (rest, None),
                };
                self.append_segment(kind, segment, &span.style);
                match tail {
                    Some(t) => {
                        self.close_line();
                        rest = t;
                    }
                    None => break,
                }
            }
        }
        // System chunks are whole messages (console.ts:76).
        if kind == LineKind::System && self.open.as_ref().is_some_and(|o| !o.text.is_empty()) {
            self.close_line();
        }
        self.trim();
    }

    /// One `\n`-free segment: pieces after each `\r` overwrite the open
    /// line instead of appending (console.ts `appendSegment`).
    fn append_segment(&mut self, kind: LineKind, text: &str, style: &SpanStyle) {
        if text.is_empty() {
            return;
        }
        for (i, piece) in text.split('\r').enumerate() {
            if i > 0 {
                self.pending_cr = true;
            }
            if piece.is_empty() {
                continue;
            }
            if self.pending_cr {
                // Overwrite: drop the open line's content, keep the line.
                if let Some(open) = &mut self.open {
                    open.spans.clear();
                    open.text.clear();
                }
                self.pending_cr = false;
            }
            self.push_span(kind, piece, style);
        }
    }

    /// Appends styled text to the open line, splitting at `MAX_LINE_LENGTH`
    /// with `continues` set, merging into the previous span of the same
    /// style (console.ts `pushSpan`).
    fn push_span(&mut self, kind: LineKind, text: &str, style: &SpanStyle) {
        let mut rest = text;
        loop {
            let (head, tail) = rest.split_at_checked(MAX_LINE_LENGTH).unwrap_or((rest, ""));
            if !head.is_empty() {
                let line = self.ensure_open(kind);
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
            if let Some(open) = &mut self.open {
                open.continues = true;
            }
            self.close_line();
            rest = tail;
        }
    }

    fn ensure_open(&mut self, kind: LineKind) -> &mut OpenLine {
        if self.open.is_none() {
            let id = self.next_id;
            self.next_id += 1;
            self.open = Some(OpenLine { id, kind, spans: Vec::new(), text: String::new(), continues: false });
        }
        self.open.as_mut().unwrap()
    }

    /// Ends the open line (creating none for a bare newline).
    fn close_line(&mut self) {
        if let Some(open) = self.open.take() {
            self.lines.push(ConsoleLine {
                id: open.id,
                kind: open.kind,
                spans: open.spans,
                text: open.text,
                continues: open.continues,
            });
        }
        self.pending_cr = false;
    }

    /// Flushes the open partial as a line (process exit closes streams).
    pub fn flush_open(&mut self) {
        self.close_line();
    }

    /// Empties the buffer (reference store.ts:1984 `clearConsole`), the
    /// stream parsers keep their state so a later chunk keeps its style.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.open = None;
        self.pending_cr = false;
    }

    /// Drops the front until `max_lines`, counting every drop.
    fn trim(&mut self) {
        if self.lines.len() > self.max_lines {
            let cut = self.lines.len() - self.max_lines;
            self.lines.drain(..cut);
            self.dropped += cut;
        }
    }

    fn slot(kind: LineKind) -> usize {
        match kind {
            LineKind::Stdout => 0,
            LineKind::Stderr => 1,
            LineKind::System => 2,
        }
    }

    /// The kept lines, oldest first. Monotonic ids stay stable: after a
    /// trim, kept ids are unchanged, only missing ones.
    pub fn lines(&self) -> &[ConsoleLine] {
        &self.lines
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The last `n` lines, for a bounded tail render.
    pub fn tail(&self, n: usize) -> &[ConsoleLine] {
        &self.lines[self.lines.len().saturating_sub(n).min(self.lines.len())..]
    }
}

/// Convenience alias matching the terminal bridge's queue shape.
pub type SharedOutputQueue = Arc<OutputQueue>;

#[cfg(test)]
mod tests {
    use super::*;

    fn stdout(text: &str) -> OutputChunk {
        OutputChunk::Stdout { text: text.into() }
    }

    fn stderr(text: &str) -> OutputChunk {
        OutputChunk::Stderr { text: text.into() }
    }

    #[test]
    fn chunks_without_newline_stay_open_until_one_arrives() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("hel"));
        console.feed(stdout("lo "));
        assert!(console.is_empty(), "no newline yet, nothing to show");
        console.feed(stdout("world\n"));
        assert_eq!(console.len(), 1);
        assert_eq!(console.lines()[0].text, "hello world");
        assert_eq!(console.lines()[0].kind, LineKind::Stdout);
    }

    #[test]
    fn one_chunk_with_many_lines_splits_into_lines() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("a\nb\nc\n"));
        let texts: Vec<&str> = console.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["a", "b", "c"]);
        // ids are monotonic.
        let ids: Vec<u64> = console.lines().iter().map(|l| l.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn streams_do_not_share_a_line() {
        // console.ts:63: a chunk of another kind closes the open line first.
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("out-partial "));
        console.feed(stderr("err-partial "));
        console.feed(stdout("out-end\n"));
        console.feed(stderr("err-end\n"));
        let by_kind: Vec<(LineKind, &str)> = console.lines().iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(
            by_kind,
            vec![
                (LineKind::Stdout, "out-partial "),
                (LineKind::Stderr, "err-partial "),
                (LineKind::Stdout, "out-end"),
                (LineKind::Stderr, "err-end"),
            ]
        );
    }

    #[test]
    fn trim_drops_from_the_front_and_counts() {
        let mut console = ConsoleModel::new(3);
        for i in 0..6 {
            console.feed(stdout(&format!("{i}\n")));
        }
        assert_eq!(console.len(), 3, "capped at 3");
        assert_eq!(console.dropped, 3);
        let texts: Vec<&str> = console.lines().iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["3", "4", "5"], "the oldest fell off");
        // ids stable across the trim.
        assert_eq!(console.lines()[0].id, 4);
    }

    #[test]
    fn very_long_lines_split_with_continues_flag() {
        let mut console = ConsoleModel::new(MAX_LINES);
        let blob: String = "x".repeat(MAX_LINE_LENGTH + 10);
        console.feed(stdout(&blob));
        console.feed(stdout("\n"));
        assert_eq!(console.len(), 2);
        assert_eq!(console.lines()[0].text.len(), MAX_LINE_LENGTH);
        assert!(console.lines()[0].continues, "the second line continues the first");
        assert_eq!(console.lines()[1].text.len(), 10);
        assert!(!console.lines()[1].continues);
    }

    #[test]
    fn flush_open_emits_pending_partials_as_lines() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("no newline"));
        assert!(console.is_empty());
        console.flush_open();
        assert_eq!(console.lines()[0].text, "no newline");
    }

    #[test]
    fn tail_returns_the_last_n_lines() {
        let mut console = ConsoleModel::new(MAX_LINES);
        for i in 0..10 {
            console.feed(stdout(&format!("{i}\n")));
        }
        let texts: Vec<&str> = console.tail(2).iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, vec!["8", "9"]);
        assert_eq!(console.tail(50).len(), 10, "asking beyond the buffer is honest");
    }

    #[test]
    fn system_chunks_get_the_system_tag() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(OutputChunk::System { text: "cargo run --bin app\n".into() });
        assert_eq!(console.lines()[0].kind, LineKind::System);
    }

    #[test]
    fn sgr_colors_become_spans_and_style_carries_across_chunks() {
        // ui/ansi.ts: the style at the end of a chunk keeps applying.
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("\x1b[31mred\x1b[0m plain\n"));
        let line = &console.lines()[0];
        assert_eq!(line.text, "red plain");
        assert_eq!(line.spans.len(), 2);
        assert_eq!(line.spans[0].style.fg, Some(AnsiSlot::Red));
        assert_eq!(line.spans[1].style.fg, None);

        let mut stream = AnsiStream::default();
        let spans = stream.parse("\x1b[1mbold ");
        let spans2 = stream.parse("still\n");
        assert!(spans[0].style.bold);
        assert!(spans2[0].style.bold, "style carried across the chunk edge");
    }

    #[test]
    fn bright_and_extended_colors_map_to_palette_slots() {
        let mut stream = AnsiStream::default();
        let spans = stream.parse("\x1b[91mA\x1b[38;5;196mB\x1b[38;2;0;200;0mC");
        // 256-color 196 is a bright red, so A and B share a style and merge
        // into one span (ui/ansi.ts appendSpans does the same).
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].text, "AB");
        assert_eq!(spans[0].style.fg, Some(AnsiSlot::BrightRed));
        assert_eq!(spans[1].style.fg, Some(AnsiSlot::BrightGreen), "truecolor green maps near, bright by max channel");
    }

    #[test]
    fn carriage_return_overwrites_the_open_line() {
        // console.ts appendSegment: text after \r replaces what was there.
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("Downloading 10%"));
        console.feed(stdout("\rDownloading 90%\n"));
        assert_eq!(console.len(), 1);
        assert_eq!(console.lines()[0].text, "Downloading 90%");
    }

    #[test]
    fn erase_line_and_cursor_to_column_become_carriage_return() {
        // ui/ansi.ts:84-88: EL 2 and CHP map to \r, so progress lines using
        // them overwrite instead of smudging.
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("step 1\u{1b}[2K\rstep 2\n"));
        assert_eq!(console.lines()[0].text, "step 2");
    }

    #[test]
    fn clear_empties_the_buffer() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("a\nb\n"));
        console.clear();
        assert!(console.is_empty());
        console.feed(stdout("after\n"));
        assert_eq!(console.lines()[0].text, "after");
    }
}
