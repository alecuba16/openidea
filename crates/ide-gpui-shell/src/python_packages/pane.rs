//! The Python Packages tool window pane, the port of
//! src/features/python-packages/PackagesView.tsx: the packages of the
//! project's interpreter, a PyPI project looked up by exact name, and
//! install / upgrade / uninstall through pip, streamed into a log.
//!
//! Deferred, honestly: the container interpreter snapshot (useInterpreter's
//! `target:` setting branch), the Install from Version Control / Disk
//! dialog, the Markdown package description rendering and the version
//! dropdown (the newest release installs when nothing else is chosen).

use super::model::{Row, SectionId, is_package_name, list_rows, normalize, requirement_of, row_key};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_sdk::python::PythonPackage;
use ide_workspace::dependencies::pypi::PypiPackage;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// pip output cap (PackagesView.tsx run's `slice(-400)`).
const LOG_MAX_LINES: usize = 400;
/// pypiSearch debounce (useNames' 300 ms) and the exact-lookup one
/// (usePypi's 300 / 200 ms delays, folded to one cadence).
const LOOKUP_DELAY: Duration = Duration::from_millis(300);
/// PyPI matches listed (PackagesView.tsx SHOWN_NAMES).
const SHOWN_NAMES: usize = 50;

/// store.ts (pythonPackages.ts) result of the two `sdk_python_packages`
/// calls: the list, then the outdated check.
#[derive(Default)]
struct PackagesState {
    packages: Vec<PythonPackage>,
    newer: Option<std::collections::BTreeMap<String, String>>,
    loading: bool,
    error: Option<String>,
    check_failed: bool,
}

/// The pip job (PackagesView.tsx Job).
struct Job {
    op: &'static str,
    target: String,
    request: RequestId,
}

/// pip output lines, the Channel bridge of the run helper.
type LogQueue = Arc<Mutex<Vec<String>>>;

pub struct PythonPackagesPane {
    theme: IslandsTheme,
    python: Option<String>,
    resolved: bool,
    packages: PackagesState,
    /// The custom-index gate: `None` unknown, `Some(None)` PyPI,
    /// `Some(Some(name))` another index, whose names are not sent to PyPI
    /// on their own (useCustomIndex).
    custom_index: Option<Option<String>>,
    asked: Option<String>,
    found: Option<PypiPackage>,
    found_error: Option<String>,
    names: Vec<String>,
    names_failed: bool,
    names_downloading: bool,
    query_input: gpui_kit::Entity<InputState>,
    selected: Option<String>,
    /// PyPI projects looked up this session (pypiCache), by normalised name.
    cache: std::collections::HashMap<String, Option<PypiPackage>>,
    job: Option<Job>,
    job_error: Option<String>,
    log: Vec<String>,
    log_queue: LogQueue,
    _tasks: Vec<Task<()>>,
    focus_handle: FocusHandle,
    reload_focus: FocusHandle,
    cancel_focus: FocusHandle,
    scroll: ScrollHandle,
    log_scroll: ScrollHandle,
}

impl EventEmitter<()> for PythonPackagesPane {}

impl PythonPackagesPane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = i18n::text_catalogs(cx).tx("Search installed packages or type a PyPI package name", &[]);
        let query_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&query_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            python: None,
            resolved: false,
            packages: PackagesState::default(),
            custom_index: None,
            asked: None,
            found: None,
            found_error: None,
            names: Vec::new(),
            names_failed: false,
            names_downloading: false,
            query_input,
            selected: None,
            cache: std::collections::HashMap::new(),
            job: None,
            job_error: None,
            log: Vec::new(),
            log_queue: Arc::new(Mutex::new(Vec::new())),
            _tasks: Vec::new(),
            focus_handle: cx.focus_handle(),
            reload_focus: crate::tabbable(cx),
            cancel_focus: crate::tabbable(cx),
            scroll: ScrollHandle::new(),
            log_scroll: ScrollHandle::new(),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn host(cx: &App) -> Arc<ide_host::Host> {
        ipc::host(cx)
    }

    /// The interpreter the active file would run with, as runs and the
    /// Python Console resolve it (useInterpreter's local branch).
    pub fn refresh_interpreter(&mut self, cx: &mut Context<Self>) {
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let python = runtime
                .spawn(async move {
                    ide_host::ops::sdk::sdk_python_effective(&host, WindowRegistry::MAIN, None).await.ok().flatten()
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |pane, cx| {
                let python = python.map(|p| p.display().to_string());
                if pane.python != python {
                    pane.python = python.clone();
                    pane.resolved = true;
                    pane.custom_index = None;
                    pane.found = None;
                    pane.found_error = None;
                    pane.names = Vec::new();
                    pane.cache.clear();
                    if let Some(python) = python {
                        pane.load_packages(std::path::PathBuf::from(python), cx);
                    }
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    /// pythonPackages.ts: the list call, then the outdated check.
    fn load_packages(&mut self, python: std::path::PathBuf, cx: &mut Context<Self>) {
        self.packages = PackagesState { loading: true, ..Default::default() };
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let list_request = ipc::next_request_id();
        let task = cx.spawn(async move |this, cx| {
            let list_python = python.clone();
            let packages = runtime
                .spawn(async move {
                    ide_host::ops::sdk::sdk_python_packages(
                        &host,
                        WindowRegistry::MAIN,
                        list_python,
                        false,
                        list_request,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("join failed")));
            let _ = this.update(cx, |pane, cx| match packages {
                Ok(packages) => {
                    pane.packages.packages = packages;
                    pane.packages.loading = false;
                    pane.packages.error = None;
                    pane.check_newer(python.clone(), cx);
                    cx.notify();
                }
                Err(e) => {
                    pane.packages =
                        PackagesState { loading: false, error: Some(e.message.clone()), ..Default::default() };
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    fn check_newer(&mut self, python: std::path::PathBuf, cx: &mut Context<Self>) {
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let request = ipc::next_request_id();
        let task = cx.spawn(async move |this, cx| {
            let check_python = python.clone();
            let outdated = runtime
                .spawn(async move {
                    ide_host::ops::sdk::sdk_python_packages(&host, WindowRegistry::MAIN, check_python, true, request)
                        .await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("join failed")));
            let _ = this.update(cx, |pane, cx| match outdated {
                Ok(outdated) => {
                    pane.packages.newer = Some(
                        outdated
                            .into_iter()
                            .map(|p| (p.name, p.latest_version.unwrap_or(p.version)))
                            .collect::<std::collections::BTreeMap<_, _>>(),
                    );
                    pane.packages.check_failed = false;
                    cx.notify();
                }
                Err(_) => {
                    pane.packages.newer = None;
                    pane.packages.check_failed = true;
                    cx.notify();
                }
            });
        });
        self._tasks.push(task);
    }

    fn query(&self, cx: &App) -> String {
        self.query_input.read(cx).value().to_string()
    }

    /// The debounced PyPI lookups of the current name: the exact project
    /// and the name search (usePypi + useNames). Reloaded whenever the
    /// name changes.
    pub fn lookup_pypi(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        let name = query.trim().to_string();
        let auto = self.custom_index.as_ref() == Some(&None);
        let searchable = self.python.is_some() && is_package_name(&name);
        let want = if !searchable || name.len() < 2 || (auto || self.asked.as_deref() == Some(name.as_str())) {
            if searchable { Some(name) } else { None }
        } else {
            None
        };
        let Some(name) = want else {
            // Still resolve the exact project when the typed name is a
            // valid one but names are gated.
            return;
        };
        let key = normalize(&name);
        if let Some(cached) = self.cache.get(&key) {
            self.found = cached.clone();
            return;
        }
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let request = ipc::next_request_id();
        let search_request = ipc::next_request_id();
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOKUP_DELAY).await;
            let lookup_name = name.clone();
            let (found, names) = runtime
                .spawn(async move {
                    let found =
                        ide_host::ops::dependencies::pypi_package(&host, WindowRegistry::MAIN, name.clone(), request)
                            .await
                            .ok()
                            .flatten();
                    let names = if name.len() >= 2 {
                        ide_host::ops::dependencies::pypi_search(
                            &host,
                            WindowRegistry::MAIN,
                            name.clone(),
                            search_request,
                        )
                        .await
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    (found, names)
                })
                .await
                .unwrap_or((None, Vec::new()));
            let _ = this.update(cx, |pane, cx| {
                pane.cache.insert(normalize(&lookup_name), found.clone());
                pane.found = found;
                pane.found_error = None;
                pane.names = names;
                pane.names_failed = false;
                pane.names_downloading = false;
                cx.notify();
            });
        });
        self._tasks.push(task);
    }

    /// The rows the list shows (PackagesView.tsx rows memo).
    fn rows(&self, cx: &App) -> Vec<Row> {
        let query = self.query(cx);
        list_rows(
            &self.packages.packages,
            self.packages.newer.as_ref(),
            self.found.as_ref(),
            &self.names[..self.names.len().min(SHOWN_NAMES)],
            &query,
        )
    }

    /// PackagesView.tsx run: install / upgrade / uninstall through pip,
    /// its output streamed into the log, the list reloaded after.
    pub fn run_pip(&mut self, op: &'static str, target: &str, upgrade: bool, editable: bool, cx: &mut Context<Self>) {
        let Some(python) = self.python.clone() else { return };
        if self.job.is_some() {
            return;
        }
        let request = ipc::next_request_id();
        self.log.clear();
        self.job_error = None;
        self.job = Some(Job { op, target: target.to_string(), request });
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let queue = self.log_queue.clone();
        let stream = ipc::Stream::new(cx, request);
        let log = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Some(line) = value.as_str() {
                let mut guard = log.lock().unwrap();
                guard.push(line.to_string());
                if guard.len() > LOG_MAX_LINES {
                    let excess = guard.len() - LOG_MAX_LINES;
                    guard.drain(..excess);
                }
            }
        }));
        let channel = stream.ops_channel::<String>();
        let uninstall = op == "uninstall";
        let target_owned = target.to_string();
        let task = cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let result = runtime
                .spawn(async move {
                    ide_host::ops::sdk::sdk_python_pip(
                        &host,
                        WindowRegistry::MAIN,
                        std::path::PathBuf::from(python),
                        target_owned,
                        uninstall,
                        upgrade,
                        editable,
                        request,
                        channel,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("pip join failed")));
            let _ = this.update(cx, |pane, cx| {
                pane.job = None;
                // The log lines that streamed in.
                pane.log = pane.log_queue.lock().unwrap().clone();
                match result {
                    Ok(()) => pane.job_error = None,
                    Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled => pane.job_error = None,
                    Err(e) => pane.job_error = Some(e.message.clone()),
                }
                // A failed or cancelled run can still have installed some
                // of the packages (run's finally).
                if let Some(python) = pane.python.clone() {
                    pane.load_packages(std::path::PathBuf::from(python), cx);
                }
                cx.notify();
            });
        });
        self._tasks.push(task);
        self.watch_log(cx);
        cx.notify();
    }

    /// Drains the pip log lines as they stream (channel.onmessage +
    /// setLog).
    fn watch_log(&mut self, cx: &mut Context<Self>) {
        let queue = self.log_queue.clone();
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let quit = this
                    .update(cx, |pane, cx| {
                        if pane.job.is_none() {
                            return true;
                        }
                        let mut log = queue.lock().unwrap();
                        if !log.is_empty() {
                            pane.log.extend(log.drain(..));
                            if pane.log.len() > LOG_MAX_LINES {
                                pane.log.drain(..pane.log.len() - LOG_MAX_LINES);
                            }
                            cx.notify();
                        }
                        false
                    })
                    .unwrap_or(true);
                if quit {
                    break;
                }
            }
        });
        self._tasks.push(task);
    }

    fn install_selected(&mut self, version: Option<&str>, cx: &mut Context<Self>) {
        let Some(row) = self.picked(cx) else { return };
        let (name, latest) = match &row {
            Row::Pypi { name, latest } => (name, latest.clone()),
            Row::Installed { name, latest, .. } => (name, latest.clone()),
            _ => return,
        };
        let version = version.map(str::to_string).or(latest);
        self.run_pip("install", &requirement_of(name, version.as_deref()), false, false, cx);
    }

    fn upgrade_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(Row::Installed { name, latest: Some(latest), .. }) = self.picked(cx) {
            self.run_pip("upgrade", &requirement_of(&name, Some(&latest)), true, false, cx);
        }
    }

    fn uninstall_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(Row::Installed { name, .. }) = self.picked(cx) {
            self.run_pip("uninstall", &name, false, false, cx);
        }
    }

    fn picked(&self, cx: &App) -> Option<Row> {
        let selected = self.selected.as_deref()?;
        self.rows(cx).into_iter().find(|row| match row {
            Row::Installed { name, .. } | Row::Pypi { name, .. } => normalize(name) == selected,
            _ => false,
        })
    }

    /// The pip job's label (PackagesView.tsx status line).
    fn job_label(&self, cx: &Context<Self>) -> String {
        let t = i18n::text_catalogs(cx);
        let Some(job) = &self.job else { return String::new() };
        let op = match job.op {
            "install" => t.tx("Installing", &[]),
            "upgrade" => t.tx("Upgrading", &[]),
            _ => t.tx("Uninstalling", &[]),
        };
        format!("{op} {}…", job.target)
    }
}

impl Render for PythonPackagesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let query = self.query(cx);
        let rows = self.rows(cx);
        let busy = self.job.is_some() || self.packages.loading;
        // The no-interpreter empty state (PackagesView.tsx:287).
        if self.resolved && self.python.is_none() {
            return div()
                .id("python-packages-empty")
                .track_focus(&self.focus_handle)
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.palette.bg_island)
                .child(
                    Label::new(t.tx("No Python interpreter", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                );
        }
        let mut list = div()
            .id("python-packages-list")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        if rows.is_empty() {
            let empty = if self.packages.loading {
                t.tx("Loading packages…", &[])
            } else if !query.trim().is_empty() {
                t.tx("No packages match", &[])
            } else {
                t.tx("No packages installed", &[])
            };
            list = list.child(
                div().id("python-packages-list-empty").p(px(spacing.two)).child(
                    Label::new(empty)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                ),
            );
        }
        for row in &rows {
            match row {
                Row::Section(id) => {
                    let label = match id {
                        SectionId::Installed => t.tx("Installed", &[]),
                        SectionId::Pypi => "PyPI".to_string(),
                    };
                    list = list.child(
                        div()
                            .id(gpui_kit::SharedString::from(row_key(row)))
                            .h(px(24.0))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .mt(px(spacing.one))
                            .child(
                                Label::new(label)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                }
                Row::Installed { name, latest, version: _ } | Row::Pypi { name, latest, .. } => {
                    let version = match row {
                        Row::Installed { version, .. } => Some(version.clone()),
                        _ => None,
                    };
                    let name = name.clone();
                    let latest = latest.clone();
                    let installed = matches!(row, Row::Installed { .. });
                    let selected = self.selected.as_deref() == Some(&normalize(&name));
                    list = list.child(
                        div()
                            .id(gpui_kit::SharedString::from(row_key(row)))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two))
                            .cursor_pointer()
                            .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
                            .hover(|row| row.bg(theme.palette.bg_tree_hover))
                            .on_click({
                                let name = name.clone();
                                cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                    pane.selected = Some(normalize(&name));
                                    cx.notify();
                                })
                            })
                            .child(
                                Label::new(name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .children(version.map(|version| {
                                Label::new(version)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_muted())
                            }))
                            .children(latest.as_ref().map(|latest| {
                                Label::new(latest.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(if installed { theme.accent() } else { theme.ink_muted() })
                            })),
                    );
                }
            }
        }
        let picked = self.picked(cx);
        let mut details = div().id("python-packages-details").flex().flex_col().flex_1().min_w_0();
        match picked {
            Some(Row::Installed { name, version, latest }) => {
                details =
                    details
                        .child(
                            div()
                                .id("python-packages-detail-title")
                                .flex()
                                .items_baseline()
                                .gap(px(spacing.one))
                                .p(px(spacing.two))
                                .child(
                                    Label::new(name.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    Label::new(version.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_muted()),
                                ),
                        )
                        .children(self.found.as_ref().and_then(|f| {
                            (!f.summary.is_empty()).then(|| {
                                Label::new(f.summary.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary())
                            })
                        }))
                        .child(
                            div()
                                .id("python-packages-detail-actions")
                                .flex()
                                .flex_wrap()
                                .gap(px(spacing.one))
                                .p(px(spacing.two))
                                .child(
                                    div()
                                        .id("python-packages-upgrade")
                                        .role(Role::Button)
                                        .tab_index(0)
                                        .track_focus(&self.cancel_focus.clone())
                                        .aria_label(t.tx("Upgrade", &[]))
                                        .h(px(24.0))
                                        .px(px(spacing.two))
                                        .flex()
                                        .items_center()
                                        .rounded(px(IslandsTheme::RADIUS.control))
                                        .bg(theme.accent())
                                        .when(busy || latest.is_none(), |b| b.opacity(0.4))
                                        .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                            pane.upgrade_selected(cx)
                                        }))
                                        .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                            if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                                pane.upgrade_selected(cx);
                                            }
                                        }))
                                        .child(
                                            Label::new(t.tx("Upgrade", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small)),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("python-packages-uninstall")
                                        .role(Role::Button)
                                        .tab_index(0)
                                        .track_focus(&self.cancel_focus.clone())
                                        .aria_label(t.tx("Uninstall", &[]))
                                        .h(px(24.0))
                                        .px(px(spacing.two))
                                        .flex()
                                        .items_center()
                                        .rounded(px(IslandsTheme::RADIUS.control))
                                        .border_1()
                                        .border_color(theme.hairline())
                                        .when(busy, |b| b.opacity(0.4))
                                        .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                            pane.uninstall_selected(cx)
                                        }))
                                        .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                            if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                                pane.uninstall_selected(cx);
                                            }
                                        }))
                                        .child(
                                            Label::new(t.tx("Uninstall", &[]))
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(theme.ink_secondary()),
                                        ),
                                ),
                        );
            }
            Some(Row::Pypi { name, latest }) => {
                details = details
                    .child(
                        div()
                            .id("python-packages-detail-title")
                            .flex()
                            .items_baseline()
                            .gap(px(spacing.one))
                            .p(px(spacing.two))
                            .child(
                                Label::new(name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(t.tx("Not installed", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            ),
                    )
                    .children(self.found.as_ref().and_then(|f| {
                        (!f.summary.is_empty()).then(|| {
                            Label::new(f.summary.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary())
                        })
                    }))
                    .child(
                        div().id("python-packages-detail-actions").flex().p(px(spacing.two)).child(
                            div()
                                .id("python-packages-install")
                                .role(Role::Button)
                                .tab_index(0)
                                .track_focus(&self.cancel_focus.clone())
                                .aria_label(t.tx("Install", &[]))
                                .h(px(24.0))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.control))
                                .bg(theme.accent())
                                .when(busy, |b| b.opacity(0.4))
                                .on_click({
                                    let latest = latest.clone();
                                    cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                        pane.install_selected(latest.as_deref(), cx);
                                    })
                                })
                                .on_key_down({
                                    let latest = latest.clone();
                                    cx.listener(move |pane, event: &KeyDownEvent, _w, cx| {
                                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                            pane.install_selected(latest.as_deref(), cx);
                                        }
                                    })
                                })
                                .child(
                                    Label::new(t.tx("Install", &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        ),
                    );
            }
            _ => {
                details = details.child(
                    div().id("python-packages-detail-empty").flex_1().flex().items_center().justify_center().child(
                        Label::new(t.tx("Select a package to see its versions.", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    ),
                );
            }
        }
        if let Some(job) = self.job.as_ref().map(|_j| self.job_label(cx)) {
            details = details.child(
                div()
                    .id("python-packages-job")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .child(
                        Label::new(job)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        div()
                            .id("python-packages-job-cancel")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.cancel_focus.clone())
                            .aria_label(t.tx("Cancel", &[]))
                            .h(px(22.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                if let Some(job) = pane.job.take() {
                                    ipc::host(cx).cancel_request(job.request);
                                }
                                cx.notify();
                            }))
                            .child(
                                Label::new(t.tx("Cancel", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            );
        }
        if let Some(error) = self.job_error.clone() {
            details = details.child(
                div().id("python-packages-job-error").role(Role::Alert).px(px(spacing.two)).py(px(spacing.one)).child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }
        if !self.log.is_empty() {
            let mut log_view = div()
                .id("python-packages-log")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.log_scroll)
                .m(px(spacing.one))
                .p(px(spacing.one))
                .rounded(px(IslandsTheme::RADIUS.control))
                .border_1()
                .border_color(theme.hairline());
            for line in &self.log {
                log_view = log_view.child(
                    Label::new(line.clone())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_code))
                        .text_color(theme.ink_secondary()),
                );
            }
            details = details.child(log_view);
        }
        div()
            .id("python-packages-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(
                div()
                    .id("python-packages-toolbar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(30.0))
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        div()
                            .id("python-packages-search")
                            .flex_1()
                            .min_w_0()
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                // One lookup per settled name, as the
                                // reference's debounce.
                                if event.keystroke.key == "enter" {
                                    pane.lookup_pypi(cx);
                                }
                            }))
                            .child(
                                Input::new(&self.query_input)
                                    .h(px(22.0))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .aria_label(gpui_kit::SharedString::from(t.tx("Search packages", &[]))),
                            ),
                    )
                    .child(
                        div()
                            .id("python-packages-reload")
                            .role(Role::Button)
                            .tab_index(0)
                            .track_focus(&self.reload_focus.clone())
                            .aria_label(t.tx("Reload List of Packages", &[]))
                            .h(px(24.0))
                            .px(px(spacing.two))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .when(busy, |b| b.opacity(0.4))
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| {
                                if let Some(python) = pane.python.clone() {
                                    pane.load_packages(std::path::PathBuf::from(python), cx);
                                }
                            }))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                if (event.keystroke.key == "enter" || event.keystroke.key == " ")
                                    && let Some(python) = pane.python.clone()
                                {
                                    pane.load_packages(std::path::PathBuf::from(python), cx);
                                }
                            }))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .child(
                                Label::new(t.tx("Reload List of Packages", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            .child(div().id("python-packages-main").flex().flex_1().min_h_0().child(list).child(details))
    }
}
