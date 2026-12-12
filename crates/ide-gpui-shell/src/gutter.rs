//! Gutter diagnostic marks: the per-line colored marks the editor pane's
//! gutter shows for a file's diagnostics. React reference:
//! src/editor/lsp/diagnostics.ts (MARK_COLOR:180, diagnosticMarks:192,
//! SEVERITY_RANK:137 - errors on top, hints uncolored).
//!
//! Module-first this round: model + render built and tested; the editor pane
//! wires it through the kit editor's line decorations
//! (`GutterLineDecorations`, the provider the pane registers when its document
//! loads) with the marks from [`GutterMark::from_diagnostics`].

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{Styled, div, px};
use ide_core::{Diagnostic, Severity};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Mark height, the problems row's compact rhythm; the mark is a short
/// colored band on the line's gutter row, not a dot.
const MARK_HEIGHT: f32 = 4.0;

/// The gutter line height the pane's gutter uses; marks center in it.
const GUTTER_ROW_HEIGHT: f32 = 28.0;

/// The whole-row band's alpha share of the mark color: a quiet tint, not the
/// loud solid the gutter icon carries (the reference's line background is a
/// subdued wash under the text).
const MARK_BAND_ALPHA: f32 = 0.25;

/// One line's diagnostic mark: the line (1-based, the gutter's numbering) and
/// the severity the reference ranks (diagnostics.ts SEVERITY_RANK: error 0,
/// warning 1, info 2, hint 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GutterMark {
    /// 1-based, the number the gutter shows.
    pub line: u32,
    pub severity: Severity,
}

impl GutterMark {
    /// The 0-based buffer row the kit editor's line decorations are keyed on
    /// (the same number, minus the gutter's 1-based offset).
    pub fn row(&self) -> usize {
        (self.line - 1) as usize
    }
    /// The marks for a file's diagnostics: one per line that has any, the
    /// line's highest severity wins (the reference's errors-on-top priority,
    /// diagnosticMarks' `3 - SEVERITY_RANK`), ordered by line.
    pub fn from_diagnostics(diagnostics: &[Diagnostic]) -> Vec<GutterMark> {
        let mut best: Vec<Option<(u32, Severity)>> = Vec::new();
        for diagnostic in diagnostics {
            // 0-based IPC line -> the 1-based gutter number.
            let line = diagnostic.range.start.line + 1;
            let rank = |s: Severity| match s {
                Severity::Error => 0,
                Severity::Warning => 1,
                Severity::Info => 2,
                Severity::Hint => 3,
            };
            let index = (line - 1) as usize;
            if best.len() <= index {
                best.resize(index + 1, None);
            }
            let slot = &mut best[index];
            match *slot {
                None => *slot = Some((line, diagnostic.severity)),
                Some((_, severity)) if rank(diagnostic.severity) < rank(severity) => {
                    *slot = Some((line, diagnostic.severity));
                }
                _ => {}
            }
        }
        best.into_iter().flatten().map(|(line, severity)| GutterMark { line, severity }).collect()
    }
}

/// The mark's color, the reference's MARK_COLOR rule (diagnostics.ts:180):
/// danger, warning, then info; hints carry no color and draw no mark, like
/// the reference skipping severities missing from MARK_COLOR.
pub fn mark_color(theme: &IslandsTheme, severity: Severity) -> Option<gpui_kit::gpui::Hsla> {
    match severity {
        Severity::Error => Some(theme.danger()),
        Severity::Warning => Some(theme.warning()),
        Severity::Info => Some(theme.palette.accent),
        Severity::Hint => None,
    }
}

/// The mark's icon in the gutter's icon column, one lucide glyph per
/// severity from the kit's asset catalog. Same skip rule as
/// [`mark_color`]: hints carry no mark at all (diagnostics.ts:180).
pub fn mark_icon(severity: Severity) -> Option<&'static str> {
    match severity {
        Severity::Error => Some("icons/circle-x.svg"),
        Severity::Warning => Some("icons/circle-alert.svg"),
        Severity::Info => Some("icons/info.svg"),
        Severity::Hint => None,
    }
}

/// The mark's whole-row band color: the same severity token as
/// [`mark_color`] at a low alpha, so the tint reads as a wash instead of a
/// highlight. `None` when the severity draws no mark (hints).
pub fn mark_band_color(theme: &IslandsTheme, severity: Severity) -> Option<gpui_kit::gpui::Hsla> {
    let mut color = mark_color(theme, severity)?;
    color.a *= MARK_BAND_ALPHA;
    Some(color)
}

/// One mark as a kit line decoration: the whole-row tint band plus the
/// severity icon in the gutter's icon column. Hints return `None`, the
/// reference draws nothing for them.
pub fn line_decoration(theme: &IslandsTheme, mark: &GutterMark) -> Option<LineDecoration> {
    let color = mark_color(theme, mark.severity)?;
    let mut decoration = LineDecoration::new(mark.row()).with_background(mark_band_color(theme, mark.severity)?);
    if let Some(icon) = mark_icon(mark.severity) {
        decoration = decoration.with_gutter_icon(icon, color);
    }
    Some(decoration)
}

/// One breakpoint dot as a kit line decoration: the marker in the gutter's
/// icon column, no row band (breakpointGutter.ts paints only the marker
/// class). Colour by look: Normal/Verified the danger red (the reference's
/// breakpoint red), Disabled/Muted the muted grey, Conditional the dashed
/// accent circle, Log the diamond, Unverified the dashed muted circle.
pub fn breakpoint_line_decoration(
    theme: &IslandsTheme,
    mark: &crate::debugger::breakpoints::BreakpointMark,
) -> LineDecoration {
    use crate::debugger::breakpoints::BreakpointLook;
    let (icon, color) = match mark.look {
        BreakpointLook::Normal | BreakpointLook::Verified => ("icons/circle-dot.svg", theme.danger()),
        BreakpointLook::Disabled | BreakpointLook::Muted => ("icons/circle-off.svg", theme.palette.fg_muted),
        BreakpointLook::Conditional => ("icons/circle-dot-dashed.svg", theme.palette.accent),
        BreakpointLook::Log => ("icons/diamond.svg", theme.palette.accent),
        BreakpointLook::Unverified => ("icons/circle-dot-dashed.svg", theme.palette.fg_muted),
    };
    LineDecoration::new((mark.line - 1) as usize).with_gutter_icon(icon, color)
}

/// The breakpoint provider: same shape as GutterLineDecorations but over
/// the breakpoint marks vector. has_gutter_icons true so the gutter
/// reserves the icon column; the marker only paints on marked rows.
pub struct BreakpointLineDecorations {
    marks: Rc<RefCell<Vec<crate::debugger::breakpoints::BreakpointMark>>>,
}

impl BreakpointLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<crate::debugger::breakpoints::BreakpointMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for BreakpointLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let marks = self.marks.borrow();
        marks
            .iter()
            .filter(|mark| rows.contains(&((mark.line - 1) as usize)))
            .map(|mark| breakpoint_line_decoration(theme, mark))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One bookmark as a kit line decoration (bookmarks/gutter.ts's marker,
/// BookmarkMarker.toDOM :29-44): the bookmark glyph in the gutter's icon
/// column for a plain bookmark, the mnemonic's digit/letter glyph for a
/// mnemonic one. The accent token matches the reference's --accent bookmark;
/// the mnemonic glyph's asset is minted in main.rs
/// (BookmarkMnemonicAssets), the border/box chrome of the TS chip rides the
/// accent tint like the plain icon (the gutter column paints one tint).
pub fn bookmark_line_decoration(theme: &IslandsTheme, mark: &crate::bookmarks::Bookmark) -> LineDecoration {
    match &mark.mnemonic {
        // gutter.ts:31-35: the mnemonic char in place of the icon.
        Some(mnemonic) => LineDecoration::new(mark.line as usize)
            .with_gutter_icon(bookmark_mnemonic_icon_path(mnemonic), theme.palette.accent),
        None => LineDecoration::new(mark.line as usize).with_gutter_icon("icons/bookmark.svg", theme.palette.accent),
    }
}

/// The asset path of `mnemonic`'s glyph (BookmarkMnemonicAssets serves it):
/// one per character of store.ts MNEMONICS.
pub fn bookmark_mnemonic_icon_path(mnemonic: &str) -> String {
    format!("icons/bookmark-mnemonic/{mnemonic}.svg")
}

/// The gutter's mnemonic glyphs (gutter.ts:29-35, the
/// .cm-openidea-bookmarkMnemonic chip :216-229): the kit's gutter column
/// paints alpha-masked SVGs tinted one color (gpui-base element.rs's
/// paint_svg), so the chip's chrome collapses to the glyph itself, the
/// accent tint carrying both TS's border and text. Wraps the app's icon
/// source; unknown paths fall through to it.
pub struct BookmarkMnemonicAssets<S> {
    inner: S,
}

impl<S: gpui_kit::gpui::AssetSource> BookmarkMnemonicAssets<S> {
    pub fn new(inner: S) -> Self {
        Self { inner }
    }

    /// The chip's SVG: the mnemonic character as the mask (gutter.ts:32's
    /// textContent, 9px bold UI font :216-229, here 16px scaled down by the
    /// column's icon size).
    fn glyph(mnemonic: char) -> Option<Vec<u8>> {
        let escaped: String = mnemonic.to_string().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\">\
<text x=\"8\" y=\"12.5\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"12\" font-weight=\"600\" fill=\"#000\">{escaped}</text></svg>"
        )
        .into_bytes()
        .into()
    }
}

impl<S: gpui_kit::gpui::AssetSource> gpui_kit::gpui::AssetSource for BookmarkMnemonicAssets<S> {
    fn load(&self, path: &str) -> gpui_kit::gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix("icons/bookmark-mnemonic/")
            && let Some(stem) = name.strip_suffix(".svg")
            && let Some(mnemonic) = stem.chars().next()
            && crate::bookmarks::is_mnemonic(stem)
        {
            return Ok(Self::glyph(mnemonic).map(std::borrow::Cow::Owned));
        }
        // The Spring AOP gutter icons (icons.tsx gutter-spring-aop-*), the
        // shell's own SVGs the kit catalog has no copy of.
        if let Some(bytes) = crate::editor::spring_aop::aop_icon_bytes(path) {
            return Ok(Some(std::borrow::Cow::Borrowed(bytes)));
        }
        self.inner.load(path)
    }

    fn list(&self, path: &str) -> gpui_kit::gpui::Result<Vec<gpui_kit::gpui::SharedString>> {
        self.inner.list(path)
    }
}

/// The bookmark provider: same shape as the breakpoint one, over the
/// shell's bookmark list filtered to the pane's file (the store is global,
/// the marks are per-file, bookmarks/gutter.ts fileBookmarks).
pub struct BookmarkLineDecorations {
    marks: Rc<RefCell<Vec<crate::bookmarks::Bookmark>>>,
}

impl BookmarkLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<crate::bookmarks::Bookmark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for BookmarkLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let marks = self.marks.borrow();
        marks
            .iter()
            .filter(|mark| rows.contains(&(mark.line as usize)))
            .map(|mark| bookmark_line_decoration(theme, mark))
            .collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// The pane's gutter provider: the editor asks it every frame for the visible
/// rows, it answers from the shared marks snapshot. Icon column on: the kit
/// reserves the column for every row so the gutter keeps its width while
/// marked rows scroll in and out (line_decorations.rs has_gutter_icons).
pub struct GutterLineDecorations {
    marks: Rc<RefCell<Vec<GutterMark>>>,
}

impl GutterLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<GutterMark>>>) -> Self {
        Self { marks }
    }

    /// The decorations for `rows` straight from the marks snapshot, painted
    /// with the live global theme. The trait impl is a one-line pass-through
    /// so the row filter stays testable without a GPUI app.
    pub fn visible_decorations(&self, rows: Range<usize>, theme: &IslandsTheme) -> Vec<LineDecoration> {
        let marks = self.marks.borrow();
        marks.iter().filter(|mark| rows.contains(&mark.row())).filter_map(|mark| line_decoration(theme, mark)).collect()
    }
}

impl LineDecorationProvider for GutterLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        self.visible_decorations(rows, ide_gpui::platform::theme::theme(cx))
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One gutter row's element for a mark: the colored band centered in the
/// line's gutter row. No mark (or a hint, which has no color) renders
/// nothing.
pub fn gutter_mark_row(theme: &IslandsTheme, mark: &GutterMark) -> Option<impl IntoElement> {
    let color = mark_color(theme, mark.severity)?;
    let row = div()
        .id(format!("gutter-mark-{}", mark.line))
        .h(px(GUTTER_ROW_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .child(
            // diagnostics.ts MARK_COLOR has no corner rounding: the band is a
            // straight 4px strip, not a pill.
            div().id(format!("gutter-mark-band-{}", mark.line)).h(px(MARK_HEIGHT)).w_full().bg(color),
        )
        // The line number stays the accessible content of the gutter row.
        .child(Label::new(mark.line.to_string()).invisible());
    Some(row)
}

/// The marks' gutter column: one row per marked line, gaps for unmarked
/// lines collapse because the pane lays rows by line; this helper renders
/// only the marked lines, dense, for the lane's later pane wiring to
/// interleave with its line-number rows.
pub fn render_gutter_marks(theme: &IslandsTheme, marks: &[GutterMark]) -> impl IntoElement {
    div().id("gutter-marks").flex().flex_col().children(marks.iter().filter_map(|mark| gutter_mark_row(theme, mark)))
}

/// The npm-script gutter provider: same shape as the breakpoint one, over
/// the script marks the pane re-parses after each edit (package.json only).
pub struct NpmScriptLineDecorations {
    marks: Rc<RefCell<Vec<NpmScriptMark>>>,
}

impl NpmScriptLineDecorations {
    pub fn new(marks: Rc<RefCell<Vec<NpmScriptMark>>>) -> Self {
        Self { marks }
    }
}

impl LineDecorationProvider for NpmScriptLineDecorations {
    fn line_decorations(&self, rows: Range<usize>, cx: &gpui_kit::App) -> Vec<LineDecoration> {
        let theme = ide_gpui::platform::theme::theme(cx);
        let marks = self.marks.borrow();
        marks.iter().filter(|mark| rows.contains(&mark.row)).map(|mark| npm_script_decoration(theme, mark)).collect()
    }

    fn has_gutter_icons(&self) -> bool {
        true
    }
}

/// One `scripts` entry of package.json text: the script name and its 0-based
/// line (npmGutter.ts ScriptEntry; the parser is the objectEntries port).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpmScriptMark {
    pub name: String,
    /// 0-based buffer row, the line the `"name":` key starts on.
    pub row: usize,
}

impl NpmScriptMark {
    /// The pure half of the decoration: the run glyph on the script's row.
    pub fn decoration(&self, theme: &IslandsTheme) -> LineDecoration {
        LineDecoration::new(self.row).with_gutter_icon("icons/circle-play.svg", theme.success())
    }
}

/// The top-level `scripts` entries of package.json text, in document order
/// (npmGutter.ts objectEntries:34-176). A small JSON scanner: values may
/// contain braces, colons and escapes; entries parsed so far survive
/// malformed text, so a trailing comma keeps earlier ones visible.
pub fn npm_script_entries(text: &str) -> Vec<NpmScriptMark> {
    object_entries(text, "scripts").into_iter().map(|(name, line)| NpmScriptMark { name, row: line }).collect()
}

/// The top-level string values the gutter's detection helpers read from
/// package.json text: `name` and `packageManager` (npmGutter.ts safeParse
/// reads the same two). A missing or non-string value reads as absent.
fn json_string_field(text: &str, key: &str) -> Option<String> {
    let mut scanner = Scanner::new(text);
    let found = (|| -> Result<Option<String>, ()> {
        scanner.ws()?;
        if !scanner.eat('{') {
            return Ok(None);
        }
        scanner.ws()?;
        if scanner.eat('}') {
            return Ok(None);
        }
        loop {
            scanner.ws()?;
            let k = scanner.str()?;
            scanner.ws()?;
            if !scanner.eat(':') {
                return Ok(None);
            }
            scanner.ws()?;
            if k == key && scanner.peek() == Some('"') {
                return Ok(Some(scanner.str()?));
            }
            scanner.value()?;
            scanner.ws()?;
            if scanner.eat(',') {
                continue;
            }
            break;
        }
        Ok(None)
    })();
    found.unwrap_or(None)
}

/// The `name` field of package.json text (scriptConfigIds' pkgName input).
pub fn package_name(text: &str) -> Option<String> {
    json_string_field(text, "name")
}

/// The `packageManager` field's manager half, before the `@version` suffix
/// (npmGutter.ts `pkg.packageManager.split("@")[0]`).
fn package_manager_field(text: &str) -> Option<String> {
    json_string_field(text, "packageManager")
        .map(|pm| pm.split('@').next().unwrap_or_default().to_string())
        .filter(|pm| !pm.is_empty())
}

/// The managers the node ecosystem knows (npmGutter.ts PACKAGE_MANAGERS).
const PACKAGE_MANAGERS: [&str; 4] = ["npm", "pnpm", "yarn", "bun"];

/// scriptPackageManager (npmGutter.ts): the configured setting wins, then
/// the package's `packageManager` field, then the lockfile on disk, npm
/// otherwise. `configured` is languages.node.packageManager ("" = unset);
/// `pkg` is the package.json text the gutter already parses.
pub fn script_package_manager(pkg: Option<&str>, lockfiles: &[&str], configured: &str) -> String {
    if PACKAGE_MANAGERS.contains(&configured) {
        return configured.to_string();
    }
    if let Some(pm) = pkg.and_then(package_manager_field)
        && PACKAGE_MANAGERS.contains(&pm.as_str())
    {
        return pm;
    }
    if lockfiles.contains(&"pnpm-lock.yaml") {
        "pnpm".into()
    } else if lockfiles.contains(&"yarn.lock") {
        "yarn".into()
    } else if lockfiles.contains(&"bun.lock") || lockfiles.contains(&"bun.lockb") {
        "bun".into()
    } else {
        "npm".into()
    }
}

/// normCwd (npmGutter.ts): the cwd the configs hold, with `./` and trailing
/// slashes gone, `""` for a root cwd.
fn norm_cwd(cwd: Option<&ide_core::IpcPath>) -> String {
    let raw = cwd.map(|p| p.display().to_string()).unwrap_or_default();
    let trimmed = raw.strip_prefix("./").unwrap_or(&raw);
    trimmed.trim_end_matches('/').to_string()
}

/// scriptConfigIds (npmGutter.ts): the backend ids a script's config may
/// carry - the root package's, the member's by its `name`, by its directory.
pub fn script_config_ids(name: &str, pkg_name: Option<&str>, dir: &str) -> Vec<String> {
    let mut ids = vec![format!("npm:{name}")];
    if let Some(pkg_name) = pkg_name {
        ids.push(format!("npm:{pkg_name}:{name}"));
    }
    if !dir.is_empty() {
        ids.push(format!("npm:{dir}:{name}"));
    }
    ids
}

/// scriptConfigFor (npmGutter.ts): the project's config for the script in
/// the package at `dir` - a detected id first, then an `npm run <name>`
/// args match in the same working directory. `None` = no match, the caller
/// starts a temporary config.
pub fn script_config_for(
    configs: &[ide_run::RunConfig],
    name: &str,
    dir: &str,
    pkg_name: Option<&str>,
) -> Option<ide_run::RunConfig> {
    let ids = script_config_ids(name, pkg_name, dir);
    let in_dir = |c: &ide_run::RunConfig| norm_cwd(c.cwd.as_ref()) == dir;
    configs.iter().find(|c| in_dir(c) && ids.contains(&c.id)).cloned().or_else(|| {
        configs
            .iter()
            .find(|c| {
                in_dir(c)
                    && c.kind == "npm"
                    && c.args.first().map(String::as_str) == Some("run")
                    && c.args.get(1).map(String::as_str) == Some(name)
            })
            .cloned()
    })
}

/// The keys of the top-level object `section` of JSON text with their 0-based
/// lines, in document order.
pub(crate) fn object_entries(text: &str, section: &str) -> Vec<(String, usize)> {
    let mut entries = Vec::new();
    let mut lines = Scanner::new(text);
    let _ = (|| -> Result<(), ()> {
        lines.ws()?;
        if !lines.eat('{') {
            return Ok(());
        }
        lines.ws()?;
        if lines.eat('}') {
            return Ok(());
        }
        loop {
            lines.ws()?;
            let key = lines.str()?;
            lines.ws()?;
            if !lines.eat(':') {
                return Ok(());
            }
            lines.ws()?;
            if key == section && lines.peek() == Some('{') {
                lines.i += 1;
                lines.ws()?;
                if !lines.eat('}') {
                    loop {
                        lines.ws()?;
                        let line = lines.line;
                        let name = lines.str()?;
                        lines.ws()?;
                        if !lines.eat(':') {
                            return Err(());
                        }
                        lines.value()?;
                        entries.push((name, line));
                        lines.ws()?;
                        if lines.eat(',') {
                            continue;
                        }
                        break;
                    }
                }
                lines.i += 1; // the closing `}` of the section
            } else {
                lines.value()?;
            }
            lines.ws()?;
            if lines.eat(',') {
                continue;
            }
            break;
        }
        Ok(())
    })();
    entries
}

/// objectEntries' cursor: `i` is a byte index, `line` counts newlines seen.
struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    i: usize,
    line: usize,
}

impl<'a> Scanner<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, bytes: text.as_bytes(), i: 0, line: 0 }
    }

    fn peek(&self) -> Option<char> {
        self.text[self.i..].chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }

    /// Skips whitespace, counting newlines (the `\u{feff}` the TS skips rides
    /// the char class too).
    fn ws(&mut self) -> Result<(), ()> {
        while let Some(c) = self.peek() {
            if c == '\n' {
                self.line += 1;
                self.i += 1;
            } else if c == ' ' || c == '\t' || c == '\r' || c == '\u{feff}' {
                self.i += c.len_utf8();
            } else {
                break;
            }
        }
        Ok(())
    }

    /// The JSON string at `i`, with escapes; advances past it.
    fn str(&mut self) -> Result<String, ()> {
        if !self.eat('"') {
            return Err(());
        }
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else { return Err(()) };
            if c == '"' {
                self.i += 1;
                return Ok(out);
            }
            if c == '\\' {
                let esc = self.text[self.i + 1..].chars().next().ok_or(())?;
                if esc == '\n' {
                    self.line += 1;
                }
                if esc == 'u' {
                    let hex = self.text.get(self.i + 2..self.i + 6).ok_or(())?;
                    let cp = u32::from_str_radix(hex, 16).map_err(|_| ())?;
                    out.push(char::from_u32(cp).ok_or(())?);
                    self.i += 6;
                } else {
                    out.push(match esc {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        other => other,
                    });
                    self.i += 2;
                }
                continue;
            }
            if c == '\n' {
                self.line += 1;
            }
            out.push(c);
            self.i += c.len_utf8();
        }
    }

    /// Skips one JSON value, objects and arrays recursively.
    fn value(&mut self) -> Result<(), ()> {
        self.ws()?;
        match self.peek() {
            Some('"') => {
                self.str()?;
                Ok(())
            }
            Some(c @ ('{' | '[')) => {
                let close = if c == '{' { '}' } else { ']' };
                self.i += 1;
                self.ws()?;
                if self.eat(close) {
                    return Ok(());
                }
                loop {
                    if c == '{' {
                        self.ws()?;
                        self.str()?;
                        self.ws()?;
                        if !self.eat(':') {
                            return Err(());
                        }
                    }
                    self.value()?;
                    self.ws()?;
                    if self.eat(',') {
                        continue;
                    }
                    if self.eat(close) {
                        return Ok(());
                    }
                    return Err(());
                }
            }
            _ => {
                // A number, true, false or null: -?digits[.digits][eE[+-]digits]
                let start = self.i;
                if self.peek() == Some('-') {
                    self.i += 1;
                }
                let number = |s: &mut Self| {
                    while s.bytes.get(s.i).is_some_and(|b| b.is_ascii_digit()) {
                        s.i += 1;
                    }
                };
                number(self);
                if self.bytes.get(self.i) == Some(&b'.') {
                    self.i += 1;
                    number(self);
                }
                if matches!(self.bytes.get(self.i), Some(b'e' | b'E')) {
                    self.i += 1;
                    if matches!(self.bytes.get(self.i), Some(b'+' | b'-')) {
                        self.i += 1;
                    }
                    number(self);
                }
                let word = &self.text[start..self.i];
                if ["true", "false", "null"].contains(&word)
                    || (start != self.i
                        && self.bytes[start].is_ascii_digit()
                        && word.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-')))
                {
                    Ok(())
                } else {
                    Err(())
                }
            }
        }
    }
}

/// The run configuration the gutter click starts: `<pm> run <script>`
/// (npmGutter.ts's temporary-config shape; `pm` is the manager the
/// detection picks, npm only as its fallback). `dir` is the package
/// directory relative to the project root ("" = root).
pub fn npm_script_run_config(name: &str, dir: &str, pm: &str) -> ide_run::RunConfig {
    ide_run::RunConfig {
        id: format!("context:npm:{}:{name}", if dir.is_empty() { "root" } else { dir }),
        name: format!("{pm} run {name}"),
        kind: "npm".into(),
        command: pm.into(),
        args: vec!["run".into(), name.into()],
        cwd: (!dir.is_empty()).then(|| ide_core::IpcPath::from(dir.to_string())),
        env: Default::default(),
        detected: true,
        is_test: name == "test" || name == "vitest" || name == "jest" || name.starts_with("test:"),
        debug_adapter: Some("js-debug".into()),
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// A run mark as a kit line decoration: the play glyph in the success green
/// the run widget uses, on the script's row, no band.
pub fn npm_script_decoration(theme: &IslandsTheme, mark: &NpmScriptMark) -> LineDecoration {
    mark.decoration(theme)
}

/// The pane's whole-gutter guard for the script marks: package.json only
/// (npmGutter.ts's `/(^|\/)package\.json$/` path test).
pub fn is_package_json(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|name| name == "package.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range};

    fn diagnostic(line: u32, severity: Severity) -> Diagnostic {
        Diagnostic {
            range: Range { start: Pos { line, col: 0 }, end: Pos { line, col: 1 } },
            severity,
            message: "m".into(),
            source: None,
            code: None,
            unnecessary: false,
            deprecated: false,
            server: None,
        }
    }

    #[test]
    fn no_diagnostics_mean_no_marks() {
        assert!(GutterMark::from_diagnostics(&[]).is_empty());
    }

    #[test]
    fn one_diagnostic_is_one_mark_on_its_line() {
        let marks = GutterMark::from_diagnostics(&[diagnostic(4, Severity::Warning)]);
        assert_eq!(marks, vec![GutterMark { line: 5, severity: Severity::Warning }]);
    }

    #[test]
    fn the_highest_severity_wins_on_the_same_line() {
        let marks = GutterMark::from_diagnostics(&[
            diagnostic(2, Severity::Warning),
            diagnostic(2, Severity::Info),
            diagnostic(2, Severity::Error),
        ]);
        assert_eq!(marks, vec![GutterMark { line: 3, severity: Severity::Error }]);
        // Order of arrival does not matter.
        let marks = GutterMark::from_diagnostics(&[diagnostic(2, Severity::Error), diagnostic(2, Severity::Warning)]);
        assert_eq!(marks, vec![GutterMark { line: 3, severity: Severity::Error }]);
    }

    #[test]
    fn marks_are_ordered_by_line_and_0based_lines_become_gutter_numbers() {
        let marks = GutterMark::from_diagnostics(&[
            diagnostic(30, Severity::Error),
            diagnostic(0, Severity::Info),
            diagnostic(7, Severity::Warning),
        ]);
        assert_eq!(
            marks,
            vec![
                GutterMark { line: 1, severity: Severity::Info },
                GutterMark { line: 8, severity: Severity::Warning },
                GutterMark { line: 31, severity: Severity::Error },
            ]
        );
    }

    #[test]
    fn hints_take_a_mark_but_never_beat_others() {
        let marks = GutterMark::from_diagnostics(&[diagnostic(1, Severity::Hint)]);
        assert_eq!(marks, vec![GutterMark { line: 2, severity: Severity::Hint }]);
        let marks = GutterMark::from_diagnostics(&[diagnostic(1, Severity::Hint), diagnostic(1, Severity::Info)]);
        assert_eq!(marks, vec![GutterMark { line: 2, severity: Severity::Info }]);
    }

    #[test]
    fn rows_are_the_zero_based_buffer_rows() {
        assert_eq!(GutterMark { line: 1, severity: Severity::Error }.row(), 0);
        assert_eq!(GutterMark { line: 31, severity: Severity::Warning }.row(), 30);
    }

    #[test]
    fn icons_follow_the_severity_and_hints_carry_none() {
        assert_eq!(mark_icon(Severity::Error), Some("icons/circle-x.svg"));
        assert_eq!(mark_icon(Severity::Warning), Some("icons/circle-alert.svg"));
        assert_eq!(mark_icon(Severity::Info), Some("icons/info.svg"));
        assert_eq!(mark_icon(Severity::Hint), None);
    }

    #[test]
    fn band_colors_are_the_severity_tokens_at_a_low_alpha() {
        let theme = IslandsTheme::light();
        let error = mark_band_color(&theme, Severity::Error).unwrap();
        let solid = theme.danger();
        assert_eq!(error.h, solid.h);
        assert!((error.a - solid.a * MARK_BAND_ALPHA).abs() < 1e-6);
        assert!(error.a < solid.a);
        assert_eq!(mark_band_color(&theme, Severity::Hint), None);
    }

    #[test]
    fn a_hint_mark_builds_no_decoration_but_others_do() {
        let theme = IslandsTheme::light();
        assert!(line_decoration(&theme, &GutterMark { line: 2, severity: Severity::Hint }).is_none());
        let decoration = line_decoration(&theme, &GutterMark { line: 2, severity: Severity::Error }).unwrap();
        assert_eq!(decoration.row(), 1);
        assert!(decoration.background().is_some());
        assert_eq!(decoration.gutter_icon().map(|(icon, _)| icon.to_string()), Some("icons/circle-x.svg".into()));
    }

    #[test]
    fn the_provider_answers_only_the_visible_rows_and_skips_hints() {
        let theme = IslandsTheme::light();
        let marks = vec![
            GutterMark { line: 1, severity: Severity::Error },
            GutterMark { line: 3, severity: Severity::Hint },
            GutterMark { line: 5, severity: Severity::Warning },
        ];
        let provider = GutterLineDecorations::new(Rc::new(RefCell::new(marks)));
        assert!(provider.has_gutter_icons());
        // Rows 2..5 hold the hint (row 2, no decoration) and the warning
        // (row 4); the error on row 0 is out of range.
        let decorations = provider.visible_decorations(2..5, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 4);
        let decorations = provider.visible_decorations(0..2, &theme);
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0].row(), 0);
    }

    #[test]
    fn bookmark_decorations_paint_the_gutter_icon_on_the_0based_row() {
        use crate::bookmarks::Bookmark;
        let theme = IslandsTheme::light();
        let mark = Bookmark {
            path: std::path::PathBuf::from("a.rs"),
            line: 4,
            text: "let x".into(),
            list: crate::bookmarks::DEFAULT_LIST_ID.into(),
            mnemonic: None,
        };
        let decoration = bookmark_line_decoration(&theme, &mark);
        assert_eq!(decoration.row(), 4, "IPC 0-based line is the row");
        assert!(decoration.background().is_none(), "no row band");
        assert_eq!(decoration.gutter_icon().map(|(icon, _)| icon.to_string()), Some("icons/bookmark.svg".into()));
    }

    #[test]
    fn a_mnemonic_mark_paints_its_glyph_a_plain_one_the_icon() {
        use crate::bookmarks::Bookmark;
        let theme = IslandsTheme::light();
        let mark = Bookmark {
            path: std::path::PathBuf::from("a.rs"),
            line: 2,
            text: "let y".into(),
            list: crate::bookmarks::DEFAULT_LIST_ID.into(),
            mnemonic: Some("7".into()),
        };
        let decoration = bookmark_line_decoration(&theme, &mark);
        assert_eq!(
            decoration.gutter_icon().map(|(icon, _)| icon.to_string()),
            Some("icons/bookmark-mnemonic/7.svg".into()),
            "gutter.ts:29-35: the mnemonic char in place of the icon"
        );
    }

    #[test]
    fn mnemonic_assets_serve_the_glyph_and_fall_through() {
        use gpui_kit::gpui::AssetSource as _;
        struct Empty;
        impl gpui_kit::gpui::AssetSource for Empty {
            fn load(&self, _path: &str) -> gpui_kit::gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
                Ok(None)
            }
            fn list(&self, _path: &str) -> gpui_kit::gpui::Result<Vec<gpui_kit::gpui::SharedString>> {
                Ok(vec![])
            }
        }
        let assets = super::BookmarkMnemonicAssets::new(Empty);
        for path in ["icons/bookmark-mnemonic/Q.svg", "icons/bookmark-mnemonic/3.svg"] {
            let bytes = assets.load(path).expect("asset").expect("glyph served");
            let svg = String::from_utf8(bytes.into_owned()).expect("utf8");
            let stem = path.trim_start_matches("icons/bookmark-mnemonic/").trim_end_matches(".svg");
            assert!(svg.contains(stem), "the glyph carries the mnemonic char");
            assert!(svg.contains("font-weight=\"600\""), "the TS chip's bold weight");
        }
        assert!(assets.load("icons/bookmark.svg").expect("asset").is_none(), "unknown paths fall through");
        assert!(assets.load("icons/bookmark-mnemonic/!.svg").expect("asset").is_none(), "non-mnemonics rejected");
    }

    #[test]
    fn npm_scripts_parse_with_names_and_rows() {
        let text = "{\n  \"name\": \"x\",\n  \"scripts\": {\n    \"dev\": \"vite\",\n    \"test:unit\": \"vitest\"\n  },\n  \"other\": {\"nested\": \"{\\\"braces\\\": 1}\" }\n}\n";
        let marks = npm_script_entries(text);
        assert_eq!(
            marks,
            vec![NpmScriptMark { name: "dev".into(), row: 3 }, NpmScriptMark { name: "test:unit".into(), row: 4 },]
        );
    }

    #[test]
    fn npm_script_parse_survives_malformed_text_and_non_scripts_keys() {
        // A value containing braces and a colon, a missing comma in scripts,
        // and no scripts at all.
        assert_eq!(npm_script_entries("not json"), Vec::new());
        assert_eq!(npm_script_entries("{}"), Vec::new());
        assert_eq!(npm_script_entries("{\"dependencies\": {\"a\": \"1\"}}"), Vec::new());
        let broken = "{\"scripts\": {\"dev\": \"vite\" \"build\": \"v\"}}";
        let marks = npm_script_entries(broken);
        assert_eq!(marks, vec![NpmScriptMark { name: "dev".into(), row: 0 }]);
    }

    #[test]
    fn npm_script_escapes_and_unicode_names_parse() {
        let text = "{\"scripts\": {\"\\u00e9cho\": \"echo\"}}";
        let marks = npm_script_entries(text);
        assert_eq!(marks, vec![NpmScriptMark { name: "\u{e9}cho".into(), row: 0 }]);
    }

    #[test]
    fn npm_config_is_a_temporary_run_config() {
        let config = npm_script_run_config("dev", "", "npm");
        assert_eq!(config.kind, "npm");
        assert_eq!(config.command, "npm");
        assert_eq!(config.args, vec!["run".to_string(), "dev".to_string()]);
        assert_eq!(config.id, "context:npm:root:dev");
        assert!(config.cwd.is_none());
        assert_eq!(config.debug_adapter.as_deref(), Some("js-debug"));
        assert!(!config.is_test);
        let nested = npm_script_run_config("test", "web", "pnpm");
        assert_eq!(nested.id, "context:npm:web:test");
        assert!(nested.is_test);
        assert!(nested.cwd.is_some());
        assert_eq!(nested.command, "pnpm");
        assert_eq!(nested.name, "pnpm run test");
    }

    #[test]
    fn package_manager_detection_follows_the_ts_precedence() {
        // scriptPackageManager: configured, packageManager field, lockfiles, npm.
        assert_eq!(script_package_manager(None, &[], "pnpm"), "pnpm");
        assert_eq!(script_package_manager(Some("{\"packageManager\":\"pnpm@9.0.0\"}"), &["yarn.lock"], ""), "pnpm");
        assert_eq!(script_package_manager(None, &["yarn.lock", "pnpm-lock.yaml"], ""), "pnpm");
        assert_eq!(script_package_manager(None, &["yarn.lock"], ""), "yarn");
        assert_eq!(script_package_manager(None, &["bun.lock"], ""), "bun");
        assert_eq!(script_package_manager(None, &["bun.lockb"], ""), "bun");
        assert_eq!(script_package_manager(None, &[], ""), "npm");
        assert_eq!(script_package_manager(None, &["yarn.lock"], "npm"), "npm");
        assert_eq!(script_package_manager(Some("{\"packageManager\":\"unknown@1\"}"), &["yarn.lock"], ""), "yarn");
    }

    #[test]
    fn package_name_reads_the_name_field() {
        assert_eq!(package_name("{\"name\":\"app\",\"scripts\":{}}"), Some("app".into()));
        assert_eq!(package_name("{\"scripts\":{}}"), None);
        assert_eq!(package_name("{}"), None);
    }

    #[test]
    fn script_config_ids_cover_root_name_and_dir() {
        assert_eq!(script_config_ids("dev", None, ""), vec!["npm:dev".to_string()]);
        assert_eq!(
            script_config_ids("dev", Some("web"), "apps/web"),
            vec!["npm:dev".to_string(), "npm:web:dev".to_string(), "npm:apps/web:dev".to_string()]
        );
    }

    #[test]
    fn script_config_for_matches_ids_then_args_in_the_same_dir() {
        let mk = |id: &str, cwd: Option<&str>, args: &[&str]| ide_run::RunConfig {
            id: id.into(),
            name: id.into(),
            kind: "npm".into(),
            command: "npm".into(),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: cwd.map(ide_core::IpcPath::from),
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        };
        let root = mk("npm:dev", None, &["run", "dev"]);
        let web = mk("npm:web:dev", Some("web"), &["run", "dev"]);
        let custom = mk("user:dev", Some("web"), &["run", "dev"]);
        // Detected id in the same dir wins, root package by bare id.
        assert_eq!(
            script_config_for(std::slice::from_ref(&web), "dev", "web", Some("web")).map(|c| c.id),
            Some("npm:web:dev".into())
        );
        assert_eq!(
            script_config_for(std::slice::from_ref(&root), "dev", "", None).map(|c| c.id),
            Some("npm:dev".into())
        );
        // Dir mismatch: the web config does not serve the root package.
        assert_eq!(script_config_for(std::slice::from_ref(&web), "dev", "", None), None);
        // No id match: an npm run <name> args match in the same dir.
        assert_eq!(
            script_config_for(std::slice::from_ref(&custom), "dev", "web", None).map(|c| c.id),
            Some("user:dev".into())
        );
        // Different script name: no match.
        assert_eq!(script_config_for(&[root], "build", "", None), None);
    }

    #[test]
    fn package_json_guard_matches_only_the_file_name() {
        assert!(is_package_json(std::path::Path::new("/p/package.json")));
        assert!(is_package_json(std::path::Path::new("package.json")));
        assert!(!is_package_json(std::path::Path::new("/p/package.json5")));
        assert!(!is_package_json(std::path::Path::new("/p/Package.json")));
    }
}
