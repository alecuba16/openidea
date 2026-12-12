//! Python interpreter and JDK dialogs (wave 3, census 2.1-2.3): Add
//! Python Interpreter (AddInterpreterDialog.tsx over sdk_detect /
//! sdk_python_create_venv / sdk_python_hatch_envs), Interpreter Paths
//! (InterpreterPathsDialog.tsx over sdk_python_sys_path /
//! sdk_python_user_path_problems plus the interpreterPaths settings map)
//! and Download JDK (DownloadJdkDialog.tsx over jdk_download_vendors /
//! jdk_download_releases / jdk_download). The TS dialogs offer WSL distros
//! and a system file picker; the shell keeps to the ops the host serves
//! in-process (no WSL form, paths typed in). Added SDKs reach the same
//! settings lists api.ts rememberSdk writes (languages.python.interpreters,
//! languages.java.addedJdks).

use crate::theme::{IslandsTheme, Spacing, Typography};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::progress::Progress;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{
    App, AppContext, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit::{MouseButton, MouseDownEvent, StatefulInteractiveElement};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_sdk::python::VenvTool;
use ide_sdk::{Sdk, SdkKind};
use std::sync::Arc;

pub mod sdk_ops;
pub mod status;

use crate::interpreters::sdk_ops::{
    LogQueue, jdk_download, jdk_download_location, jdk_download_releases, jdk_download_vendors, remember_jdk,
    remember_python, sdk_detect, sdk_python_create_venv, sdk_python_hatch_envs, sdk_python_interpreter,
    sdk_python_sys_path, user_path_problems,
};

/// AddInterpreterDialog.tsx KINDS, PyCharm's order; the value is the op's
/// VenvTool, the third field the TS row's "not installed" hint.
const KINDS: [(VenvTool, &str, &str); 6] = [
    (VenvTool::Venv, "Virtualenv Environment", ""),
    (VenvTool::Conda, "Conda Environment", "conda is not installed"),
    (VenvTool::Uv, "uv Environment", "uv is not installed"),
    (VenvTool::Poetry, "Poetry Environment", "Poetry is not installed"),
    (VenvTool::Pipenv, "Pipenv Environment", "pipenv is not installed"),
    (VenvTool::Hatch, "Hatch Environment", "hatch is not installed"),
];

/// Tools that keep the environment in a directory of their own
/// (AddInterpreterDialog.tsx OWN_LOCATION): no location is asked for.
fn own_location(tool: VenvTool) -> bool {
    matches!(tool, VenvTool::Poetry | VenvTool::Pipenv)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InterpreterEvent {
    /// An interpreter was added; the body is its path (AddInterpreterDialog
    /// onAdded: the caller makes it the project interpreter).
    Added(String),
    Closed,
}

impl EventEmitter<InterpreterEvent> for AddInterpreterOverlay {}

pub struct AddInterpreterOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    tool: VenvTool,
    mode_new: bool,
    detected: Vec<Sdk>,
    hatch_names: Vec<String>,
    hatch_error: Option<String>,
    base: Option<String>,
    location_input: Entity<InputState>,
    env_name_input: Entity<InputState>,
    existing_input: Entity<InputState>,
    install_packages: bool,
    inherit_packages: bool,
    log: Vec<String>,
    error: Option<String>,
    busy: bool,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl AddInterpreterOverlay {
    pub fn new(host: Arc<ide_host::Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let location_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(".venv".to_string(), window, cx);
            state
        });
        let env_name_input = cx.new(|cx| InputState::new(window, cx));
        let existing_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&location_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&env_name_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        cx.subscribe(&existing_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            theme,
            host,
            tool: VenvTool::Venv,
            mode_new: true,
            detected: Vec::new(),
            hatch_names: Vec::new(),
            hatch_error: None,
            base: None,
            location_input,
            env_name_input,
            existing_input,
            install_packages: true,
            inherit_packages: false,
            log: Vec::new(),
            error: None,
            busy: false,
            focus_handle: cx.focus_handle(),
            _task: None,
        }
    }

    /// The detected base list plus Hatch's envs (useDetected("python") and
    /// the hatchEnvs effect).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let detected = sdk_detect(&host, SdkKind::Python).await.unwrap_or_default();
            let hatch = sdk_python_hatch_envs(&host, ipc::next_request_id()).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.detected = detected;
                match hatch {
                    Ok(names) => this.hatch_names = names,
                    Err(e) => this.hatch_error = Some(e.to_string()),
                }
                this.base = this.detected.first().map(|s| s.path.to_string_lossy().to_string());
                cx.notify();
            });
        }));
    }

    fn base_label(&self, cx: &App) -> String {
        match &self.base {
            Some(path) => self
                .detected
                .iter()
                .find(|s| s.path.to_string_lossy() == *path)
                .map(|s| format!("{} ({})", s.name, s.path.display()))
                .unwrap_or_else(|| path.clone()),
            None => i18n::text_catalogs(cx).tx("No base interpreter found", &[]).to_string(),
        }
    }

    /// The createVenv location argument (conda: the name, hatch: the env,
    /// poetry/pipenv: none of their own).
    fn target(&self, cx: &App) -> String {
        if own_location(self.tool) {
            return String::new();
        }
        match self.tool {
            VenvTool::Conda => self.env_name_input.read(cx).value().trim().to_string(),
            VenvTool::Hatch => self.hatch_names.first().cloned().unwrap_or_default(),
            _ => self.location_input.read(cx).value().trim().to_string(),
        }
    }

    fn can_ok(&self, cx: &App) -> bool {
        !self.busy
            && if self.mode_new {
                self.base.is_some() && !self.target(cx).is_empty()
            } else {
                !self.existing_input.read(cx).value().trim().is_empty()
            }
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_ok(cx) {
            return;
        }
        self.error = None;
        self.busy = true;
        if !self.mode_new {
            // AddInterpreterDialog.tsx checkExisting: pythonInterpreter
            // resolves the typed path; None is the TS "cannot run" notice.
            let host = self.host.clone();
            let existing = self.existing_input.read(cx).value().trim().to_string();
            self._task = Some(cx.spawn(async move |this, cx| {
                let sdk = sdk_python_interpreter(&host, existing.into()).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.busy = false;
                    match sdk {
                        Ok(Some(sdk)) => {
                            remember_python(&host, &sdk, cx);
                            cx.emit(InterpreterEvent::Added(sdk.path.to_string_lossy().to_string()));
                        }
                        Ok(None) => {
                            this.error = Some(
                                i18n::text_catalogs(cx)
                                    .tx(
                                        "Cannot run this Python interpreter. Select a working Python executable or virtualenv folder.",
                                        &[],
                                    )
                                    .to_string(),
                            );
                            cx.notify();
                        }
                        Err(e) => {
                            this.error = Some(e.to_string());
                            cx.notify();
                        }
                    }
                });
            }));
            return;
        }
        let host = self.host.clone();
        let tool = self.tool;
        let Some(base) = self.base.clone() else { return };
        let target = self.target(cx);
        let install = self.install_packages;
        let inherit = self.inherit_packages;
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = Arc::new(LogQueue::default());
        let log_queue = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Ok(line) = serde_json::from_value::<String>(value.clone()) {
                log_queue.push(line);
            }
        }));
        let channel = stream.ops_channel::<String>();
        self._task = Some(cx.spawn(async move |this, cx| {
            let _ = subscription;
            let result = sdk_python_create_venv(
                &host,
                WindowRegistry::MAIN,
                tool,
                base.into(),
                target.into(),
                install,
                inherit,
                request,
                channel,
            )
            .await;
            let drained = queue.take();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this.log = drained;
                match result {
                    Ok(sdk) => {
                        remember_python(&host, &sdk, cx);
                        cx.emit(InterpreterEvent::Added(sdk.path.to_string_lossy().to_string()));
                    }
                    Err(e) => {
                        this.error = Some(e.to_string());
                        cx.notify();
                    }
                }
            });
            drop(subscription);
        }));
        cx.notify();
    }
}

impl Render for AddInterpreterOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let target = self.target(cx);
        let can_ok = self.can_ok(cx);
        let base_label = self.base_label(cx);
        div()
            .id("add-interpreter-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(InterpreterEvent::Closed)),
            )
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(InterpreterEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("add-interpreter-card")
                    .w(px(520.0))
                    .max_h(px(520.0))
                    .overflow_y_scroll()
                    .p(px(spacing.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(tx.tx("Add Python Interpreter", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("interpreter-kinds")
                            .role(Role::TabList)
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .children(KINDS.iter().map(|&(tool, label, hint)| {
                                let selected = tool == self.tool;
                                div()
                                    .id(SharedString::from(format!("interpreter-kind-{label}")))
                                    .role(Role::Tab)
                                    .aria_label(label)
                                    .cursor_pointer()
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.tool = tool;
                                        this.error = None;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(spacing.half))
                                            .child(
                                                Label::new(tx.tx(label, &[]))
                                                    .font_family(typography.font_ui)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink()),
                                            )
                                            .when(!hint.is_empty(), |row| {
                                                row.child(
                                                    Label::new(tx.tx(hint, &[]))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_tiny))
                                                        .text_color(theme.ink_faint()),
                                                )
                                            }),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .id("interpreter-mode")
                            .flex()
                            .gap(px(spacing.one))
                            .child(mode_button(
                                "interpreter-mode-new",
                                tx.tx("New environment", &[]).clone(),
                                self.mode_new,
                                theme.clone(),
                                &typography,
                                spacing,
                                cx.listener(|this, _, _, cx| {
                                    this.mode_new = true;
                                    cx.notify();
                                }),
                            ))
                            .child(mode_button(
                                "interpreter-mode-existing",
                                tx.tx("Existing interpreter", &[]).clone(),
                                !self.mode_new,
                                theme.clone(),
                                &typography,
                                spacing,
                                cx.listener(|this, _, _, cx| {
                                    this.mode_new = false;
                                    cx.notify();
                                }),
                            )),
                    )
                    .when(self.mode_new, |card| {
                        card.child(
                            Label::new(SharedString::from(format!("{}: {base_label}", tx.tx("Base interpreter", &[]))))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .when(!own_location(self.tool), |card| {
                            card.child(
                                Label::new(tx.tx("Location:", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Input::new(&self.location_input)
                                    .h(px(26.0))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            )
                        })
                        .when(self.tool == VenvTool::Conda, |card| {
                            card.child(
                                Label::new(tx.tx("Environment name:", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Input::new(&self.env_name_input)
                                    .h(px(26.0))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui)),
                            )
                        })
                        .when(self.tool == VenvTool::Hatch, |card| {
                            card.child(
                                Label::new(SharedString::from(match (self.hatch_names.first(), &self.hatch_error) {
                                    (Some(first), _) => format!("{} ({first})", tx.tx("Hatch environment", &[])),
                                    (None, Some(e)) => format!("{} ({e})", tx.tx("Hatch environment", &[])),
                                    (None, None) => tx.tx("Hatch environment", &[]).to_string(),
                                }))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                            )
                        })
                        .when(self.tool == VenvTool::Pipenv, |card| {
                            card.child(
                                Label::new(tx.tx("Install packages from Pipfile", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Checkbox::new("interpreter-install-packages")
                                    .accessibility_label(tx.tx("Install packages from Pipfile", &[]))
                                    .checked(self.install_packages)
                                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                                        this.install_packages = *value;
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(matches!(self.tool, VenvTool::Venv | VenvTool::Uv), |card| {
                            card.child(
                                Label::new(tx.tx("Inherit packages of the base interpreter", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Checkbox::new("interpreter-inherit-packages")
                                    .accessibility_label(tx.tx("Inherit packages of the base interpreter", &[]))
                                    .checked(self.inherit_packages)
                                    .on_click(cx.listener(|this, value: &bool, _, cx| {
                                        this.inherit_packages = *value;
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(!target.is_empty(), |card| {
                            card.child(
                                Label::new(tx.tx("Target: {path}", &[("path", target.as_str())]))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            )
                        })
                    })
                    .when(!self.mode_new, |card| {
                        card.child(
                            Label::new(tx.tx("Python executable or virtualenv folder:", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Input::new(&self.existing_input)
                                .h(px(26.0))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        )
                    })
                    .when_some(self.error.clone(), |card, error| {
                        card.child(
                            Label::new(error)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })
                    .when(self.busy, |card| card.child(Progress::new("interpreter-busy").loading(true).h(px(4.0))))
                    .when(!self.log.is_empty(), |card| {
                        card.children(self.log.iter().rev().take(10).rev().map(|line| {
                            Label::new(line.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint())
                        }))
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("interpreter-cancel")
                                    .role(Role::Button)
                                    .aria_label("Cancel")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(InterpreterEvent::Closed)))
                                    .child(
                                        Label::new(tx.tx("Cancel", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("interpreter-ok")
                                    .role(Role::Button)
                                    .aria_label("OK")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(!can_ok, |b| b.opacity(0.5))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                                    .child(
                                        Label::new(tx.tx("OK", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    ),
            )
    }
}

fn mode_button(
    id: &'static str,
    label: String,
    selected: bool,
    theme: IslandsTheme,
    typography: &Typography,
    spacing: Spacing,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Tab)
        .aria_label(label.clone())
        .cursor_pointer()
        .px(px(spacing.one))
        .py(px(spacing.half))
        .rounded_md()
        .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
        .on_click(Box::new(on_click))
        .child(
            Label::new(label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink()),
        )
}

// ---------------------------------------------------------------------------
// Interpreter Paths

/// InterpreterPathsDialog.tsx rows: the interpreter's own sys.path plus the
/// folders the user added (the only removable ones).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRow {
    pub path: String,
    pub added: bool,
}

/// InterpreterPathsDialog.tsx rows(): own first, then the user's.
pub fn path_rows(own: &[String], user: &[String]) -> Vec<PathRow> {
    own.iter()
        .map(|p| PathRow { path: p.clone(), added: false })
        .chain(user.iter().map(|p| PathRow { path: p.clone(), added: true }))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathsEvent {
    /// OK committed the user folders (AddInterpreterDialog save shape:
    /// languages.python.interpreterPaths).
    Saved(Vec<String>),
    Closed,
}

impl EventEmitter<PathsEvent> for InterpreterPathsOverlay {}

pub struct InterpreterPathsOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    interpreter: String,
    name: String,
    own: Vec<String>,
    user: Vec<String>,
    problems: Vec<(String, Option<ide_sdk::apply::UserPathProblem>)>,
    loading: bool,
    error: Option<String>,
    selected: Option<usize>,
    new_path_input: Entity<InputState>,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl InterpreterPathsOverlay {
    pub fn new(
        host: Arc<ide_host::Host>,
        interpreter: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let new_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Add a folder…", &[])));
        cx.subscribe(&new_path_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            theme,
            host,
            interpreter,
            name,
            own: Vec::new(),
            user: Vec::new(),
            problems: Vec::new(),
            loading: false,
            error: None,
            selected: None,
            new_path_input,
            focus_handle: cx.focus_handle(),
            _task: None,
        }
    }

    /// Seed the user folders from the settings map (the useSetting read).
    pub fn set_user_paths(&mut self, user: Vec<String>) {
        self.user = user;
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let interpreter = self.interpreter.clone();
        self.loading = true;
        self._task = Some(cx.spawn(async move |this, cx| {
            let paths =
                sdk_python_sys_path(&host, WindowRegistry::MAIN, interpreter.into(), ipc::next_request_id()).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.loading = false;
                match paths {
                    Ok(own) => this.own = own.into_iter().map(|p| p.to_string_lossy().to_string()).collect(),
                    Err(e) => this.error = Some(e.to_string()),
                }
                this.reload_problems(cx);
                cx.notify();
            });
        }));
    }

    fn reload_problems(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let user = self.user.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let problems = user_path_problems(&host, user).await.unwrap_or_default();
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.problems = problems;
                cx.notify();
            });
        }));
    }

    fn add_path(&mut self, path: String, cx: &mut Context<Self>) {
        if path.is_empty() || path_rows(&self.own, &self.user).iter().any(|r| r.path == path) {
            return;
        }
        self.user.push(path);
        self.reload_problems(cx);
        cx.notify();
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.selected else { return };
        let rows = path_rows(&self.own, &self.user);
        let Some(row) = rows.get(index) else { return };
        if !row.added {
            return;
        }
        self.user.retain(|p| p != &row.path);
        let next = if index < rows.len() - 1 { index } else { index.saturating_sub(1) };
        self.selected = (next < path_rows(&self.own, &self.user).len()).then_some(next);
        self.reload_problems(cx);
        cx.notify();
    }

    fn problem_label(&self, index: usize, cx: &App) -> Option<SharedString> {
        let row = path_rows(&self.own, &self.user).into_iter().nth(index)?;
        if !row.added {
            return None;
        }
        let problem = self.problems.iter().find(|(p, _)| p == &row.path).and_then(|(_, problem)| *problem)?;
        Some(match problem {
            ide_sdk::apply::UserPathProblem::Missing => i18n::text_catalogs(cx).tx("Missing", &[]).clone().into(),
            ide_sdk::apply::UserPathProblem::Invalid => i18n::text_catalogs(cx).tx("Invalid", &[]).clone().into(),
        })
    }
}

impl Render for InterpreterPathsOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let rows = path_rows(&self.own, &self.user);
        div()
            .id("interpreter-paths-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(PathsEvent::Closed)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(PathsEvent::Closed);
                } else if event.keystroke.key == "delete" || event.keystroke.key == "backspace" {
                    this.remove_selected(cx);
                }
            }))
            .child(
                div()
                    .id("interpreter-paths-card")
                    .w(px(620.0))
                    .max_h(px(520.0))
                    .p(px(spacing.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(tx.tx("Interpreter Paths: {name}", &[("name", self.name.as_str())]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("paths-rows")
                            .role(Role::ListBox)
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .max_h(px(360.0))
                            .overflow_y_scroll()
                            .children(rows.iter().enumerate().map(|(i, row)| {
                                let selected = self.selected == Some(i);
                                let problem = self.problem_label(i, cx);
                                div()
                                    .id(SharedString::from(format!("path-row-{i}")))
                                    .role(Role::ListBoxOption)
                                    .aria_label(row.path.clone())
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
                                            this.selected = Some(i);
                                            cx.notify();
                                        }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(spacing.one))
                                            .child(
                                                Label::new(row.path.clone())
                                                    .font_family(typography.font_mono)
                                                    .text_size(px(typography.fs_small))
                                                    .text_color(theme.ink()),
                                            )
                                            .when(row.added, |row_el| {
                                                row_el.child(
                                                    Label::new(tx.tx("added by user", &[]))
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_tiny))
                                                        .text_color(theme.ink_faint()),
                                                )
                                            })
                                            .when_some(problem, |row_el, problem| {
                                                row_el.child(
                                                    Label::new(problem)
                                                        .font_family(typography.font_ui)
                                                        .text_size(px(typography.fs_tiny))
                                                        .text_color(theme.danger()),
                                                )
                                            }),
                                    )
                            })),
                    )
                    .when_some(self.error.clone(), |card, error| {
                        card.child(
                            Label::new(error)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })
                    .child(
                        div()
                            .id("paths-add-row")
                            .flex()
                            .gap(px(spacing.one))
                            .child(Input::new(&self.new_path_input).h(px(24.0)))
                            .child(
                                div()
                                    .id("paths-add")
                                    .role(Role::Button)
                                    .aria_label(tx.tx("Add", &[]).clone())
                                    .cursor_pointer()
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        let path = this.new_path_input.read(cx).value().trim().to_string();
                                        this.add_path(path, cx);
                                    }))
                                    .child(
                                        Label::new(tx.tx("Add", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    )
                    .child(
                        Label::new(tx.tx(
                            "Added folders are on the import path of every project that uses this interpreter.",
                            &[],
                        ))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("paths-cancel")
                                    .role(Role::Button)
                                    .aria_label("Cancel")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(PathsEvent::Closed)))
                                    .child(
                                        Label::new(tx.tx("Cancel", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("paths-ok")
                                    .role(Role::Button)
                                    .aria_label("OK")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let user = this.user.clone();
                                        cx.emit(PathsEvent::Saved(user));
                                    }))
                                    .child(
                                        Label::new(tx.tx("OK", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    ),
            )
    }
}

// ---------------------------------------------------------------------------
// Download JDK

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JdkEvent {
    /// The JDK downloaded and was remembered; the body is its home.
    Downloaded(String),
    Closed,
}

impl EventEmitter<JdkEvent> for DownloadJdkOverlay {}

pub struct DownloadJdkOverlay {
    theme: IslandsTheme,
    host: Arc<ide_host::Host>,
    vendors: Vec<ide_tools::jdk::JdkVendor>,
    vendor_index: usize,
    releases: Option<ide_tools::jdk::JdkReleases>,
    version: Option<u32>,
    location: String,
    default_location: String,
    progress: Option<(Option<f64>, String)>,
    error: Option<String>,
    busy: bool,
    focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

impl DownloadJdkOverlay {
    pub fn new(host: Arc<ide_host::Host>, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        Self {
            theme,
            host,
            vendors: Vec::new(),
            vendor_index: 0,
            releases: None,
            version: None,
            location: String::new(),
            default_location: String::new(),
            progress: None,
            error: None,
            busy: false,
            focus_handle: cx.focus_handle(),
            _task: None,
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let vendors = jdk_download_vendors();
            let location = jdk_download_location(&host);
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.vendors = vendors;
                if let Ok(dir) = location {
                    this.location = dir.to_string_lossy().to_string();
                    this.default_location = dir.to_string_lossy().to_string();
                }
                cx.notify();
            });
            this.update(cx, |this: &mut Self, cx| this.load_releases(cx)).ok();
        }));
    }

    fn load_releases(&mut self, cx: &mut Context<Self>) {
        let Some(vendor) = self.vendors.get(self.vendor_index).map(|v| v.id.clone()) else {
            return;
        };
        self.releases = None;
        let host = self.host.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let releases = jdk_download_releases(&host, vendor, ipc::next_request_id()).await;
            let _ = this.update(cx, |this: &mut Self, cx| match releases {
                Ok(releases) => {
                    this.version = Some(releases.recommended);
                    this.releases = Some(releases);
                    cx.notify();
                }
                Err(e) => {
                    this.error = Some(e.to_string());
                    cx.notify();
                }
            });
        }));
    }

    fn download(&mut self, cx: &mut Context<Self>) {
        let Some(version) = self.version else { return };
        let Some(vendor) = self.vendors.get(self.vendor_index).map(|v| v.id.clone()) else { return };
        self.error = None;
        self.busy = true;
        let message = i18n::text_catalogs(cx).tx("Resolving the latest build…", &[]).to_string();
        self.progress = Some((None, message));
        let host = self.host.clone();
        let location = {
            let typed = self.location.trim();
            (typed != self.default_location && !typed.is_empty()).then(|| typed.to_string())
        };
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let progress = Arc::new(std::sync::Mutex::new((None::<f64>, String::new())));
        let progress_slot = progress.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            // InstallEvent serializes without Deserialize; the two
            // tagged shapes come back as plain objects.
            let kind = value.get("type").and_then(serde_json::Value::as_str).unwrap_or("");
            let text = value.get("text").and_then(serde_json::Value::as_str).unwrap_or("");
            let message = value.get("message").and_then(serde_json::Value::as_str).unwrap_or("");
            let fraction = value.get("fraction").and_then(serde_json::Value::as_f64);
            let mut slot = progress_slot.lock().unwrap();
            match kind {
                "line" => slot.1 = text.to_string(),
                "progress" => {
                    slot.0 = fraction;
                    slot.1 = message.to_string();
                }
                _ => {}
            }
        }));
        let channel = stream.ops_channel::<ide_tools::InstallEvent>();
        self._task = Some(cx.spawn(async move |this, cx| {
            let _ = subscription;
            let result =
                jdk_download(&host, vendor, version, location.map(std::path::PathBuf::from), request, channel).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.busy = false;
                this.progress = None;
                match result {
                    Ok(sdk) => {
                        remember_jdk(&host, &sdk, cx);
                        cx.emit(JdkEvent::Downloaded(sdk.path.to_string_lossy().to_string()));
                    }
                    Err(e) => {
                        this.error = Some(e.to_string());
                        cx.notify();
                    }
                }
            });
            drop(subscription);
        }));
        cx.notify();
    }
}

impl Render for DownloadJdkOverlay {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let tx = &tx;
        let vendor_name = self.vendors.get(self.vendor_index).map(|v| v.name.clone()).unwrap_or_default();
        let version_label = self.version.map(|v| v.to_string()).unwrap_or_default();
        let can_ok = self.version.is_some() && !self.busy;
        let releases = self.releases.clone();
        div()
            .id("download-jdk-overlay")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(JdkEvent::Closed)))
            .on_key_down(cx.listener(|_this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(JdkEvent::Closed);
                }
            }))
            .child(
                div()
                    .id("download-jdk-card")
                    .w(px(460.0))
                    .max_h(px(520.0))
                    .overflow_y_scroll()
                    .p(px(spacing.two))
                    .rounded_lg()
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .child(
                        Label::new(tx.tx("Download JDK", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(tx.tx(
                            "{vendor} {version} is unpacked into a folder of its own in {location}, where JDK detection finds it.",
                            &[
                                ("vendor", vendor_name.as_str()),
                                ("version", version_label.as_str()),
                                ("location", self.location.as_str()),
                            ],
                        ))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(tx.tx("Vendor:", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("jdk-vendors")
                            .role(Role::ListBox)
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .children(self.vendors.iter().enumerate().map(|(i, vendor)| {
                                let selected = i == self.vendor_index;
                                div()
                                    .id(SharedString::from(format!("jdk-vendor-{}", vendor.id)))
                                    .role(Role::ListBoxOption)
                                    .aria_label(vendor.name.clone())
                                    .aria_selected(selected)
                                    .cursor_pointer()
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.vendor_index != i {
                                            this.vendor_index = i;
                                            this.load_releases(cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(
                                        Label::new(vendor.name.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    )
                            })),
                    )
                    .child(
                        Label::new(tx.tx("Version:", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("jdk-versions")
                            .role(Role::ListBox)
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .max_h(px(180.0))
                            .overflow_y_scroll()
                            .children(releases.as_ref().map(|releases| {
                                releases.versions.iter().map(|&version| {
                                    let selected = self.version == Some(version);
                                    let lts = releases.lts.contains(&version);
                                    let label = if lts { format!("{version} (LTS)") } else { version.to_string() };
                                    div()
                                        .id(SharedString::from(format!("jdk-version-{version}")))
                                        .role(Role::ListBoxOption)
                                        .aria_label(label.clone())
                                        .aria_selected(selected)
                                        .cursor_pointer()
                                        .px(px(spacing.one))
                                        .py(px(spacing.half))
                                        .rounded_md()
                                        .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.version = Some(version);
                                            cx.notify();
                                        }))
                                        .child(
                                            Label::new(label)
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink()),
                                        )
                                })
                                .collect::<Vec<_>>()
                            }).unwrap_or_default()),
                    )
                    .when_some(self.progress.clone(), |card, (fraction, message)| {
                        let mut progress = Progress::new("jdk-download-progress").h(px(4.0));
                        if let Some(fraction) = fraction {
                            progress = progress.value(fraction as f32);
                        } else {
                            progress = progress.loading(true);
                        }
                        card.child(progress).child(
                            Label::new(message)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        )
                    })
                    .when_some(self.error.clone(), |card, error| {
                        card.child(
                            Label::new(error)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.danger()),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(spacing.one))
                            .child(
                                div()
                                    .id("jdk-cancel")
                                    .role(Role::Button)
                                    .aria_label("Cancel")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(JdkEvent::Closed)))
                                    .child(
                                        Label::new(tx.tx("Cancel", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            )
                            .child(
                                div()
                                    .id("jdk-download")
                                    .role(Role::Button)
                                    .aria_label("Download")
                                    .px(px(spacing.one))
                                    .py(px(spacing.half))
                                    .rounded_md()
                                    .when(!can_ok, |b| b.opacity(0.5))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                                    .on_click(cx.listener(|this, _, _, cx| this.download(cx)))
                                    .child(
                                        Label::new(tx.tx("Download", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_location_matches_the_ts_set() {
        assert!(own_location(VenvTool::Poetry));
        assert!(own_location(VenvTool::Pipenv));
        assert!(!own_location(VenvTool::Venv));
        assert!(!own_location(VenvTool::Conda));
        assert!(!own_location(VenvTool::Uv));
        assert!(!own_location(VenvTool::Hatch));
    }

    #[test]
    fn kinds_keep_pycharm_order() {
        assert_eq!(KINDS[0].0, VenvTool::Venv);
        assert_eq!(KINDS[5].0, VenvTool::Hatch);
    }

    #[test]
    fn path_rows_own_first_user_flagged() {
        let rows = path_rows(&["/usr/lib".into()], &["/home/me/lib".into()]);
        assert_eq!(rows.len(), 2);
        assert!(!rows[0].added);
        assert_eq!(rows[0].path, "/usr/lib");
        assert!(rows[1].added);
        assert_eq!(rows[1].path, "/home/me/lib");
    }
}
