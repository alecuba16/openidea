//! Structure tool window, the StructureView.tsx slice: the active file's
//! symbol outline as a tree. doc_outline fed (LSP document symbols when
//! available, tree-sitter otherwise, commands.rs:132). Click/Enter a row
//! jumps to the symbol's selection range; the shell owns the open path.

use crate::search_everywhere::kind_label;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeEvent, OutlineItem};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Row height: --h-row (tokens.css:354) / 22px compact (:1593). The value
/// comes from the theme's density tokens at render time; this const is only
/// for tests and callers without a theme.
pub const ROW_HEIGHT: f32 = 24.0;

/// The row height this window renders with, density-aware: --h-row normal
/// 24px / compact 22px (tokens.css:354, 1593).
pub fn row_height(theme: &IslandsTheme) -> f32 {
    theme.density_tokens().h_row
}

/// Indent per nesting level, --space-2 (StructureView.module.css tree rows).
const DEPTH_INDENT: f32 = 8.0;

/// One visible symbol row, StructureView's SymbolRow: kind label + name, the
/// navigation target in the last three fields. Plain data, unit-testable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolNode {
    pub name: String,
    /// The kind text before the name; the reference's SymbolBadge rendered
    /// as a word (search_everywhere kind_label, badgeKind's mapping).
    pub kind: &'static str,
    /// Optional trailing detail, StructureView's detail span.
    pub detail: Option<String>,
    /// 0-based line/col of the symbol's identifier, IPC convention.
    pub line: u32,
    pub col: u32,
    /// Flattening depth, 0 for the file's top level.
    pub depth: u32,
}

/// What the shell tells the window when the editor moves: the doc the rows
/// must describe. NoFile = no editor open, the honest blank state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureState {
    /// No document tracked yet.
    NoFile,
    /// doc_outline in flight for `path`.
    Loading(PathBuf),
    /// Rows for `path`; empty = the file has no symbols (a plain text file
    /// is not an error).
    Loaded(PathBuf, Vec<SymbolNode>),
    /// doc_outline failed; the error string, Problems pane's Failed shape.
    Failed(PathBuf, String),
}

impl StructureState {
    /// The doc the rows describe, whatever the substate.
    pub fn path(&self) -> Option<&Path> {
        match self {
            StructureState::NoFile => None,
            StructureState::Loading(path) | StructureState::Loaded(path, _) | StructureState::Failed(path, _) => {
                Some(path)
            }
        }
    }
}

/// Flattens the outline tree depth-first, StructureView's Tree with all
/// nodes expanded (the reference's expandable keys start all-open). Kind
/// labels reuse the SE mapping; detail passes through when the row has one.
/// Plain data, unit-testable.
pub fn flatten_outline(items: &[OutlineItem], depth: u32, out: &mut Vec<SymbolNode>) {
    for item in items {
        out.push(SymbolNode {
            name: item.name.clone(),
            kind: kind_label(item.kind),
            detail: item.detail.clone(),
            line: item.selection_range.start.line,
            col: item.selection_range.start.col,
            depth,
        });
        flatten_outline(&item.children, depth + 1, out);
    }
}

/// Window events: Enter/click on a row wants the editor at the symbol's
/// selection range. The shell routes it through its open_editor_at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureToolWindowEvent {
    GotoSymbol { path: PathBuf, line: u32, col: u32 },
}

/// A copy of ide_core's Range narrowed to what selection needs; the pure
/// functions stay free of the host types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdeRange {
    pub start_line: u32,
    pub start_col: u32,
    pub end_line: u32,
    pub end_col: u32,
}

impl IdeRange {
    fn contains(&self, line: u32, col: u32) -> bool {
        (self.start_line, self.start_col) <= (line, col) && (line, col) <= (self.end_line, self.end_col)
    }
}

/// Flattens ranges alongside [`flatten_outline`]; index-aligned with the
/// nodes so symbol_at can test containment.
pub fn flatten_ranges(items: &[OutlineItem], out: &mut Vec<IdeRange>) {
    for item in items {
        out.push(IdeRange {
            start_line: item.range.start.line,
            start_col: item.range.start.col,
            end_line: item.range.end.line,
            end_col: item.range.end.col,
        });
        flatten_ranges(&item.children, out);
    }
}

/// The pick that drives selection-from-caret: deepest covering row.
pub fn symbol_at_ranges(nodes_len: usize, ranges: &[IdeRange], line: u32, col: u32) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (idx, range) in ranges.iter().enumerate() {
        if idx >= nodes_len {
            break;
        }
        if range.contains(line, col) {
            // Later rows in the flattened DFS order are deeper; the last
            // covering row is the innermost symbol.
            best = Some(idx);
        }
    }
    best
}

impl EventEmitter<StructureToolWindowEvent> for StructureToolWindow {}

pub struct StructureToolWindow {
    theme: IslandsTheme,
    state: StructureState,
    /// Row indices whose children render (all-open flattening means this
    /// only ever marks the file root; kept for the later collapse slice).
    selected: Option<usize>,
    /// Flattened ranges, index-aligned with the Loaded rows.
    ranges: Vec<IdeRange>,
    /// Generation counter: a doc switch bumps it, stale folds drop.
    generation: u64,
    focus_handle: FocusHandle,
    /// Tracks the symbol list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    /// `docPatched`/`docDirty` refresh subscriptions; the tags are the
    /// events' `event.type` (event_tag, ipc.ts dispatch).
    _patched: Option<ipc::Subscription>,
    _dirty: Option<ipc::Subscription>,
    /// Wakes the drain when a refresh event lands.
    _notify: Arc<tokio::sync::Notify>,
}

impl StructureToolWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let notify = Arc::new(tokio::sync::Notify::new());
        let mut window = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: StructureState::NoFile,
            selected: None,
            ranges: Vec::new(),
            generation: 0,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            _load: None,
            _drain: None,
            _patched: None,
            _dirty: None,
            _notify: notify.clone(),
        };
        // Repaint when the global Theme swaps (the React CSS-variable swap).
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|window, cx| {
            window.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        window.listen_host(cx, notify);
        window
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The shell calls this when the active editor changes: the outline
    /// follows the doc (StructureView's useOutline path switch, store.ts:77
    /// re-requests docOutline per path). Clearing = no editor open.
    pub fn set_document(&mut self, path: Option<PathBuf>, doc: Option<ide_core::DocId>, cx: &mut Context<Self>) {
        let Some(path) = path else {
            self.state = StructureState::NoFile;
            self.selected = None;
            self.ranges.clear();
            cx.notify();
            return;
        };
        if matches!(self.state.path(), Some(current) if current == path) {
            return;
        }
        self.load(path, doc, cx);
    }

    /// Marks the caret position so the covering row selects (the reference's
    /// autoscroll-from-source). The shell feeds it on editor caret moves.
    pub fn set_caret(&mut self, line: u32, col: u32, cx: &mut Context<Self>) {
        self.selected = symbol_at_ranges(
            match &self.state {
                StructureState::Loaded(_, rows) => rows.len(),
                _ => 0,
            },
            &self.ranges,
            line,
            col,
        );
        cx.notify();
    }

    /// (Re)loads the outline for a path. A doc id skips a re-open.
    fn load(&mut self, path: PathBuf, doc: Option<ide_core::DocId>, cx: &mut Context<Self>) {
        self.state = StructureState::Loading(path.clone());
        self.selected = None;
        self.ranges.clear();
        self.generation += 1;
        cx.notify();

        let host = ipc::host(cx);
        let generation = self.generation;
        let load = cx.spawn(async move |this, cx| {
            let result = load_outline(&host, path.clone(), doc).await;
            let _ = this.update(cx, move |structure: &mut Self, cx| {
                // A doc switch raced this fold: stale, drop it.
                if structure.generation != generation {
                    return;
                }
                let mut rows = Vec::new();
                let mut ranges = Vec::new();
                match result {
                    Ok(items) => {
                        flatten_outline(&items, 0, &mut rows);
                        flatten_ranges(&items, &mut ranges);
                    }
                    Err(e) => {
                        structure.state = StructureState::Failed(path, e.to_string());
                        cx.notify();
                        return;
                    }
                }
                structure.ranges = ranges;
                structure.state = StructureState::Loaded(path, rows);
                cx.notify();
            });
        });
        self._load = Some(load);
    }

    /// Refresh on backend patches (formatting, refactors change the outline);
    /// the same stream problems.rs consumes. The window does not know DocIds
    /// (the shell owns docs), so a patch refreshes whatever path is shown; a
    /// doc switch's generation drops any race.
    fn listen_host(&mut self, cx: &mut Context<Self>, notify: Arc<tokio::sync::Notify>) {
        let notify_patched = notify.clone();
        let notify_dirty = notify.clone();
        let bus = cx.global::<ipc::EventBus>();
        self._patched = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "docPatched",
            Arc::new(move |_event: &IdeEvent| {
                notify_patched.notify_one();
            }),
        ));
        self._dirty = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "docDirty",
            Arc::new(move |_event: &IdeEvent| {
                notify_dirty.notify_one();
            }),
        ));
        self._drain = Some(cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                let _ = this.update(cx, |structure: &mut Self, cx| {
                    if let Some(path) = structure.state.path().map(Path::to_path_buf) {
                        structure.load(path, None, cx);
                    }
                });
            }
        }));
    }

    /// Enter on the selected row jumps to its symbol (StructureView's
    /// navigate -> openLocation).
    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        let StructureState::Loaded(path, rows) = &self.state else { return };
        let Some(at) = self.selected.filter(|at| *at < rows.len()) else {
            return;
        };
        let row = &rows[at];
        cx.emit(StructureToolWindowEvent::GotoSymbol { path: path.clone(), line: row.line, col: row.col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let StructureState::Loaded(_, rows) = &self.state else { return };
        if rows.is_empty() {
            return;
        }
        let last = rows.len().saturating_sub(1);
        match event.keystroke.key.as_ref() {
            "down" => {
                self.selected = Some(self.selected.map_or(0, |at| (at + 1).min(last)));
                cx.notify();
                cx.stop_propagation();
            }
            "up" => {
                self.selected = Some(self.selected.map_or(last, |at| at.saturating_sub(1)));
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => self.activate_selected(cx),
            _ => {}
        }
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        match &self.state {
            StructureState::NoFile => {
                div().id("structure-empty").flex_1().py(px(spacing.two + spacing.half)).px(px(spacing.three)).child(
                    Label::new(tx.tx("No file is open", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
            }
            StructureState::Loading(_) => {
                div().id("structure-loading").flex_1().py(px(spacing.two + spacing.half)).px(px(spacing.three)).child(
                    Label::new(tx.tx("Loading symbols…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
            }
            StructureState::Failed(_, e) => {
                div().id("structure-error").flex_1().py(px(spacing.two + spacing.half)).px(px(spacing.three)).child(
                    Label::new(e.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                )
            }
            StructureState::Loaded(path, rows) if rows.is_empty() => {
                // The file exists but has no symbols: a config or plain text
                // file, not an error. The path names the blank so the state is
                // readable, not faked.
                div().id("structure-none").flex_1().py(px(spacing.two + spacing.half)).px(px(spacing.three)).child(
                    Label::new(tx.tx("No symbols in {path}", &[("path", path.display().to_string().as_str())]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
            }
            StructureState::Loaded(path, rows) => {
                // The file itself heads the tree, StructureView's FileRoot.
                let row_h = row_height(&self.theme);
                let basename = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let root = div()
                    .id("structure-root")
                    .h(px(row_h))
                    .pl(px(spacing.two))
                    .pr(px(spacing.two))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        Label::new(basename)
                            .id("structure-root-name")
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                // Relative wrapper so the overlay scrollbar hangs off the
                // rows box, not the panel: the overlay's layout bounds must
                // equal the scroll viewport (gpui-base scrollbar.rs
                // viewport_from_layout), and it must stay a sibling of the
                // scroll container so the scroll offset never translates it
                // (gpui-fast div.rs begin_children).
                div()
                    .id("structure-rows-wrap")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("structure-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .flex()
                            .flex_col()
                            .child(root)
                            .children(rows.iter().enumerate().map(|(idx, row)| {
                                let selected = self.selected == Some(idx);
                                div()
                                    .id(("structure-row", idx))
                                    .h(px(row_h))
                                    .pl(px(spacing.two + DEPTH_INDENT * row.depth as f32))
                                    .pr(px(spacing.two))
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .overflow_hidden()
                                    .when(selected, |el| {
                                        el.bg(theme.palette.bg_tree_selected).border_l_2().border_color(theme.accent())
                                    })
                                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                    .on_click(cx.listener(move |structure, _: &ClickEvent, _, cx| {
                                        structure.selected = Some(idx);
                                        cx.notify();
                                        structure.activate_selected(cx);
                                    }))
                                    .child(
                                        Label::new(row.kind)
                                            .id(("structure-kind", idx))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .child(
                                        Label::new(row.name.clone())
                                            .id(("structure-name", idx))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(if selected { theme.accent() } else { theme.ink() }),
                                    )
                                    .when_some(row.detail.clone(), |el, detail| {
                                        el.child(
                                            Label::new(detail)
                                                .id(("structure-detail", idx))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_faint()),
                                        )
                                    })
                            })),
                    )
                    // Themed scrollbar over the symbol list. Metrics per the
                    // reference: the structure surface declares no own
                    // ::-webkit-scrollbar (StructureView.module.css has no
                    // scrollbar rules), it inherits the global one
                    // (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border
                    // + background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div().id("structure-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("structure-scrollbar-thumb")
                                .styles(|styles| {
                                    styles
                                        .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                        .thumb(|thumb| {
                                            thumb.inset(px(2.)).radius(px(6.)).bg(self.theme.palette.scrollbar_thumb)
                                        })
                                        .thumb_hover(|thumb| thumb.bg(self.theme.palette.scrollbar_thumb_hover))
                                        .thumb_active(|thumb| thumb.bg(self.theme.palette.scrollbar_thumb_hover))
                                })
                                .viewport_from_layout(),
                        ),
                    )
            }
        }
    }
}

/// Spawns doc_outline for a path, opening the doc when the shell did not
/// hand one over (doc_open is idempotent for open files, commands.rs:11).
pub async fn load_outline(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    doc: Option<ide_core::DocId>,
) -> ide_core::IdeResult<Vec<OutlineItem>> {
    // doc_open/doc_outline reach LSP wait_ready, which uses tokio timers: run
    // inside the host runtime, never a bare GPUI executor thread. The Arc
    // moves into the task ('static); the caller keeps its own handle.
    let host = host.clone();
    let handle = host.runtime.clone();
    handle
        .spawn(async move {
            let doc = match doc {
                Some(doc) => doc,
                None => ide_host::ops::doc::doc_open(&host, WindowRegistry::MAIN, path.clone()).await?.id,
            };
            ide_host::ops::doc::doc_outline(&host, WindowRegistry::MAIN, doc).await
        })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

impl Render for StructureToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("structure")
            .track_focus(&self.focus_handle)
            .key_context("Structure")
            .on_key_down(cx.listener(|structure, event: &KeyDownEvent, window, cx| {
                structure.handle_key(event, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .child(
                div()
                    .id("structure-toolbar")
                    .flex_none()
                    .h(px(row_height(&self.theme)))
                    .flex()
                    .items_center()
                    .px(px(IslandsTheme::SPACING.two))
                    .border_b_1()
                    .border_color(self.theme.hairline())
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Structure", &[]))
                            .id("structure-title")
                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(self.theme.ink_secondary()),
                    )
                    .role(Role::Heading),
            )
            .child(self.body(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range, SymbolKind};

    #[test]
    fn row_height_follows_density_tokens() {
        use crate::theme::{Density, IslandsTheme, ThemeMode};
        let normal = IslandsTheme::new(ThemeMode::Light).with_density(Density::Normal);
        let compact = IslandsTheme::new(ThemeMode::Light).with_density(Density::Compact);
        assert_eq!(row_height(&normal), 24.0, "--h-row normal (tokens.css:354)");
        assert_eq!(row_height(&compact), 22.0, "--h-row compact (tokens.css:1593)");
    }

    fn outline(name: &str, kind: SymbolKind, line: u32, col: u32, children: Vec<OutlineItem>) -> OutlineItem {
        OutlineItem {
            name: name.to_owned(),
            detail: None,
            kind,
            range: Range::new(Pos::new(line, col), Pos::new(line + 10, 0)),
            selection_range: Range::new(Pos::new(line, col), Pos::new(line, col + name.len() as u32)),
            children,
            visibility: None,
            implements: None,
            self_type: None,
        }
    }

    #[test]
    fn flatten_walks_depth_first_with_kind_and_detail() {
        let items = vec![
            outline(
                "Shell",
                SymbolKind::Struct,
                0,
                0,
                vec![
                    outline("open", SymbolKind::Method, 2, 4, vec![]),
                    outline("close", SymbolKind::Method, 8, 4, vec![]),
                ],
            ),
            outline("free", SymbolKind::Function, 20, 0, vec![]),
        ];
        let mut rows = Vec::new();
        flatten_outline(&items, 0, &mut rows);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].name, "Shell");
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[1].name, "open");
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[1].kind, "method");
        assert_eq!(rows[2].name, "close");
        assert_eq!(rows[3].name, "free");
        assert_eq!(rows[3].kind, "func");
        // The navigation target is the selection range start.
        assert_eq!((rows[1].line, rows[1].col), (2, 4));
    }

    #[test]
    fn detail_passes_through_when_present() {
        let mut item = outline("MAX", SymbolKind::Constant, 1, 0, vec![]);
        item.detail = Some("usize".to_owned());
        let mut rows = Vec::new();
        flatten_outline(&[item], 0, &mut rows);
        assert_eq!(rows[0].detail.as_deref(), Some("usize"));
    }

    #[test]
    fn symbol_at_picks_the_innermost_covering_row() {
        // Outer spans 0..10, inner 10..20 (the constructor's +10 extents).
        let items =
            vec![outline("outer", SymbolKind::Struct, 0, 0, vec![outline("inner", SymbolKind::Method, 10, 0, vec![])])];
        let mut rows = Vec::new();
        let mut ranges = Vec::new();
        flatten_outline(&items, 0, &mut rows);
        flatten_ranges(&items, &mut ranges);
        // Whole extents: the outer ends where the inner begins.
        assert_eq!(ranges[0].end_line, 10);
        assert_eq!(ranges[1].end_line, 20);
        // Caret inside the child: the last covering row in DFS order wins.
        let pick = symbol_at_ranges(rows.len(), &ranges, 12, 2).unwrap();
        assert_eq!(rows[pick].name, "inner");
        // Caret at the outer's start: the outer itself.
        let pick = symbol_at_ranges(rows.len(), &ranges, 0, 0).unwrap();
        assert_eq!(rows[pick].name, "outer");
        // Caret past everything: no row.
        assert!(symbol_at_ranges(rows.len(), &ranges, 30, 0).is_none());
    }

    #[test]
    fn state_path_tracks_the_doc_through_substates() {
        let p = PathBuf::from("/x/a.rs");
        assert_eq!(StructureState::NoFile.path(), None);
        assert_eq!(StructureState::Loading(p.clone()).path(), Some(p.as_path()));
        assert_eq!(StructureState::Loaded(p.clone(), vec![]).path(), Some(p.as_path()));
        assert_eq!(StructureState::Failed(p.clone(), "e".into()).path(), Some(p.as_path()));
    }
}
