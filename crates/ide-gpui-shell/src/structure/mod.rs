//! Structure tool window, the StructureView.tsx slice: the active file's
//! symbol outline as a tree. doc_outline fed (LSP document symbols when
//! available, tree-sitter otherwise, commands.rs:132). Click/Enter a row
//! jumps to the symbol's selection range; the shell owns the open path.
//! Expand/collapse rows, the View Options menu (sort + Show* toggles,
//! StructureView.tsx:49-91) and inherited members (inherited.ts) live here.

use crate::search_everywhere::kind_label;
use crate::theme::IslandsTheme;
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement, KeyDownEvent, ParentElement,
    Point, Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{IdeEvent, OutlineItem, Pos, SymbolKind, Visibility};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_lsp::types::{HierarchyDirection, HierarchyItem};
use std::collections::{HashMap, HashSet};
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

/// Chevrons, Tree.module.css .chevron: lucide chevron-right / chevron-down at
/// fg-muted, embedded as SVG data (no asset source registers).
const CHEVRON_RIGHT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const CHEVRON_DOWN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const ICON_SIZE: f32 = 16.0;

/// One visible symbol row, StructureView's SymbolRow: kind label + name, the
/// navigation target in the last fields. Plain data, unit-testable.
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
    /// The whole extent's start; the panel_kind/type probes use it.
    pub range_start: Pos,
    /// Row's outline kind; the view filter and inherited walks need it.
    pub symbol_kind: SymbolKind,
    /// None for package/public/unknown (applyViewFilter keeps those).
    pub visibility: Option<Visibility>,
    /// Show Inherited: the supertype's member, declared in `path` by
    /// `owner`; inherited rows grey and navigate to the owner's file.
    pub inherited: Option<InheritedOrigin>,
    /// Has children in the tree (drives the chevron).
    pub expandable: bool,
}

/// A supertype's declaration site, OutlineNode.inherited (outline.ts:12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InheritedOrigin {
    pub path: PathBuf,
    pub owner: String,
}

/// Field kinds the Show Fields toggle hides, outline.ts FIELD_KINDS.
fn is_field_kind(kind: SymbolKind) -> bool {
    matches!(kind, SymbolKind::Field | SymbolKind::Property)
}

/// "Class-like" kinds whose members inherited members walk (isTypeKind,
/// open.ts:66) and sortOutline's source order share.
fn is_type_kind(kind: SymbolKind) -> bool {
    matches!(
        kind,
        SymbolKind::Class | SymbolKind::Interface | SymbolKind::Struct | SymbolKind::Enum | SymbolKind::Trait
    )
}

/// Sort by Visibility rank, outline.ts VISIBILITY_RANK: unknown counts as
/// public.
fn visibility_rank(item: &OutlineItem) -> u8 {
    match item.visibility {
        Some(Visibility::Public) | None => 0,
        Some(Visibility::Protected) => 1,
        Some(Visibility::Package) => 2,
        Some(Visibility::Private) => 3,
    }
}

/// Whether any symbol carries visibility, hasVisibility (outline.ts).
fn has_visibility(items: &[OutlineItem]) -> bool {
    items.iter().any(|i| i.visibility.is_some() || has_visibility(&i.children))
}

/// Whether any symbol is a field or property, hasFields (outline.ts).
fn has_fields(items: &[OutlineItem]) -> bool {
    items.iter().any(|i| is_field_kind(i.kind) || has_fields(&i.children))
}

/// applyViewFilter (outline.ts): hides filtered-out symbols with their
/// members. Plain data, unit-testable.
pub fn apply_view_filter(items: &[OutlineItem], fields: bool, non_public: bool, out: &mut Vec<OutlineItem>) {
    if fields && non_public {
        out.extend(items.iter().cloned());
        return;
    }
    for item in items {
        if !fields && is_field_kind(item.kind) {
            continue;
        }
        if !non_public && item.visibility.is_some_and(|v| !matches!(v, Visibility::Public)) {
            continue;
        }
        let mut children = Vec::new();
        apply_view_filter(&item.children, fields, non_public, &mut children);
        let mut kept = item.clone();
        kept.children = children;
        out.push(kept);
    }
}

/// sortOutline (outline.ts): visibility rank then base-insensitive name
/// order, recursive. Plain data, unit-testable.
pub fn sort_outline(items: &mut [OutlineItem], alphabetical: bool, by_visibility: bool) {
    if alphabetical || by_visibility {
        items.sort_by(|a, b| {
            visibility_rank(a).cmp(&visibility_rank(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
    }
    for item in items {
        sort_outline(&mut item.children, alphabetical, by_visibility);
    }
}

/// The view options, StructureOptions (store.ts:238-253); narrowDown is
/// the File Structure popup's own toggle (store.ts:244/258, default on).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StructureOptions {
    pub alphabetical: bool,
    pub sort_by_visibility: bool,
    pub show_fields: bool,
    pub show_non_public: bool,
    pub show_inherited: bool,
    pub narrow_down: bool,
}

impl StructureOptions {
    /// The reference's defaults (store.ts:255-262): everything shown, source
    /// order, no inherited members, speed search narrows.
    pub fn default_on() -> Self {
        Self { show_fields: true, show_non_public: true, narrow_down: true, ..Default::default() }
    }

    /// The View Options button's pressed state, `narrowed` (StructureView.tsx:266).
    pub fn narrowed(self) -> bool {
        self.alphabetical
            || self.sort_by_visibility
            || !self.show_fields
            || !self.show_non_public
            || self.show_inherited
    }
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
            range_start: item.range.start,
            symbol_kind: item.kind,
            visibility: item.visibility,
            inherited: None,
            expandable: !item.children.is_empty(),
        });
        flatten_outline(&item.children, depth + 1, out);
    }
}

/// The kinds gotoClass keeps (ide-index SymbolFilter::Types doc: classes,
/// interfaces, structs, enums, traits, type aliases).
fn types_in<'a>(items: &'a [OutlineItem], out: &mut Vec<&'a OutlineItem>) {
    for item in items {
        if is_type_kind(item.kind) {
            out.push(item);
        }
        types_in(&item.children, out);
    }
}

/// `beta(int)` (jdtls) and `beta` name the same member, inherited.ts:23.
fn base_name(name: &str) -> &str {
    match name.find(['(', '<']) {
        Some(at) => name[..at].trim_end(),
        None => name,
    }
}

/// inheritedMembers (inherited.ts:51): BFS over one type's supertypes,
/// nearest declaration wins, `own` hides the type's and nearer supertypes'
/// members. Runs inside the host runtime (LSP wait_ready uses tokio timers).
pub async fn inherited_members(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    doc: ide_core::DocId,
    type_item: &OutlineItem,
) -> Vec<(OutlineItem, InheritedOrigin)> {
    const DEPTH: usize = 6;
    let mut own: HashSet<String> = type_item.children.iter().map(|c| base_name(&c.name).to_string()).collect();
    let mut seen: HashSet<(String, u32)> = HashSet::new();
    let mut out = Vec::new();
    let mut level: Vec<(PathBuf, Pos)> = vec![(path.clone(), type_item.selection_range.start)];
    for _ in 0..DEPTH {
        if level.is_empty() {
            break;
        }
        // Supertypes of this level, then their outlines; levels are
        // sequential (inherited.ts:67-97).
        let mut supers: Vec<HierarchyItem> = Vec::new();
        let mut next: Vec<(PathBuf, Pos)> = Vec::new();
        for (p, pos) in &level {
            let Ok(doc_at) = doc_for(host, p.clone(), doc).await else { continue };
            let Ok(items) = type_hierarchy(host, doc_at, *pos).await else { continue };
            for s in items {
                if seen.insert((s.path.to_string_lossy().to_string(), s.selection_range.start.line)) {
                    next.push((s.path.as_ref().to_path_buf(), s.selection_range.start));
                    supers.push(s);
                }
            }
        }
        for s in &supers {
            let Ok((doc_at, outline)) = outline_of(host, s.path.as_ref().to_path_buf(), doc).await else { continue };
            let _ = doc_at;
            let Some(decl) = type_at(&outline, s.selection_range.start.line) else { continue };
            for m in &decl.children {
                let name = base_name(&m.name).to_string();
                let skip = m.kind == SymbolKind::Constructor || is_type_kind(m.kind) || own.contains(&name);
                if skip {
                    continue;
                }
                own.insert(name);
                out.push((
                    m.clone(),
                    InheritedOrigin { path: s.path.as_ref().to_path_buf(), owner: base_name(&s.name).to_string() },
                ));
            }
        }
        level = next;
    }
    out
}

/// The type declared at `at` in `outline` (matched by its identifier's line),
/// inherited.ts typeAt.
fn type_at(items: &[OutlineItem], at: u32) -> Option<&OutlineItem> {
    for i in items {
        if is_type_kind(i.kind) && i.selection_range.start.line == at {
            return Some(i);
        }
        if i.range.start.line <= at
            && at <= i.range.end.line
            && let Some(deeper) = type_at(&i.children, at)
        {
            return Some(deeper);
        }
    }
    None
}

async fn type_hierarchy(
    host: &Arc<ide_host::Host>,
    doc: ide_core::DocId,
    pos: Pos,
) -> ide_core::IdeResult<Vec<HierarchyItem>> {
    ide_host::ops::lsp::lsp_type_hierarchy(host, WindowRegistry::MAIN, doc, pos, HierarchyDirection::Incoming).await
}

/// doc_open is idempotent for open files (commands.rs:11); the current doc
/// skips the re-open entirely.
async fn doc_for(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    current: ide_core::DocId,
) -> ide_core::IdeResult<ide_core::DocId> {
    let _ = current;
    let info = ide_host::ops::doc::doc_open(host, WindowRegistry::MAIN, path.clone()).await?;
    Ok(info.id)
}

/// The outline of a supertype's file, over a fresh doc open.
async fn outline_of(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    current: ide_core::DocId,
) -> ide_core::IdeResult<(ide_core::DocId, Vec<OutlineItem>)> {
    let doc = doc_for(host, path, current).await?;
    let items = ide_host::ops::doc::doc_outline(host, WindowRegistry::MAIN, doc).await?;
    Ok((doc, items))
}

/// Window events: Enter/click on a row wants the editor at the symbol's
/// selection range. The shell routes it through its open_editor_at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureToolWindowEvent {
    GotoSymbol {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    /// A registered action the menu/toolbar wants (expand/collapse/all,
    /// the six option toggles); the shell's drain runs it.
    RunAction {
        id: &'static str,
    },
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

/// Whether a flat row renders: no folded ancestor. The flatten keeps
/// source order, so the row's ancestors are the earlier rows on the path
/// back to depth 0 (useStructureExpansion's per-doc folds, 84a29b98a).
pub fn row_visible_by(depths: &[u32], expanded_at: &dyn Fn(usize) -> bool, idx: usize) -> bool {
    let mut stack: Vec<usize> = Vec::new();
    for (at, d) in depths.iter().enumerate().take(idx) {
        while let Some(last) = stack.last() {
            if depths[*last] >= *d {
                stack.pop();
            } else {
                break;
            }
        }
        stack.push(at);
    }
    stack.iter().all(|at| expanded_at(*at))
}

impl EventEmitter<StructureToolWindowEvent> for StructureToolWindow {}

/// The raw outline, kept beside the flattened rows so re-filtering and the
/// inherited walk do not re-request it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutlineDoc {
    pub items: Vec<OutlineItem>,
    pub doc: Option<ide_core::DocId>,
    pub language: String,
}

/// store.ts isMarkdownOutline: a Markdown file's outline is its heading
/// hierarchy; it keeps document order (no sorters) and its controls hide
/// (84a29b98a).
pub fn is_markdown_outline(language: &str) -> bool {
    language == "markdown" || language == "mdx"
}

/// store.ts setStructureExpansion: the explicit folds, kept per open
/// document (`byDoc`; the shell keys them by path, the doc the outline
/// tracks) until no editor is open. New symbols take the language's
/// default expansion, not the previous file's folds.
pub type StructureExpansion = HashMap<String, bool>;

/// A row's fold key: its symbol's line:col plus depth, matching the
/// outline.ts key's stability across sorts (same symbol, same key).
fn fold_key(row: &SymbolNode) -> String {
    format!("{}:{}:{}", row.line, row.col, row.depth)
}

pub struct StructureToolWindow {
    theme: IslandsTheme,
    state: StructureState,
    selected: Option<usize>,
    /// Flattened ranges, index-aligned with the Loaded rows.
    ranges: Vec<IdeRange>,
    /// Generation counter: a doc switch bumps it, stale folds drop.
    generation: u64,
    /// The explicit folds per open document (useStructureExpansion's
    /// `byDoc`, keyed by path), `true` = expanded; a row with no entry
    /// takes the language's default expansion (84a29b98a).
    expansion: HashMap<PathBuf, StructureExpansion>,
    /// View options, StructureOptions defaults (store.ts:255-262).
    options: StructureOptions,
    /// The unfiltered outline of the shown doc, for menu gating and the
    /// inherited walk.
    outline: OutlineDoc,
    /// Inherited members per type key ("line:col" of the identifier,
    /// inherited.ts typeKey), loaded when the toggle first flips on.
    inherited: Vec<(String, Vec<(OutlineItem, InheritedOrigin)>)>,
    inherited_supported: Option<bool>,
    /// The View Options popup, when open (the welcome more-menu pattern).
    view_menu: Option<Entity<PopupMenu>>,
    view_menu_at: Point<gpui_kit::Pixels>,
    focus_handle: FocusHandle,
    /// Per-control toolbar focus handles (one tab stop each, problems pane
    /// toolbar rule).
    expand_focus: FocusHandle,
    collapse_focus: FocusHandle,
    options_focus: FocusHandle,
    /// Tracks the symbol list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
    _load: Option<Task<()>>,
    _drain: Option<Task<()>>,
    _inherited: Option<Task<()>>,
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
            expansion: HashMap::new(),
            options: StructureOptions::default_on(),
            outline: OutlineDoc::default(),
            inherited: Vec::new(),
            inherited_supported: None,
            view_menu: None,
            view_menu_at: Point::new(px(0.), px(0.)),
            focus_handle: cx.focus_handle(),
            expand_focus: cx.focus_handle(),
            collapse_focus: cx.focus_handle(),
            options_focus: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
            _load: None,
            _drain: None,
            _inherited: None,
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

    /// The options the View Options menu edits, for actions and tests.
    pub fn options(&self) -> StructureOptions {
        self.options
    }

    pub fn set_options(&mut self, options: StructureOptions, cx: &mut Context<Self>) {
        let inherited_turned_on = options.show_inherited && !self.options.show_inherited;
        self.options = options;
        if inherited_turned_on {
            self.start_inherited_load(cx);
        }
        self.reflatten(cx);
    }

    /// Toggles one option, run_*.action ids run this; unknown ids pass.
    pub fn toggle_option(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut options = self.options;
        let changed = match id {
            "structure.sortAlphabetically" => {
                options.alphabetical = !options.alphabetical;
                true
            }
            "structure.sortByVisibility" => {
                options.sort_by_visibility = !options.sort_by_visibility;
                true
            }
            "structure.showFields" => {
                options.show_fields = !options.show_fields;
                true
            }
            "structure.showNonPublic" => {
                options.show_non_public = !options.show_non_public;
                true
            }
            "structure.showInherited" => {
                options.show_inherited = !options.show_inherited;
                true
            }
            "structure.expandAll" => {
                self.expand_all(cx);
                false
            }
            "structure.collapseAll" => {
                self.collapse_all(cx);
                false
            }
            _ => false,
        };
        if changed {
            self.set_options(options, cx);
        }
    }

    /// The rows' fold keys in tree order (allKeys, outline.ts:137).
    fn fold_keys(&self) -> Vec<String> {
        match &self.state {
            StructureState::Loaded(_, rows) => rows.iter().filter(|r| r.expandable).map(fold_key).collect(),
            _ => Vec::new(),
        }
    }

    /// Sets this doc's folds (store.ts setStructureExpansion: keys + the
    /// expanded set, or one boolean for Expand/Collapse All).
    fn set_expansion(&mut self, keys: &[String], expanded: impl Fn(&str) -> bool) {
        if keys.is_empty() {
            return;
        }
        let Some(path) = self.state.path().map(Path::to_path_buf) else { return };
        self.expansion.insert(path, keys.iter().map(|key| (key.clone(), expanded(key))).collect());
    }

    /// Expands every fold (the header menu's Expand All, now per doc).
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        let keys = self.fold_keys();
        self.set_expansion(&keys, |_| true);
        cx.notify();
    }

    /// Collapses every expandable row (Expand All's inverse, expand_all/
    /// collapse_all, StructureView.tsx:225-227).
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        let keys = self.fold_keys();
        self.set_expansion(&keys, |_| false);
        cx.notify();
    }

    /// Toggles one row's expansion (setExpanded, StructureView.tsx:166).
    fn toggle_row(&mut self, idx: usize, cx: &mut Context<Self>) {
        let StructureState::Loaded(_, rows) = &self.state else { return };
        let Some(row) = rows.get(idx) else { return };
        if !row.expandable {
            return;
        }
        let key = fold_key(row);
        let Some(path) = self.state.path().map(Path::to_path_buf) else { return };
        let default = self.default_expanded(row);
        let folds = self.expansion.entry(path).or_default();
        let next = !folds.get(&key).copied().unwrap_or(default);
        folds.insert(key, next);
        cx.notify();
    }

    /// A row with no explicit fold's expansion (StructureView's default:
    /// everything for code; a Markdown outline opens two heading tiers,
    /// 84a29b98a).
    fn default_expanded(&self, row: &SymbolNode) -> bool {
        if self.markdown() { row.depth < 1 } else { true }
    }

    /// Whether the shown doc is a Markdown outline (store.ts
    /// isMarkdownOutline).
    fn markdown(&self) -> bool {
        is_markdown_outline(&self.outline.language)
    }

    /// Whether the row renders expanded: its explicit fold, else the
    /// default (StructureView's `expansion?.get(key) ?? (!roots ||
    /// roots.has(key))`).
    fn row_expanded(&self, row: &SymbolNode) -> bool {
        let Some(path) = self.state.path() else { return false };
        self.expansion
            .get(path)
            .and_then(|folds| folds.get(&fold_key(row)).copied())
            .unwrap_or_else(|| self.default_expanded(row))
    }

    /// Loads the inherited members of the shown doc's types when the toggle
    /// first needs them (loadInherited, store.ts:87-116).
    fn start_inherited_load(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.outline.doc else { return };
        let Some(path) = self.state.path().map(Path::to_path_buf) else { return };
        let mut refs = Vec::new();
        types_in(&self.outline.items, &mut refs);
        let types: Vec<OutlineItem> = refs.into_iter().cloned().collect();
        if types.is_empty() {
            self.inherited_supported = Some(false);
            return;
        }
        let generation = self.generation;
        let language = self.outline.language.clone();
        let host = ipc::host(cx);
        let load_host = host.clone();
        let runtime = host.runtime.clone();
        self._inherited = Some(cx.spawn(async move |this, cx| {
            let host = load_host;
            let members = runtime
                .spawn(async move {
                    // probeHierarchy (store.ts:80): one request decides
                    // whether any server answers the hierarchy.
                    let probe = type_hierarchy(&host, doc, types[0].selection_range.start).await;
                    let supported = if language == "python" { true } else { probe.map(|_| true).unwrap_or(false) };
                    if !supported {
                        return (false, Vec::new());
                    }
                    let mut out = Vec::new();
                    for t in &types {
                        let key = format!("{}:{}", t.selection_range.start.line, t.selection_range.start.col);
                        let members = inherited_members(&host, path.clone(), doc, t).await;
                        out.push((key, members));
                    }
                    (true, out)
                })
                .await
                .unwrap_or((false, Vec::new()));
            let _ = this.update(cx, move |structure: &mut Self, cx| {
                if structure.generation != generation {
                    return;
                }
                structure.inherited_supported = Some(members.0);
                structure.inherited = members.1;
                structure.reflatten(cx);
            });
        }));
    }

    /// Rebuilds the flat rows from the outline + options.
    fn reflatten(&mut self, cx: &mut Context<Self>) {
        let StructureState::Loaded(path, _) = &self.state else { return };
        let path = path.clone();
        let mut filtered = Vec::new();
        apply_view_filter(&self.outline.items, self.options.show_fields, self.options.show_non_public, &mut filtered);
        // A Markdown outline keeps document order (store.ts outlineNodes
        // passes !markdown to both sorters, 84a29b98a).
        let markdown = self.markdown();
        sort_outline(
            &mut filtered,
            !markdown && self.options.alphabetical,
            !markdown && self.options.sort_by_visibility,
        );
        let mut rows = Vec::new();
        let mut ranges = Vec::new();
        build_rows(self.options.show_inherited, &self.inherited, &filtered, 0, &mut rows, &mut ranges);
        self.ranges = ranges;
        self.state = StructureState::Loaded(path, rows);
        self.selected = self.selected.filter(|at| *at < self.flat_len());
        cx.notify();
    }

    fn flat_len(&self) -> usize {
        match &self.state {
            StructureState::Loaded(_, rows) => rows.len(),
            _ => 0,
        }
    }

    /// The shell calls this when the active editor changes: the outline
    /// follows the doc (StructureView's useOutline path switch, store.ts:77
    /// re-requests docOutline per path). Clearing = no editor open.
    pub fn set_document(&mut self, path: Option<PathBuf>, doc: Option<ide_core::DocId>, cx: &mut Context<Self>) {
        let Some(path) = path else {
            self.state = StructureState::NoFile;
            self.selected = None;
            self.ranges.clear();
            self.outline = OutlineDoc::default();
            self.inherited.clear();
            self.inherited_supported = None;
            // No editor open = every tracked doc is gone (store.ts drops
            // a doc's folds on its docClosed).
            self.expansion.clear();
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
        self.inherited.clear();
        self.inherited_supported = None;
        // The View Options menu closes on a document change and does not
        // reopen on its own (84a29b98a).
        self.view_menu = None;
        // A same-doc refresh keeps the doc's folds (84a29b98a: kept per
        // open document until it is closed); a new file takes the
        // language's default expansion.
        self.expansion.retain(|shown, _| shown == &path);
        cx.notify();

        let host = ipc::host(cx);
        let generation = self.generation;
        let options = self.options;
        let load = cx.spawn(async move |this, cx| {
            let result = load_outline_doc(&host, path.clone(), doc).await;
            let _ = this.update(cx, move |structure: &mut Self, cx| {
                // A doc switch raced this fold: stale, drop it.
                if structure.generation != generation {
                    return;
                }
                match result {
                    Ok((items, doc, language)) => {
                        structure.outline = OutlineDoc { items, doc: Some(doc), language };
                        structure.state = StructureState::Loaded(path.clone(), Vec::new());
                        if structure.options.show_inherited {
                            structure.start_inherited_load(cx);
                        }
                        structure.reflatten(cx);
                        let _ = options;
                        cx.notify();
                    }
                    Err(e) => {
                        structure.state = StructureState::Failed(path, e.to_string());
                        cx.notify();
                    }
                }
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
                        let doc = structure.outline.doc;
                        structure.load(path, doc, cx);
                    }
                });
            }
        }));
    }

    /// Enter on the selected row jumps to its symbol (StructureView's
    /// navigate -> openLocation); inherited rows open the owner's file.
    fn activate_selected(&mut self, cx: &mut Context<Self>) {
        let StructureState::Loaded(path, rows) = &self.state else { return };
        let Some(at) = self.selected.filter(|at| *at < rows.len()) else {
            return;
        };
        let row = &rows[at];
        let target = match &row.inherited {
            Some(origin) => origin.path.clone(),
            None => path.clone(),
        };
        cx.emit(StructureToolWindowEvent::GotoSymbol { path: target, line: row.line, col: row.col });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let StructureState::Loaded(_, rows) = &self.state else { return };
        if rows.is_empty() {
            return;
        }
        let visible_len = self.visible_indices().len();
        let last = visible_len.saturating_sub(1);
        match event.keystroke.key.as_ref() {
            "down" => {
                self.selected = Some(self.visible_after(self.selected, 1).unwrap_or(0).min(last));
                cx.notify();
                cx.stop_propagation();
            }
            "up" => {
                self.selected = Some(self.visible_after(self.selected, -1).unwrap_or(last));
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => self.activate_selected(cx),
            "right" => {
                if let Some(at) = self.selected.filter(|at| !self.row_expanded_at(*at)) {
                    self.toggle_row(at, cx);
                }
            }
            "left" => {
                if let Some(at) = self.selected.filter(|at| self.row_expanded_at(*at) && self.row_expandable(*at)) {
                    self.toggle_row(at, cx);
                }
            }
            _ => {}
        }
    }

    fn row_expandable(&self, at: usize) -> bool {
        match &self.state {
            StructureState::Loaded(_, rows) => rows.get(at).is_some_and(|r| r.expandable),
            _ => false,
        }
    }

    /// Whether the row at `at` renders expanded (its fold or the default).
    fn row_expanded_at(&self, at: usize) -> bool {
        match &self.state {
            StructureState::Loaded(_, rows) => rows.get(at).is_some_and(|row| self.row_expanded(row)),
            _ => false,
        }
    }

    /// Indices of the rows that render (no folded ancestor).
    fn visible_indices(&self) -> Vec<usize> {
        let StructureState::Loaded(_, rows) = &self.state else { return Vec::new() };
        let depths: Vec<u32> = rows.iter().map(|r| r.depth).collect();
        let expanded_at = |idx: usize| self.row_expanded_at(idx);
        (0..rows.len()).filter(|idx| row_visible_by(&depths, &expanded_at, *idx)).collect()
    }

    /// The visible row `delta` steps from `at` (0 when none selected).
    fn visible_after(&self, at: Option<usize>, delta: i32) -> Option<usize> {
        let visible = self.visible_indices();
        let pos = at.and_then(|at| visible.iter().position(|v| *v == at)).unwrap_or(0) as i32;
        let next = (pos + delta).clamp(0, visible.len() as i32 - 1).max(0) as usize;
        visible.get(next).copied()
    }

    /// Opens the View Options menu at the filter button (PopupMenu::build +
    /// dismiss subscription + focus, the welcome more-menu pattern).
    fn open_view_menu(&mut self, position: Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        let items = self.outline.items.clone();
        let visibility = has_visibility(&items);
        let fields = has_fields(&items);
        let inherited_supported = self.inherited_supported.unwrap_or(false);
        let options = self.options;
        let weak = cx.entity().downgrade();
        let sort_label = tx.tx("Sort Alphabetically", &[]);
        let visibility_label = tx.tx("Sort by Visibility", &[]);
        let fields_label = tx.tx("Show fields", &[]);
        let non_public_label = tx.tx("Show non-public", &[]);
        let inherited_label = tx.tx("Show inherited members", &[]);
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            menu = menu.item(
                PopupMenuItem::new(sort_label)
                    .checked(options.alphabetical)
                    .on_click(toggle_run(weak.clone(), "structure.sortAlphabetically")),
            );
            if visibility {
                menu = menu.item(
                    PopupMenuItem::new(visibility_label)
                        .checked(options.sort_by_visibility)
                        .on_click(toggle_run(weak.clone(), "structure.sortByVisibility")),
                );
            }
            if fields || !options.show_fields {
                menu = menu.item(
                    PopupMenuItem::new(fields_label)
                        .checked(options.show_fields)
                        .on_click(toggle_run(weak.clone(), "structure.showFields")),
                );
            }
            if visibility {
                menu = menu.item(
                    PopupMenuItem::new(non_public_label)
                        .checked(options.show_non_public)
                        .on_click(toggle_run(weak.clone(), "structure.showNonPublic")),
                );
            }
            if inherited_supported {
                menu = menu.item(
                    PopupMenuItem::new(inherited_label)
                        .checked(options.show_inherited)
                        .on_click(toggle_run(weak, "structure.showInherited")),
                );
            }
            menu
        });
        cx.subscribe(&menu, |pane, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            pane.view_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.view_menu = Some(menu);
        self.view_menu_at = position;
        cx.notify();
    }

    /// One toolbar button (IconButton size="small"), the problems pane's
    /// tool_button shape: a real tab stop, click + keyboard activation.
    /// A disabled button keeps its look but ignores input (the View Options
    /// control of a Markdown outline, 84a29b98a).
    #[allow(clippy::too_many_arguments)]
    fn tool_button(
        &self,
        id: &'static str,
        label: String,
        focus: FocusHandle,
        pressed: bool,
        disabled: bool,
        handler: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> impl IntoElement {
        let handler = std::rc::Rc::new(handler);
        let key_handler = handler.clone();
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS.control;
        div()
            .id(id)
            .h(px(row_height(&self.theme)))
            .flex()
            .items_center()
            .px(px(spacing.one + spacing.half))
            .rounded(px(radius))
            .when(!disabled && pressed, |el| el.bg(theme.palette.bg_toolbar_selected))
            .when(!disabled && !pressed, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
            .role(Role::Button)
            .aria_label(label.clone())
            .track_focus(&focus)
            .tab_index(0)
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .when(!disabled, |el| {
                el.on_click(move |event: &ClickEvent, window, cx| handler(event, window, cx)).on_key_down(
                    move |event: &KeyDownEvent, window, cx| {
                        if key_activates(event) {
                            key_handler(&ClickEvent::default(), window, cx);
                        }
                    },
                )
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)).text_color(
                if disabled {
                    theme.ink_faint()
                } else if pressed {
                    theme.ink()
                } else {
                    theme.ink_secondary()
                },
            ))
            .a11y_disabled(disabled)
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
                // The outline starts with the file's symbols, as in IntelliJ:
                // no docked file root (84a29b98a dropped StructureView's
                // FileRoot; the header toolbar carries the controls).
                let row_h = row_height(&self.theme);
                let _ = path;
                let depths: Vec<u32> = rows.iter().map(|r| r.depth).collect();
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
                            .children(rows.iter().enumerate().filter_map(|(idx, row)| {
                                let expanded_here = self.row_expanded_at(idx);
                                if !row_visible_by(&depths, &|at| self.row_expanded_at(at), idx) {
                                    return None;
                                }
                                let selected = self.selected == Some(idx);
                                let collapsed_here = !expanded_here;
                                let expandable = row.expandable;
                                let mut el = div()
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
                                    }));
                                if expandable {
                                    let chevron = if collapsed_here {
                                        Icon::default()
                                            .data(CHEVRON_RIGHT_SVG)
                                            .with_size(px(ICON_SIZE))
                                            .text_color(theme.ink_muted())
                                    } else {
                                        Icon::default()
                                            .data(CHEVRON_DOWN_SVG)
                                            .with_size(px(ICON_SIZE))
                                            .text_color(theme.ink_muted())
                                    };
                                    el = el
                                        .child(
                                            div()
                                                .id(("structure-chevron", idx))
                                                .role(Role::Button)
                                                .aria_label(if collapsed_here {
                                                    tx.tx("Expand", &[]).to_string()
                                                } else {
                                                    tx.tx("Collapse", &[]).to_string()
                                                })
                                                .on_click(cx.listener(move |structure, event: &ClickEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    structure.toggle_row(idx, cx);
                                                    let _ = event;
                                                })),
                                        )
                                        .child(chevron);
                                } else {
                                    el = el
                                        .child(div().id(("structure-chevron-slot", idx)).w(px(ICON_SIZE)).flex_none());
                                }
                                Some(
                                    el.child(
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
                                            .text_color(if selected {
                                                theme.accent()
                                            } else if row.inherited.is_some() {
                                                theme.ink_muted()
                                            } else {
                                                theme.ink()
                                            }),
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
                                    .when_some(
                                        row.inherited.as_ref().map(|origin| format!("↑{}", origin.owner)),
                                        |el, owner| {
                                            el.child(
                                                Label::new(owner)
                                                    .id(("structure-inherited-owner", idx))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink_faint()),
                                            )
                                        },
                                    ),
                                )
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

/// Enter/Space accept a row-button (the shell's problems pane helper rule).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

/// A menu item's click arm: emit RunAction, the shell's drain runs it.
fn toggle_run(
    weak: gpui_kit::gpui::WeakEntity<StructureToolWindow>,
    id: &'static str,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static {
    move |_, _, cx| {
        weak.update(cx, |structure, cx| {
            structure.view_menu = None;
            cx.emit(StructureToolWindowEvent::RunAction { id });
            cx.notify();
        })
        .ok();
    }
}

/// row_visible is the pub sibling above (render's hot path uses it).
//
// row_visible's recursive pair, building rows and ranges together so the
// two stay index-aligned: the tree's rows first, then the type's inherited
// members after its own ones (withInherited, outline.ts:24), then the
// children. Inherited rows carry no range (never caret-selected).
#[allow(clippy::too_many_arguments)]
fn build_rows(
    show_inherited: bool,
    inherited: &[(String, Vec<(OutlineItem, InheritedOrigin)>)],
    items: &[OutlineItem],
    depth: u32,
    rows: &mut Vec<SymbolNode>,
    ranges: &mut Vec<IdeRange>,
) {
    for item in items {
        let range = IdeRange {
            start_line: item.range.start.line,
            start_col: item.range.start.col,
            end_line: item.range.end.line,
            end_col: item.range.end.col,
        };
        rows.push(SymbolNode {
            name: item.name.clone(),
            kind: kind_label(item.kind),
            detail: item.detail.clone(),
            line: item.selection_range.start.line,
            col: item.selection_range.start.col,
            depth,
            range_start: item.range.start,
            symbol_kind: item.kind,
            visibility: item.visibility,
            inherited: None,
            expandable: !item.children.is_empty() || (show_inherited && inherited_member_count(inherited, item) > 0),
        });
        ranges.push(range);
        if show_inherited && let Some((_, members)) = inherited_key(inherited, item) {
            for (member, origin) in members {
                rows.push(SymbolNode {
                    name: member.name.clone(),
                    kind: kind_label(member.kind),
                    detail: member.detail.clone(),
                    line: member.selection_range.start.line,
                    col: member.selection_range.start.col,
                    depth: depth + 1,
                    range_start: member.range.start,
                    symbol_kind: member.kind,
                    visibility: member.visibility,
                    inherited: Some(origin.clone()),
                    expandable: false,
                });
                ranges.push(IdeRange { start_line: u32::MAX, start_col: 0, end_line: 0, end_col: 0 });
            }
        }
        build_rows(show_inherited, inherited, &item.children, depth + 1, rows, ranges);
    }
}

fn inherited_key<'a>(
    inherited: &'a [(String, Vec<(OutlineItem, InheritedOrigin)>)],
    item: &OutlineItem,
) -> Option<&'a (String, Vec<(OutlineItem, InheritedOrigin)>)> {
    let key = format!("{}:{}", item.selection_range.start.line, item.selection_range.start.col);
    inherited.iter().find(|(k, _)| *k == key)
}

fn inherited_member_count(inherited: &[(String, Vec<(OutlineItem, InheritedOrigin)>)], item: &OutlineItem) -> usize {
    inherited_key(inherited, item).map(|(_, members)| members.len()).unwrap_or(0)
}

/// Spawns doc_outline for a path, opening the doc when the shell did not
/// hand one over (doc_open is idempotent for open files, commands.rs:11).
/// Returns the items with the doc id and language the inherited walk needs.
pub async fn load_outline_doc(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    doc: Option<ide_core::DocId>,
) -> ide_core::IdeResult<(Vec<OutlineItem>, ide_core::DocId, String)> {
    // doc_open/doc_outline reach LSP wait_ready, which uses tokio timers: run
    // inside the host runtime, never a bare GPUI executor thread. The Arc
    // moves into the task ('static); the caller keeps its own handle.
    let host = host.clone();
    let handle = host.runtime.clone();
    handle
        .spawn(async move {
            let info = match doc {
                Some(doc) => ide_host::ops::doc::doc_snapshot(&host, WindowRegistry::MAIN, doc).await?,
                None => ide_host::ops::doc::doc_open(&host, WindowRegistry::MAIN, path.clone()).await?,
            };
            let items = ide_host::ops::doc::doc_outline(&host, WindowRegistry::MAIN, info.id).await?;
            Ok((items, info.id, info.language.0.clone()))
        })
        .await
        .map_err(|e| ide_core::error::IdeError::internal(e.to_string()))?
}

/// Spawns doc_outline for a path, opening the doc when the shell did not
/// hand one over. Kept for the shell's File Structure picker (main.rs).
pub async fn load_outline(
    host: &Arc<ide_host::Host>,
    path: PathBuf,
    doc: Option<ide_core::DocId>,
) -> ide_core::IdeResult<Vec<OutlineItem>> {
    load_outline_doc(host, path, doc).await.map(|(items, _, _)| items)
}

impl Render for StructureToolWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let options = self.options;
        let narrowed = options.narrowed();
        // A Markdown outline keeps document order and its controls stay
        // inert; an outline with no expandable rows has nothing to fold
        // (84a29b98a: View Options hide for a symbol-less file).
        let markdown = self.markdown();
        let can_expand = !self.fold_keys().is_empty();
        let expand_label = tx.tx("Expand All", &[]).to_string();
        let collapse_label = tx.tx("Collapse All", &[]).to_string();
        let view_options_label = tx.tx("View Options", &[]).to_string();
        let options_focus = self.options_focus.clone();
        let expand_focus = self.expand_focus.clone();
        let collapse_focus = self.collapse_focus.clone();
        let view_menu_open = self.view_menu.is_some();
        let toolbar = div()
            .id("structure-toolbar")
            .flex_none()
            .h(px(row_height(&self.theme)))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.half))
            .px(px(IslandsTheme::SPACING.two))
            .border_b_1()
            .border_color(self.theme.hairline())
            .child(
                Label::new(tx.tx("Structure", &[]))
                    .id("structure-title")
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(self.theme.ink_secondary()),
            )
            .child(div().flex_1())
            .child(self.tool_button(
                "structure-expand-all",
                expand_label,
                expand_focus,
                false,
                !can_expand,
                cx.listener(|structure, _: &ClickEvent, _, cx| structure.expand_all(cx)),
            ))
            .child(self.tool_button(
                "structure-collapse-all",
                collapse_label,
                collapse_focus,
                false,
                !can_expand,
                cx.listener(|structure, _: &ClickEvent, _, cx| structure.collapse_all(cx)),
            ))
            .child(self.tool_button(
                "structure-view-options",
                view_options_label,
                options_focus,
                !markdown && narrowed,
                markdown || !can_expand,
                cx.listener(move |structure, event: &ClickEvent, window, cx| {
                    let position = Point::new(event.position().x, event.position().y);
                    structure.open_view_menu(position, window, cx);
                }),
            ))
            .role(Role::Heading);
        let menu = self.view_menu.clone().map(|menu| {
            let at = self.view_menu_at;
            div().id("structure-view-menu").absolute().top(at.y).left(at.x).child(menu)
        });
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
            .child(toolbar)
            .child(self.body(cx))
            .when_some(menu, |this, menu| this.child(menu))
            .when(view_menu_open, |this| this)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Range, SymbolKind};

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
        assert!(rows[0].expandable);
        assert_eq!(rows[1].name, "open");
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[1].kind, "method");
        assert!(!rows[1].expandable);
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

    #[test]
    fn view_filter_hides_fields_and_non_public_with_members() {
        let mut private = outline("hidden", SymbolKind::Method, 5, 4, vec![]);
        private.visibility = Some(Visibility::Private);
        let field = outline("x", SymbolKind::Field, 1, 4, vec![]);
        let class = outline("A", SymbolKind::Class, 0, 0, vec![field, private]);
        // Everything shown: nothing drops.
        let mut out = Vec::new();
        apply_view_filter(std::slice::from_ref(&class), true, true, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].children.len(), 2);
        // Fields off: the field goes, the method stays.
        let mut out = Vec::new();
        apply_view_filter(std::slice::from_ref(&class), false, true, &mut out);
        assert_eq!(out[0].children.len(), 1);
        assert_eq!(out[0].children[0].name, "hidden");
        // Non-public off: the private method goes.
        let mut out = Vec::new();
        apply_view_filter(&[class], true, false, &mut out);
        assert_eq!(out[0].children.len(), 1);
        assert_eq!(out[0].children[0].name, "x");
    }

    #[test]
    fn sort_outline_orders_visibility_then_name_recursively() {
        let mut b = outline("b", SymbolKind::Method, 0, 0, vec![]);
        b.visibility = Some(Visibility::Private);
        let a = outline("a", SymbolKind::Method, 0, 0, vec![]);
        let mut items = vec![b, a];
        sort_outline(&mut items, true, false);
        assert_eq!(items[0].name, "a");
        let mut pub_b = outline("b", SymbolKind::Method, 0, 0, vec![]);
        pub_b.visibility = Some(Visibility::Public);
        let mut priv_a = outline("a", SymbolKind::Method, 0, 0, vec![]);
        priv_a.visibility = Some(Visibility::Private);
        let mut items = vec![priv_a, pub_b];
        sort_outline(&mut items, false, true);
        // Public outranks private regardless of the name order.
        assert_eq!(items[0].name, "b");
    }

    #[test]
    fn options_defaults_and_narrowed_match_the_reference() {
        let defaults = StructureOptions::default_on();
        assert!(defaults.show_fields && defaults.show_non_public);
        assert!(!defaults.alphabetical && !defaults.show_inherited);
        assert!(!defaults.narrowed());
        assert!(StructureOptions { show_inherited: true, ..defaults }.narrowed());
    }

    #[test]
    fn base_name_strips_parameter_lists() {
        assert_eq!(base_name("beta(int)"), "beta");
        assert_eq!(base_name("map<K, V>"), "map");
        assert_eq!(base_name("plain"), "plain");
    }

    #[test]
    fn type_at_matches_by_identifier_line() {
        let class = outline("A", SymbolKind::Class, 0, 0, vec![]);
        let func = outline("f", SymbolKind::Function, 5, 0, vec![]);
        let items = vec![class, func];
        assert_eq!(type_at(&items, 0).unwrap().name, "A");
        assert!(type_at(&items, 5).is_none());
    }

    #[test]
    fn has_visibility_and_fields_walk_children() {
        let field = outline("x", SymbolKind::Field, 1, 0, vec![]);
        let class = outline("A", SymbolKind::Class, 0, 0, vec![field]);
        assert!(has_fields(std::slice::from_ref(&class)));
        assert!(!has_visibility(&[class]));
        let mut m = outline("m", SymbolKind::Method, 2, 0, vec![]);
        m.visibility = Some(Visibility::Protected);
        assert!(has_visibility(&[m]));
    }

    #[test]
    fn markdown_outline_detection_matches_the_reference() {
        // store.ts isMarkdownOutline: markdown and mdx alone.
        assert!(is_markdown_outline("markdown"));
        assert!(is_markdown_outline("mdx"));
        assert!(!is_markdown_outline("markdown-extra"));
        assert!(!is_markdown_outline("typescript"));
    }

    #[test]
    fn fold_keys_stay_stable_across_sorts_and_folds() {
        // outline.ts keys a node by its position path: same symbol, same
        // key whatever the sort; the fold key keeps the two-level shape
        // (84a29b98a's per-doc folds).
        let items =
            vec![outline("Zebra", SymbolKind::Key, 0, 0, vec![]), outline("Apple", SymbolKind::Key, 10, 0, vec![])];
        let mut rows = Vec::new();
        flatten_outline(&items, 0, &mut rows);
        let mut sorted = items.clone();
        sort_outline(&mut sorted, true, false);
        let mut sorted_rows = Vec::new();
        flatten_outline(&sorted, 0, &mut sorted_rows);
        assert_eq!(sorted_rows[0].name, "Apple");
        fn keys(rows: &[SymbolNode]) -> Vec<(String, String)> {
            rows.iter().map(|r| (r.name.clone(), super::fold_key(r))).collect()
        }
        let mut unsorted_keys = keys(&rows);
        let mut sorted_keys = keys(&sorted_rows);
        unsorted_keys.sort();
        sorted_keys.sort();
        assert_eq!(unsorted_keys, sorted_keys);
    }

    #[test]
    fn row_visibility_follows_the_expanded_folds() {
        // Title > Section > Subsection: a folded Section hides its child.
        let depths = [0u32, 1, 2];
        let expanded: Vec<bool> = vec![true, false, true];
        assert!(row_visible_by(&depths, &|at| expanded[at], 0));
        assert!(row_visible_by(&depths, &|at| expanded[at], 1));
        assert!(!row_visible_by(&depths, &|at| expanded[at], 2));
        // All open: every row renders.
        assert!(row_visible_by(&depths, &|_| true, 2));
    }

    #[test]
    fn markdown_keeps_document_order_despite_sorters() {
        // store.ts outlineNodes: !markdown gates both sorters; a markdown
        // outline with Sort Alphabetically on keeps document order
        // (84a29b98a).
        let items =
            vec![outline("Zebra", SymbolKind::Key, 0, 0, vec![]), outline("Apple", SymbolKind::Key, 4, 0, vec![])];
        let markdown = is_markdown_outline("markdown");
        let mut nodes = items.clone();
        sort_outline(&mut nodes, !markdown && true, !markdown && false);
        assert_eq!(nodes[0].name, "Zebra");
        let mut code = items;
        sort_outline(&mut code, true, false);
        assert_eq!(code[0].name, "Apple");
    }
}
