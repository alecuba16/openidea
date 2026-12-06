//! Rainbow brackets (C3): `()`, `[]`, `{}` (and `<` `>` where the syntax
//! tree marks them) coloured by nesting depth - TS `cm/rainbowBrackets.ts`,
//! the IDEA / VS Code bracket pair colorization.
//!
//! Engine only, no painting: `BracketScanner::marks` returns the visible
//! brackets with their depth and the renderer maps a depth to a palette
//! colour (`bracket_color`) or to the error colour when unmatched. The
//! shell's editor overlay applies the marks to the viewport (hookpoint
//! spec in this chunk's report); the engine never touches the theme.
//!
//! TS port differences, by design:
//! - The lexical scanner (strings, comments, primes/lifetimes) runs only
//!   when `LiteralRanges::tree` is false - with a syntax tree the ranges
//!   and angle events the caller supplies replace it wholesale, as TS's
//!   `tree ? literalRanges(...) : []` (rainbowBrackets.ts:373).
//! - `<` `>` scan as brackets only through the events those inputs carry;
//!   a bare `<` outside the tree is never a bracket, so comparisons and
//!   shifts stay uncoloured (rainbowBrackets.ts:9-15).
//! - Only the caller asks for the viewport; the engine seeks the closers
//!   of visible openers up to `LOOKAHEAD` past it (:64, :305-319).

use gpui_kit::Hsla;

use crate::theme::IslandsTheme;
use ide_core::settings::{EditorSettings, RainbowBracketKinds};

/// Number of `--syn-bracket-<n>` colours the theme defines.
/// TS `BRACKET_COLORS` (rainbowBrackets.ts:30).
pub const BRACKET_COLORS: u32 = 5;
/// Colours the depth cycles through by default. TS `DEFAULT_BRACKET_COLORS` (:32).
pub const DEFAULT_BRACKET_COLORS: u32 = 3;
/// Checkpoint spacing. TS `CHUNK` (:62).
const CHUNK: usize = 4096;
/// How far past the viewport the closers of visible openers are sought. TS `LOOKAHEAD` (:64).
const LOOKAHEAD: usize = 64_000;
/// Longest comment / quote token the lexical scanner needs past a chunk end. TS `TOKEN_SLACK` (:66).
const TOKEN_SLACK: usize = 8;
/// Lines at least this long are skipped whole: no marks, no nesting. TS `LONG_LINE` (:72).
pub const LONG_LINE: usize = 10_000;

/// Comment tokens of a language: the `line-comment` / `block-comment` keys
/// of `languages/<id>.toml`, reaching the shell through `ide-language`.
/// TS `CommentTokens` (:119), read from `commentTokens` language data (:273).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentTokens {
    pub line: Option<String>,
    pub block: Option<(String, String)>,
}

/// Angle events the syntax tree marks: `<`/`>` opens, closes, a start
/// tag's end, an end tag's start, or a `<` never closed. TS :84-92.
pub const OPEN: i32 = 0;
pub const CLOSE: i32 = 1;
pub const START_TAG_END: i32 = 2;
pub const END_TAG: i32 = 3;
pub const LONE: i32 = 4;

/// One angle event: (offset in chunk, event, element start offset or -1).
/// TS `angleEvents`' triples (:146-173).
pub type AngleEvent = (usize, i32, isize);

/// Literal ranges and angle events of a chunk. With `tree` false both
/// lists are ignored and the scanner runs lexically. TS `literalRanges`
/// (:179-207); the holes interpolated code punches in the ranges arrive
/// the same way, as the gaps between them.
#[derive(Clone, Debug, Default)]
pub struct LiteralRanges {
    pub tree: bool,
    /// Flat `[start, end)` offset pairs, ascending, covering the chunk's
    /// strings, comments, regexps and other literals.
    pub skips: Vec<(usize, usize)>,
    pub angles: Vec<AngleEvent>,
}

/// Which bracket kinds are coloured: settings' `rainbow_bracket_kinds`.
/// A kind switched off is still tracked - the other brackets keep their
/// depth - only uncoloured; angle off means `<` `>` are no brackets at
/// all (rainbowBrackets.ts:9-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BracketKinds {
    pub round: bool,
    pub square: bool,
    pub curly: bool,
    pub angle: bool,
}

impl Default for BracketKinds {
    fn default() -> Self {
        Self { round: true, square: true, curly: true, angle: false }
    }
}

impl From<&RainbowBracketKinds> for BracketKinds {
    fn from(kinds: &RainbowBracketKinds) -> Self {
        Self { round: kinds.round, square: kinds.square, curly: kinds.curly, angle: kinds.angle }
    }
}

impl From<&EditorSettings> for BracketKinds {
    fn from(settings: &EditorSettings) -> Self {
        Self::from(&settings.rainbow_bracket_kinds)
    }
}

/// Colours the depth cycles through, clamped to 2..BRACKET_COLORS. TS
/// `clampColors` (:517-520); NaN has no u32 twin, 0 falls back to the
/// default like `Number.isFinite` rejecting it.
pub fn clamp_colors(colors: u32) -> u32 {
    match colors {
        0 => DEFAULT_BRACKET_COLORS,
        1 => 2,
        n => n.min(BRACKET_COLORS),
    }
}

/// One visible bracket: 0-based offset, depth or -1 when unmatched.
/// TS `BracketMark` (:113).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BracketMark {
    pub from: usize,
    /// 0-based nesting depth, or -1 for an unmatched bracket.
    pub depth: i64,
}

/// An open bracket on the scanner's stack. TS `Opener` (:95); the Rust
/// stack is a Vec, checkpoints clone it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Opener {
    /// Closer byte, `>` for `<`, `LONE_GT` / `ELEMENT` for tags.
    closer: u8,
    pos: usize,
    depth: i64,
}

const GT: u8 = b'>';
const ELEMENT: u8 = 0xFF;
const LONE_GT: u8 = 0xFE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Code,
    LineComment,
    BlockComment,
    Str { quote: u8 },
}

impl Mode {
    fn in_literal(self) -> bool {
        !matches!(self, Mode::Code)
    }
}

/// Scanner state at a checkpoint, resumable mid-string and mid-comment.
/// TS `ScanState` (:106).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ScanState {
    pos: usize,
    stack: Vec<Opener>,
    mode: Mode,
}

impl Default for ScanState {
    fn default() -> Self {
        Self { pos: 0, stack: Vec::new(), mode: Mode::Code }
    }
}

/// A bracket matching engine for one editor, TS `BracketScanner` (:209):
/// keeps checkpoints between viewport rescans, drops those after an edit
/// (`invalidate`), one per editor, rebuilt when the settings change.
#[derive(Clone, Debug, Default)]
pub struct BracketScanner {
    kinds: BracketKinds,
    colors: u32,
    comments: CommentTokens,
    checkpoints: Vec<ScanState>,
}

impl BracketScanner {
    /// TS constructor (:219-232).
    pub fn new(kinds: BracketKinds, colors: u32, comments: CommentTokens) -> Self {
        Self { kinds, colors: clamp_colors(colors), comments, checkpoints: Vec::new() }
    }

    /// From the settings the settings rows write (`editor.rainbowBrackets`
    /// gates the caller; kinds and colour count come from
    /// `editor.rainbowBracketKinds` / `editor.rainbowBracketColors`).
    pub fn from_settings(settings: &EditorSettings, comments: CommentTokens) -> Self {
        Self::new(BracketKinds::from(settings), settings.rainbow_bracket_colors, comments)
    }

    /// Colours the depth cycles through, clamped. TS `get colors` (:234).
    pub fn colors(&self) -> u32 {
        self.colors
    }

    /// Whether any kind is on: the renderer's off switch.
    pub fn enabled(&self) -> bool {
        self.kinds.round || self.kinds.square || self.kinds.curly || self.kinds.angle
    }

    /// Forget checkpoints after `pos` (first changed position of the old
    /// document, from its line start: a line grown past `LONG_LINE` must
    /// not keep checkpoints inside it). TS `invalidate` (:245-251) and
    /// `update`'s `first` (:573-576).
    pub fn invalidate(&mut self, pos: usize) {
        let keep = pos.saturating_sub(TOKEN_SLACK);
        self.checkpoints.retain(|c| c.pos <= keep);
    }

    /// Brackets in `[from, to)` with their depth; unmatched ones -1.
    /// `literals` supplies the syntax tree's skip ranges and angle events
    /// chunk by chunk (TS `marks`, :293-320).
    pub fn marks(
        &mut self,
        doc: &str,
        from: usize,
        to: usize,
        mut literals: impl FnMut(usize, usize) -> LiteralRanges,
    ) -> Vec<BracketMark> {
        let len = doc.len();
        let from = from.min(len);
        let to = to.min(len);
        let mut out = Vec::new();
        let mut s = self.start(from);
        self.scan(
            doc,
            &mut s,
            to,
            &mut literals,
            &mut |pos, depth| {
                if (from..to).contains(&pos) {
                    out.push(BracketMark { from: pos, depth });
                }
            },
            -1,
        );
        // Visible openers whose closer never comes are unmatched; past the
        // lookahead give up and leave them coloured (TS :305-319).
        let mut shallowest = i64::MAX;
        for o in s.stack.iter().rev() {
            if o.pos < from {
                break;
            }
            shallowest = o.depth;
        }
        if shallowest != i64::MAX {
            self.scan(doc, &mut s, len.min(to + LOOKAHEAD), &mut literals, &mut |_, _| {}, shallowest);
            if s.pos >= len && s.stack.last().map(|o| o.depth).unwrap_or(-1) >= shallowest {
                let unmatched: Vec<usize> =
                    s.stack.iter().rev().take_while(|o| o.depth >= shallowest).map(|o| o.pos).collect();
                for m in &mut out {
                    if unmatched.contains(&m.from) {
                        m.depth = -1;
                    }
                }
            }
        }
        out
    }

    /// The innermost bracket still open at `positions` (ascending), or
    /// None where none is. Indent guides and sticky rows take bracket
    /// colours from this. TS `openAt` (:268-290).
    pub fn open_at(
        &mut self,
        doc: &str,
        positions: &[usize],
        mut literals: impl FnMut(usize, usize) -> LiteralRanges,
    ) -> Vec<Option<BracketMark>> {
        let len = doc.len();
        let mut out = Vec::with_capacity(positions.len());
        let mut s: Option<ScanState> = None;
        for &pos in positions {
            let pos = pos.min(len);
            let cp = self.start(pos);
            let reuse = s.as_ref().is_some_and(|st| st.pos <= pos && st.pos >= cp.pos);
            if !reuse {
                s = Some(cp);
            }
            let st = s.as_mut().unwrap();
            self.scan(doc, st, pos, &mut literals, &mut |_, _| {}, -1);
            let top = st.stack.last().copied();
            let shown = top.is_some_and(|o| {
                o.closer == ELEMENT
                    || (o.closer == b')' && self.kinds.round)
                    || (o.closer == b']' && self.kinds.square)
                    || (o.closer == b'}' && self.kinds.curly)
                    || (o.closer == GT && self.kinds.angle)
            });
            out.push(top.filter(|_| shown).map(|o| BracketMark { from: o.pos, depth: o.depth }));
        }
        out
    }

    /// The checkpoint nearest below `from`, or a fresh start. TS `start` (:322-334).
    fn start(&mut self, from: usize) -> ScanState {
        match self.checkpoints.partition_point(|c| c.pos <= from).checked_sub(1) {
            Some(i) => self.checkpoints[i].clone(),
            None => ScanState::default(),
        }
    }

    /// Advances `s` to `end`, visiting every bracket. With `until_below`
    /// not -1, stops once the stack is shallower (lookahead). TS `scan` (:341-427).
    fn scan(
        &mut self,
        doc: &str,
        s: &mut ScanState,
        end: usize,
        literals: &mut dyn FnMut(usize, usize) -> LiteralRanges,
        visit: &mut dyn FnMut(usize, i64),
        until_below: i64,
    ) {
        let bytes = doc.as_bytes();
        let len = bytes.len();
        let end = end.min(len);
        let line_tok = self.comments.line.as_deref().map(str::as_bytes);
        let block_open = self.comments.block.as_ref().map(|(o, _)| o.as_bytes());
        let block_close = self.comments.block.as_ref().map(|(_, c)| c.as_bytes());
        while s.pos < end {
            let (line_from, line_to) = line_bounds(doc, s.pos);
            if line_to - line_from >= LONG_LINE && s.pos < line_to {
                // Minified line: unmarked, uncounted, resume at its break.
                s.pos = line_to;
                continue;
            }
            let mut chunk_end = end.min((s.pos / CHUNK + 1) * CHUNK);
            if chunk_end < len {
                let (last_from, last_to) = line_bounds(doc, chunk_end);
                if last_from > s.pos && last_to - last_from >= LONG_LINE {
                    chunk_end = last_from;
                }
            }
            let base = s.pos;
            let text = &bytes[base..len.min(chunk_end + TOKEN_SLACK)];
            let stop = chunk_end.saturating_sub(base).min(text.len());
            let lit = literals(base, chunk_end);
            let mut ranges = lit.skips.iter().copied();
            let mut skip = ranges.next();
            let mut events = lit.angles.iter().copied();
            let mut event = events.next();
            let mut i = 0usize;
            while i < stop {
                if let Some((a, b)) = skip {
                    if b <= i {
                        skip = ranges.next();
                        continue;
                    }
                    if a <= i {
                        i = b;
                        continue;
                    }
                }
                if !lit.tree && s.mode.in_literal() {
                    i = lex_skip(text, i, stop, s, block_close);
                    continue;
                }
                let ch = text[i];
                if !lit.tree {
                    let entered = lex_enter(text, i, s, line_tok, block_open);
                    if entered != i {
                        i = entered;
                        continue;
                    }
                }
                match ch {
                    b'(' | b'[' | b'{' => {
                        let closer = match ch {
                            b'(' => b')',
                            b'[' => b']',
                            _ => b'}',
                        };
                        let depth = s.stack.last().map(|o| o.depth + 1).unwrap_or(0);
                        if self.shown(closer) {
                            visit(base + i, depth);
                        }
                        s.stack.push(Opener { closer, pos: base + i, depth });
                    }
                    b')' | b']' | b'}' => {
                        if s.stack.last().is_some_and(|o| o.closer == ch) {
                            let o = s.stack.pop().unwrap();
                            if self.shown(ch) {
                                visit(base + i, o.depth);
                            }
                            if s.stack.last().map(|t| t.depth).unwrap_or(-1) < until_below {
                                s.pos = base + i + 1;
                                return;
                            }
                        } else if self.shown(ch) {
                            visit(base + i, -1);
                        }
                    }
                    b'<' | b'>' if lit.tree => {
                        while let Some(e) = event {
                            if e.0 < i {
                                event = events.next();
                            } else {
                                break;
                            }
                        }
                        if event.is_some_and(|e| e.0 == i) {
                            let (o, ev, element_from) = event.unwrap();
                            angle_step(s, base + o, ev, element_from, self.kinds.angle, visit);
                            event = events.next();
                            if s.stack.last().map(|t| t.depth).unwrap_or(-1) < until_below {
                                s.pos = base + i + 1;
                                return;
                            }
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            s.pos = base + i;
            if s.pos >= self.checkpoints.last().map(|c| c.pos).unwrap_or(0) + CHUNK {
                self.checkpoints.push(s.clone());
            }
        }
    }

    /// Whether the kind owning closer byte `c` is coloured. TS `shown` (:216).
    fn shown(&self, closer: u8) -> bool {
        match closer {
            b')' => self.kinds.round,
            b']' => self.kinds.square,
            b'}' => self.kinds.curly,
            _ => false,
        }
    }
}

/// Line bounds around `pos`.
fn line_bounds(doc: &str, pos: usize) -> (usize, usize) {
    let from = doc[..pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let to = doc[pos..].find('\n').map(|i| pos + i).unwrap_or(doc.len());
    (from, to)
}

/// `'` starts a string unless it ends a word (Haskell's `x'`) or has no
/// partner on the line (Rust lifetimes). TS `quoteStartsString` (:489-495).
fn quote_starts_string(text: &[u8], i: usize) -> bool {
    if i > 0 && text[i - 1].is_ascii_alphanumeric() {
        return false;
    }
    let Some(close) = text[i + 1..].iter().position(|&b| b == b'\'') else {
        return false;
    };
    text[i + 1..].iter().position(|&b| b == b'\n').is_none_or(|nl| close < nl)
}

/// In code at `i`: enters a comment / string and returns the index after
/// its opening token, else `i`. TS `lexEnter` (:471-487).
fn lex_enter(text: &[u8], i: usize, s: &mut ScanState, line_tok: Option<&[u8]>, block_open: Option<&[u8]>) -> usize {
    if let Some(tok) = line_tok
        && text[i..].starts_with(tok)
    {
        s.mode = Mode::LineComment;
        return i + tok.len();
    }
    if let Some(tok) = block_open
        && text[i..].starts_with(tok)
    {
        s.mode = Mode::BlockComment;
        return i + tok.len();
    }
    let ch = text[i];
    if ch == b'"' || ch == b'`' || (ch == b'\'' && quote_starts_string(text, i)) {
        s.mode = Mode::Str { quote: ch };
        return i + 1;
    }
    i
}

/// Inside a comment or string at `i`: the index after its end (back in
/// code), or `stop` when still inside. TS `lexSkip` (:498-515).
fn lex_skip(text: &[u8], mut i: usize, stop: usize, s: &mut ScanState, block_close: Option<&[u8]>) -> usize {
    match s.mode {
        Mode::Code => unreachable!("lex_skip only runs inside a literal"),
        Mode::LineComment => match text[i..stop].iter().position(|&b| b == b'\n') {
            // Still inside at the chunk edge: stay in the mode, the next
            // chunk resumes the search.
            None => stop,
            Some(at) => {
                s.mode = Mode::Code;
                i + at + 1
            }
        },
        Mode::BlockComment => {
            let close = block_close.unwrap_or(b"\n");
            match text[i..stop].windows(close.len()).position(|w| w == close) {
                None => stop,
                Some(at) => {
                    s.mode = Mode::Code;
                    i + at + close.len()
                }
            }
        }
        Mode::Str { quote } => {
            while i < stop {
                let ch = text[i];
                if ch == b'\\' {
                    i += 2;
                } else if ch == quote || (ch == b'\n' && quote != b'`') {
                    s.mode = Mode::Code;
                    return i + 1;
                } else {
                    i += 1;
                }
            }
            stop
        }
    }
}

/// Applies the angle event `ev` at `pos` to the stack; `shown` is the
/// angle kind's toggle. TS `angleStep` (:431-462).
fn angle_step(
    s: &mut ScanState,
    pos: usize,
    ev: i32,
    element_from: isize,
    shown: bool,
    visit: &mut dyn FnMut(usize, i64),
) {
    let top = s.stack.last().copied();
    match ev {
        OPEN => {
            let depth = top.map(|o| o.depth + 1).unwrap_or(0);
            if shown {
                visit(pos, depth);
            }
            s.stack.push(Opener { closer: GT, pos, depth });
        }
        LONE => {
            if shown {
                visit(pos, -1);
            }
        }
        END_TAG => {
            // The element's entry, past anything left open inside it; the
            // end tag takes its depth. `truncate(at)` drops the entry and
            // everything opened inside the element.
            let entry = s.stack.iter().rposition(|o| o.closer == ELEMENT && o.pos as isize == element_from);
            match entry {
                None => {
                    if shown {
                        visit(pos, -1);
                    }
                    let depth = top.map(|t| t.depth + 1).unwrap_or(0);
                    s.stack.push(Opener { closer: LONE_GT, pos, depth });
                }
                Some(at) => {
                    let opener = s.stack[at];
                    if shown {
                        visit(pos, opener.depth);
                    }
                    s.stack.truncate(at);
                    s.stack.push(Opener { closer: GT, pos, depth: opener.depth });
                }
            }
        }
        _ => {
            if top.is_some_and(|o| o.closer == GT) {
                let o = top.unwrap();
                if shown {
                    visit(pos, o.depth);
                }
                s.stack.pop();
                if ev == START_TAG_END {
                    s.stack.push(Opener { closer: ELEMENT, pos: o.pos, depth: o.depth });
                }
            } else {
                if shown {
                    visit(pos, -1);
                }
                if top.is_some_and(|o| o.closer == LONE_GT) {
                    s.stack.pop();
                }
            }
        }
    }
}

/// Palette index (1-based) of a bracket at `depth` (-1: unmatched); the
/// palette repeats every `colors` levels. TS `bracketClass` (:522-525).
pub fn bracket_level(depth: i64, colors: u32) -> u32 {
    if depth < 0 { 0 } else { (depth % clamp_colors(colors) as i64 + 1) as u32 }
}

/// The colour a bracket at `depth` renders with: `--syn-bracket-<n>` of
/// the theme, `--syn-invalid` when unmatched. The theme's token table
/// already carries both families (`theme_tokens`' bracket_1..5 rows and
/// syn-invalid), so the palette maps by level with the engine's cycle.
pub fn bracket_color(depth: i64, colors: u32, theme: &IslandsTheme) -> Hsla {
    let syntax = theme.palette.syntax;
    match bracket_level(depth, colors) {
        0 => syntax.invalid,
        1 => syntax.bracket_1,
        2 => syntax.bracket_2,
        3 => syntax.bracket_3,
        4 => syntax.bracket_4,
        _ => syntax.bracket_5,
    }
}

/// Byte offset where line `line` (0-based) starts, or `None` when the
/// document has no such line. Sticky rows and the viewport scan map the
/// kit's buffer-row indices to offsets with this.
pub fn line_start_offset(doc: &str, line: usize) -> Option<usize> {
    if line == 0 {
        return Some(0);
    }
    doc.lines().take(line).try_fold(0usize, |acc, l| Some(acc + l.len() + if l.ends_with('\r') { 2 } else { 1 }))
}

/// The byte window a viewport paint scans for the visible buffer rows
/// `[rows.start, rows.end)`, clamped to `len`: from the first visible line's
/// start to the last visible line's end (its break, or the document end).
/// The TS build rescans exactly the viewport on `updateViewport`
/// (rainbowBrackets.ts:295); the kit's `visible_row_range` is that viewport
/// in buffer lines, so the window lands on line boundaries the scan shares
/// with sticky scroll. An empty or inverted range yields an empty window,
/// the paint's own clear.
pub fn visible_scan_window(doc: &str, rows: std::ops::Range<usize>, len: usize) -> (usize, usize) {
    if rows.start >= rows.end {
        return (0, 0);
    }
    let Some(from) = line_start_offset(doc, rows.start) else {
        return (0, 0);
    };
    if from >= len {
        return (0, 0);
    }
    let to = line_start_offset(doc, rows.end).unwrap_or(doc.len()).min(len);
    (from.min(to), to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c_style() -> CommentTokens {
        CommentTokens { line: Some("//".into()), block: Some(("/*".into(), "*/".into())) }
    }

    fn scanner() -> BracketScanner {
        BracketScanner::new(BracketKinds::default(), DEFAULT_BRACKET_COLORS, CommentTokens::default())
    }

    /// `marks` over the whole doc, as `char@depth` (`!` for unmatched) - TS test helper (:27).
    fn marks(doc: &str, scanner: &mut BracketScanner) -> Vec<String> {
        render(doc, scanner.marks(doc, 0, doc.len(), |_, _| LiteralRanges::default()))
    }

    fn render(doc: &str, out: Vec<BracketMark>) -> Vec<String> {
        out.iter()
            .map(|m| {
                format!(
                    "{}{}",
                    &doc[m.from..m.from + 1],
                    if m.depth < 0 { "!".to_string() } else { m.depth.to_string() }
                )
            })
            .collect()
    }

    #[test]
    fn colors_by_nesting_depth_cycling() {
        // TS :48-56.
        let mut s = scanner();
        assert_eq!(marks("f(a[b{c}d]e)", &mut s), ["(0", "[1", "{2", "}2", "]1", ")0"]);
        assert_eq!((0..5).map(|d| bracket_level(d, DEFAULT_BRACKET_COLORS)).collect::<Vec<_>>(), [1, 2, 3, 1, 2]);
    }

    #[test]
    fn clamps_colors_into_two_to_five() {
        // TS clampColors: 2..=5 keeps, outside falls back / clamps.
        assert_eq!(clamp_colors(2), 2);
        assert_eq!(clamp_colors(5), 5);
        assert_eq!(clamp_colors(6), 5);
        assert_eq!(clamp_colors(0), DEFAULT_BRACKET_COLORS);
        assert_eq!(clamp_colors(1), 2);
    }

    #[test]
    fn unmatched_and_mismatched_brackets() {
        // TS :58-63.
        let mut s = scanner();
        assert_eq!(marks("a)b", &mut s), [")!"]);
        let mut s = scanner();
        assert_eq!(marks("(]", &mut s), ["(!", "]!"]);
        let mut s = scanner();
        assert_eq!(marks("x(y", &mut s), ["(!"]);
        let mut s = scanner();
        assert_eq!(marks("((a)", &mut s), ["(!", "(1", ")1"]);
        assert_eq!(bracket_level(-1, DEFAULT_BRACKET_COLORS), 0);
    }

    #[test]
    fn skips_strings_and_comments_lexically() {
        // TS :65-68.
        let mut s = BracketScanner::new(BracketKinds::default(), DEFAULT_BRACKET_COLORS, c_style());
        let doc = "f(\"(\", '[', `{\n)`) // (\n/* ] */ g()";
        assert_eq!(marks(doc, &mut s), ["(0", ")0", "(0", ")0"]);
        // Primes and lifetimes are not quotes.
        let mut s = BracketScanner::new(BracketKinds::default(), DEFAULT_BRACKET_COLORS, c_style());
        assert_eq!(marks("f x' = (x', y)", &mut s), ["(0", ")0"]);
    }

    #[test]
    fn skips_literals_with_the_syntax_tree_ranges() {
        // TS :70-73 (the JS fixture): the tree's ranges replace the lexical
        // scanner; the gaps between ranges (interpolations) still scan.
        let doc = "f(\"(\", /[(]/, `{`) // )\n/* ] */ g([1, {a: 2}])";
        let lit = |from: usize, _to: usize| {
            let mut skips = Vec::new();
            for pat in ["\"(\",", "/[(]/,", "`{`", "// )\n", "/* ] */"] {
                skips.extend(doc.match_indices(pat).map(|(i, m)| (i.saturating_sub(from), i + m.len() - from)));
            }
            skips.sort_unstable();
            LiteralRanges { tree: true, skips, angles: Vec::new() }
        };
        let mut s = scanner();
        assert_eq!(render(doc, s.marks(doc, 0, doc.len(), lit)), ["(0", ")0", "(0", "[1", "{2", "}2", "]1", ")0"]);
    }

    #[test]
    fn kind_toggles_keep_the_depth() {
        // A kind off is tracked, not coloured (TS :9-11): the uncoloured
        // `(` still counts toward the depth of what it encloses.
        let kinds = BracketKinds { round: false, square: true, curly: true, angle: false };
        let mut s = BracketScanner::new(kinds, DEFAULT_BRACKET_COLORS, c_style());
        assert_eq!(marks("f(a[b])", &mut s), ["[1", "]1"]);
    }

    #[test]
    fn angle_brackets_only_through_tree_events() {
        // `<` `>` with no events are not brackets (comparisons stay plain).
        let mut s = scanner();
        assert_eq!(marks("a < b > c", &mut s), Vec::<String>::new());
        // With the tree marking an OPEN/CLOSE pair (a type argument list).
        let doc = "Vec<(i32)>";
        let lit = |from: usize, _to: usize| {
            let open = doc.find('<').unwrap();
            let close = doc.find('>').unwrap();
            LiteralRanges {
                tree: true,
                skips: Vec::new(),
                angles: vec![(open - from, OPEN, 0), (close - from, CLOSE, 0)],
            }
        };
        let mut s = BracketScanner::new(
            BracketKinds { angle: true, ..BracketKinds::default() },
            DEFAULT_BRACKET_COLORS,
            c_style(),
        );
        assert_eq!(render(doc, s.marks(doc, 0, doc.len(), lit)), ["<0", "(1", ")1", ">0"]);
        // Angle kind off: no marks even with events.
        let kinds = BracketKinds { angle: false, ..BracketKinds::default() };
        let mut s = BracketScanner::new(kinds, DEFAULT_BRACKET_COLORS, c_style());
        assert_eq!(render(doc, s.marks(doc, 0, doc.len(), lit)), ["(1", ")1"]);
    }

    #[test]
    fn markup_tags_pair_across_the_element() {
        // TS :74-77 shape: an element's start and end tags take one depth,
        // its content the next. START_TAG_END swaps the `<` entry for the
        // ELEMENT entry; END_TAG finds it again.
        let doc = "<a>(<b>x</b>)</a>";
        let lit = |from: usize, _to: usize| {
            // Events the tree walk would emit: OPEN at each start tag's
            // `<`, START_TAG_END at its `>` (the element has a whole end
            // tag), END_TAG at each end tag's `<` carrying the element's
            // start offset (TS :146-173).
            let evs: Vec<AngleEvent> = vec![
                (doc.find("<a>").unwrap(), OPEN, 0isize),
                (doc.find("<a>").unwrap() + 2, START_TAG_END, 0),
                (doc.find("<b>").unwrap(), OPEN, 0),
                (doc.find("<b>").unwrap() + 2, START_TAG_END, 0),
                (doc.find("</b>").unwrap(), END_TAG, doc.find("<b>").unwrap() as isize),
                (doc.find("</b>").unwrap() + 3, CLOSE, 0),
                (doc.find("</a>").unwrap(), END_TAG, doc.find("<a>").unwrap() as isize),
                (doc.find("</a>").unwrap() + 3, CLOSE, 0),
            ];
            LiteralRanges {
                tree: true,
                skips: Vec::new(),
                angles: evs.iter().map(|&(o, e, el)| (o - from, e, el)).collect(),
            }
        };
        let kinds = BracketKinds { angle: true, ..BracketKinds::default() };
        let mut s = BracketScanner::new(kinds, DEFAULT_BRACKET_COLORS, c_style());
        assert_eq!(
            render(doc, s.marks(doc, 0, doc.len(), lit)),
            ["<0", ">0", "(1", "<2", ">2", "<2", ">2", ")1", "<0", ">0"]
        );
    }

    #[test]
    fn viewport_window_keeps_the_outer_depth() {
        // Marks asked for a window see the depths of the whole scan
        // (TS marks' checkpointed start, :300).
        let doc = "a(b[c{d}e]f)g(h)";
        let mut s = scanner();
        let win = s.marks(doc, doc.find("g(").unwrap(), doc.len(), |_, _| LiteralRanges::default());
        assert_eq!(
            win,
            [BracketMark { from: doc.find("(h").unwrap(), depth: 0 }, BracketMark { from: doc.len() - 1, depth: 0 }]
        );
    }

    #[test]
    fn checkpoints_resume_mid_document() {
        // A later window resumes from the nearest checkpoint without
        // rescanning from the top (TS :322-334, :424-426).
        let unit = "(a)".repeat(2 * CHUNK / 3);
        let mut s = scanner();
        let mid = CHUNK + 100;
        let first = s.marks(&unit, 0, mid, |_, _| LiteralRanges::default());
        assert!(!first.is_empty());
        assert!(!s.checkpoints.is_empty(), "scanning past a chunk boundary saved a checkpoint");
        let before = s.checkpoints.len();
        let second = s.marks(&unit, mid, unit.len(), |_, _| LiteralRanges::default());
        assert!(s.checkpoints.len() >= before, "the second window kept the checkpoints");
        assert!(second.iter().all(|m| m.depth == 0));
        let mut fresh = scanner();
        let whole = fresh.marks(&unit, 0, unit.len(), |_, _| LiteralRanges::default());
        assert_eq!(whole.len(), first.len() + second.len());
    }

    #[test]
    fn invalidate_drops_checkpoints_after_an_edit() {
        // Four CHUNK lines of openers: the scan checkpoints each completed
        // chunk boundary (the last chunk ends with the doc, nothing past it
        // to resume into, so it saves no checkpoint; lines stay under
        // LONG_LINE — a line at/over it is skipped whole).
        let mut s = scanner();
        let line = "(".repeat(CHUNK - 1);
        let doc = format!("{line}\n{line}\n{line}\n{line}");
        s.marks(&doc, 0, doc.len(), |_, _| LiteralRanges::default());
        assert!(s.checkpoints.len() >= 3, "each completed chunk boundary saved a checkpoint");
        s.invalidate(2 * CHUNK);
        assert!(s.checkpoints.iter().all(|c| c.pos <= 2 * CHUNK - TOKEN_SLACK));
        assert!(s.checkpoints.len() < 3, "the checkpoint past the edit is dropped");
    }

    #[test]
    fn open_at_reports_the_innermost_open_bracket() {
        // TS openAt (:268-290), indent guides' colour source.
        let mut s = scanner();
        let doc = "f(a, [b";
        let out = s.open_at(doc, &[doc.len()], |_, _| LiteralRanges::default());
        assert_eq!(out, vec![Some(BracketMark { from: doc.find('[').unwrap(), depth: 1 })]);
    }

    #[test]
    fn long_lines_are_jumped_over() {
        // TS :357-361: no marks, no nesting, resume at the line break.
        let junk: String = "(".repeat(LONG_LINE + 10);
        let doc = format!("a{junk}\n()");
        let mut s = scanner();
        assert_eq!(marks(&doc, &mut s), ["(0", ")0"]);
    }

    #[test]
    fn checkpoint_resumes_inside_a_block_comment() {
        // A checkpoint saved inside a literal resumes in the same literal.
        let open = "/* (".repeat(CHUNK / 4 + 2);
        let doc = format!("{open}*/ ()");
        let mut s = BracketScanner::new(BracketKinds::default(), DEFAULT_BRACKET_COLORS, c_style());
        assert_eq!(render(&doc, s.marks(&doc, 0, doc.len(), |_, _| LiteralRanges::default())), ["(0", ")0"]);
    }

    #[test]
    fn viewport_scan_window_covers_the_visible_lines() {
        // rainbowBrackets.ts:295: the extension rescans the viewport; the
        // window spans whole lines, the same rows the kit lays out.
        let doc = "a(b\nc[d\ne)f\ng(h\ni)j";
        let third = line_start_offset(doc, 2).unwrap();
        assert_eq!(&doc[third..third + 1], "e");
        let (from, to) = visible_scan_window(doc, 2..4, doc.len());
        assert_eq!((from, to), (third, line_start_offset(doc, 4).unwrap()));
        // Whole viewport from the top.
        let (from, to) = visible_scan_window(doc, 0..3, doc.len());
        assert_eq!((from, to), (0, line_start_offset(doc, 3).unwrap()));
        // Through the last line: its end is the document end.
        let (from, to) = visible_scan_window(doc, 4..5, doc.len());
        assert_eq!((from, to), (line_start_offset(doc, 4).unwrap(), doc.len()));
        // Out-of-range and empty viewports give an empty window.
        assert_eq!(visible_scan_window(doc, 6..9, doc.len()), (0, 0));
        assert_eq!(visible_scan_window(doc, 2..2, doc.len()), (0, 0));
        assert_eq!(visible_scan_window(doc, 0..0, doc.len()), (0, 0));
    }

    #[test]
    fn viewport_marks_match_the_whole_document_depths() {
        // A window scan's marks carry the same depths as a whole-document
        // scan (the checkpoints hold the outer state) - TS :300.
        let doc = "a{b[c]d\ne(f)g\nh}i";
        let mut whole = scanner();
        let mut win = scanner();
        let (from, to) = visible_scan_window(doc, 1..2, doc.len());
        let windowed = win.marks(doc, from, to, |_, _| LiteralRanges::default());
        let expected: Vec<BracketMark> = whole
            .marks(doc, 0, doc.len(), |_, _| LiteralRanges::default())
            .into_iter()
            .filter(|m| (from..to).contains(&m.from))
            .collect();
        assert_eq!(windowed, expected);
        // Line 1 sits inside line 0's `{` (the `[` closed on line 0): its
        // brackets carry depth 1, the whole-document depth, not a
        // window-local 0.
        assert!(windowed.iter().all(|m| m.depth == 1));
    }

    #[test]
    fn sticky_row_window_keeps_the_outer_depth() {
        // stickyScroll.ts:287: a pinned row's marks are scanned from its own
        // line start, so the row's brackets keep the depths their source
        // line has in the whole document (the innermost open scope counts).
        let doc = "fn f() {\n    a(b[1])\n}\n";
        let row = line_start_offset(doc, 1).unwrap();
        let mut s = scanner();
        let marks = s.marks(doc, row, doc.len(), |_, _| LiteralRanges::default());
        assert_eq!(render(doc, marks), ["(1", "[2", "]2", ")1", "}0"]);
    }
}
