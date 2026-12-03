use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, FontWeight, Hsla, IntoElement, TitlebarOptions, WindowBounds, size};
use gpui_kit::{
    App, AppContext, Bounds, Context, Div, Entity, InteractiveElement, ParentElement, Render, SharedString, Styled,
    Window, WindowOptions, div, px,
};
use ide_gpui_shell::editor::{EditorPane, editor_pane, editor_placeholder};
use ide_gpui_shell::find::{FindToolWindow, FindToolWindowEvent};
use ide_gpui_shell::host::HostHandle;
use ide_gpui_shell::theme::{IslandsTheme, ThemeMode};
use ide_gpui_shell::tree::{ProjectTree, ProjectTreeEvent};
use ide_gpui_shell::workbench::statusbar::{self, StatusData};
use ide_gpui_shell::workbench::{stripes, titlebar};
use std::path::PathBuf;
use std::sync::Arc;

/// Window state: opening (project loading), ready (workbench), or failed
/// to open (inline error, no panic). Mirrors the React workbench boot path.
struct Shell {
    theme: IslandsTheme,
    state: ShellState,
}

enum ShellState {
    Opening,
    Ready {
        name: String,
        tree: Entity<ProjectTree>,
        find: Entity<FindToolWindow>,
        editor: Option<Entity<EditorPane>>,
        status: StatusData,
    },
    Failed(String),
}

/// Tool window column widths: the Project stripe is narrow, the editor takes
/// the rest (IDEA default proportions).
const TREE_WIDTH: f32 = 280.0;
/// Bottom tool window height (IDEA's Find stripe dock default).
const FIND_HEIGHT: f32 = 240.0;

impl Shell {
    /// Swaps the editor pane for `path`; building the pane entity needs a
    /// window, so the open happens deferred in window context.
    fn open_editor(&mut self, host: &HostHandle, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let pane = editor_pane(host, path, window, cx);
        if let ShellState::Ready { editor, .. } = &mut self.state {
            *editor = Some(pane);
        }
        cx.notify();
    }

    fn centered_note(&self, text: impl Into<SharedString>, color: Hsla) -> Div {
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing.four))
            .bg(self.theme.frame().hsla())
            .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color))
    }

    /// Island frame: island bg, hairline border, island radius, title strip.
    fn island(&self, title: Option<SharedString>) -> Div {
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut island: Div = div()
            .flex()
            .flex_col()
            .flex_1()
            .bg(self.theme.island().hsla())
            .border_1()
            .border_color(self.theme.hairline().hsla())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden();
        if let Some(title) = title {
            island = island.child(
                div()
                    .id("island-title")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(self.theme.hairline().hsla())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(self.theme.ink().hsla()),
                    ),
            );
        }
        island
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;

        let shell: AnyElement = match &self.state {
            ShellState::Opening => self.centered_note("Opening project…", theme.ink_muted().hsla()).into_any_element(),
            ShellState::Failed(message) => {
                self.centered_note(format!("Cannot open project: {message}"), theme.danger().hsla()).into_any_element()
            }
            ShellState::Ready { name, tree, find, editor, status } => {
                let tree_island = self.island(Some(name.clone().into())).child(tree.clone());
                let editor_island = match editor {
                    Some(pane) => self.island(None).child(pane.clone()),
                    None => self.island(None).child(editor_placeholder()),
                };
                // Stripe click/key activation: focus the tree island.
                let tree_focus = tree.read(cx).focus_handle().clone();
                let tree_focus_for_stripe = tree_focus.clone();
                let editor_row = div()
                    .id("editor-row")
                    .flex_1()
                    .flex()
                    .gap(px(spacing.one))
                    .child(stripes::left_stripe(theme, &tree_focus_for_stripe, move |window, cx| {
                        window.focus(&tree_focus, cx);
                    }))
                    .child(editor_island)
                    .child(stripes::right_stripe());
                let find_island = self.island(None).h(px(FIND_HEIGHT)).child(find.clone());
                let workbench = div()
                    .id("workbench")
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(theme.frame().hsla())
                    .child(titlebar::title_bar(theme, name))
                    .child(
                        div()
                            .id("workbench-row")
                            .flex_1()
                            .flex()
                            .gap(px(spacing.one))
                            .px(px(spacing.four))
                            .pb(px(spacing.one))
                            .child(div().id("tree-col").w(px(TREE_WIDTH)).flex().flex_col().child(tree_island))
                            .child(
                                div()
                                    .id("editor-col")
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing.one))
                                    .child(editor_row)
                                    .child(find_island),
                            ),
                    )
                    .child(statusbar::status_bar(theme, status));
                workbench.into_any_element()
            }
        };
        shell
    }
}

fn main() {
    // argv[1] or the cwd, like the spike brief.
    let project = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().expect("cannot read the working directory"));

    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("OpenIDEA".into()), ..Default::default() }),
            ..Default::default()
        };

        // Spike host base: fixed dir under the user home, the app has no config yet.
        let base = std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join(".openidea-gpui"))
            .unwrap_or_else(|| std::env::temp_dir().join("openidea-gpui"));
        let host = Arc::new(HostHandle::new(&base).expect("cannot build the host"));

        gpui_kit::open_window(options, cx, |_window, cx| {
            cx.new(|cx| {
                // The open runs on the host runtime; the window shows a real
                // loading state meanwhile, never a blocked render thread (D1).
                let host = host.clone();
                let project = project.clone();
                cx.spawn(async move |this, cx| {
                    let opened = host.open_project(project).await;
                    this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                        match opened {
                            Ok(snapshot) => {
                                let name = snapshot.name.clone();
                                let tree: Entity<ProjectTree> =
                                    cx.new(|cx| ProjectTree::new(host.clone(), shell.theme, snapshot, cx));
                                let find: Entity<FindToolWindow> =
                                    cx.new(|cx| FindToolWindow::new(host.clone(), shell.theme, window, cx));
                                // A match row opens its file in the editor, the
                                // same path a tree row takes.
                                let find_host = host.clone();
                                cx.subscribe_in(&find, window, move |shell, _, event, window, cx| {
                                    let FindToolWindowEvent::OpenFile(path) = event;
                                    shell.open_editor(&find_host, path.clone(), window, cx);
                                })
                                .detach();
                                // Opening a file row swaps the editor pane.
                                // `EditorPane` needs a window at construction,
                                // so the handler runs in window context.
                                let tree_host = host.clone();
                                cx.subscribe_in(&tree, window, move |shell, _, event, window, cx| {
                                    let ProjectTreeEvent::OpenFile(path) = event;
                                    shell.open_editor(&tree_host, path.clone(), window, cx);
                                })
                                .detach();
                                // Status bar loads its real data off the render thread.
                                let status_host = host.clone();
                                let project_name = name.clone();
                                cx.spawn(async move |this, cx| {
                                    let branch = statusbar::collect_branch(&status_host).await;
                                    this.update_in(
                                        cx,
                                        |shell: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>| {
                                            if let ShellState::Ready { name, status, .. } = &mut shell.state
                                                && *name == project_name
                                            {
                                                *status = StatusData::new(name.clone(), branch);
                                            }
                                            cx.notify();
                                        },
                                    )
                                    .ok();
                                })
                                .detach();
                                shell.state =
                                    ShellState::Ready { name, tree, find, editor: None, status: StatusData::default() };
                            }
                            Err(e) => shell.state = ShellState::Failed(e.to_string()),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                Shell { theme: IslandsTheme::new(ThemeMode::Light), state: ShellState::Opening }
            })
        })
        .expect("failed to open window");
    });
}
