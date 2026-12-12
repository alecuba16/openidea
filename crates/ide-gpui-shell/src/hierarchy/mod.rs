//! Type Hierarchy dialog (code-insight/hierarchy.ts): ⌃H opens the caret
//! type's hierarchy tree over `lsp_type_hierarchy`, one level per expand,
//! direction switch between supertypes and subtypes, rows open the type.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, ScrollHandle, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::{DocId, IdeError, Pos, RequestId};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::{lsp_call_hierarchy, lsp_type_hierarchy};
use ide_lsp::types::{CallHierarchy, HierarchyDirection, HierarchyItem};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// The docked Hierarchy tool window pane (window.rs).
pub mod window;

/// The tree's root id, hierarchy.ts ROOT_ID.
pub const ROOT_ID: &str = "root";

/// The catalog lookup the find surfaces share.
fn tx(cx: &App, key: &str, params: &[(&str, String)]) -> String {
    let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
    i18n::text_catalogs(cx).tx(key, &borrowed)
}

/// hierarchy.ts directionLabel for the type tree.
pub fn direction_label(direction: HierarchyDirection) -> &'static str {
    match direction {
        HierarchyDirection::Incoming => "Supertypes",
        HierarchyDirection::Outgoing => "Subtypes",
    }
}

/// hierarchy.ts noneFoundLabel for the type tree.
pub fn none_found_label(direction: HierarchyDirection) -> &'static str {
    match direction {
        HierarchyDirection::Incoming => "— no supertypes found",
        HierarchyDirection::Outgoing => "— no subtypes found",
    }
}

/// hierarchy.ts childId: the parent chain plus the item's position, unique
/// per parent (a recursive type has a fresh id on every level).
pub fn child_id(parent: &str, item: &HierarchyItem) -> String {
    let p = item.selection_range.start;
    format!("{parent}/{}:{}:{}:{}", item.path.display(), p.line, p.col, item.name)
}

/// hierarchy.ts itemKey: position-unique, the same symbol always the same.
fn item_key(item: &HierarchyItem) -> String {
    let p = item.selection_range.start;
    format!("{}:{}:{}:{}", item.path.display(), p.line, p.col, item.name)
}

/// The root type, hierarchy.ts HierarchyRoot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierarchyRoot {
    pub name: String,
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
}

/// One tree node, hierarchy.ts HierarchyNode.
#[derive(Clone, Debug)]
pub struct HierarchyNode {
    pub id: String,
    pub item: HierarchyItem,
    /// The node repeats an ancestor: kept a leaf, marked recursive.
    pub recursion: bool,
    /// The level below has loaded (empty or not); None = not loaded.
    pub has_children: Option<bool>,
}

/// The fold of one loaded level, hierarchy.ts setChildren: dedupe by id,
/// recursion against the ancestors' keys, first-seen order kept. Pure, the
/// tree-building unit-test target.
pub fn build_nodes(parent_keys: &[String], items: &[HierarchyItem], parent: &str) -> Vec<HierarchyNode> {
    let ancestors: HashSet<&String> = parent_keys.iter().collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut nodes = Vec::new();
    for item in items {
        let id = child_id(parent, item);
        if !seen.insert(id.clone()) {
            continue;
        }
        let key = item_key(item);
        let recursion = ancestors.contains(&key);
        nodes.push(HierarchyNode { id, item: item.clone(), recursion, has_children: None });
    }
    nodes
}

/// A parent's id and its ancestors' keys, what one level load needs.
#[derive(Clone, Debug)]
pub struct LevelRequest {
    pub parent_id: String,
    pub item: HierarchyItem,
    pub parent_keys: Vec<String>,
}

/// Level request for a node's children, hierarchy.ts loadChildren.
pub fn level_request(node: &HierarchyNode, parent_keys: &[String]) -> LevelRequest {
    LevelRequest {
        parent_id: node.id.clone(),
        item: node.item.clone(),
        parent_keys: {
            let mut keys = parent_keys.to_vec();
            keys.push(item_key(&node.item));
            keys
        },
    }
}

/// The root's level request: the root itself is the first "ancestor", so a
/// self-reference marks recursive (rootKey's role in setChildren).
pub fn root_level_request(root: &HierarchyRoot, direction: HierarchyDirection) -> HierarchyRootRequest {
    HierarchyRootRequest { root: root.clone(), direction }
}

/// The root's request shape.
#[derive(Clone, Debug)]
pub struct HierarchyRootRequest {
    pub root: HierarchyRoot,
    pub direction: HierarchyDirection,
}

/// What activating a node opens, hierarchy.ts hierarchyTarget for the type
/// tree: the symbol's own selection.
pub fn node_target(item: &HierarchyItem) -> (PathBuf, u32, u32) {
    let at = item.selection_range.start;
    (item.path.as_ref().to_path_buf(), at.line, at.col)
}

/// The caret query one open needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HierarchyQuery {
    pub doc: DocId,
    pub pos: Pos,
}

/// One level's load result: the request's items or the error.
#[derive(Clone, Debug)]
pub enum LevelOutcome {
    Loaded { parent_id: String, nodes: Vec<HierarchyNode> },
    Failed { parent_id: String, message: String },
}

/// Spawns one `lsp_type_hierarchy` call on the host runtime. Pure plumbing,
/// the call is the TS dialog's `request(mode: "type", …)`.
pub fn spawn_type_level(
    cx: &App,
    request: RequestId,
    doc: DocId,
    pos: Pos,
    direction: HierarchyDirection,
) -> tokio::task::JoinHandle<ide_core::IdeResult<Vec<HierarchyItem>>> {
    let host = ipc::host(cx);
    let runtime = host.runtime.clone();
    runtime.spawn(async move {
        let _ = host.begin_request(request);
        let result = lsp_type_hierarchy(&host, WindowRegistry::MAIN, request, doc, pos, direction).await;
        host.end_request(request);
        result
    })
}

/// The Type Hierarchy dialog, HierarchyDialog.tsx: direction switch, the
/// tree with lazy levels, click-to-open rows, Escape closes.
pub struct HierarchyDialog {
    theme: IslandsTheme,
    mode: HierarchyMode,
    root: Option<HierarchyRoot>,
    /// Parent id → its loaded children; ROOT_ID → the top level.
    children: HashMap<String, Vec<HierarchyNode>>,
    failed: HashSet<String>,
    direction: HierarchyDirection,
    loading: bool,
    /// Expanded ids (inclusive of ROOT_ID while the top level shows).
    expanded: HashSet<String>,
    focus_handle: FocusHandle,
    super_focus_handle: FocusHandle,
    sub_focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    query: Option<HierarchyQuery>,
    _drain: Option<Task<()>>,
    /// Call-hierarchy mode's root item, when the server prepared one.
    call_root: Option<HierarchyItem>,
    /// The last load's error, shown in the body's failed state.
    error: Option<String>,
}

/// The dialog's mode, showHierarchy's two entries. Call rides the same
/// dialog so ⌃⌥H reuses the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HierarchyMode {
    Type,
    Call,
}

impl HierarchyDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            mode: HierarchyMode::Type,
            root: None,
            children: HashMap::new(),
            failed: HashSet::new(),
            direction: HierarchyDirection::Outgoing,
            loading: false,
            expanded: HashSet::new(),
            focus_handle: cx.focus_handle(),
            super_focus_handle: tabbable(cx),
            sub_focus_handle: tabbable(cx),
            close_focus_handle: tabbable(cx),
            scroll_handle: ScrollHandle::new(),
            query: None,
            _drain: None,
            call_root: None,
            error: None,
        };
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        let _ = window;
        this
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// Whether a hierarchy tree is loaded (HierarchyView's `root` check,
    /// HierarchyView.tsx:181). The tool window pane reads this to pick its
    /// hint empty state.
    pub fn has_root(&self) -> bool {
        self.root.is_some()
    }

    /// The header without the dialog's Close button, for the docked tool
    /// window mirror (HierarchyTabs carries the direction switches there).
    /// Same switches as [`Self::header`], no modal chrome.
    pub fn docked_header(&self, cx: &Context<Self>) -> AnyElement {
        self.header(cx).into_any_element()
    }

    /// The tree body as the docked pane's content: the same rows the
    /// modal shows (HierarchyView renders the shared state's tree).
    pub fn docked_body(&self, cx: &Context<Self>) -> AnyElement {
        self.body(cx).into_any_element()
    }

    /// navigate.typeHierarchy / navigate.callHierarchy: opens the hierarchy
    /// of the symbol at the caret. showHierarchy's root seed + loadRoot.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        mode: HierarchyMode,
        query: HierarchyQuery,
        symbol: String,
        path: PathBuf,
        pos: Pos,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            // One open at a time: the drain of the previous load is replaced
            // below, its host request ends with the op's own task.
            self.loading = false;
        }
        self.mode = mode;
        // A mode switch resets the direction, showHierarchy's rule.
        self.direction =
            if mode == HierarchyMode::Call { HierarchyDirection::Incoming } else { HierarchyDirection::Outgoing };
        self.root = Some(HierarchyRoot { name: symbol, path, line: pos.line, col: pos.col });
        self.children.clear();
        self.failed.clear();
        self.expanded.clear();
        self.expanded.insert(ROOT_ID.to_string());
        self.loading = true;
        self.query = Some(query);
        cx.notify();
        self.load_root(window, cx);
    }

    /// loadRoot: the root's level through the mode's op.
    fn load_root(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self.query.clone() else { return };
        let Some(root) = self.root.clone() else { return };
        let mode = self.mode;
        let direction = self.direction;
        let request = ipc::next_request_id();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let run = runtime.spawn(async move {
            match mode {
                HierarchyMode::Type => {
                    let _ = host.begin_request(request);
                    let r =
                        lsp_type_hierarchy(&host, WindowRegistry::MAIN, request, query.doc, query.pos, direction).await;
                    host.end_request(request);
                    r.map(|items| (items, None))
                }
                HierarchyMode::Call => {
                    let _ = host.begin_request(request);
                    let r =
                        lsp_call_hierarchy(&host, WindowRegistry::MAIN, request, query.doc, query.pos, direction).await;
                    host.end_request(request);
                    r.map(|ch: CallHierarchy| (ch.items, ch.root))
                }
            }
        });
        let drain = cx.spawn_in(window, async move |this, cx| {
            let result = run.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |dialog, _window, cx| {
                dialog.loading = false;
                let _ = root;
                match result {
                    Ok((items, call_root)) => {
                        if mode == HierarchyMode::Call {
                            dialog.call_root = call_root;
                        }
                        let root_keys = vec![format!(
                            "{}:{}:{}:{}",
                            dialog.root.as_ref().map(|r| r.path.display().to_string()).unwrap_or_default(),
                            dialog.root.as_ref().map(|r| r.line).unwrap_or_default(),
                            dialog.root.as_ref().map(|r| r.col).unwrap_or_default(),
                            dialog.root.as_ref().map(|r| r.name.clone()).unwrap_or_default()
                        )];
                        let nodes = build_nodes(&root_keys, &items, ROOT_ID);
                        dialog.children.insert(ROOT_ID.to_string(), nodes);
                    }
                    Err(e) => {
                        dialog.failed.insert(ROOT_ID.to_string());
                        dialog.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        });
        self._drain = Some(drain);
    }

    /// setDirection: a switch re-loads the root's level with the new side.
    fn set_direction(&mut self, direction: HierarchyDirection, window: &mut Window, cx: &mut Context<Self>) {
        if self.direction == direction {
            return;
        }
        self.direction = direction;
        self.children.clear();
        self.failed.clear();
        self.expanded.clear();
        self.expanded.insert(ROOT_ID.to_string());
        self.loading = true;
        cx.notify();
        self.load_root(window, cx);
    }

    /// loadChildren: a node's level, lazily on expand.
    fn load_children(&mut self, request: LevelRequest, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query_doc) = self.query.clone() else { return };
        // Children load at the item's own position: the op takes the type
        // at pos, and the item's selection range is that type.
        let doc = query_doc.doc;
        let at = request.item.selection_range.start;
        let direction = self.direction;
        let mode = self.mode;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let parent_id = request.parent_id.clone();
        let parent_keys = request.parent_keys.clone();
        let req = ipc::next_request_id();
        let run = runtime.spawn(async move {
            let _ = host.begin_request(req);
            let r = match mode {
                HierarchyMode::Type => lsp_type_hierarchy(&host, WindowRegistry::MAIN, req, doc, at, direction).await,
                HierarchyMode::Call => {
                    lsp_call_hierarchy(&host, WindowRegistry::MAIN, req, doc, at, direction).await.map(|ch| ch.items)
                }
            };
            host.end_request(req);
            r
        });
        let drain = cx.spawn_in(window, async move |this, cx| {
            let result = run.await.unwrap_or_else(|e| Err(IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |dialog, _window, cx| {
                match result {
                    Ok(items) => {
                        let nodes = build_nodes(&parent_keys, &items, &parent_id);
                        if let Some(list) = dialog.children.get_mut(&parent_id) {
                            for node in list {
                                node.has_children = Some(!nodes.is_empty());
                            }
                        }
                        dialog.children.insert(parent_id.clone(), nodes);
                    }
                    Err(e) => {
                        dialog.failed.insert(parent_id.clone());
                        dialog.children.insert(parent_id, Vec::new());
                        dialog.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        });
        self._drain = Some(drain);
    }

    /// Toggle a node's expansion; a first expand loads its level.
    fn toggle_node(&mut self, node: &HierarchyNode, window: &mut Window, cx: &mut Context<Self>) {
        if node.recursion {
            return;
        }
        if self.expanded.contains(&node.id) {
            self.expanded.remove(&node.id);
            cx.notify();
            return;
        }
        self.expanded.insert(node.id.clone());
        cx.notify();
        if !self.children.contains_key(&node.id) {
            let parent_keys = self.ancestor_keys(&node.id);
            let request = level_request(node, &parent_keys);
            self.load_children(request, window, cx);
        }
    }

    /// The node's ancestors' position keys, nodeKeys' role: the id carries
    /// the parent chain, so the keys walk back along it.
    fn ancestor_keys(&self, id: &str) -> Vec<String> {
        // The root key first (the root type's own), then each level between.
        let mut keys = Vec::new();
        if let Some(root) = &self.root {
            keys.push(format!("{}:{}:{}:{}", root.path.display(), root.line, root.col, root.name));
        }
        // Parent-chain keys live in the children map's items; walk the id's
        // chain by looking up each ancestor id's node.
        let mut current = id.to_string();
        while let Some((parent, _tail)) = current.rsplit_once('/') {
            if parent == ROOT_ID || parent.is_empty() {
                break;
            }
            if let Some(nodes) = self.children.get(parent) {
                // The ancestor node whose id prefixes `current`.
                for node in nodes {
                    if node.id == parent {
                        keys.push(item_key(&node.item));
                    }
                }
            }
            current = parent.to_string();
        }
        keys
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(HierarchyDialogEvent::Closed);
        }
    }

    /// The header: title with the root name, direction switch, Close.
    fn header(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let txs = i18n::text_catalogs(cx);
        let title = self.root.as_ref().map(|r| {
            let name = r.name.clone();
            tx(cx, "Hierarchy of {name}", &[("name", name)])
        });
        let mut row = div()
            .id("hierarchy-header")
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.hairline());
        if let Some(title) = title {
            row = row.child(
                Label::new(title)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink())
                    .truncate(),
            );
        }
        row = row.child(div().id("hierarchy-header-spacer").flex_1());
        for (direction, focus, label) in [
            (HierarchyDirection::Incoming, self.super_focus_handle.clone(), "Supertypes"),
            (HierarchyDirection::Outgoing, self.sub_focus_handle.clone(), "Subtypes"),
        ] {
            let on = self.direction == direction && self.mode == HierarchyMode::Type;
            let mut button = div()
                .id(match direction {
                    HierarchyDirection::Incoming => "hierarchy-super-toggle",
                    HierarchyDirection::Outgoing => "hierarchy-sub-toggle",
                })
                .role(Role::Switch)
                .aria_label(txs.tx(label, &[]))
                .track_focus(&focus)
                .tab_index(0)
                .h(px(24.0))
                .px(px(spacing.two))
                .flex()
                .items_center()
                .rounded(px(radius))
                .on_click(cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                    dialog.set_direction(direction, window, cx);
                }))
                .on_key_down(cx.listener(move |dialog, event: &KeyDownEvent, window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        dialog.set_direction(direction, window, cx);
                    }
                }))
                .child(
                    Label::new(txs.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_small)),
                );
            button = if on {
                button
                    .bg(theme.accent())
                    .text_color(theme.island())
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            } else {
                button
                    .text_color(theme.ink_muted())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink_secondary()))
                    .focus_visible(|s| {
                        s.bg(theme.palette.bg_stripe_hover)
                            .text_color(theme.ink())
                            .border_1()
                            .border_color(theme.focus_ring())
                    })
            };
            row = row.child(button);
        }
        row = row.child(
            div()
                .id("hierarchy-close")
                .role(Role::Button)
                .aria_label(txs.tx("Close", &[]))
                .track_focus(&self.close_focus_handle)
                .tab_index(0)
                .h(px(24.0))
                .w(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .text_color(theme.ink_faint())
                .hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink_secondary()))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
                    cx.emit(HierarchyDialogEvent::Closed);
                }))
                .on_key_down(cx.listener(|_dialog, event: &KeyDownEvent, _window, cx| {
                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                        cx.emit(HierarchyDialogEvent::Closed);
                    }
                }))
                .child(Label::new("\u{2715}").font_family(typography.font_ui).text_size(px(typography.fs_small))),
        );
        row.into_any_element()
    }

    /// One tree row: indent, the item name (detail beside), expand chevron
    /// when the level below loaded non-recursively, click opens the type.
    fn node_row(&self, node: &HierarchyNode, depth: usize, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let expanded = self.expanded.contains(&node.id);
        let has_children = node.has_children.unwrap_or(true) && !node.recursion;
        let chevron = if node.recursion {
            None
        } else if has_children {
            Some(if expanded { "▾" } else { "▸" })
        } else {
            None
        };
        let (path, line, col) = node_target(&node.item);
        let node_for_toggle = node.clone();
        div()
            .id(SharedString::from(node.id.clone()))
            .h(px(crate::find::ROW_HEIGHT))
            .pl(px(depth as f32 * spacing.two + spacing.two))
            .pr(px(spacing.two))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .overflow_hidden()
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .on_click(cx.listener(move |dialog, _: &ClickEvent, window, cx| {
                // IDEA's double duty: plain click expands, and the type is
                // where activating goes (the reference opens on enter/double).
                dialog.toggle_node(&node_for_toggle, window, cx);
                cx.emit(HierarchyDialogEvent::OpenType { path: path.clone(), line, col });
            }))
            .children(chevron.map(|c| {
                Label::new(c)
                    .id(SharedString::from(format!("{}-chevron", node.id)))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint())
            }))
            .child(
                Label::new(node.item.name.clone())
                    .id(SharedString::from(format!("{}-name", node.id)))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(if node.recursion { theme.ink_faint() } else { theme.ink() })
                    .truncate(),
            )
            .children(node.item.detail.clone().map(|d| {
                Label::new(d)
                    .id(SharedString::from(format!("{}-detail", node.id)))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_faint())
                    .truncate()
            }))
    }

    /// The subtree of one parent id: its rows, then the expanded children.
    fn subtree(&self, parent: &str, depth: usize, cx: &Context<Self>, out: &mut Vec<AnyElement>) {
        let Some(nodes) = self.children.get(parent) else { return };
        for node in nodes {
            let row = self.node_row(node, depth, cx).into_any_element();
            out.push(row);
            if self.expanded.contains(&node.id) {
                self.subtree(&node.id, depth + 1, cx, out);
            }
        }
    }

    fn body(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(root) = &self.root {
            let root_expanded = self.expanded.contains(ROOT_ID);
            let chevron = if root_expanded { "▾" } else { "▸" };
            let _ = root;
            rows.push(
                div()
                    .id("hierarchy-root-row")
                    .h(px(crate::find::ROW_HEIGHT))
                    .pl(px(IslandsTheme::SPACING.two))
                    .pr(px(IslandsTheme::SPACING.two))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .overflow_hidden()
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .child(
                        Label::new(chevron)
                            .id("hierarchy-root-chevron")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx(direction_label(self.direction), &[]))
                            .id("hierarchy-root-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .into_any_element(),
            );
        }
        if self.expanded.contains(ROOT_ID) {
            self.subtree(ROOT_ID, 1, cx, &mut rows);
            if self.children.get(ROOT_ID).is_some_and(|l| l.is_empty()) {
                rows.push(
                    Label::new(i18n::text_catalogs(cx).tx(none_found_label(self.direction), &[]))
                        .id("hierarchy-none-found")
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_faint())
                        .pl(px(IslandsTheme::SPACING.four))
                        .into_any_element(),
                );
            }
        }
        let mut body: Div = div().flex_1().min_h_0().flex().flex_col();
        if self.loading && self.children.is_empty() {
            body = body.child(
                div().id("hierarchy-loading").p(px(IslandsTheme::SPACING.two)).child(
                    Label::new(i18n::text_catalogs(cx).tx("Searching…", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            );
        } else if let Some(root) = &self.root {
            if self.failed.contains(ROOT_ID) {
                body = body.child(
                    div().id("hierarchy-error").p(px(IslandsTheme::SPACING.two)).child(
                        Label::new(i18n::text_catalogs(cx).tx("No type at the caret to show the hierarchy of", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.danger()),
                    ),
                );
            } else {
                let _ = root;
                body = body
                    .child(
                        div()
                            .id("hierarchy-rows")
                            .track_scroll(&self.scroll_handle)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .children(rows),
                    )
                    .child(
                        div().id("hierarchy-scrollbar").absolute().top(px(0.)).right(px(0.)).bottom(px(0.)).child(
                            Scrollbar::vertical(&self.scroll_handle)
                                .id("hierarchy-scrollbar-thumb")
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
                    );
            }
        } else {
            body = body.child(
                div().id("hierarchy-empty").p(px(IslandsTheme::SPACING.two)).child(
                    Label::new(i18n::text_catalogs(cx).tx("Open a file to show the hierarchy", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        body
    }
}

/// What the dialog tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HierarchyDialogEvent {
    /// A row activation: open this type (0-based line/col).
    OpenType {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    Closed,
}

impl EventEmitter<HierarchyDialogEvent> for HierarchyDialog {}

impl Render for HierarchyDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let radius = IslandsTheme::RADIUS.dialog;
        div()
            .id("hierarchy-dialog")
            .role(Role::Dialog)
            .aria_label(i18n::text_catalogs(cx).tx("Type Hierarchy", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key))
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.palette.bg_scrim)
            .child(
                div()
                    .id("hierarchy-dialog-panel")
                    .w(px(420.0))
                    .max_h(px(420.0))
                    .p(px(spacing.four))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .rounded(px(radius))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .shadow_md()
                    .child(self.header(cx))
                    .child(self.body(cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HierarchyDirection, HierarchyItem, HierarchyNode, build_nodes, child_id, direction_label, level_request,
        node_target, none_found_label,
    };
    use ide_core::SymbolKind;
    use ide_core::{Pos, Range};
    use std::path::PathBuf;

    fn item(path: &str, line: u32, col: u32, name: &str) -> HierarchyItem {
        HierarchyItem {
            name: name.to_string(),
            kind: SymbolKind::Class,
            detail: Some("pkg".to_string()),
            path: PathBuf::from(path).into(),
            uri: None,
            range: Range::new(Pos::new(line, 0), Pos::new(line + 4, 0)),
            selection_range: Range::new(Pos::new(line, col), Pos::new(line, col + name.len() as u32)),
            from_ranges: Vec::new(),
            from_path: None,
        }
    }

    #[test]
    fn child_ids_carry_the_parent_chain_and_position() {
        let i = item("/p/a.rs", 3, 6, "Alpha");
        assert_eq!(child_id("root", &i), "root//p/a.rs:3:6:Alpha");
        assert_eq!(child_id("root/x", &i), "root/x//p/a.rs:3:6:Alpha");
    }

    #[test]
    fn build_nodes_dedupes_by_id_and_marks_recursion() {
        let items = vec![
            item("/p/a.rs", 0, 6, "Base"),
            item("/p/a.rs", 1, 6, "Base"),
            // Same position twice: drops.
            item("/p/a.rs", 1, 6, "Base"),
        ];
        let nodes = build_nodes(&[], &items, "root");
        assert_eq!(nodes.len(), 2, "duplicate id drops");
        assert!(!nodes[0].recursion);

        // The root as its own supertype: recursion against the ancestors.
        let recursive = build_nodes(&["/p/a.rs:0:6:Base".to_string()], std::slice::from_ref(&items[0]), "root/inner");
        assert!(recursive[0].recursion, "an ancestor repeat is marked recursive");
    }

    #[test]
    fn build_nodes_keep_first_seen_order() {
        let items = vec![item("/p/z.rs", 0, 0, "Zed"), item("/p/a.rs", 0, 0, "Ay")];
        let nodes = build_nodes(&[], &items, "root");
        assert_eq!(nodes[0].item.name, "Zed");
        assert_eq!(nodes[1].item.name, "Ay");
    }

    #[test]
    fn level_request_appends_the_node_key_to_its_ancestors() {
        let node = HierarchyNode {
            id: "root/inner".to_string(),
            item: item("/p/a.rs", 2, 5, "Mid"),
            recursion: false,
            has_children: None,
        };
        let request = level_request(&node, &["/p/a.rs:0:6:Base".to_string()]);
        assert_eq!(request.parent_id, "root/inner");
        assert_eq!(request.parent_keys, vec!["/p/a.rs:0:6:Base".to_string(), "/p/a.rs:2:5:Mid".to_string()]);
    }

    #[test]
    fn node_target_points_at_the_selection_range_start() {
        let i = item("/p/a.rs", 8, 4, "Alpha");
        let (path, line, col) = node_target(&i);
        assert_eq!(path, PathBuf::from("/p/a.rs"));
        assert_eq!((line, col), (8, 4));
    }

    #[test]
    fn labels_match_the_reference_words() {
        assert_eq!(direction_label(HierarchyDirection::Incoming), "Supertypes");
        assert_eq!(direction_label(HierarchyDirection::Outgoing), "Subtypes");
        assert_eq!(none_found_label(HierarchyDirection::Incoming), "— no supertypes found");
        assert_eq!(none_found_label(HierarchyDirection::Outgoing), "— no subtypes found");
    }
}
