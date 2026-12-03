//! Run console line model: streamed `OutputChunk`s folded into lines and
//! capped, the pure half of the run tool window. React reference:
//! src/features/run/console.ts `ConsoleModel` + src/features/run/store.ts
//! `SessionStatus`.
//!
//! What the reference does (src/features/run/console.ts:36-54):
//! - `MAX_LINES = 50_000`, a cycle buffer that drops from the front and
//!   counts the drops (`dropped`).
//! - `ConsoleLine { id, kind, text }`, monotonic id stable across trims.
//! - Chunks arrive as `{ kind: "stdout" | "stderr" | "system", text }` with
//!   no line guarantees: the model splits on `\n`.
//!
//! ANSI SGR parsing and `\r` overwrite handling live in the reference's
//! `AnsiStream`; deferred here, honestly (see pane.rs's doc header).

use ide_run::OutputChunk;
use std::sync::{Arc, Mutex};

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

/// One console line: monotonic id (stable across trimming, the reference's
/// `ConsoleLine.id`), source tag, text already stripped to plain lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleLine {
    pub id: u64,
    pub kind: LineKind,
    pub text: String,
    /// Split off a line longer than `MAX_LINE_LENGTH`; the continuation
    /// follows with no line break, the reference's `continues`.
    pub continues: bool,
}

/// Pending output the pane has not folded in yet: the op's Channel pushes
/// here from the host runtime, the pane drains it on the UI side (the
/// terminal session.rs `OutputQueue` pattern).
#[derive(Default)]
pub struct OutputQueue {
    chunks: Mutex<Vec<OutputChunk>>,
}

impl OutputQueue {
    pub fn push(&self, chunk: OutputChunk) {
        self.chunks.lock().unwrap().push(chunk);
    }

    /// Takes everything buffered, oldest first.
    pub fn take(&self) -> Vec<OutputChunk> {
        std::mem::take(&mut *self.chunks.lock().unwrap())
    }
}

/// The run console's line buffer. The host streams `OutputChunk`s; each
/// carries raw text with no line guarantees, so the model keeps a
/// partial line per stream open until a `\n` completes it, then caps the
/// whole buffer at `max_lines` dropping from the front and counting drops.
///
/// Trim is honest: `dropped` reports how many complete lines fell off, the
/// UI can show "N lines dropped" instead of pretending nothing was lost.
pub struct ConsoleModel {
    lines: Vec<ConsoleLine>,
    /// Total lines ever dropped from the front (the reference's `dropped`).
    pub dropped: usize,
    next_id: u64,
    max_lines: usize,
    /// Open partial line per stream kind; keyed by kind because stdout and
    /// stderr interleave and a `\n` in one must not close the other's text.
    open: [String; 3],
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
            open: [String::new(), String::new(), String::new()],
        }
    }

    /// Folds one chunk in: appends its text to the kind's open partial,
    /// flushing a line per `\n`. Long lines split at `MAX_LINE_LENGTH` with
    /// `continues` set, the reference's `ConsoleLine.continues`.
    pub fn feed(&mut self, chunk: OutputChunk) {
        let kind = LineKind::from_chunk(&chunk);
        let text = match chunk {
            OutputChunk::Stdout { text } | OutputChunk::Stderr { text } | OutputChunk::System { text } => text,
        };
        let slot = Self::slot(kind);
        self.open[slot].push_str(&text);
        while let Some(newline) = self.open[slot].find('\n') {
            let line: String = self.open[slot].drain(..=newline).collect();
            let line = line.trim_end_matches('\n');
            self.push_line(kind, line);
        }
        // A chunk with no newline stays open in its slot, not a line yet.
    }

    /// Flushes every open partial as a line (process exit closes streams).
    pub fn flush_open(&mut self) {
        for kind in [LineKind::Stdout, LineKind::Stderr, LineKind::System] {
            let slot = Self::slot(kind);
            if !self.open[slot].is_empty() {
                let text = std::mem::take(&mut self.open[slot]);
                self.push_line(kind, &text);
            }
        }
    }

    fn push_line(&mut self, kind: LineKind, text: &str) {
        // Long lines split so one minified blob cannot stall rendering.
        let mut rest = text;
        loop {
            let (head, tail) = rest.split_at_checked(MAX_LINE_LENGTH).unwrap_or((rest, ""));
            let continues = !tail.is_empty();
            let id = self.next_id;
            self.next_id += 1;
            self.lines.push(ConsoleLine { id, kind, text: head.to_string(), continues });
            if !continues {
                break;
            }
            rest = tail;
        }
        self.trim();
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
    fn stdout_and_stderr_interleave_without_cross_contamination() {
        let mut console = ConsoleModel::new(MAX_LINES);
        console.feed(stdout("out-partial "));
        console.feed(stderr("err-partial "));
        console.feed(stdout("out-end\n"));
        console.feed(stderr("err-end\n"));
        let by_kind: Vec<(LineKind, &str)> = console.lines().iter().map(|l| (l.kind, l.text.as_str())).collect();
        assert_eq!(by_kind, vec![(LineKind::Stdout, "out-partial out-end"), (LineKind::Stderr, "err-partial err-end")]);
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
}
