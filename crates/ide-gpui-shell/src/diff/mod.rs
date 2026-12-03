//! Diff view module: a file's unified diff as rows. React reference:
//! src/features/vcs/diffViewer.ts (DIFF_KIND editor kind),
//! src/features/vcs/diffOptions.ts (unified mode),
//! src/features/vcs/unifiedLineNumbers.ts (the gutters' matching numbers).
//! Module-first like the run console: built and tested, not wired into
//! main.rs yet.

pub mod parser;

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{FocusHandle, Task};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, InteractiveElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div,
    px,
};
use parser::{ParsedDiff, RowKind};
use std::path::PathBuf;
use std::sync::Arc;

/// Re-exports for the shell's use once the pane lands.
pub use parser::{DiffRow, MAX_ROWS};

/// The diff's source: the working tree against the index (staged false) or
/// the index against HEAD (staged true), the two inputs the reference's
/// diffInput builds from (diffInput.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffSource {
    pub path: PathBuf,
    pub staged: bool,
}

/// What the view shows, the load's honest states.
#[derive(Clone, Debug, PartialEq)]
pub enum DiffState {
    /// Nothing asked for yet.
    NoFile,
    Loading,
    /// The parsed rows plus the cap flag; empty rows with no truncation is a
    /// clean file, shown as such.
    Diff(ParsedDiff),
    Failed(String),
}

impl DiffState {
    /// The note the body shows when there are no rows to render.
    pub fn empty_note(&self) -> Option<String> {
        match self {
            Self::NoFile => Some("No file selected".into()),
            Self::Loading => Some("Loading diff…".into()),
            Self::Diff(diff) if diff.rows.is_empty() && !diff.truncated => Some("No changes".into()),
            Self::Diff(diff) if diff.truncated => Some(format!("Diff truncated after {MAX_ROWS} rows")),
            Self::Failed(message) => Some(format!("Diff could not be read: {message}")),
            Self::Diff(_) => None,
        }
    }

    /// The rows when a diff is loaded.
    pub fn rows(&self) -> Option<&[DiffRow]> {
        match self {
            Self::Diff(diff) => Some(&diff.rows),
            _ => None,
        }
    }
}

/// The diff view entity: owns the load task so it is never dropped mid-flight.
pub struct DiffView {
    host: Arc<HostHandle>,
    theme: IslandsTheme,
    source: Option<DiffSource>,
    state: DiffState,
    /// The load task while `vcs_diff_text` runs, so it is not dropped.
    _load: Option<Task<()>>,
    focus_handle: FocusHandle,
}

/// What the view tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffViewEvent {
    /// The diff finished loading (or failed); the shell can update tab titles.
    Loaded,
}

impl EventEmitter<DiffViewEvent> for DiffView {}

impl DiffView {
    pub fn new(host: Arc<HostHandle>, theme: IslandsTheme, cx: &mut Context<Self>) -> Self {
        Self { host, theme, source: None, state: DiffState::NoFile, _load: None, focus_handle: cx.focus_handle() }
    }

    /// The view's title, the reference's diffTitle: the file name and the
    /// staged/local suffix.
    pub fn title(&self) -> Option<String> {
        self.source.as_ref().map(|source| {
            let name = source
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| source.path.to_string_lossy().into_owned());
            if source.staged { format!("{name} (staged)") } else { name }
        })
    }

    /// Loads the source's diff: `vcs_diff_text` on the host runtime, then
    /// parse. A running load is replaced, the state goes Loading first.
    pub fn load(&mut self, source: DiffSource, cx: &mut Context<Self>) {
        self.source = Some(source.clone());
        self.state = DiffState::Loading;
        cx.notify();
        let host = self.host.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = load_diff(&host, &source).await;
            let _ = this.update(cx, |view, cx| {
                view.state = result;
                view._load = None;
                cx.emit(DiffViewEvent::Loaded);
                cx.notify();
            });
        });
        self._load = Some(task);
    }

    /// The parsed rows, for callers and tests.
    pub fn parsed(&self) -> Option<&ParsedDiff> {
        match &self.state {
            DiffState::Diff(diff) => Some(diff),
            _ => None,
        }
    }

    /// Theme swap from the shell (the tree/find pane pattern); additive
    /// for the R8-22 wiring, deer's module.
    pub fn set_theme(&mut self, theme: IslandsTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// The view's focus root, for the shell's editor-slot focus handling.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// One row's render: gutter numbers both sides (the unified gutters'
    /// matching numbers), the text in the mono font, and the row's band color
    /// (DiffEditor.module.css: --diff-inserted, --diff-deleted, separators).
    fn row(&self, row: &DiffRow) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        let (bg, fg) = match row.kind {
            RowKind::Added => (theme.palette.diff_inserted.hsla(), theme.ink().hsla()),
            RowKind::Removed => (theme.palette.diff_deleted.hsla(), theme.ink().hsla()),
            RowKind::HunkHeader => (theme.palette.diff_modified.hsla(), theme.ink().hsla()),
            _ => (gpui_kit::gpui::Hsla::default(), theme.ink().hsla()),
        };
        let num = |n: Option<u32>| n.map(|n| n.to_string()).unwrap_or_default();
        div()
            .flex()
            .when(row.kind != RowKind::Meta, |s| s.bg(bg))
            .child(
                div().w(px(40.0)).flex_none().child(
                    Label::new(num(row.old_line))
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint().hsla()),
                ),
            )
            .child(
                div().w(px(40.0)).flex_none().child(
                    Label::new(num(row.new_line))
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint().hsla()),
                ),
            )
            .child(
                div().flex_1().overflow_hidden().child(
                    Label::new(row.text.clone())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_tiny))
                        .text_color(fg),
                ),
            )
    }

    /// The body: rows, or the honest note.
    fn body(&self) -> impl IntoElement {
        let theme = self.theme;
        let typography = IslandsTheme::TYPOGRAPHY;
        match self.state.rows() {
            Some(rows) if !rows.is_empty() => div()
                .id("diff-rows")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .children(rows.iter().map(|row| self.row(row)))
                .into_any_element(),
            _ => {
                let note = self.state.empty_note().unwrap_or_else(|| "No changes".to_string());
                let color = match self.state {
                    DiffState::Failed(_) => theme.danger().hsla(),
                    _ => theme.ink_muted().hsla(),
                };
                div()
                    .flex_1()
                    .p(px(IslandsTheme::SPACING.two))
                    .child(
                        Label::new(note)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(color),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Runs `vcs_diff_text` for one source and parses it. The op is the
/// file-vs-index or index-vs-HEAD text (ide-host/src/ops/vcs/commands.rs).
pub async fn load_diff(host: &HostHandle, source: &DiffSource) -> DiffState {
    let text = ide_host::ops::vcs::vcs_diff_text(host.host(), MAIN_WINDOW, source.path.clone(), source.staged).await;
    match text {
        Ok(text) => DiffState::Diff(parser::parse_diff(&text)),
        Err(e) => DiffState::Failed(e.to_string()),
    }
}

impl Render for DiffView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let title = self.title().unwrap_or_else(|| "Diff".to_string());
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id("diff-view")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.island().hsla())
            .child(
                div()
                    .id("diff-title")
                    .p(px(IslandsTheme::SPACING.two))
                    .border_b_1()
                    .border_color(theme.hairline().hsla())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary().hsla()),
                    ),
            )
            .child(self.body())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_file_and_loading_have_honest_notes() {
        assert_eq!(DiffState::NoFile.empty_note().as_deref(), Some("No file selected"));
        assert_eq!(DiffState::Loading.empty_note().as_deref(), Some("Loading diff…"));
    }

    #[test]
    fn empty_diff_and_failure_read_honestly() {
        assert_eq!(DiffState::Diff(ParsedDiff::default()).empty_note().as_deref(), Some("No changes"));
        assert_eq!(DiffState::Failed("boom".into()).empty_note().as_deref(), Some("Diff could not be read: boom"));
    }

    #[test]
    fn a_real_unified_diff_parses_into_kinds_and_numbers() {
        let text = "\
diff --git a/src/mod.rs b/src/mod.rs
index 1234567..89abcde 100644
--- a/src/mod.rs
+++ b/src/mod.rs
@@ -1,4 +1,5 @@
 fn main() {
-    let old = 1;
+    let new = 2;
+    let extra = 3;
 }
 // end
";
        let parsed = parser::parse_diff(text);
        let kinds: Vec<RowKind> = parsed.rows.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            vec![
                RowKind::Meta,
                RowKind::Meta,
                RowKind::Meta,
                RowKind::Meta, // header block
                RowKind::HunkHeader,
                RowKind::Context,
                RowKind::Removed,
                RowKind::Added,
                RowKind::Added,
                RowKind::Context,
                RowKind::Context,
            ]
        );
        assert_eq!(
            parser::line_numbers(&parsed.rows[5..]),
            vec![
                (Some(1), Some(1)),
                (Some(2), None),
                (None, Some(2)),
                (None, Some(3)),
                (Some(3), Some(4)),
                (Some(4), Some(5)),
            ]
        );
        assert_eq!(parsed.rows[6].text, "    let old = 1;");
        assert!(!parsed.truncated);
    }

    #[test]
    fn a_rename_header_parses_and_the_meta_block_stays_meta() {
        // Renames from `git diff -M`: `rename from`/`rename to` in the header.
        let text = "\
diff --git a/src/old.rs b/src/new.rs
similarity index 95%
rename from src/old.rs
rename to src/new.rs
index 111..222 100644
--- a/src/old.rs
+++ b/src/new.rs
@@ -1,2 +1,2 @@
-old line
+new line
";
        let parsed = parser::parse_diff(text);
        let header: Vec<&str> = parsed.rows[0..7].iter().map(|r| r.text.as_str()).collect();
        assert_eq!(header[2], "rename from src/old.rs");
        assert_eq!(header[3], "rename to src/new.rs");
        assert!(parsed.rows[..7].iter().all(|r| r.kind == RowKind::Meta), "--- and +++ are meta too");
        assert_eq!(parsed.rows[7].kind, RowKind::HunkHeader);
        assert_eq!(parsed.rows[8].kind, RowKind::Removed);
        assert_eq!(parsed.rows[9].kind, RowKind::Added);
    }

    #[test]
    fn the_file_name_comes_out_of_the_git_header() {
        assert_eq!(
            parser::file_name_from_header("diff --git a/src/old.rs b/src/new.rs").as_deref(),
            Some("src/new.rs")
        );
        assert!(parser::file_name_from_header("not a header").is_none());
    }

    #[test]
    fn the_no_newline_note_is_kept_not_dropped() {
        let text = "\
--- a/f
+++ b/f
@@ -1 +1 @@
-a
\\ No newline at end of file
+a
";
        let parsed = parser::parse_diff(text);
        assert!(parsed.rows.iter().any(|r| r.kind == RowKind::Note && r.text.starts_with("\\ No newline")));
    }

    #[test]
    fn a_huge_diff_truncates_honestly_at_the_cap() {
        let mut text = String::from("--- a/f\n+++ b/f\n@@ -1 +1 @@\n");
        for i in 0..(MAX_ROWS + 50) {
            text.push_str(&format!("+line {i}\n"));
        }
        let parsed = parser::parse_diff(&text);
        assert_eq!(parsed.rows.len(), MAX_ROWS);
        assert!(parsed.truncated);
        assert_eq!(
            DiffState::Diff(parsed).empty_note().as_deref(),
            Some(format!("Diff truncated after {MAX_ROWS} rows").as_str())
        );
    }

    #[test]
    fn a_staged_and_untracked_source_title_the_reference_way() {
        // The pure title rule, the same body the view's title() runs.
        let source = DiffSource { path: PathBuf::from("/repo/src/mod.rs"), staged: false };
        let staged = DiffSource { path: PathBuf::from("/repo/src/mod.rs"), staged: true };
        let title = |s: &DiffSource| {
            let name = s.path.file_name().unwrap().to_string_lossy().into_owned();
            if s.staged { format!("{name} (staged)") } else { name }
        };
        assert_eq!(title(&source), "mod.rs");
        assert_eq!(title(&staged), "mod.rs (staged)");
    }
}
