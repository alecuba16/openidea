//! Jump to Navigation Bar (navigate.navigationBar, NavBarPopup.tsx):
//! the active file's segments (project › dirs › file › the caret's symbol
//! chain, navBar.ts navSegments) with a child list per segment: a
//! directory lists its entries (fs_read_dir), a file or symbol its outline
//! children. Enter on a child steps into it (a file opens in the editor, a
//! folder becomes the next segment, a symbol navigates), Escape closes.
//! The TS popup anchors to the editor; the shell centers it like the
//! other overlays. The existing static strip (editor/breadcrumbs.rs)
//! stays the caret feed.

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    Context, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    SharedString, Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{MouseButton, MouseDownEvent, StatefulInteractiveElement};
use ide_core::ignored::IgnoredNames;
use ide_core::text::OutlineItem;
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use std::path::PathBuf;
use std::sync::Arc;

/// navBar.ts parentOf: the path without its last component.
pub fn parent_of(path: &str) -> String {
    let cut = path.rfind('/').unwrap_or(0);
    let parent = &path[..cut];
    if parent.is_empty() { "/".to_string() } else { parent.to_string() }
}

/// navBar.ts nameOf.
pub fn name_of(path: &str) -> String {
    path.rfind('/').map(|i| path[i + 1..].to_string()).unwrap_or_else(|| path.to_string())
}

/// navBar.ts navSegments: dirs from the project root, the file, then the
/// caret's symbol chain minus a leading symbol the file already names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavSegment {
    Dir { path: String, label: String },
    File { path: String, label: String },
    Symbol { label: String, item: OutlineItem },
}

pub fn nav_segments(
    project_root: Option<&str>,
    project_name: &str,
    path: &str,
    chain: &[OutlineItem],
) -> Vec<NavSegment> {
    let mut out = Vec::new();
    let parent = parent_of(path);
    let inside = project_root.is_some_and(|root| {
        parent == root
            || (root.len() < parent.len()
                && parent.starts_with(root)
                && parent.as_bytes().get(root.len()) == Some(&b'/'))
    });
    if inside {
        let root = project_root.unwrap();
        out.push(NavSegment::Dir { path: root.to_string(), label: project_name.to_string() });
        let rel = parent.strip_prefix(root).unwrap_or("");
        let rel = rel.strip_prefix('/').unwrap_or(rel);
        let mut dir = root.to_string();
        for part in rel.split('/') {
            if part.is_empty() {
                continue;
            }
            dir = format!("{dir}/{part}");
            out.push(NavSegment::Dir { path: dir.clone(), label: part.to_string() });
        }
    } else {
        let label = name_of(&parent);
        out.push(NavSegment::Dir { path: parent.clone(), label: if label.is_empty() { parent } else { label } });
    }
    let file = name_of(path);
    out.push(NavSegment::File { path: path.to_string(), label: file.clone() });
    let stem = match file.rfind('.') {
        Some(0) | None => file.clone(),
        Some(dot) => file[..dot].to_string(),
    };
    for (i, item) in chain.iter().enumerate() {
        // `Foo.java › Foo`: the file already names its single class.
        if i == 0 && item.name == stem {
            continue;
        }
        out.push(NavSegment::Symbol { label: item.name.clone(), item: item.clone() });
    }
    out
}

/// One child row of the open segment (navBar.ts NavChild).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavChild {
    Dir { path: String, label: String },
    File { path: String, label: String },
    Symbol { label: String, line: u32, col: u32 },
}

/// navBar.ts dirChildren: the entries the ignored-names list drops.
pub fn dir_children(entries: &[ide_vfs::FileEntry], ignored: &IgnoredNames) -> Vec<NavChild> {
    entries
        .iter()
        .filter(|e| !ignored.is_ignored_name(&e.name))
        .map(|e| {
            let dir = e.kind == ide_vfs::EntryKind::Dir || (e.kind == ide_vfs::EntryKind::Symlink && e.size == 0);
            let path = e.path.to_string_lossy().to_string();
            let label = e.name.clone();
            if dir { NavChild::Dir { path, label } } else { NavChild::File { path, label } }
        })
        .collect()
}

/// navBar.ts symbolChildren: one level of outline items.
pub fn symbol_children(items: &[OutlineItem]) -> Vec<NavChild> {
    items
        .iter()
        .map(|item| NavChild::Symbol {
            label: item.name.clone(),
            line: item.selection_range.start.line,
            col: item.selection_range.start.col,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavBarEvent {
    /// Open a file (Enter on a file child or the file segment after close).
    OpenFile(String),
    /// Navigate to a symbol (Enter on a symbol child).
    Goto {
        line: u32,
        col: u32,
    },
    Closed,
}

impl EventEmitter<NavBarEvent> for NavBarPopup {}

pub struct NavBarPopup {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    segments: Vec<NavSegment>,
    active: usize,
    children: Option<Vec<NavChild>>,
    selected: usize,
    ignored: IgnoredNames,
    file_outline: Vec<OutlineItem>,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl NavBarPopup {
    /// The segments of `path`, the outline used by the file's own child list.
    pub fn new(
        host: Arc<ide_host::Host>,
        path: &str,
        outline: Vec<OutlineItem>,
        caret: (u32, u32),
        project_root: Option<String>,
        project_name: &str,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let ignored = IgnoredNames::new(
            &ide_core::ignored::DEFAULT_IGNORED_NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        );
        let chain = crate::editor::breadcrumbs::symbol_chain(&outline, caret.0, caret.1)
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        let segments = nav_segments(project_root.as_deref(), project_name, path, &chain);
        let active = segments.len().saturating_sub(1);
        Self {
            theme,
            host,
            segments,
            active,
            children: None,
            selected: 0,
            ignored,
            file_outline: outline,
            focus_handle: cx.focus_handle(),
            _task: None,
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.load_children(cx);
    }

    fn load_children(&mut self, cx: &mut Context<Self>) {
        let Some(segment) = self.segments.get(self.active).cloned() else {
            self.children = None;
            return;
        };
        let host = self.host.clone();
        let ignored = self.ignored.clone();
        let outline = self.file_outline.clone();
        let dir_path = match &segment {
            NavSegment::Dir { path, .. } => Some(PathBuf::from(path)),
            _ => None,
        };
        self._task = Some(cx.spawn(async move |this, cx| {
            // A dir's children read the host; file and symbol children are
            // already in hand.
            let children = match dir_path {
                Some(path) => {
                    let entries =
                        ide_host::ops::fs::fs_read_dir(&host, WindowRegistry::MAIN, path).await.unwrap_or_default();
                    dir_children(&entries, &ignored)
                }
                None => match &segment {
                    NavSegment::File { .. } => symbol_children(&outline),
                    NavSegment::Symbol { item, .. } => symbol_children(&item.children),
                    NavSegment::Dir { .. } => Vec::new(),
                },
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.children = Some(children);
                this.selected = 0;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn step(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        if self.segments.is_empty() {
            return;
        }
        let next = self.active as i32 + delta;
        if next < 0 || next as usize >= self.segments.len() {
            cx.emit(NavBarEvent::Closed);
            window.prevent_default();
            return;
        }
        self.active = next as usize;
        self.children = None;
        cx.notify();
        window.prevent_default();
    }

    fn open_segment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(segment) = self.segments.get(self.active).cloned() else { return };
        match segment {
            NavSegment::Dir { .. } => {}
            NavSegment::File { path, .. } => {
                cx.emit(NavBarEvent::OpenFile(path));
                window.prevent_default();
            }
            NavSegment::Symbol { item, .. } => {
                cx.emit(NavBarEvent::Goto {
                    line: item.selection_range.start.line,
                    col: item.selection_range.start.col,
                });
                window.prevent_default();
            }
        }
    }

    fn choose_child(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(child) = self.children.as_ref().and_then(|c| c.get(self.selected)).cloned() else {
            self.open_segment(window, cx);
            return;
        };
        match child {
            NavChild::Dir { path, label } => {
                // A folder becomes the next segment (stepSegment's tail).
                self.segments.truncate(self.active + 1);
                self.segments.push(NavSegment::Dir { path: path.clone(), label });
                self.active += 1;
                self.children = None;
                cx.notify();
                window.prevent_default();
            }
            NavChild::File { path, .. } => {
                cx.emit(NavBarEvent::OpenFile(path));
                window.prevent_default();
            }
            NavChild::Symbol { line, col, .. } => {
                cx.emit(NavBarEvent::Goto { line, col });
                window.prevent_default();
            }
        }
    }

    fn move_selection(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(children) = &self.children else { return };
        if children.is_empty() {
            return;
        }
        let next = self.selected as i32 + delta;
        if next < 0 || next as usize >= children.len() {
            return;
        }
        self.selected = next as usize;
        cx.notify();
        window.prevent_default();
    }
}

impl Render for NavBarPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let segments = self.segments.clone();
        let children = self.children.clone().unwrap_or_default();
        div()
            .id("navbar-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(80.0))
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(NavBarEvent::Closed)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_ref() {
                "escape" => cx.emit(NavBarEvent::Closed),
                "left" => this.step(-1, window, cx),
                "right" => this.step(1, window, cx),
                "down" => this.move_selection(1, window, cx),
                "up" => this.move_selection(-1, window, cx),
                "enter" => this.choose_child(window, cx),
                _ => {}
            }))
            .child(
                div()
                    .id("navbar-card")
                    .w(px(560.0))
                    .max_h(px(480.0))
                    .p(px(spacing.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        div()
                            .id("navbar-segments")
                            .role(Role::TabList)
                            .flex()
                            .flex_wrap()
                            .gap(px(spacing.half))
                            .children(segments.iter().enumerate().map(|(i, segment)| {
                                let (label, is_active) = match segment {
                                    NavSegment::Dir { label, .. } | NavSegment::File { label, .. } => {
                                        (label.clone(), i == self.active)
                                    }
                                    NavSegment::Symbol { label, .. } => (label.clone(), i == self.active),
                                };
                                div()
                                    .id(SharedString::from(format!("navbar-segment-{i}")))
                                    .role(Role::Tab)
                                    .aria_label(label.clone())
                                    .cursor_pointer()
                                    .px(px(spacing.half))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(is_active, |s| s.bg(theme.palette.bg_tab_selected))
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.active = i;
                                        this.children = None;
                                        this.selected = 0;
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(label)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(if is_active { theme.ink() } else { theme.ink_secondary() }),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .id("navbar-children")
                            .role(Role::ListBox)
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .max_h(px(360.0))
                            .overflow_y_scroll()
                            .children(children.iter().enumerate().map(|(i, child)| {
                                let label = match child {
                                    NavChild::Dir { label, .. } | NavChild::File { label, .. } => label.clone(),
                                    NavChild::Symbol { label, .. } => label.clone(),
                                };
                                let selected = self.selected == i;
                                div()
                                    .id(SharedString::from(format!("navbar-child-{i}")))
                                    .role(Role::ListBoxOption)
                                    .aria_label(label.clone())
                                    .aria_selected(selected)
                                    .cursor_pointer()
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                            this.selected = i;
                                            cx.notify();
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected = i;
                                        this.choose_child(window, cx);
                                    }))
                                    .child(
                                        Label::new(label)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    )
                            })),
                    )
                    .when(children.is_empty(), |card| {
                        card.child(
                            Label::new(tx.tx("No matches", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, line: u32) -> OutlineItem {
        OutlineItem {
            name: name.into(),
            detail: None,
            kind: ide_core::text::SymbolKind::Function,
            range: ide_core::text::Range::new(
                ide_core::text::Pos::new(line, 0),
                ide_core::text::Pos::new(line + 10, 0),
            ),
            selection_range: ide_core::text::Range::new(
                ide_core::text::Pos::new(line, 4),
                ide_core::text::Pos::new(line, 4),
            ),
            children: Vec::new(),
            visibility: None,
            implements: None,
            self_type: None,
            flavor: None,
        }
    }

    fn ignored() -> IgnoredNames {
        IgnoredNames::new(&ide_core::ignored::DEFAULT_IGNORED_NAMES.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn parent_and_name_split() {
        assert_eq!(parent_of("/a/b/c.rs"), "/a/b");
        assert_eq!(parent_of("/a"), "/");
        assert_eq!(name_of("/a/b/c.rs"), "c.rs");
        assert_eq!(name_of("c.rs"), "c.rs");
    }

    #[test]
    fn segments_root_dirs_file_symbols() {
        let chain = vec![item("Foo", 0), item("run", 5)];
        let segments = nav_segments(Some("/proj"), "proj", "/proj/src/lib.rs", &chain);
        let labels: Vec<String> = segments
            .iter()
            .map(|s| match s {
                NavSegment::Dir { label, .. } | NavSegment::File { label, .. } => label.clone(),
                NavSegment::Symbol { label, .. } => label.clone(),
            })
            .collect();
        // `lib.rs › lib` would be the stem match; Foo is the first symbol.
        assert_eq!(labels, vec!["proj", "src", "lib.rs", "Foo", "run"]);
    }

    #[test]
    fn segments_skip_stem_named_first_symbol() {
        let chain = vec![item("lib", 0), item("run", 20)];
        let segments = nav_segments(Some("/proj"), "proj", "/proj/lib.rs", &chain);
        assert_eq!(segments.len(), 3);
        assert!(matches!(&segments[2], NavSegment::Symbol { label, .. } if label == "run"));
    }

    #[test]
    fn segments_drop_the_chain_when_only_the_stem_symbol_remains() {
        let chain = vec![item("lib", 0)];
        let segments = nav_segments(Some("/proj"), "proj", "/proj/lib.rs", &chain);
        assert_eq!(segments.len(), 2);
        assert!(matches!(segments[1], NavSegment::File { .. }));
    }

    #[test]
    fn segments_outside_project_use_parent() {
        let segments = nav_segments(Some("/proj"), "proj", "/elsewhere/x/a.rs", &[]);
        assert_eq!(segments.len(), 2);
        assert!(matches!(&segments[0], NavSegment::Dir { label, .. } if label == "x"));
    }

    #[test]
    fn dir_children_drop_ignored() {
        let entry = |name: &str, kind: ide_vfs::EntryKind| ide_vfs::FileEntry {
            name: name.into(),
            path: format!("/p/{name}").into(),
            kind,
            size: 0,
            mtime_ms: 0.0,
            ignored: false,
            excluded: false,
            hidden: false,
            target_kind: None,
        };
        let entries = vec![
            entry("src", ide_vfs::EntryKind::Dir),
            entry(".git", ide_vfs::EntryKind::Dir),
            entry("a.rs", ide_vfs::EntryKind::File),
        ];
        let children = dir_children(&entries, &ignored());
        assert_eq!(children.len(), 2);
        assert!(matches!(children[0], NavChild::Dir { .. }));
        assert!(matches!(children[1], NavChild::File { .. }));
    }

    #[test]
    fn symbol_children_carry_selection_start() {
        let children = symbol_children(&[item("run", 5)]);
        assert_eq!(children.len(), 1);
        assert!(matches!(children[0], NavChild::Symbol { line: 5, col: 4, .. }));
    }
}
