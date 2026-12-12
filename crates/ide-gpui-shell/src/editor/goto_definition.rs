//! Go to Definition, the cmd+b port of `src/editor/lsp/navigation.ts` in the
//! React reference. The host op does the real work (`lsp_goto` with the
//! Definition kind); this slice only picks what to do with the answer:
//! one target jumps, several open a chooser list, zero is an honest no-op
//! (navigation.ts never toasts a normal "nothing found").

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, Styled, Window, div, px,
};
use ide_core::{DocId, IdeResult, Location, Pos};
use ide_gpui::platform::i18n;
use ide_gpui::platform::window::WindowRegistry;
use ide_lsp::types::GotoKind;
use std::path::{Path, PathBuf};

/// What one lsp_goto answer reduces to for navigation and the chooser rows.
/// Plain data: same-file targets keep the path out of the row label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GotoTarget {
    pub path: PathBuf,
    /// 0-based, UTF-16 col, `Pos` semantics, ready for goto_position.
    pub line: u32,
    pub col: u32,
    /// `path:line` like navigation.ts chooserWhere (1-based line there).
    where_label: String,
}

impl GotoTarget {
    pub fn new(path: PathBuf, line: u32, col: u32) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Self { where_label: format!("{name}:{}", line + 1), path, line, col }
    }

    pub fn from_location(loc: &Location) -> Self {
        Self::new(PathBuf::from(loc.path.clone()), loc.range.start.line, loc.range.start.col)
    }
}

/// navigation.ts goto: zero targets never navigates and never asks.
pub fn choose_targets(locations: Vec<Location>, current: &Path) -> Vec<GotoTarget> {
    if locations.is_empty() {
        return Vec::new();
    }
    let mut targets: Vec<GotoTarget> = locations.iter().map(GotoTarget::from_location).collect();
    // Same-file repeats collapse, the shared one first: nothing else can be
    // distinguished in the row, and cmd+b at the declaration already stays.
    targets.sort_by(|a, b| (a.path != current, &a.path, a.line).cmp(&(b.path != current, &b.path, b.line)));
    targets.dedup_by(|a, b| a.path == b.path && a.line == b.line && a.col == b.col);
    targets
}

/// The pure command the pane's cmd+b calls run on the host runtime. Rust 2024
/// let chains keep it flat; the runtime is the host's (doc ops run through
/// `host.blocking`, which the GPUI executor threads cannot host).
pub async fn goto_definition_at(host: &ide_host::Host, doc: DocId, line: u32, col: u32) -> IdeResult<Vec<Location>> {
    let pos = Pos::new(line, col);
    ide_host::ops::lsp::lsp_goto(host, WindowRegistry::MAIN, doc, pos, GotoKind::Definition, Some(true)).await
}

/// What the chooser tells the workbench about; the shell closes the overlay
/// on either variant and owns the actual navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefinitionChooserEvent {
    /// The chosen target: 0-based line/col plus the file to open.
    Chosen {
        path: PathBuf,
        line: u32,
        col: u32,
    },
    Closed,
}

impl EventEmitter<DefinitionChooserEvent> for DefinitionChooser {}

/// Small picker for multiple definitions, navigation.ts's chooser popup:
/// one row per target, Escape or the header button dismisses. Plain data in,
/// list rendering out, no kit popup dependency.
pub struct DefinitionChooser {
    targets: Vec<GotoTarget>,
    /// The AOP chooser's custom header (springAopGutter.ts's chooser title);
    /// the definition chooser keeps the count header.
    title: Option<String>,
    /// Per-row primary label override (the target's own name, e.g.
    /// "before · AuditAspect.before()"); the definition chooser keeps the
    /// `path:line` where-label.
    labels: Vec<String>,
    /// Per-row detail label (the advice's kind and order, adviceDetail);
    /// empty rows show the primary label alone.
    details: Vec<String>,
    focus_handle: FocusHandle,
    /// Tracks the chooser list scroll for the themed scrollbar overlay.
    scroll_handle: ScrollHandle,
}

impl DefinitionChooser {
    pub fn new(targets: Vec<GotoTarget>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            targets,
            title: None,
            labels: Vec::new(),
            details: Vec::new(),
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
        }
    }

    /// The AOP chooser (springAopGutter.ts's openTargets popup): a custom
    /// title, one label and one detail per target row (advice rows say
    /// their kind and order).
    pub fn new_titled(
        targets: Vec<GotoTarget>,
        title: String,
        rows: Vec<(String, String)>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (labels, details): (Vec<String>, Vec<String>) = rows.into_iter().unzip();
        Self {
            targets,
            title: Some(title),
            labels,
            details,
            focus_handle: cx.focus_handle(),
            scroll_handle: ScrollHandle::new(),
        }
    }

    pub fn target_count(&self) -> usize {
        self.targets.len()
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
    }
}

impl Render for DefinitionChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let count = self.targets.len();
        let header = match &self.title {
            Some(title) => title.clone(),
            None => {
                // One key per plural variant, C1's find conventions. navigation.ts
                // chooserTitle prints the count unpluralised (`Choose Declaration
                // (${count} found)`, navigation.ts:1011), which the shell mirrors
                // with its single key instead of a 1/N split.
                let key = "Choose Definition ({count} found)";
                let params = [("count", count.to_string())];
                let borrowed: Vec<(&str, &str)> = params.iter().map(|(name, value)| (*name, value.as_str())).collect();
                i18n::text_catalogs(cx).tx(key, &borrowed)
            }
        };
        let mut list = div().id("definition-chooser-list").flex().flex_col().p(px(spacing.two)).gap(px(spacing.one));
        for (index, target) in self.targets.iter().enumerate() {
            let chosen = target.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("definition-row-{}", target.where_label)))
                    .role(Role::Button)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .text_color(theme.ink())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(DefinitionChooserEvent::Chosen {
                            path: chosen.path.clone(),
                            line: chosen.line,
                            col: chosen.col,
                        });
                    }))
                    .child(
                        Label::new(self.labels.get(index).cloned().unwrap_or_else(|| target.where_label.clone()))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    )
                    .when(self.details.get(index).is_some_and(|detail| !detail.is_empty()), |row| {
                        row.child(
                            Label::new(self.details[index].clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                    }),
            );
        }
        div()
            .id("definition-chooser-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    // Same as the goto dialog's esc: closing consumes the key
                    // so dispatch reports it handled.
                    cx.stop_propagation();
                    cx.emit(DefinitionChooserEvent::Closed);
                }
            }))
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four + spacing.two))
            .bg(theme.frame().opacity(0.5))
            .child(
                // Popup box carries the w/max_h + decoration; the inner panel
                // is the scroll container. The overlay scrollbar hangs off
                // the wrapper, whose bounds equal the scroll viewport
                // (gpui-base scrollbar.rs viewport_from_layout), and stays
                // a sibling of the scroll container so the scroll offset
                // never translates it (gpui-fast div.rs begin_children).
                div()
                    .id("definition-chooser")
                    .relative()
                    .w(px(340.0))
                    .max_h(px(240.0))
                    .flex()
                    .flex_col()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .shadow_lg()
                    .child(
                        div()
                            .id("definition-chooser-panel")
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .bg(theme.island())
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll_handle)
                            .child(
                                div()
                                    .id("definition-chooser-header")
                                    .px(px(spacing.two))
                                    .py(px(spacing.two))
                                    .border_b_1()
                                    .border_color(theme.hairline())
                                    .child(
                                        Label::new(header)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(list),
                    )
                    // Themed scrollbar over the chooser list. Metrics per the
                    // reference: the definition chooser is a list popup
                    // (LSP Popups.module.css .listPopup, no own
                    // ::-webkit-scrollbar), it inherits the global one
                    // (styles/global.css:280-298): 10px track, thumb
                    // var(--scrollbar-thumb) with 2px transparent border +
                    // background-clip content-box, radius 6, hover
                    // var(--scrollbar-thumb-hover).
                    .child(
                        div()
                            .id("definition-chooser-scrollbar")
                            .absolute()
                            .top(px(0.))
                            .right(px(0.))
                            .bottom(px(0.))
                            .child(
                                Scrollbar::vertical(&self.scroll_handle)
                                    .id("definition-chooser-scrollbar-thumb")
                                    .styles(|styles| {
                                        styles
                                            .track(|track| track.width(px(10.)).bg(gpui_kit::gpui::transparent_black()))
                                            .thumb(|thumb| {
                                                thumb.inset(px(2.)).radius(px(6.)).bg(theme.palette.scrollbar_thumb)
                                            })
                                            .thumb_hover(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                            .thumb_active(|thumb| thumb.bg(theme.palette.scrollbar_thumb_hover))
                                    })
                                    .viewport_from_layout(),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Pos, Range};

    fn loc(path: &str, line: u32, col: u32) -> Location {
        Location::file(PathBuf::from(path), Range::new(Pos::new(line, col), Pos::new(line, col + 2)))
    }

    #[test]
    fn empty_answer_stays_a_no_op() {
        // navigation.ts: no targets, no jump, no toast.
        assert!(choose_targets(vec![], Path::new("/p/a.rs")).is_empty());
    }

    #[test]
    fn one_target_keeps_its_coordinates() {
        let targets = choose_targets(vec![loc("/p/a.rs", 9, 4)], Path::new("/p/a.rs"));
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].path, PathBuf::from("/p/a.rs"));
        assert_eq!((targets[0].line, targets[0].col), (9, 4));
        assert_eq!(targets[0].where_label, "a.rs:10");
    }

    #[test]
    fn same_file_targets_sort_first_and_dedup() {
        // The current file's targets win the sort; exact repeats collapse.
        let targets = choose_targets(
            vec![loc("/p/b.rs", 3, 0), loc("/p/a.rs", 12, 2), loc("/p/a.rs", 12, 2)],
            Path::new("/p/a.rs"),
        );
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].path, PathBuf::from("/p/a.rs"));
        assert_eq!(targets[1].path, PathBuf::from("/p/b.rs"));
    }

    #[test]
    fn target_label_is_one_based_line() {
        // chooserWhere prints 1-based lines, navigation.ts's `path:line`.
        let target = GotoTarget::new(PathBuf::from("/p/long/path/mod.rs"), 41, 0);
        assert_eq!(target.where_label, "mod.rs:42");
    }
}
