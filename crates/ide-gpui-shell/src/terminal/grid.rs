//! VT grid: the terminal's screen state built on vte's parser. Plain data,
//! unit-testable without a window. Rendered by `pane.rs` from this module's
//! snapshot view; PTY sessions are owned by `session.rs`.

use std::collections::VecDeque;
use unicode_width::UnicodeWidthChar as _;

/// Cap for scrollback, bounded: the pane stores at most this many lines above
/// the screen.
pub const SCROLLBACK_CAP: usize = 10_000;

/// The 16 ANSI colors + defaults, as slots the theme maps to palette entries
/// (`palette.rs`, D4: tokens.css `--terminal-ansi-*`, no raw hex here).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AnsiSlot {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
}

impl AnsiSlot {
    pub const ALL: [Self; 16] = [
        Self::Black,
        Self::Red,
        Self::Green,
        Self::Yellow,
        Self::Blue,
        Self::Magenta,
        Self::Cyan,
        Self::White,
        Self::BrightBlack,
        Self::BrightRed,
        Self::BrightGreen,
        Self::BrightYellow,
        Self::BrightBlue,
        Self::BrightMagenta,
        Self::BrightCyan,
        Self::BrightWhite,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Foreground of a cell: the theme's defaults, or one of the 16 ANSI slots.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fg {
    Ink,
    InkSecondary,
    InkMuted,
    InkFaint,
    Accent,
    Danger,
    Warning,
    Success,
    Ansi(AnsiSlot),
}

/// Background of a cell: transparent (the console surface) or an ANSI slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bg {
    Transparent,
    Ansi(AnsiSlot),
}

/// Text attributes carried per cell; underline only, the classic terminal set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Attrs {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub reverse: bool,
}

/// One grid cell: a char, wide cells occupy their leading position and leave
/// a spacer behind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    /// Continuation of a double-width grapheme: not printable, not selectable.
    pub spacer: bool,
    pub fg: Fg,
    pub bg: Bg,
    pub attrs: Attrs,
    /// OSC 8 hyperlink id: index into `Grid::links`, the URI the cell opens.
    pub link: Option<u16>,
}

impl Cell {
    pub fn blank() -> Self {
        Self { ch: ' ', spacer: false, fg: Fg::Ink, bg: Bg::Transparent, attrs: Attrs::default(), link: None }
    }

    pub fn is_blank(&self) -> bool {
        !self.spacer
            && self.ch == ' '
            && self.bg == Bg::Transparent
            && self.attrs == Attrs::default()
            && self.link.is_none()
    }
}

/// A row of cells at a stable address while the grid is alive.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// A hard wrap was emitted at the end of this row (the cursor wrapped or
    /// a line feed continued here), so join it with the next line.
    pub wrapped: bool,
}

impl Row {
    pub fn blank(cols: usize) -> Self {
        Self { cells: vec![Cell::blank(); cols], wrapped: false }
    }
}

/// VT grid state: screen + scrollback ring + cursor + parser attributes.
/// The `Perform` impl is the vte output side; the public API is the plain ops
/// (`feed`, `resize`, `row`, `text_of`, `viewport_rows`) the pane renders from.
pub struct Grid {
    cols: usize,
    rows: usize,
    screen: Vec<Row>,
    scrollback: VecDeque<Row>,
    /// Cursor column; can sit one past the last cell while a wide char wraps.
    cursor_x: usize,
    cursor_y: usize,
    /// Pending wrap after printing in the last column (DECAWM).
    pending_wrap: bool,
    // Parser state while a sequence runs
    fg: Fg,
    bg: Bg,
    attrs: Attrs,
    saved_cursor: Option<(usize, usize)>,
    /// DECSTBM margins, inclusive screen rows; scrolling happens inside.
    scroll_top: usize,
    scroll_bottom: usize,
    /// DECOM: cursor addressing is relative to the top margin.
    origin_mode: bool,
    /// DECCKM: arrows/Home/End emit SS3 application sequences (pane reads it).
    cursor_key_mode: bool,
    /// The parked main grid while a full-screen app owns the alternate screen
    /// (DECSET 47/1047/1049). Entering it pauses scrollback entirely.
    main_screen: Option<Vec<Row>>,
    in_alt_screen: bool,
    /// SCS: G0/G1 charset slots and which one printing goes through.
    g0: Charset,
    g1: Charset,
    shift_out: bool,
    osc7_cwd: Option<String>,
    /// OSC 8 hyperlink URIs, id -> URI; cells carry the id (xterm stores the
    /// URI per cell internally; the port keeps one table plus ids).
    links: Vec<String>,
    /// The OSC 8 link open right now; printed cells get stamped with it.
    active_link: Option<u16>,
    /// OSC 52 text a program asked to put on the clipboard, writes only
    /// (osc52.ts); the pane drains it on the next output tick.
    osc52: Option<String>,
    parser: vte::Parser,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Charset {
    Ascii,
    /// DEC special graphics: the VT100 line-drawing set progress bars use.
    DecSpecial,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols,
            rows,
            screen: (0..rows).map(|_| Row::blank(cols)).collect(),
            scrollback: VecDeque::new(),
            cursor_x: 0,
            cursor_y: 0,
            pending_wrap: false,
            fg: Fg::Ink,
            bg: Bg::Transparent,
            attrs: Attrs::default(),
            saved_cursor: None,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            origin_mode: false,
            cursor_key_mode: false,
            main_screen: None,
            in_alt_screen: false,
            g0: Charset::Ascii,
            g1: Charset::Ascii,
            shift_out: false,
            osc7_cwd: None,
            links: Vec::new(),
            active_link: None,
            osc52: None,
            parser: vte::Parser::new(),
        }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor_x, self.cursor_y)
    }

    /// Working directory the shell reported via OSC 7, if any.
    pub fn osc7_cwd(&self) -> Option<&str> {
        self.osc7_cwd.as_deref()
    }

    /// OSC 52 clipboard text waiting to be written, taken once.
    /// Read requests (`?`) and invalid payloads never land (osc52.ts).
    pub fn take_osc52(&mut self) -> Option<String> {
        self.osc52.take()
    }

    /// DECCKM state, so the pane's key encoder can switch sequences.
    pub fn cursor_key_mode(&self) -> bool {
        self.cursor_key_mode
    }

    /// The OSC 8 URI a cell's link id resolves to, if the id is live.
    pub fn link_uri(&self, id: u16) -> Option<&str> {
        self.links.get(id as usize).map(String::as_str)
    }

    /// Whether the normal buffer is showing (regex link decorations are
    /// normal-buffer only, linkHighlights.ts:58; OSC 8 stays live in alt).
    pub fn in_alt_screen(&self) -> bool {
        self.in_alt_screen
    }

    /// Feeds raw PTY bytes through the vte parser into the grid. The parser
    /// moves out for the advance (it cannot borrow the grid it writes into)
    /// and back in after, keeping `Grid` self-contained.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        {
            let mut performer = Performer { grid: self };
            parser.advance(&mut performer, bytes);
        }
        self.parser = parser;
    }

    /// The scrollback length, bounded by [`SCROLLBACK_CAP`].
    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// Clear Buffer (TerminalView.tsx paneMenu:141, session.clear()): the
    /// scrollback drops, the screen blanks and the cursor homes. The PTY
    /// keeps running.
    pub fn clear(&mut self) {
        self.scrollback.clear();
        for row in &mut self.screen {
            *row = Row::blank(self.cols);
        }
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.pending_wrap = false;
    }

    /// Row `idx` of the combined scrollback + screen view, oldest first.
    pub fn row(&self, idx: usize) -> Option<&Row> {
        if idx < self.scrollback.len() {
            self.scrollback.get(idx)
        } else {
            self.screen.get(idx - self.scrollback.len())
        }
    }

    pub fn total_rows(&self) -> usize {
        self.scrollback.len() + self.screen.len()
    }

    /// A rendered row's text: chars, spacer cells collapse into the wide char.
    pub fn text_of(&self, idx: usize) -> String {
        self.row(idx).map(row_text).unwrap_or_default()
    }

    /// The visible screen rows, oldest first, for the pane's clipped view.
    pub fn viewport_rows(&self) -> &[Row] {
        &self.screen
    }

    /// Resizes the screen to `cols` x `rows`. Scrollback is preserved; the
    /// cursor clamps into the new bounds.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(2);
        let rows = rows.max(2);
        for row in &mut self.screen {
            row.cells.resize(cols, Cell::blank());
        }
        self.screen.resize(rows, Row::blank(cols));
        self.cols = cols;
        self.rows = rows;
        self.cursor_x = self.cursor_x.min(cols - 1);
        self.cursor_y = self.cursor_y.min(rows - 1);
        // xterm resets the margins on resize: the region no longer fits.
        self.scroll_top = 0;
        self.scroll_bottom = rows - 1;
        self.pending_wrap = false;
    }

    /// Scroll offset >= 0, given a pixel scroll and the row height in px.
    /// Scrollback end (cursor at the bottom) means offset 0.
    pub fn clamp_scroll(&self, offset: f32) -> f32 {
        if self.in_alt_screen {
            return 0.0;
        }
        let max = self.scrollback.len() as f32;
        offset.clamp(0.0, max)
    }

    // -- internals --

    /// The effective margins, clamped after a resize.
    fn region(&self) -> (usize, usize) {
        (self.scroll_top.min(self.rows - 1), self.scroll_bottom.min(self.rows - 1))
    }

    fn push_scrollback(&mut self, row: Row) {
        self.scrollback.push_back(row);
        while self.scrollback.len() > SCROLLBACK_CAP {
            self.scrollback.pop_front();
        }
    }

    /// Advances the cursor past the printed cell: wide chars occupy two cells.
    fn advance_after_print(&mut self, width: usize) {
        self.pending_wrap = false;
        // A wide char at the last column wraps its spacer to the next line.
        if self.cursor_x + width > self.cols {
            self.carriage_return();
            self.linefeed();
            if width > 1 {
                // The wide char prints at column 0, spacer at 1.
                self.cursor_x = width - 1;
                return;
            }
        }
        self.cursor_x += width;
        if self.cursor_x >= self.cols {
            self.cursor_x = self.cols - 1;
            self.pending_wrap = true;
        }
    }

    fn carriage_return(&mut self) {
        self.cursor_x = 0;
        self.pending_wrap = false;
    }

    fn linefeed(&mut self) {
        let (_, bottom) = self.region();
        if self.cursor_y == bottom {
            self.scroll_region_up(1);
        } else if self.cursor_y + 1 < self.rows {
            self.cursor_y += 1;
        }
    }

    fn backspace(&mut self) {
        self.pending_wrap = false;
        self.cursor_x = self.cursor_x.saturating_sub(1);
    }

    /// Scrolls the margins up by `n`; rows pushed past the region's top go to
    /// scrollback only when the region starts at the real top of the screen.
    fn scroll_up(&mut self, n: usize) {
        self.scroll_region_up(n);
    }

    fn scroll_region_up(&mut self, n: usize) {
        let (top, bottom) = self.region();
        let n = n.min(bottom - top + 1);
        for _ in 0..n {
            let row = self.screen.remove(top);
            if top == 0 && !self.in_alt_screen {
                self.push_scrollback(row);
            }
            self.screen.insert(bottom, Row::blank(self.cols));
        }
        self.pending_wrap = false;
    }

    fn save_cursor(&mut self) {
        self.saved_cursor = Some((self.cursor_x, self.cursor_y));
    }

    fn restore_cursor(&mut self) {
        if let Some((x, y)) = self.saved_cursor {
            self.move_cursor(x, y);
        }
    }

    fn move_to_origin(&mut self) {
        let (top, _) = self.region();
        self.cursor_x = 0;
        self.cursor_y = if self.origin_mode { top } else { 0 };
        self.pending_wrap = false;
    }

    /// DECSET 47/1047/1049: switch to the alternate screen (saved main grid
    /// and, for 1049, saved cursor too); switching back restores both.
    fn set_alt_screen(&mut self, enter: bool, with_cursor: bool) {
        if enter == self.in_alt_screen {
            if with_cursor {
                if enter {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            return;
        }
        if enter {
            if with_cursor {
                self.save_cursor();
            }
            let blank = (0..self.rows).map(|_| Row::blank(self.cols)).collect();
            self.main_screen = Some(std::mem::replace(&mut self.screen, blank));
            self.in_alt_screen = true;
            self.cursor_x = 0;
            self.cursor_y = 0;
            self.pending_wrap = false;
        } else {
            if let Some(main) = self.main_screen.take() {
                self.screen = main;
            }
            self.in_alt_screen = false;
            self.cursor_x = self.cursor_x.min(self.cols - 1);
            self.cursor_y = self.cursor_y.min(self.rows - 1);
            if with_cursor {
                self.restore_cursor();
            }
        }
    }

    /// Printing goes through the active charset slot; DEC special graphics
    /// remaps its 0x60..=0x7e range to box-drawing glyphs.
    fn translate_char(&self, c: char) -> char {
        let active = if self.shift_out { self.g1 } else { self.g0 };
        if active == Charset::DecSpecial
            && let Some(glyph) = dec_special(c)
        {
            return glyph;
        }
        c
    }

    fn tab(&mut self) {
        let next = (self.cursor_x / 8 + 1) * 8;
        self.cursor_x = next.min(self.cols - 1);
        self.pending_wrap = false;
    }

    fn erase_in_display(&mut self, mode: u16) {
        let (top, bottom) = self.region();
        match mode {
            0 => {
                // Cursor to end of screen.
                let cy = self.cursor_y;
                self.erase_in_line(0);
                for row in &mut self.screen[cy + 1..=bottom] {
                    *row = Row::blank(self.cols);
                }
            }
            1 => {
                // Start of screen to cursor, inclusive.
                for row in &mut self.screen[top..self.cursor_y] {
                    *row = Row::blank(self.cols);
                }
                self.erase_in_line(1);
            }
            2 | 3 => {
                for row in &mut self.screen {
                    *row = Row::blank(self.cols);
                }
                // xterm moves the cursor home only on mode 3 history-clear
                // in some emulators; clearing does not move the cursor here.
            }
            _ => {}
        }
    }

    fn erase_in_line(&mut self, mode: u16) {
        let row = &mut self.screen[self.cursor_y];
        let (from, to) = match mode {
            0 => (self.cursor_x, self.cols),
            1 => (0, (self.cursor_x + 1).min(self.cols)),
            2 => (0, self.cols),
            _ => return,
        };
        for cell in &mut row.cells[from..to] {
            *cell = Cell::blank();
        }
        row.wrapped = false;
    }

    fn move_cursor(&mut self, x: usize, y: usize) {
        let (top, bottom) = self.region();
        self.cursor_x = x.min(self.cols - 1);
        self.cursor_y = if self.origin_mode { (top + y).min(bottom) } else { y.min(self.rows - 1) };
        self.pending_wrap = false;
    }
}

/// DEC special graphics, 0x60..=0x7e, the xterm.js reference table (the
/// VT100 line-drawing set; `q` is the full horizontal line, `s`/`u`/`v` the
/// partial-scan and tee glyphs `htop`-style progress bars draw with).
fn dec_special(c: char) -> Option<char> {
    Some(match c {
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        _ => return None,
    })
}

fn row_text(row: &Row) -> String {
    let mut text = String::new();
    for cell in &row.cells {
        if !cell.spacer {
            text.push(cell.ch);
        }
    }
    text.trim_end().to_string()
}

/// Test-visible row text (the pane's run builder derives from the same cells).
#[cfg(test)]
pub fn row_text_public_test(row: &Row) -> String {
    row_text(row)
}

/// Adapter implementing vte's `Perform` over the grid.
struct Performer<'a> {
    grid: &'a mut Grid,
}

impl Performer<'_> {
    fn param(&self, params: &vte::Params, idx: usize, default: u16) -> u16 {
        params.iter().nth(idx).and_then(|p| p.first().copied()).unwrap_or(default)
    }

    fn sgr(&mut self, params: &vte::Params) {
        let mut iter = params.iter().peekable();
        while let Some(p) = iter.next() {
            match p.first().copied().unwrap_or(0) {
                0 => {
                    self.grid.fg = Fg::Ink;
                    self.grid.bg = Bg::Transparent;
                    self.grid.attrs = Attrs::default();
                }
                1 => self.grid.attrs.bold = true,
                3 => self.grid.attrs.italic = true,
                4 => self.grid.attrs.underline = true,
                22 => {
                    self.grid.attrs.bold = false;
                }
                23 => self.grid.attrs.italic = false,
                24 => self.grid.attrs.underline = false,
                7 => self.grid.attrs.reverse = true,
                27 => self.grid.attrs.reverse = false,
                39 => self.grid.fg = Fg::Ink,
                49 => self.grid.bg = Bg::Transparent,
                code @ 30..=37 => self.grid.fg = Fg::Ansi(AnsiSlot::ALL[(code - 30) as usize]),
                code @ 90..=97 => self.grid.fg = Fg::Ansi(AnsiSlot::ALL[(code - 90 + 8) as usize]),
                code @ 40..=47 => self.grid.bg = Bg::Ansi(AnsiSlot::ALL[(code - 40) as usize]),
                code @ 100..=107 => self.grid.bg = Bg::Ansi(AnsiSlot::ALL[(code - 100 + 8) as usize]),
                38 => {
                    if let Some(slot) = self.extended_color(&mut iter) {
                        self.grid.fg = Fg::Ansi(slot);
                    }
                }
                48 => {
                    if let Some(slot) = self.extended_color(&mut iter) {
                        self.grid.bg = Bg::Ansi(slot);
                    }
                }
                _ => {}
            }
        }
    }

    /// 38/48 ; 5 ; n (256-color) and ; 2 ; r ; g ; b (truecolor), mapped to
    /// the nearest of the 16 palette slots: the pane renders only palette
    /// entries (D4), truecolor fidelity is out of scope.
    fn extended_color<'a, I>(&self, params: &mut std::iter::Peekable<I>) -> Option<AnsiSlot>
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
    fn scroll_region(&self, params: &vte::Params) -> Option<(usize, usize)> {
        let top = self.param(params, 0, 1).saturating_sub(1) as usize;
        let bottom = self.param(params, 1, self.grid.rows as u16).saturating_sub(1) as usize;
        if top < bottom && bottom < self.grid.rows { Some((top, bottom)) } else { None }
    }
}

impl vte::Perform for Performer<'_> {
    fn print(&mut self, c: char) {
        let c = self.grid.translate_char(c);
        let width = if c.width_cjk().map(|w| w > 1).unwrap_or(false) { 2 } else { 1 };
        // Wrap when the last print left the cursor past the edge, or when a
        // wide char does not fit in the remaining columns.
        if self.grid.pending_wrap || self.grid.cursor_x + width > self.grid.cols {
            self.grid.carriage_return();
            self.grid.linefeed();
        }
        let cell = Cell {
            ch: c,
            spacer: false,
            fg: self.grid.fg,
            bg: self.grid.bg,
            attrs: self.grid.attrs,
            link: self.grid.active_link,
        };
        let row = &mut self.grid.screen[self.grid.cursor_y];
        if self.grid.cursor_x < self.grid.cols {
            row.cells[self.grid.cursor_x] = cell;
            if width == 2 && self.grid.cursor_x + 1 < self.grid.cols {
                row.cells[self.grid.cursor_x + 1] = Cell { spacer: true, ..cell };
            }
        }
        self.grid.advance_after_print(width);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            b'\n' | 0x0B | 0x0C => self.grid.linefeed(),
            b'\r' => self.grid.carriage_return(),
            0x08 => self.grid.backspace(),
            b'\t' => self.grid.tab(),
            0x0E => self.grid.shift_out = true,  // SO: G1
            0x0F => self.grid.shift_out = false, // SI: G0
            0x07 => {}                           // BEL: no bell UI yet
            _ => {}
        }
    }

    fn hook(&mut self, _params: &vte::Params, _intermediates: &[u8], _ignore: bool, _action: char) {}
    fn esc_dispatch(&mut self, intermediates: &[u8], _ignore: bool, byte: u8) {
        // SCS: ESC ( <final> selects G0, ESC ) <final> selects G1. Only the
        // DEC special graphics final 0 is remapped; everything else is ASCII
        // (UK/other national sets pass through untranslated, boundary noted
        // in the module docs).
        if byte == b'0' {
            let charset = Charset::DecSpecial;
            match intermediates {
                [b'('] => self.grid.g0 = charset,
                [b')'] => self.grid.g1 = charset,
                _ => {}
            }
        } else if byte == b'B' {
            let charset = Charset::Ascii;
            match intermediates {
                [b'('] => self.grid.g0 = charset,
                [b')'] => self.grid.g1 = charset,
                _ => {}
            }
        }
    }

    fn csi_dispatch(&mut self, params: &vte::Params, _intermediates: &[u8], _ignore: bool, action: char) {
        let (top, bottom) = self.grid.region();
        // vte 0.15 drops the CSI `?` private marker, so SM/RM cannot be told
        // apart from DECSET/DECRST here. Every mode handled below (1/6/47/
        // 1047/1048/1049) is private-only in practice; public SM/RM modes
        // (4 IRM, 20 LNM) are unimplemented and fall through untouched.
        if action == 'h' || action == 'l' {
            let set = action == 'h';
            for p in params.iter() {
                match p.first().copied().unwrap_or(0) {
                    1 => self.grid.cursor_key_mode = set,
                    6 => {
                        self.grid.origin_mode = set;
                        self.grid.move_to_origin();
                    }
                    // 47/1047: alt screen without cursor save; 1049: with.
                    47 | 1047 => self.grid.set_alt_screen(set, false),
                    1048 => {
                        if set {
                            self.grid.save_cursor();
                        } else {
                            self.grid.restore_cursor();
                        }
                    }
                    1049 => self.grid.set_alt_screen(set, true),
                    _ => {}
                }
            }
            return;
        }
        match action {
            'A' => {
                let n = self.param(params, 0, 1).max(1) as usize;
                self.grid.cursor_y = self.grid.cursor_y.saturating_sub(n).max(top);
                self.grid.pending_wrap = false;
            }
            'B' => {
                let n = self.param(params, 0, 1).max(1) as usize;
                self.grid.cursor_y = (self.grid.cursor_y + n).min(bottom);
                self.grid.pending_wrap = false;
            }
            'C' => {
                let n = self.param(params, 0, 1).max(1) as usize;
                self.grid.cursor_x = (self.grid.cursor_x + n).min(self.grid.cols - 1);
                self.grid.pending_wrap = false;
            }
            'D' => {
                let n = self.param(params, 0, 1).max(1) as usize;
                self.grid.cursor_x = self.grid.cursor_x.saturating_sub(n);
                self.grid.pending_wrap = false;
            }
            'H' | 'f' => {
                let y = self.param(params, 0, 1).saturating_sub(1) as usize;
                let x = self.param(params, 1, 1).saturating_sub(1) as usize;
                self.grid.move_cursor(x, y);
            }
            'J' => self.grid.erase_in_display(self.param(params, 0, 0)),
            'K' => self.grid.erase_in_line(self.param(params, 0, 0)),
            'L' => {
                // Insert blank lines at the cursor, inside the margins.
                let n = (self.param(params, 0, 1) as usize).min(bottom - self.grid.cursor_y + 1);
                for _ in 0..n {
                    self.grid.screen.insert(self.grid.cursor_y, Row::blank(self.grid.cols));
                    // The line pushed past the bottom margin is dropped;
                    // rows below the region stay in place.
                    self.grid.screen.remove(bottom + 1);
                }
            }
            'M' => {
                // Delete lines at the cursor, inside the margins.
                let n = (self.param(params, 0, 1) as usize).min(bottom - self.grid.cursor_y + 1);
                for _ in 0..n {
                    self.grid.screen.remove(self.grid.cursor_y);
                    self.grid.screen.insert(bottom, Row::blank(self.grid.cols));
                }
            }
            'P' => {
                // Delete characters: cells shift left, blanks fill the end.
                let n = (self.param(params, 0, 1) as usize).min(self.grid.cols - self.grid.cursor_x);
                let row = &mut self.grid.screen[self.grid.cursor_y];
                for i in self.grid.cursor_x..self.grid.cols - n {
                    row.cells[i] = row.cells[i + n];
                }
                for cell in &mut row.cells[self.grid.cols - n..] {
                    *cell = Cell::blank();
                }
            }
            'S' => {
                let n = self.param(params, 0, 1) as usize;
                self.grid.scroll_up(n);
            }
            'm' => self.sgr(params),
            'r' => {
                // DECSTBM: set the margins and home the cursor (xterm moves
                // to the origin, which DECOM shifts to the top margin).
                if let Some((t, b)) = self.scroll_region(params) {
                    self.grid.scroll_top = t;
                    self.grid.scroll_bottom = b;
                    self.grid.move_to_origin();
                }
            }
            's' => self.grid.save_cursor(),
            'u' => self.grid.restore_cursor(),
            'd' => {
                // VPA: row absolute (DECOM-relative), column unchanged.
                let y = self.param(params, 0, 1).saturating_sub(1) as usize;
                let x = self.grid.cursor_x;
                self.grid.move_cursor(x, y);
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        match params.first() {
            // OSC 7: shell working directory. Parsed as UTF-8; ignored otherwise.
            Some(osc) if *osc == b"7" => {
                if let Some(url) = params.get(1) {
                    // file://host/path -> path (percent-decoding out of scope).
                    let text = String::from_utf8_lossy(url);
                    let path = text.trim_start_matches("file://").split_once('/').map(|(_, rest)| format!("/{rest}"));
                    self.grid.osc7_cwd = path;
                }
            }
            // OSC 52: a program that can't reach the clipboard (tmux over
            // ssh) asks the terminal to set it; writes only, 1 MiB cap,
            // read requests and cut buffers ignored (osc52.ts).
            Some(osc) if *osc == b"52" => {
                // vte splits the payload's own ';' into params; rejoin them
                // with the separators back (52;c;base64 -> "c;base64").
                let mut joined = Vec::new();
                for (i, p) in params[1..].iter().enumerate() {
                    if i > 0 {
                        joined.push(b';');
                    }
                    joined.extend_from_slice(p);
                }
                if let Some(text) = osc52_text(&joined) {
                    self.grid.osc52 = Some(text);
                }
            }
            // OSC 8: hyperlink open/close. `8;params;URI` opens (id param
            // not tracked, the URI is the identity), `8;` or `8;;` closes.
            // vte splits the payload's own ';' into params; rejoin after the
            // first two (the OSC 52 pattern below).
            Some(osc) if *osc == b"8" => {
                // params[1] holds the link params, the URI is params[2..]
                // rejoined; only params[1] present means an empty close.
                let uri = params.get(2..).map(|rest| {
                    let mut joined = Vec::new();
                    for (i, p) in rest.iter().enumerate() {
                        if i > 0 {
                            joined.push(b';');
                        }
                        joined.extend_from_slice(p);
                    }
                    joined
                });
                match uri {
                    Some(bytes) if !bytes.is_empty() => {
                        let text = String::from_utf8_lossy(&bytes).trim().to_string();
                        if !text.is_empty() {
                            self.grid.links.push(text);
                            self.grid.active_link = Some((self.grid.links.len() - 1) as u16);
                        }
                    }
                    _ => self.grid.active_link = None,
                }
            }
            // OSC 133: prompt marks (A/B/C/D command regions), OSC 0/2
            // title, Sixel images: ignored this round,
            // noted honestly in the module docs.
            _ => {}
        }
    }
}

/// OSC 52 payload -> the clipboard text, or none for a read request,
/// cut buffers, an invalid or oversized (>1 MiB) payload (osc52.ts).
/// Inline base64 decode, the only place the crate would need it.
fn osc52_text(data: &[u8]) -> Option<String> {
    let data = String::from_utf8_lossy(data);
    let text = data.trim();
    let (selections, payload) = text.split_once(';')?;
    let payload: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    // A read request would hand the clipboard to whatever runs in the
    // terminal; never answered (osc52.ts).
    if payload.is_empty() || payload == "?" {
        return None;
    }
    // s0 / c / p all map to the one clipboard; digits alone are cut
    // buffers, which the reference never answers (osc52.ts).
    if !selections.is_empty() && !selections.chars().any(|c| matches!(c, 'c' | 'p' | 's')) {
        return None;
    }
    let mut bytes = Vec::with_capacity(payload.len() / 4 * 3);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for ch in payload.chars() {
        if ch == '=' {
            break;
        }
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((acc >> bits) as u8);
        }
    }
    if bytes.len() > 1 << 20 {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Nearest palette slot for a 256-color index: the 16 base slots, then the
/// 6x6x6 cube and the greyscale ramp mapped to their nearest base.
fn nearest_ansi_256(n: u16) -> AnsiSlot {
    match n {
        0..=15 => AnsiSlot::ALL[n as usize],
        16..=231 => {
            // Cube: xterm's channel ladder 0,95,135,175,215,255 per 0-5 level.
            let i = n - 16;
            let level = |v: u16| [0.0, 95.0, 135.0, 175.0, 215.0, 255.0][v as usize] / 255.0;
            nearest_ansi_rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        _ => {
            // Greyscale ramp 232-255: 8..=238 over 26 steps.
            let g = (n - 232) as f32 / 23.0;
            nearest_ansi_grey(g)
        }
    }
}

fn nearest_ansi_rgb(r: f32, g: f32, b: f32) -> AnsiSlot {
    // Bright vs normal by the strongest channel, hue by the dominant channel.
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

fn nearest_ansi_grey(g: f32) -> AnsiSlot {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_feed(grid: &mut Grid, s: &str) {
        grid.feed(s.as_bytes());
    }

    #[test]
    fn prints_text_and_tracks_the_cursor() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "hi");
        assert_eq!(grid.text_of(0), "hi");
        assert_eq!(grid.cursor(), (2, 0));
    }

    #[test]
    fn newline_cr_and_backspace() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "hi\r\nworld");
        assert_eq!(grid.text_of(0), "hi");
        assert_eq!(grid.text_of(1), "world");
        assert_eq!(grid.cursor(), (5, 1));
        grid_feed(&mut grid, "\u{8}");
        assert_eq!(grid.cursor(), (4, 1));
        grid_feed(&mut grid, "d");
        assert_eq!(grid.text_of(1), "world", "backspace moves the cursor, typing overwrites");
    }

    #[test]
    fn lone_lf_keeps_the_column() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "ab\n");
        assert_eq!(grid.text_of(1), "");
        assert_eq!(grid.cursor(), (2, 1), "LF alone moves only the row");
    }

    #[test]
    fn tab_advances_to_the_next_multiple_of_8() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "x\t");
        assert_eq!(grid.cursor(), (8, 0));
        grid_feed(&mut grid, "\t");
        assert_eq!(grid.cursor(), (16, 0));
        grid_feed(&mut grid, "\t");
        assert_eq!(grid.cursor(), (19, 0), "the last tab clamps to the last column");
    }

    #[test]
    fn sgr_colors_map_to_palette_slots() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "\x1b[31mred\x1b[0;1;44mbold on blue");
        assert_eq!(grid.viewport_rows()[0].cells[0].fg, Fg::Ansi(AnsiSlot::Red));
        let after = &grid.viewport_rows()[0].cells[3];
        assert!(after.attrs.bold);
        assert_eq!(after.bg, Bg::Ansi(AnsiSlot::Blue));
        assert_eq!(after.fg, Fg::Ink, "SGR 0 reset before 1;44");
    }

    #[test]
    fn wide_cjk_occupies_two_cells() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "你");
        let row = &grid.viewport_rows()[0];
        assert_eq!(row.cells[0].ch, '你');
        assert!(row.cells[1].spacer);
        assert_eq!(grid.cursor(), (2, 0));
        assert_eq!(grid.text_of(0), "你");
    }

    #[test]
    fn wide_char_at_the_last_column_wraps() {
        let mut grid = Grid::new(3, 5);
        grid_feed(&mut grid, "ab\u{4f60}");
        // ab fill cols 0-1; the wide char needs two cells but only one is
        // left, so it wraps whole to the next line.
        assert_eq!(grid.text_of(0), "ab");
        assert_eq!(grid.text_of(1), "\u{4f60}");
    }

    #[test]
    fn erase_in_line_modes() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "0123456789\r\x1b[5C\x1b[0K");
        // Mode 0 (default): from the cursor (col 5) to the end.
        assert_eq!(grid.text_of(0), "01234");
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "0123456789\x1b[1;5H\x1b[1K");
        // Mode 1: start to cursor inclusive (cols 0-4 erased to blanks).
        assert_eq!(grid.text_of(0), "     56789");
    }

    #[test]
    fn clear_screen_leaves_the_cursor() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "hello\r\x1b[2J");
        assert_eq!(grid.text_of(0), "");
        assert_eq!(grid.cursor(), (0, 0));
    }

    #[test]
    fn cursor_moves_clamp_to_the_grid() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "\x1b[99;99H");
        assert_eq!(grid.cursor(), (9, 4));
        grid_feed(&mut grid, "\x1b[H");
        assert_eq!(grid.cursor(), (0, 0));
        grid_feed(&mut grid, "\x1b[3;5HX");
        assert_eq!(grid.cursor(), (5, 2));
        assert_eq!(grid.text_of(2), "    X");
    }

    #[test]
    fn scrolling_pushes_rows_into_scrollback_and_views_stack() {
        let mut grid = Grid::new(10, 3);
        for i in 0..5 {
            grid_feed(&mut grid, &format!("line{i}\r\n"));
        }
        // Five lines, each followed by \r\n: the final linefeed after line4
        // scrolls too, so lines 0-2 are in scrollback, line4 on screen.
        assert_eq!(grid.scrollback_len(), 3, "three lines scrolled off a 3-row screen");
        assert_eq!(grid.text_of(0), "line0");
        assert_eq!(grid.text_of(1), "line1");
        assert_eq!(grid.text_of(2), "line2");
        assert_eq!(grid.text_of(3), "line3");
        assert_eq!(grid.text_of(4), "line4");
        assert_eq!(grid.text_of(5), "", "the blank row scrolled in after line4");
        assert_eq!(grid.total_rows(), 6);
    }

    #[test]
    fn scrollback_is_capped() {
        let mut grid = Grid::new(10, 2);
        // Feed more than the cap's lines in one bash to keep the test fast.
        let mut data = String::new();
        for i in 0..(SCROLLBACK_CAP + 50) {
            data.push_str(&format!("l{i}\r\n"));
        }
        grid_feed(&mut grid, &data);
        assert_eq!(grid.scrollback_len(), SCROLLBACK_CAP);
    }

    #[test]
    fn resize_keeps_content_and_clamps_the_cursor() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "hello\r\nworld");
        grid.resize(8, 3);
        assert_eq!(grid.cursor(), (5, 1));
        assert_eq!(grid.viewport_rows()[0].cells.len(), 8);
    }

    #[test]
    fn osc7_sets_the_cwd() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "\x1b]7;file://host/Users/me/project\x07");
        assert_eq!(grid.osc7_cwd(), Some("/Users/me/project"));
    }

    #[test]
    fn osc52_writes_only_and_133_stays_dropped() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "\x1b]52;c;aGVsbG8=\x07\x1b]133;A\x07ok");
        assert_eq!(grid.text_of(0), "ok", "unknown OSC does not corrupt the grid");
        assert_eq!(grid.take_osc52(), Some("hello".to_string()));
        assert_eq!(grid.take_osc52(), None, "taken once");
    }

    #[test]
    fn osc52_read_requests_and_cut_buffers_are_never_answered() {
        let mut grid = Grid::new(20, 5);
        // Reads (?) would hand the clipboard to the program; 4-7 are cut
        // buffers (osc52.ts).
        grid_feed(&mut grid, "\x1b]52;c;?\x07\x1b]52;4;aGVsbG8=\x07");
        assert_eq!(grid.take_osc52(), None);
    }

    #[test]
    fn osc52_rejects_invalid_and_oversized_payloads() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "\x1b]52;c;aGV!sbG8=\x07");
        assert_eq!(grid.take_osc52(), None, "bad base64");
        // >1 MiB decoded: ~349525 chars of / (all-zero bits, 3/4 ratio).
        let huge = "/".repeat(349526);
        grid_feed(&mut grid, &format!("\x1b]52;c;{huge}\x07"));
        assert_eq!(grid.take_osc52(), None, "over the osc52.ts cap");
    }

    #[test]
    fn prompt_then_echo_looks_like_zsh_output() {
        let mut grid = Grid::new(40, 5);
        grid_feed(
            &mut grid,
            "\x1b]133;A\x07\x1b[32m➜\x1b[0m  project git:(\x1b[31mmain\x1b[0m) \x1b]7;file://x/p\x07\r\n",
        );
        grid_feed(&mut grid, "hi\r\nhi\r\n");
        assert!(grid.text_of(0).contains("➜"));
        assert_eq!(grid.text_of(1), "hi");
        let row = &grid.viewport_rows()[0];
        assert_eq!(row.cells[0].fg, Fg::Ansi(AnsiSlot::Green));
        assert_eq!(grid.osc7_cwd(), Some("/p"));
    }

    #[test]
    fn extended_256_and_truecolor_map_to_nearest_slot() {
        let mut grid = Grid::new(20, 5);
        grid_feed(&mut grid, "\x1b[38;5;196mX\x1b[38;2;0;255;0mY");
        assert_eq!(grid.viewport_rows()[0].cells[0].fg, Fg::Ansi(AnsiSlot::BrightRed));
        assert_eq!(grid.viewport_rows()[0].cells[1].fg, Fg::Ansi(AnsiSlot::BrightGreen));
    }

    #[test]
    fn alt_screen_1049_restores_content_and_cursor() {
        let mut grid = Grid::new(10, 3);
        grid_feed(&mut grid, "main\r\nmore");
        assert_eq!(grid.cursor(), (4, 1));
        grid_feed(&mut grid, "\x1b[?1049h");
        // Blank alternate screen, cursor saved and home.
        assert_eq!(grid.text_of(0), "");
        assert_eq!(grid.text_of(1), "");
        assert_eq!(grid.cursor(), (0, 0));
        grid_feed(&mut grid, "vim");
        assert_eq!(grid.text_of(0), "vim");
        // Scrolling inside the alt screen never appends scrollback.
        grid_feed(&mut grid, "\r\n\r\n\r\n");
        assert_eq!(grid.scrollback_len(), 0, "alt screen pauses scrollback");
        assert_eq!(grid.clamp_scroll(5.0), 0.0, "no history to scroll in alt screen");
        grid_feed(&mut grid, "\x1b[?1049l");
        // Main grid and the saved cursor come back exactly.
        assert_eq!(grid.text_of(0), "main");
        assert_eq!(grid.text_of(1), "more");
        assert_eq!(grid.cursor(), (4, 1));
    }

    #[test]
    fn alt_screen_47_and_1047_alias_the_same_buffer() {
        let mut grid = Grid::new(10, 2);
        grid_feed(&mut grid, "main");
        grid_feed(&mut grid, "\x1b[?47h");
        assert_eq!(grid.text_of(0), "", "47 enters a blank alt screen");
        grid_feed(&mut grid, "alt");
        // 1047l leaves: same restore path as 1049 without the cursor dance.
        grid_feed(&mut grid, "\x1b[?1047l");
        assert_eq!(grid.text_of(0), "main");
    }

    #[test]
    fn decstbm_region_scroll_leaves_outside_rows_untouched() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "header\r\nrow1\r\nrow2\r\nrow3\r\nfooter");
        // Margins rows 2..4 (1-based 2..=4), cursor homes.
        grid_feed(&mut grid, "\x1b[2;4r");
        assert_eq!(grid.cursor(), (0, 0));
        grid_feed(&mut grid, "\x1b[4;1H\x1b[2Knew\r\n");
        // The linefeed at the bottom margin scrolls the region, not the screen.
        assert_eq!(grid.text_of(0), "header", "outside the region, untouched");
        assert_eq!(grid.text_of(1), "row2");
        assert_eq!(grid.text_of(2), "new");
        assert_eq!(grid.text_of(3), "");
        assert_eq!(grid.text_of(4), "footer", "outside the region, untouched");
        // Nothing scrolled into history: the region does not start at row 0.
        assert_eq!(grid.scrollback_len(), 0);
    }

    #[test]
    fn decstbm_il_dl_stay_inside_the_region() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "a\r\nb\r\nc\r\nd\r\ne");
        grid_feed(&mut grid, "\x1b[2;4r");
        grid_feed(&mut grid, "\x1b[2;1H\x1b[1L");
        // One blank line inserted at row 1 pushes b,c down; d is pushed past
        // the bottom margin and lost, e outside the region stays put.
        assert_eq!(grid.text_of(1), "");
        assert_eq!(grid.text_of(2), "b");
        assert_eq!(grid.text_of(3), "c");
        assert_eq!(grid.text_of(4), "e");
        grid_feed(&mut grid, "\x1b[2;1H\x1b[1M");
        // Deleting the blank line pulls b,c back up and blanks the bottom row
        // of the region; d stays gone, e outside is untouched.
        assert_eq!(grid.text_of(1), "b");
        assert_eq!(grid.text_of(2), "c");
        assert_eq!(grid.text_of(3), "");
        assert_eq!(grid.text_of(4), "e");
    }

    #[test]
    fn decom_addresses_relative_to_the_top_margin() {
        let mut grid = Grid::new(10, 5);
        grid_feed(&mut grid, "\x1b[2;4r\x1b[?6h");
        // Origin mode homes into the top margin.
        assert_eq!(grid.cursor(), (0, 1));
        // CUP row 1 means the region's first row.
        grid_feed(&mut grid, "\x1b[1;3HX");
        assert_eq!(grid.cursor(), (3, 1));
        assert_eq!(grid.text_of(1), "  X");
        // Row addressing clamps to the bottom margin, not the screen; Y
        // prints there and advances the column.
        grid_feed(&mut grid, "\x1b[99;1HY");
        assert_eq!(grid.cursor(), (1, 3));
        // Leaving origin mode restores absolute addressing.
        grid_feed(&mut grid, "\x1b[?6l\x1b[1;1H");
        assert_eq!(grid.cursor(), (0, 0));
    }

    #[test]
    fn decckm_toggles_the_mode_flag() {
        let mut grid = Grid::new(10, 3);
        assert!(!grid.cursor_key_mode());
        grid_feed(&mut grid, "\x1b[?1h");
        assert!(grid.cursor_key_mode(), "less/vim set CSI ?1h");
        grid_feed(&mut grid, "\x1b[?1l");
        assert!(!grid.cursor_key_mode());
    }

    #[test]
    fn osc8_stamps_cells_and_close_clears() {
        let mut grid = Grid::new(40, 5);
        // Open, print, close, print: only the wrapped text carries the id.
        grid_feed(&mut grid, "\x1b]8;;https://example.com\x07Example\x1b]8;;\x07 plain");
        let row = &grid.viewport_rows()[0];
        for (i, cell) in row.cells.iter().enumerate().take(7) {
            assert_eq!(cell.link, Some(0), "cell {i} inside the link span");
            assert_eq!(grid.link_uri(0), Some("https://example.com"));
        }
        assert_eq!(row.cells[8].link, None, "after the close");
    }

    #[test]
    fn osc8_empty_close_and_st_terminator() {
        let mut grid = Grid::new(40, 5);
        // `8;` (no URI field) closes; ST-terminated open parses the same.
        grid_feed(&mut grid, "\x1b]8;;https://a.example\x1b\\A\x1b]8;\x07B");
        let row = &grid.viewport_rows()[0];
        assert_eq!(row.cells[0].link, Some(0));
        assert_eq!(row.cells[1].link, None, "`8;` with no third field closes");
    }

    #[test]
    fn osc8_survives_scrollback_and_alt_screen_stays_live() {
        let mut grid = Grid::new(10, 2);
        grid_feed(&mut grid, "\x1b]8;;https://scroll.example\x07link\x1b]8;;\x07\r\n");
        for _ in 0..3 {
            grid_feed(&mut grid, "filler\r\n");
        }
        let scrolled = grid.row(0).expect("row in scrollback");
        assert_eq!(scrolled.cells[0].link, Some(0), "rows carry links wholesale into history");
        assert_eq!(grid.link_uri(0), Some("https://scroll.example"));
        // OSC 8 stays live in the alternate screen (xterm keeps it there).
        grid_feed(&mut grid, "\x1b[?1049h");
        grid_feed(&mut grid, "\x1b]8;;https://alt.example\x07alt\x1b]8;;\x07");
        assert_eq!(grid.viewport_rows()[0].cells[0].link, Some(1));
        assert_eq!(grid.link_uri(1), Some("https://alt.example"));
    }

    #[test]
    fn dec_special_graphics_draw_boxes_and_bars() {
        let mut grid = Grid::new(20, 5);
        // ESC ( 0 selects DEC special graphics in G0, the vttest path.
        grid_feed(&mut grid, "\x1b(0lqk");
        assert_eq!(grid.text_of(0), "┌─┐", "lqk: box top-left, line, top-right");
        // ESC ( B back to ASCII, on the next row.
        grid_feed(&mut grid, "\x1b(B\r\nlqk");
        assert_eq!(grid.text_of(1), "lqk");
    }

    #[test]
    fn scs_g1_via_shift_in_out() {
        let mut grid = Grid::new(20, 5);
        // ESC ) 0 loads G1, SO (0x0E) shifts to it, SI (0x0F) back to G0.
        grid_feed(&mut grid, "\x1b)0\x0eqqq\x0fq");
        assert_eq!(grid.text_of(0), "───q");
    }
}
