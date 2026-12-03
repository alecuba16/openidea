use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, FontWeight, Hsla, IntoElement, TitlebarOptions, WindowBounds, size};
use gpui_kit::{App, AppContext, Bounds, Context, Div, Entity, InteractiveElement, ParentElement, Render, SharedString, Styled, Window, WindowOptions, div, px};
use ide_gpui_shell::host::HostHandle;
use ide_gpui_shell::theme::{IslandsTheme, ThemeMode};
use ide_gpui_shell::tree::ProjectTree;
use std::path::PathBuf;
use std::sync::Arc;

/// Window state: opening (project loading), ready (workbench island), or failed
/// to open (inline error, no panic). Mirrors the React workbench boot path.
struct Shell {
    theme: IslandsTheme,
    state: ShellState,
}

enum ShellState {
    Opening,
    Ready { name: String, tree: Entity<ProjectTree> },
    Failed(String),
}

impl Shell {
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
            .child(
                Label::new(text)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(color),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;

        let shell: AnyElement = match &self.state {
            ShellState::Opening => self.centered_note("Opening project…", theme.ink_muted().hsla()).into_any_element(),
            ShellState::Failed(message) => self
                .centered_note(format!("Cannot open project: {message}"), theme.danger().hsla())
                .into_any_element(),
            ShellState::Ready { name, tree } => {
                // Tool window island: island bg, hairline border, island radius.
                let title_strip = div()
                    .id("project-title")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline().hsla())
                    .child(
                        Label::new(name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.ink().hsla()),
                    );
                let island = div()
                    .id("project-island")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .my(px(spacing.four))
                    .mx(px(spacing.four))
                    .bg(theme.island().hsla())
                    .border_1()
                    .border_color(theme.hairline().hsla())
                    .rounded(px(IslandsTheme::RADIUS.island))
                    .overflow_hidden()
                    .child(title_strip)
                    .child(tree.clone());
                div()
                    .id("workbench")
                    .size_full()
                    .bg(theme.frame().hsla())
                    .child(island)
                    .into_any_element()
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

        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|cx| {
                // The open runs on the host runtime; the window shows a real
                // loading state meanwhile, never a blocked render thread (D1).
                let host = host.clone();
                let project = project.clone();
                cx.spawn(async move |this, cx| {
                    let opened = host.open_project(project).await;
                    this.update(cx, |shell: &mut Shell, cx: &mut Context<Shell>| {
                        match opened {
                            Ok(snapshot) => {
                                let name = snapshot.name.clone();
                                let tree: Entity<ProjectTree> =
                                    cx.new(|cx| ProjectTree::new(host.clone(), shell.theme, snapshot, cx));
                                shell.state = ShellState::Ready { name, tree };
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