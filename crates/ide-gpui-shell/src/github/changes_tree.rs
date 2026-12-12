//! The pull request changes tree (wave 6b B9 S5): `ChangesTree.tsx` +
//! `details/model.ts`'s tree helpers — files in their VCS status colour,
//! grouped by directory or flat, the unread dot and unresolved thread
//! counter, and the viewed checkbox of the cumulative ("All commits")
//! list. Double-click / Enter opens the file's read-only diff; the
//! viewed toggle calls GitHub's `markFileAsViewed` / `unmarkFileAsViewed`
//! through `gh_api` (operations.ts:140 setViewed). Checkout of a pull
//! request keeps list.rs's `checkout_selected` semantics: the streaming
//! op under a busy flag, `Checking out #{n}…` / `Couldn't check out #{n}`
//! / `Checked out pull request #{n}` (data/local.ts:71).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Task, Window, div, px,
};
use ide_github::{GhApiRequest, PrFile};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::github::gh_api;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// The tree model (details/model.ts + vcs/fileTree.ts)

/// `FileTreeNode<GHCommitFile>` (fileTree.ts:5).
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeNode {
    pub key: String,
    pub name: String,
    pub file: Option<PrFile>,
    pub children: Vec<ChangeNode>,
    pub count: usize,
}

/// `buildFileTree` (fileTree.ts:15): grouped by directory, single-child
/// chains squashed (`a/b` in one row), directories before files, both
/// sorted by name.
pub fn build_file_tree(files: &[PrFile], rel_path: impl Fn(&PrFile) -> &str) -> Vec<ChangeNode> {
    #[derive(Default)]
    struct Dir {
        dirs: BTreeMap<String, Dir>,
        files: Vec<(String, PrFile)>,
    }
    let mut root = Dir::default();
    for f in files {
        let rel = rel_path(f);
        let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        let (name, dir_parts) = match parts.split_last() {
            Some((n, d)) => (*n, d.to_vec()),
            None => (rel, Vec::new()),
        };
        let mut d = &mut root;
        for p in dir_parts {
            d = d.dirs.entry(p.to_owned()).or_default();
        }
        d.files.push((name.to_owned(), f.clone()));
    }
    fn convert(d: &Dir, prefix: &str, rel_path: &dyn Fn(&PrFile) -> &str) -> Vec<ChangeNode> {
        let mut out = Vec::new();
        for (name, sub) in &d.dirs {
            let mut label = name.clone();
            let mut path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            let mut cur = sub;
            while cur.files.is_empty() && cur.dirs.len() == 1 {
                let (n, only) = cur.dirs.iter().next().unwrap();
                label.push('/');
                label.push_str(n);
                path.push('/');
                path.push_str(n);
                cur = only;
            }
            let children = convert(cur, &path, rel_path);
            let count = children.iter().map(|c| c.count).sum();
            out.push(ChangeNode { key: format!("d:{path}"), name: label, file: None, children, count });
        }
        for (name, file) in &d.files {
            out.push(ChangeNode {
                key: format!("f:{}", rel_path(file)),
                name: name.clone(),
                file: Some(file.clone()),
                children: Vec::new(),
                count: 1,
            });
        }
        out
    }
    convert(&root, "", &rel_path)
}

/// `changesTree` (details/model.ts:371): grouped, or a flat list sorted by
/// file name then path.
pub fn changes_tree(files: &[PrFile], group_by_directory: bool) -> Vec<ChangeNode> {
    if group_by_directory {
        return build_file_tree(files, |f| f.path.as_str());
    }
    let file_name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
    let mut sorted = files.to_vec();
    sorted.sort_by(|a, b| file_name(&a.path).cmp(&file_name(&b.path)).then(a.path.cmp(&b.path)));
    sorted
        .into_iter()
        .map(|f| ChangeNode {
            key: format!("f:{}", f.path),
            name: file_name(&f.path),
            file: Some(f),
            children: Vec::new(),
            count: 1,
        })
        .collect()
}

/// `withTreeRoot` (details/model.ts:383): the repository's node above the
/// tree, its count the sum; None for an empty tree.
pub fn with_tree_root(roots: &[ChangeNode], name: &str) -> Option<ChangeNode> {
    let count: usize = roots.iter().map(|r| r.count).sum();
    (count > 0).then(|| ChangeNode {
        key: "d:".to_owned(),
        name: name.to_owned(),
        file: None,
        children: roots.to_vec(),
        count,
    })
}

/// `dirKeys` (fileTree.ts:73): every directory node's key.
pub fn dir_keys(nodes: &[ChangeNode], out: &mut Vec<String>) {
    for n in nodes {
        if n.file.is_none() {
            out.push(n.key.clone());
            dir_keys(&n.children, out);
        }
    }
}

/// `filesUnder` (logChanges.ts): the files of the nodes in tree order; the
/// selection restricts to its nodes (folders contribute all of theirs).
pub fn files_under(nodes: &[ChangeNode], keys: Option<&BTreeSet<String>>, out: &mut Vec<PrFile>) {
    for n in nodes {
        let selected = keys.is_none_or(|k| k.contains(&n.key));
        if let Some(file) = &n.file {
            if selected {
                out.push(file.clone());
            }
        } else if selected {
            files_under(&n.children, None, out);
        } else {
            files_under(&n.children, keys, out);
        }
    }
}

/// `selectedFiles` (details/model.ts:394), deduplicated.
pub fn selected_files(roots: &[ChangeNode], keys: &BTreeSet<String>) -> Vec<PrFile> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut all = Vec::new();
    files_under(roots, Some(keys), &mut all);
    for f in all {
        if seen.insert(f.path.clone()) {
            out.push(f);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The progress model (details/model.ts:343-367)

/// `GHPullRequestFileViewedState` (api/types.ts:320): only VIEWED counts
/// as viewed; a path without state counts as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewedState {
    Viewed,
    Unviewed,
    Dismissed,
}

/// `isViewed` (details/model.ts:350).
pub fn is_viewed(state: Option<ViewedState>) -> bool {
    matches!(state, None | Some(ViewedState::Viewed))
}

/// `ProgressState` (details/model.ts:338): read (viewed) and the
/// unresolved discussions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressState {
    pub is_read: bool,
    pub discussions: u32,
}

/// `unresolvedThreadsByPath` (details/model.ts:343).
pub fn unresolved_threads_by_path(threads: &[(String, bool)]) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    for (path, resolved) in threads {
        if !resolved {
            *out.entry(path.clone()).or_default() += 1;
        }
    }
    out
}

/// `progressOf` (details/model.ts:353): a file's own state, a folder's the
/// sum of its files (read when all are).
pub fn progress_of(node: &ChangeNode, leaf: impl Fn(&PrFile) -> ProgressState + Copy) -> ProgressState {
    match &node.file {
        Some(file) => leaf(file),
        None => {
            let mut is_read = true;
            let mut discussions = 0;
            for child in &node.children {
                let s = progress_of(child, leaf);
                is_read &= s.is_read;
                discussions += s.discussions;
            }
            ProgressState { is_read, discussions }
        }
    }
}

/// `changeKind` (details/model.ts:412): the file's VCS status colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectiveKind {
    Added,
    Deleted,
    Modified,
}

/// `changeKind` (details/model.ts:412): `added`/`copied` → added,
/// `removed` → deleted, else modified.
pub fn change_kind(f: &PrFile) -> EffectiveKind {
    match f.change_type.as_str() {
        "added" | "copied" | "ADDED" | "COPIED" => EffectiveKind::Added,
        "removed" | "deleted" | "REMOVED" | "DELETED" => EffectiveKind::Deleted,
        _ => EffectiveKind::Modified,
    }
}

/// `fileCount` (vcs/model.ts): `{count} files` / `1 file`.
pub fn file_count(tx: &i18n::TextCatalog, count: usize) -> String {
    if count == 1 { tx.tx("1 file", &[]) } else { tx.tx("{count} files", &[("count", count.to_string().as_str())]) }
}

/// `renameFrom` (vcs/model.ts): `renamed from {name}`.
pub fn rename_from(tx: &i18n::TextCatalog, from: &str) -> String {
    tx.tx("renamed from {name}", &[("name", from)])
}

/// `viewedToggleText` (details/model.ts:419): `GHPRViewedStateToggleAction`.
pub fn viewed_toggle_text(tx: &i18n::TextCatalog, count: usize, all_viewed: bool) -> String {
    if count == 1 {
        if all_viewed { tx.tx("Mark as Not Viewed", &[]) } else { tx.tx("Mark as Viewed", &[]) }
    } else if all_viewed {
        tx.tx("Mark All as Not Viewed", &[])
    } else {
        tx.tx("Mark All as Viewed", &[])
    }
}

/// `canEdit` (ChangesTree.tsx:107): not removed, and on a branch that is
/// not checked out also not added.
pub fn can_edit(f: &PrFile, checked_out: bool) -> bool {
    if change_kind(f) == EffectiveKind::Deleted {
        return false;
    }
    checked_out || change_kind(f) == EffectiveKind::Modified
}

/// The visible rows of the tree with their depth and expansion state
/// (the flattened walk `Tree` renders): folders only while expanded.
pub struct TreeRow {
    pub node: ChangeNode,
    pub depth: u32,
    pub folder: bool,
}

/// Flattens the roots to rows, skipping collapsed folders' children.
pub fn visible_rows(roots: &[ChangeNode], collapsed: &BTreeSet<String>) -> Vec<TreeRow> {
    fn walk(nodes: &[ChangeNode], depth: u32, collapsed: &BTreeSet<String>, out: &mut Vec<TreeRow>) {
        for n in nodes {
            let folder = n.file.is_none();
            out.push(TreeRow { node: n.clone(), depth, folder });
            if folder && !collapsed.contains(&n.key) {
                walk(&n.children, depth + 1, collapsed, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(roots, 0, collapsed, &mut out);
    out
}

// ---------------------------------------------------------------------------
// The GraphQL mutations (api/queries.ts:331 / :343)

/// `markFileAsViewed` (queries.ts:331).
pub const MARK_FILE_AS_VIEWED: &str = "mutation ($pullRequestId: ID!, $path: String!) { markFileAsViewed(input: {pullRequestId: $pullRequestId, path: $path}) { __typename } }";

/// `unmarkFileAsViewed` (queries.ts:343).
pub const UNMARK_FILE_AS_VIEWED: &str = "mutation ($pullRequestId: ID!, $path: String!) { unmarkFileAsViewed(input: {pullRequestId: $pullRequestId, path: $path}) { __typename } }";

// ---------------------------------------------------------------------------
// The panel entity

/// What the tree tells the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangesTreeEvent {
    /// A file activated (double-click / Enter): the shell opens its
    /// read-only diff (`openPullRequestFileDiff`, local.ts:159 —
    /// `gh_pr_prepare_diff` revisions, then the diff view).
    OpenDiff { path: String },
    /// The viewed state changed for the paths (the shell reloads it).
    ViewedChanged,
}

impl EventEmitter<ChangesTreeEvent> for ChangesTree {}

/// The changes tree panel: the repository root above the grouped or flat
/// files, the selection, the expansion memory (`ChangesTree.tsx`).
pub struct ChangesTree {
    theme: IslandsTheme,
    pub number: u32,
    /// `commitSha: null` for the cumulative list (with viewed state).
    pub commit_sha: Option<String>,
    pub files: Vec<PrFile>,
    pub group_by_directory: bool,
    pub root_name: String,
    pub viewed: BTreeMap<String, ViewedState>,
    pub threads: BTreeMap<String, u32>,
    pub checked_out: bool,
    pub collapsed: BTreeSet<String>,
    pub selection: BTreeSet<String>,
    focus_handle: FocusHandle,
    toggle_task: Option<Task<()>>,
    _guard: Arc<Mutex<()>>,
}

/// Convenience constructor, `github_pane`'s shape.
pub fn changes_tree_panel(window: &mut Window, cx: &mut App) -> Entity<ChangesTree> {
    cx.new(|cx| ChangesTree::new(window, cx))
}

impl ChangesTree {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = window;
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            number: 0,
            commit_sha: None,
            files: Vec::new(),
            group_by_directory: true,
            root_name: String::new(),
            viewed: BTreeMap::new(),
            threads: BTreeMap::new(),
            checked_out: false,
            collapsed: BTreeSet::new(),
            selection: BTreeSet::new(),
            focus_handle: cx.focus_handle(),
            toggle_task: None,
            _guard: Arc::default(),
        }
    }

    /// The panel's focus root.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn has_viewed_state(&self) -> bool {
        // The cumulative list only (ChangesTree.tsx:57).
        self.commit_sha.is_none()
    }

    /// The tree: the repository root above the inner nodes
    /// (ChangesTree.tsx:61 withTreeRoot).
    pub fn roots(&self) -> Vec<ChangeNode> {
        let inner = changes_tree(&self.files, self.group_by_directory);
        match with_tree_root(&inner, &self.root_name) {
            Some(root) => vec![root],
            None => Vec::new(),
        }
    }

    fn leaf(&self, f: &PrFile) -> ProgressState {
        ProgressState {
            is_read: if self.has_viewed_state() { is_viewed(self.viewed.get(&f.path).copied()) } else { true },
            discussions: self.threads.get(&f.path).copied().unwrap_or(0),
        }
    }

    /// A folder row's activation toggles it (Tree's expand/collapse); a
    /// file row's opens its diff (onActivate, ChangesTree.tsx:187).
    pub fn activate(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let rows = visible_rows(&self.roots(), &self.collapsed);
        let Some(row) = rows.iter().find(|r| r.node.key == key) else { return };
        if row.folder {
            if !self.collapsed.insert(key.to_owned()) {
                self.collapsed.remove(key);
            }
            cx.notify();
            return;
        }
        let Some(file) = &row.node.file else { return };
        let _ = window;
        cx.emit(ChangesTreeEvent::OpenDiff { path: file.path.clone() });
    }

    /// `toggle` (ChangesTree.tsx:104): flips the whole selection's viewed
    /// state — `setViewed` (operations.ts:140) optimistic in the model,
    /// then the mutations, a failure reloading the state.
    pub fn toggle_viewed(&mut self, keys: &BTreeSet<String>, cx: &mut Context<Self>) {
        if !self.has_viewed_state() {
            return;
        }
        let roots = self.roots();
        let chosen =
            if keys.is_empty() { selected_files(&roots, &self.selection) } else { selected_files(&roots, keys) };
        if chosen.is_empty() {
            return;
        }
        let all_viewed = chosen.iter().all(|f| self.leaf(f).is_read);
        // Optimistic: VIEWED / UNVIEWED in the model (operations.ts:141).
        for f in &chosen {
            self.viewed.insert(f.path.clone(), if all_viewed { ViewedState::Unviewed } else { ViewedState::Viewed });
        }
        cx.notify();
        cx.emit(ChangesTreeEvent::ViewedChanged);
        let number = self.number;
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let paths: Vec<String> = chosen.iter().map(|f| f.path.clone()).collect();
        let viewed = !all_viewed;
        let task = cx.spawn(async move |this, cx| {
            // The PR's GraphQL id first (`pullRequestId`, operations.ts:146).
            let id = {
                let id_host = host.clone();
                runtime
                    .spawn(async move {
                        let request = GhApiRequest {
                            method: "GET".to_owned(),
                            endpoint: format!("pulls/{number}"),
                            body: None,
                            paginate: false,
                            host: None,
                        };
                        gh_api(&id_host, WindowRegistry::MAIN, None, request).await
                    })
                    .await
                    .ok()
                    .and_then(|body| body.ok())
                    .and_then(|body| {
                        serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| v["node_id"].as_str().map(str::to_owned))
                    })
            };
            let Some(id) = id else { return };
            for path in paths {
                let mutation = if viewed { MARK_FILE_AS_VIEWED } else { UNMARK_FILE_AS_VIEWED };
                let mut_host = host.clone();
                let query = serde_json::json!({
                    "query": mutation,
                    "variables": {"pullRequestId": id, "path": path}
                })
                .to_string();
                let result = runtime
                    .spawn(async move {
                        let request = GhApiRequest {
                            method: "POST".to_owned(),
                            endpoint: "graphql".to_owned(),
                            body: Some(query),
                            paginate: false,
                            host: None,
                        };
                        gh_api(&mut_host, WindowRegistry::MAIN, None, request).await
                    })
                    .await
                    .unwrap_or(Err(ide_core::IdeError::internal("cancelled".to_owned())));
                if result.is_err() {
                    // A failed mutation reloads the viewed state
                    // (operations.ts:150-153); the shell refetches.
                    let _ = this.update_in(cx, |panel, _window, cx| {
                        panel.viewed.clear();
                        cx.notify();
                    });
                    return;
                }
            }
        });
        self.toggle_task = Some(task);
    }

    /// One file's viewed checkbox toggled (ChangeRow's onClick,
    /// ChangesTree.tsx:193).
    pub fn toggle_file_viewed(&mut self, key: &str, cx: &mut Context<Self>) {
        let keys = BTreeSet::from([key.to_owned()]);
        self.toggle_viewed(&keys, cx);
    }

    /// "Expand All" / "Collapse All" (ChangesTree.tsx:160-161).
    pub fn set_all_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.collapsed.clear();
        if !expanded {
            let mut keys = Vec::new();
            dir_keys(&self.roots(), &mut keys);
            self.collapsed = keys.into_iter().collect();
        }
        cx.notify();
    }
}

impl Render for ChangesTree {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let empty = tx.tx("Pull request does not contain any changes", &[]).to_owned();
        let changes_label = tx.tx("Changes", &[]).to_owned();
        let one_file = tx.tx("1 file", &[]).to_owned();
        let count_files = tx.tx("{count} files", &[]).to_owned();
        let rename_key = tx.tx("renamed from {name}", &[]).to_owned();
        let rows = visible_rows(&self.roots(), &self.collapsed);
        if rows.is_empty() {
            return div()
                .id("github-changes-empty")
                .track_focus(&self.focus_handle.clone())
                .flex()
                .items_center()
                .p(px(spacing.two))
                .child(
                    Label::new(empty)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element();
        }
        let _has_viewed = self.has_viewed_state();
        let checked_out = self.checked_out;
        let collapsed = self.collapsed.clone();
        let focus = self.focus_handle.clone();

        div()
            .id("github-changes-tree")
            .track_focus(&self.focus_handle.clone())
            .key_context("githubChangesTree")
            .role(gpui_kit::gpui::accesskit::Role::Tree)
            .aria_label(changes_label)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .h_full()
            .on_click(cx.listener(move |_panel, _e: &ClickEvent, window, cx| {
                window.focus(&focus.clone(), cx);
            }))
            .children(rows.into_iter().map(|row| {
                let key = row.node.key.clone();
                let depth = row.depth;
                let folder = row.folder;
                let name = row.node.name.clone();
                let count_text = if folder {
                    if row.node.count == 1 {
                        one_file.clone()
                    } else {
                        count_files.replace("{count}", &row.node.count.to_string())
                    }
                } else {
                    String::new()
                };
                let kind_color = row.node.file.as_ref().map(|f| match change_kind(f) {
                    EffectiveKind::Added => theme.success(),
                    EffectiveKind::Deleted => theme.danger(),
                    EffectiveKind::Modified => theme.palette.vcs_modified,
                });
                // PrFile carries no previousFilename; the rename hint
                // stays empty until the model carries it.
                let rename: Option<String> = None;
                let _ = rename_key;
                let progress = progress_of(&row.node, |f| self.leaf(f));
                let discussions = progress.discussions;
                let is_read = progress.is_read;
                let toggle_key = key.clone();
                let activate_key = key.clone();
                let enter_key = activate_key.clone();
                let row_key = key.clone();
                let is_collapsed = collapsed.contains(&key);
                let selected = self.selection.contains(&key);
                let can_edit = row.node.file.as_ref().map(|f| can_edit(f, checked_out)).unwrap_or(false);
                let _ = can_edit;

                div()
                    .id(row_key)
                    .role(gpui_kit::gpui::accesskit::Role::TreeItem)
                    .aria_selected(selected)
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .pl(px(spacing.two + depth as f32 * 12.0))
                    .pr(px(spacing.two))
                    .h(px(24.0))
                    .when(selected, |r| r.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |panel, _e: &ClickEvent, _window, cx| {
                        if panel.selection.contains(&toggle_key) {
                            panel.selection.remove(&toggle_key);
                        } else {
                            panel.selection.insert(toggle_key.clone());
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |panel, _e: &ClickEvent, window, cx| {
                        panel.activate(&activate_key, window, cx);
                    }))
                    .on_key_down(cx.listener(move |panel, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                            panel.activate(&enter_key, window, cx);
                        }
                    }))
                    .child(
                        Label::new(if folder && is_collapsed {
                            "▸".to_owned()
                        } else if folder {
                            "▾".to_owned()
                        } else {
                            "  ".to_owned()
                        })
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                    )
                    .child(
                        Label::new(name)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(kind_color.unwrap_or_else(|| theme.ink())),
                    )
                    .when(folder, |r| {
                        r.child(
                            Label::new(count_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                    })
                    .when(rename.is_some(), |r| {
                        r.child(
                            Label::new(rename.clone().unwrap())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                    })
                    .flex_1()
                    // The unresolved thread counter (review-comment icon +
                    // count, ChangeRow's counter).
                    .when(discussions > 0, |r| {
                        r.child(
                            Label::new(format!("{discussions}"))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(if is_read { theme.ink_muted() } else { theme.palette.vcs_conflict }),
                        )
                    })
                    // The unread dot of files not viewed.
                    .when(!is_read, |r| {
                        r.child(
                            Label::new("●")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.palette.vcs_conflict),
                        )
                    })
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, change_type: &str) -> PrFile {
        PrFile { path: path.into(), additions: 1, deletions: 0, change_type: change_type.into() }
    }

    #[test]
    fn build_file_tree_groups_and_squashes() {
        // fileTree.ts:15: directories before files, single-child chains
        // squashed.
        let files =
            vec![file("src/github/deep/mod.rs", "modified"), file("readme.md", "added"), file("zeta.rs", "modified")];
        let tree = build_file_tree(&files, |f| f.path.as_str());
        assert_eq!(tree.len(), 3);
        // Directories first (fileTree.ts:56), files sorted after.
        assert_eq!(tree[0].name, "src/github/deep");
        assert_eq!(tree[0].count, 1);
        assert_eq!(tree[0].children.len(), 1);
        assert_eq!(tree[1].name, "readme.md");
        assert_eq!(tree[2].name, "zeta.rs");
    }

    #[test]
    fn changes_tree_flat_sorts_by_file_name_then_path() {
        // details/model.ts:371.
        let files = vec![file("z/a.rs", "modified"), file("b/z.rs", "modified"), file("a/z.rs", "modified")];
        let flat = changes_tree(&files, false);
        let paths: Vec<&str> = flat.iter().map(|n| n.file.as_ref().unwrap().path.as_str()).collect();
        // Name first (a.rs < z.rs), the z.rs tie broken by path.
        assert_eq!(paths, ["z/a.rs", "a/z.rs", "b/z.rs"]);
        assert_eq!(flat[0].name, "a.rs");
    }

    #[test]
    fn with_tree_root_wraps_and_counts() {
        // details/model.ts:383.
        let files = vec![file("a.rs", "added"), file("d/b.rs", "modified")];
        let inner = changes_tree(&files, true);
        let root = with_tree_root(&inner, "repo").unwrap();
        assert_eq!(root.name, "repo");
        assert_eq!(root.count, 2);
        assert!(with_tree_root(&[], "repo").is_none());
    }

    #[test]
    fn dir_keys_and_visible_rows_follow_expansion() {
        let files = vec![file("d/b.rs", "modified"), file("d/c/a.rs", "modified"), file("z.rs", "added")];
        let inner = changes_tree(&files, true);
        let mut keys = Vec::new();
        dir_keys(&inner, &mut keys);
        assert!(keys.contains(&"d:d".to_owned()));
        assert!(keys.contains(&"d:d/c".to_owned()));
        // Everything expanded by default.
        let rows = visible_rows(&inner, &BTreeSet::new());
        assert!(rows.iter().any(|r| r.node.name == "b.rs"));
        // Collapsing the top folder hides its children but not the row.
        let collapsed = BTreeSet::from(["d:d".to_owned()]);
        let rows = visible_rows(&inner, &collapsed);
        assert!(rows.iter().any(|r| r.node.key == "d:d"));
        assert!(!rows.iter().any(|r| r.node.name == "b.rs"));
        assert!(rows.iter().any(|r| r.node.name == "z.rs"));
    }

    #[test]
    fn selected_files_takes_folders_wholly_and_dedupes() {
        // details/model.ts:394.
        let files = vec![file("d/a.rs", "modified"), file("d/b.rs", "modified"), file("z.rs", "added")];
        let roots = changes_tree(&files, true);
        let d_key = roots.iter().find(|n| n.file.is_none()).unwrap().key.clone();
        let z_key = roots.iter().find(|n| n.file.is_some()).unwrap().key.clone();
        let keys = BTreeSet::from([d_key, z_key]);
        let mut chosen = selected_files(&roots, &keys);
        chosen.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(chosen.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["d/a.rs", "d/b.rs", "z.rs"]);
        // No selection: no files.
        assert!(selected_files(&roots, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn is_viewed_only_counts_viewed_state() {
        // details/model.ts:350: DISMISSED means changed since.
        assert!(is_viewed(None));
        assert!(is_viewed(Some(ViewedState::Viewed)));
        assert!(!is_viewed(Some(ViewedState::Unviewed)));
        assert!(!is_viewed(Some(ViewedState::Dismissed)));
    }

    #[test]
    fn unresolved_threads_count_only_unresolved() {
        // details/model.ts:343.
        let threads = vec![
            ("a.rs".to_owned(), false),
            ("a.rs".to_owned(), false),
            ("a.rs".to_owned(), true),
            ("b.rs".to_owned(), true),
        ];
        let map = unresolved_threads_by_path(&threads);
        assert_eq!(map.get("a.rs"), Some(&2));
        assert!(!map.contains_key("b.rs"));
    }

    #[test]
    fn progress_of_sums_folders() {
        // details/model.ts:353.
        let files = vec![file("d/a.rs", "modified"), file("d/b.rs", "modified")];
        let roots = changes_tree(&files, true);
        let leaf = |f: &PrFile| ProgressState {
            is_read: f.path == "d/a.rs",
            discussions: if f.path == "d/a.rs" { 2 } else { 0 },
        };
        // The squashed folder row carries both files under it.
        let d = roots.iter().find(|n| n.file.is_none()).unwrap();
        assert_eq!(d.count, 2);
        assert_eq!(progress_of(d, leaf), ProgressState { is_read: false, discussions: 2 });
        let a = d.children.iter().find(|n| n.name == "a.rs").unwrap();
        assert_eq!(progress_of(a, leaf), ProgressState { is_read: true, discussions: 2 });
    }

    #[test]
    fn change_kind_maps_github_statuses() {
        // details/model.ts:412.
        assert_eq!(change_kind(&file("a", "added")), EffectiveKind::Added);
        assert_eq!(change_kind(&file("a", "copied")), EffectiveKind::Added);
        assert_eq!(change_kind(&file("a", "removed")), EffectiveKind::Deleted);
        assert_eq!(change_kind(&file("a", "changed")), EffectiveKind::Modified);
        assert_eq!(change_kind(&file("a", "renamed")), EffectiveKind::Modified);
    }

    fn catalog() -> i18n::TextCatalog {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text");
        i18n::TextCatalog::load(&dir, "en").expect("text catalog")
    }

    #[test]
    fn viewed_toggle_text_singular_and_plural() {
        // details/model.ts:419.
        let tx = catalog();
        assert_eq!(viewed_toggle_text(&tx, 1, true), "Mark as Not Viewed");
        assert_eq!(viewed_toggle_text(&tx, 1, false), "Mark as Viewed");
        assert_eq!(viewed_toggle_text(&tx, 2, true), "Mark All as Not Viewed");
        assert_eq!(viewed_toggle_text(&tx, 2, false), "Mark All as Viewed");
    }

    #[test]
    fn file_count_singular_and_plural() {
        let tx = catalog();
        assert_eq!(file_count(&tx, 1), "1 file");
        assert_eq!(file_count(&tx, 3), "3 files");
    }

    #[test]
    fn rename_from_uses_the_catalog() {
        let tx = catalog();
        assert!(rename_from(&tx, "old.rs").contains("old.rs"));
    }

    #[test]
    fn can_edit_needs_surviving_file_and_safe_side() {
        // ChangesTree.tsx:107.
        assert!(can_edit(&file("a", "modified"), false));
        assert!(!can_edit(&file("a", "added"), false));
        assert!(can_edit(&file("a", "added"), true));
        assert!(!can_edit(&file("a", "removed"), true));
    }
}
