//! The Build tool window pane, the port of src/features/build (store.ts,
//! BuildView.tsx): one build at a time, streamed over `build_run` (or
//! `build_compile_file`) into a console-line list, `build.running`
//! published through the shell's live context keys.
//!
//! Deferred, honestly: the .NET task variants (dotnet format / publish /
//! build / clean / restore, store.ts startDotnetTask), the
//! before-launch `followLaunchBuild` follower, the notifications task
//! surface (upsertTask) and the file/message tree console hyperlinks.

use super::model::{
    BuildStatus, ConsoleLine, LineKind, append_output, finish_summary, message_files, root_children, root_node,
};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_build::compile::{BuildEvent, BuildKind, BuildMessage, BuildResult, BuildSystem};
use ide_core::RequestId;
use ide_core::Severity;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The events' drain cadence (store.ts flush's 16 ms timer).
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);

/// store.ts:61 BUILD_TASK_ID.
pub const BUILD_TASK_ID: &str = "build:compile";
/// store.ts:62 BUILD_RUNNING, the context key the actions gate on.
pub const BUILD_RUNNING: &str = "build.running";
/// store.ts:64 BUILD_LAST_STATUS.
pub const BUILD_LAST_STATUS: &str = "build.lastStatus";

/// The streamed events of one build, queued for the pane to fold
/// (store.ts executeBuild's queue + 16 ms flush).
#[derive(Default)]
pub struct EventQueue {
    events: Mutex<Vec<BuildEvent>>,
    notify: tokio::sync::Notify,
}

impl EventQueue {
    pub fn push(&self, event: BuildEvent) {
        self.events.lock().unwrap().push(event);
        self.notify.notify_one();
    }

    fn take(&self) -> Vec<BuildEvent> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    async fn notified(&self) {
        self.notify.notified().await;
    }
}

/// What the last build was, for Rerun (store.ts rerunBuild).
#[derive(Clone, Debug)]
pub enum LastRun {
    Build {
        kind: BuildKind,
        file: Option<String>,
        cmake: Option<String>,
    },
    CompileFile {
        file: String,
    },
    Dotnet {
        command: ide_build::compile::DotnetCommand,
        file: String,
    },
    DotnetFormat {
        verify: bool,
        file: String,
    },
    /// Publish .NET Project (dotnet/index.ts:188): `dotnet publish`, the
    /// Rerun row the Publish dialog's run leaves behind.
    DotnetPublish {
        file: String,
    },
    /// The EF Core runs (store.ts:361 startDotnetEf, ef.ts `build`):
    /// `dotnet ef <args>` on `file` run by `startup`, the Rerun row the
    /// dotnet.ef.* flow leaves behind.
    DotnetEf {
        file: String,
        startup: String,
        framework: String,
        args: Vec<String>,
    },
}

impl LastRun {
    fn title(&self, t: &i18n::TextCatalogs) -> String {
        match self {
            LastRun::Build { kind: BuildKind::Build, .. } => t.tx("Build", &[]),
            LastRun::Build { kind: BuildKind::Rebuild, .. } => t.tx("Rebuild", &[]),
            LastRun::Build { kind: BuildKind::Artifacts, .. } => t.tx("Build Artifacts", &[]),
            LastRun::CompileFile { .. } => t.tx("Compile File", &[]),
            LastRun::Dotnet { command: ide_build::compile::DotnetCommand::Build, .. } => {
                t.tx("Build .NET Project", &[])
            }
            LastRun::Dotnet { command: ide_build::compile::DotnetCommand::Clean, .. } => {
                t.tx("Clean .NET Project", &[])
            }
            LastRun::Dotnet { command: ide_build::compile::DotnetCommand::Restore, .. } => {
                t.tx("Restore .NET Project", &[])
            }
            LastRun::DotnetFormat { verify: false, .. } => t.tx("Run dotnet format", &[]),
            LastRun::DotnetFormat { verify: true, .. } => t.tx("Verify dotnet format (No Changes)", &[]),
            LastRun::DotnetPublish { .. } => t.tx("Publish .NET Project…", &[]),
            LastRun::DotnetEf { .. } => t.tx("dotnet ef", &[]),
        }
    }
}

/// The pane's state fold, the parts of BuildState (store.ts:144) the pane
/// owns. `request`/`kind` live here too, one build at a time.
pub struct BuildPane {
    theme: IslandsTheme,
    /// The running build's request, or the last one's while it lasts.
    request: Option<RequestId>,
    last: Option<LastRun>,
    title: String,
    system: Option<BuildSystem>,
    status: Option<BuildStatus>,
    message: Option<String>,
    duration_ms: Option<f64>,
    messages: Vec<BuildMessage>,
    lines: Vec<ConsoleLine>,
    files: Vec<String>,
    selected: Option<String>,
    step_cwd: Option<String>,
    /// Whether the op returned already: only output/step events still fold
    /// after it (store.ts `finished`).
    finished: bool,
    queue: Arc<EventQueue>,
    _drain: Option<Task<()>>,
    focus_handle: FocusHandle,
    rerun_focus: FocusHandle,
    stop_focus: FocusHandle,
    scroll: ScrollHandle,
}

/// The pane tells the shell the context keys it owns (store.ts setContext
/// through the reference's platform/context).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildPaneEvent {
    /// `build.running` changed.
    RunningChanged(bool),
    /// The last build finished with this status (build.lastStatus).
    LastStatus(String),
}

impl EventEmitter<BuildPaneEvent> for BuildPane {}

impl BuildPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            request: None,
            last: None,
            title: String::new(),
            system: None,
            status: None,
            message: None,
            duration_ms: None,
            messages: Vec::new(),
            lines: Vec::new(),
            files: Vec::new(),
            selected: None,
            step_cwd: None,
            finished: false,
            queue: Arc::new(EventQueue::default()),
            _drain: None,
            focus_handle: cx.focus_handle(),
            rerun_focus: crate::tabbable(cx),
            stop_focus: crate::tabbable(cx),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_running(&self) -> bool {
        self.status == Some(BuildStatus::Running)
    }

    /// store.ts:221 isBuilding, over the pane's state.
    pub fn status(&self) -> Option<BuildStatus> {
        self.status
    }

    /// The files that received diagnostics from the last build, to clear
    /// before the next one (store.ts files).
    pub fn diagnostic_files(&self) -> &[String] {
        &self.files
    }

    /// The failed run's error message count (build/index.ts:56
    /// useErrorBadge): zero while running or successful.
    pub fn error_count(&self) -> usize {
        self.messages.iter().filter(|m| m.severity == Severity::Error).count()
    }

    /// store.ts:206 applyBuildEvent (pure, folded by the drain).
    fn apply_event(&mut self, event: BuildEvent) {
        match event {
            BuildEvent::Started { system, title } => {
                self.title = title;
                self.system = Some(system);
                self.step_cwd = None;
            }
            BuildEvent::Step { command, cwd } => {
                self.step_cwd = Some(cwd.display().to_string());
                append_output(
                    &mut self.lines,
                    &format!("{command}\n"),
                    LineKind::System,
                    Some(&cwd.display().to_string()),
                );
            }
            BuildEvent::Output { text, stderr } => {
                let kind = if stderr { LineKind::Err } else { LineKind::Out };
                let cwd = self.step_cwd.clone();
                append_output(&mut self.lines, &text, kind, cwd.as_deref());
            }
            BuildEvent::Message { message } => self.messages.push(message),
            BuildEvent::Progress { message, .. } => self.message = Some(message),
        }
    }

    /// The drain task: waits for the queue's first push, then folds what
    /// arrived after the 16 ms window (store.ts flush).
    fn start_drain(&mut self, cx: &mut Context<Self>) {
        let queue = self.queue.clone();
        let drain = cx.spawn(async move |this, cx| {
            loop {
                queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let events = queue.take();
                let quit = this
                    .update(cx, |pane, cx| {
                        if pane.request.is_none() {
                            return true;
                        }
                        for event in events {
                            // Past the op's result only console output still
                            // belongs to the build (store.ts flush's filter).
                            if pane.finished && !matches!(event, BuildEvent::Output { .. } | BuildEvent::Step { .. }) {
                                continue;
                            }
                            pane.apply_event(event);
                        }
                        cx.notify();
                        false
                    })
                    .unwrap_or(true);
                if quit {
                    break;
                }
            }
        });
        self._drain = Some(drain);
    }

    /// store.ts:229 startBuild: builds the project (`file` null) or the
    /// module containing `file`. One build at a time; a second is ignored.
    pub fn start_build(
        &mut self,
        kind: BuildKind,
        file: Option<String>,
        cmake: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::Build { kind, file: file.clone(), cmake: cmake.clone() }.title(t);
        self.last = Some(LastRun::Build { kind, file: file.clone(), cmake: cmake.clone() });
        self.reset_for_run(request, title, cx);
        self.spawn_run(
            cx,
            request,
            kind,
            file.map(std::path::PathBuf::from),
            cmake,
            self.files.iter().map(std::path::PathBuf::from).collect::<Vec<_>>(),
            |host, kind, file, cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_run(
                        &host,
                        WindowRegistry::MAIN,
                        kind,
                        file,
                        cmake,
                        request,
                        clear,
                        channel,
                    )
                    .await
                })
            },
        );
    }

    /// store.ts:267 startCompileFile.
    pub fn start_compile_file(&mut self, file: String, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::CompileFile { file: file.clone() }.title(t);
        self.last = Some(LastRun::CompileFile { file: file.clone() });
        self.reset_for_run(request, title, cx);
        let path = std::path::PathBuf::from(file);
        let clear = self.files.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        self.spawn_run(
            cx,
            request,
            BuildKind::Build,
            Some(path.clone()),
            None,
            clear,
            |host, _kind, _file, _cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_compile_file(&host, WindowRegistry::MAIN, path, request, clear, channel)
                        .await
                })
            },
        );
    }

    /// store.ts startDotnetTask (dotnet/index.ts buildDotnet):
    /// `dotnet build` / `clean` / `restore` of the solution or project
    /// `file`, streamed like a build. The NuGet-window ops without a
    /// store chain (audit/search/publish dialog) stay deferred.
    pub fn start_dotnet(&mut self, command: ide_build::compile::DotnetCommand, file: String, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::Dotnet { command, file: file.clone() }.title(t);
        self.last = Some(LastRun::Dotnet { command, file: file.clone() });
        self.reset_for_run(request, title, cx);
        let path = std::path::PathBuf::from(file);
        let clear = self.files.iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        self.spawn_run(
            cx,
            request,
            BuildKind::Build,
            Some(path.clone()),
            None,
            clear,
            move |host, _kind, _file, _cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_dotnet_command(
                        &host,
                        WindowRegistry::MAIN,
                        path,
                        command,
                        Vec::new(),
                        request,
                        clear,
                        channel,
                    )
                    .await
                })
            },
        );
    }

    /// store.ts startDotnetTask's format arm: `dotnet format` on the
    /// solution or project `file` (`verify` = `--verify-no-changes`).
    pub fn start_dotnet_format(&mut self, file: String, verify: bool, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::DotnetFormat { verify, file: file.clone() }.title(t);
        self.last = Some(LastRun::DotnetFormat { verify, file: file.clone() });
        self.reset_for_run(request, title, cx);
        let path = std::path::PathBuf::from(file);
        let clear = Vec::new();
        self.spawn_run(
            cx,
            request,
            BuildKind::Build,
            Some(path.clone()),
            None,
            clear,
            move |host, _kind, _file, _cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_dotnet_format(
                        &host,
                        WindowRegistry::MAIN,
                        path,
                        verify,
                        request,
                        clear,
                        channel,
                    )
                    .await
                })
            },
        );
    }

    /// dotnet/index.ts:188 dotnet.publish (PublishDialog.tsx:41's
    /// build.dotnetPublish): `dotnet publish` on the solution or project
    /// `file`, streamed like a build. The TS dialog collects
    /// configuration / framework / runtime options first (publishOptions);
    /// the port runs the plan with `dotnet publish`'s own defaults until a
    /// publish-options dialog exists.
    pub fn start_dotnet_publish(&mut self, file: String, cx: &mut Context<Self>) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::DotnetPublish { file: file.clone() }.title(t);
        self.last = Some(LastRun::DotnetPublish { file: file.clone() });
        self.reset_for_run(request, title, cx);
        let path = std::path::PathBuf::from(file);
        let clear = Vec::new();
        self.spawn_run(
            cx,
            request,
            BuildKind::Build,
            Some(path.clone()),
            None,
            clear,
            move |host, _kind, _file, _cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_dotnet_publish(
                        &host,
                        WindowRegistry::MAIN,
                        path,
                        Vec::new(),
                        request,
                        clear,
                        channel,
                    )
                    .await
                })
            },
        );
    }

    /// store.ts:361 startDotnetEf (ef.ts `build`): `dotnet ef <args>` on
    /// `file` run by `startup`, streamed like a build after building the
    /// startup project, over the host's build_dotnet_ef.
    #[allow(clippy::too_many_arguments)]
    pub fn start_dotnet_ef(
        &mut self,
        file: String,
        startup: String,
        framework: String,
        args: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if self.is_running() {
            return;
        }
        let request = ipc::next_request_id();
        let t = i18n::text_catalogs(cx);
        let title = LastRun::DotnetEf {
            file: file.clone(),
            startup: startup.clone(),
            framework: framework.clone(),
            args: args.clone(),
        }
        .title(t);
        self.last = Some(LastRun::DotnetEf {
            file: file.clone(),
            startup: startup.clone(),
            framework: framework.clone(),
            args: args.clone(),
        });
        self.reset_for_run(request, title, cx);
        let (path, startup_path) = (std::path::PathBuf::from(file), std::path::PathBuf::from(startup));
        let clear = Vec::new();
        self.spawn_run(
            cx,
            request,
            BuildKind::Build,
            Some(path.clone()),
            None,
            clear,
            move |host, _kind, _file, _cmake, request, clear, channel| {
                Box::pin(async move {
                    ide_host::ops::build::build_dotnet_ef(
                        &host,
                        WindowRegistry::MAIN,
                        path,
                        startup_path,
                        framework,
                        args,
                        request,
                        clear,
                        channel,
                    )
                    .await
                })
            },
        );
    }

    fn reset_for_run(&mut self, request: RequestId, title: String, cx: &mut Context<Self>) {
        self.request = Some(request);
        self.system = None;
        self.status = Some(BuildStatus::Running);
        self.message = None;
        self.duration_ms = None;
        self.messages = Vec::new();
        self.lines = Vec::new();
        self.selected = None;
        self.step_cwd = None;
        self.finished = false;
        self.title = title;
        cx.emit(BuildPaneEvent::LastStatus(String::new()));
        cx.emit(BuildPaneEvent::RunningChanged(true));
        cx.notify();
    }

    /// The shared body of startBuild / startCompileFile: the op streams
    /// into the pane's queue, its result lands in `finished_with`.
    #[allow(clippy::too_many_arguments)]
    fn spawn_run<F>(
        &mut self,
        cx: &mut Context<Self>,
        request: RequestId,
        kind: BuildKind,
        file: Option<std::path::PathBuf>,
        cmake: Option<String>,
        clear: Vec<std::path::PathBuf>,
        op: F,
    ) where
        F: FnOnce(
                std::sync::Arc<ide_host::Host>,
                BuildKind,
                Option<std::path::PathBuf>,
                Option<String>,
                RequestId,
                Vec<std::path::PathBuf>,
                ide_host::ops::Channel<BuildEvent>,
            )
                -> std::pin::Pin<Box<dyn std::future::Future<Output = ide_core::IdeResult<BuildResult>> + Send>>
            + Send
            + 'static,
    {
        self.start_drain(cx);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let queue = self.queue.clone();
        let stream = ipc::Stream::new(cx, request);
        let events = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Ok(event) = serde_json::from_value::<BuildEvent>(value.clone()) {
                events.push(event);
            }
        }));
        let channel = stream.ops_channel::<BuildEvent>();
        let run = cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let result = runtime
                .spawn(async move { op(host, kind, file, cmake, request, clear, channel).await })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("build join failed")));
            let _ = this.update(cx, |pane, cx| pane.finished_with(request, result, cx));
        });
        self._drain = Some(run);
    }

    /// store.ts executeBuild's completion: status, title, messages and the
    /// summary; cancelled builds keep no files.
    fn finished_with(&mut self, request: RequestId, result: ide_core::IdeResult<BuildResult>, cx: &mut Context<Self>) {
        if self.request != Some(request) {
            return;
        }
        self.finished = true;
        let cancelled = matches!(&result, Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled);
        match result {
            Ok(result) => {
                self.status = Some(if result.success { BuildStatus::Success } else { BuildStatus::Failed });
                self.title = result.title.clone();
                self.system = Some(result.system);
                self.messages = result.messages.clone();
                self.duration_ms = Some(result.duration_ms);
                self.files = message_files(&result.messages);
                self.message = None;
                cx.emit(BuildPaneEvent::LastStatus(if result.success { "success".into() } else { "failed".into() }));
                // The notification (store.ts notifications().notify): the
                // summary line goes to the console instead, the shell has
                // no notification surface for builds yet.
                let summary = finish_summary(result.success, result.errors, result.warnings, result.duration_ms);
                append_output(&mut self.lines, &format!("{summary}\n"), LineKind::System, None);
                if !result.success {
                    self.show_failure(cx);
                }
            }
            Err(_e) if cancelled => {
                self.status = Some(BuildStatus::Cancelled);
                self.files = Vec::new();
                self.message = None;
                cx.emit(BuildPaneEvent::LastStatus("cancelled".into()));
            }
            Err(e) => {
                self.status = Some(BuildStatus::Failed);
                self.files = Vec::new();
                self.message = None;
                let text = e.message.clone();
                append_output(&mut self.lines, &format!("{text}\n"), LineKind::Err, None);
                self.messages.push(BuildMessage {
                    severity: Severity::Error,
                    text,
                    path: None,
                    range: None,
                    code: None,
                });
                cx.emit(BuildPaneEvent::LastStatus("failed".into()));
                self.show_failure(cx);
            }
        }
        self.request = None;
        cx.emit(BuildPaneEvent::RunningChanged(false));
        cx.notify();
    }

    /// store.ts:572 showFailure: selects the first error (the shell opens
    /// it when the tree row is clicked; no automatic navigation port).
    fn show_failure(&mut self, cx: &mut Context<Self>) {
        if let Some(node) = super::model::first_error(&self.messages) {
            self.selected = Some(node.key_value().to_string());
        }
        cx.notify();
    }

    /// store.ts:580 stopBuild, through the running request.
    pub fn stop_build(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request {
            ipc::host(cx).cancel_request(request);
            cx.notify();
        }
    }

    /// store.ts:589 rerunBuild: runs the last build again.
    pub fn rerun_build(&mut self, cx: &mut Context<Self>) {
        match self.last.clone() {
            Some(LastRun::Build { kind, file, cmake }) => self.start_build(kind, file, cmake, cx),
            Some(LastRun::CompileFile { file }) => self.start_compile_file(file, cx),
            Some(LastRun::Dotnet { command, file }) => self.start_dotnet(command, file, cx),
            Some(LastRun::DotnetFormat { verify, file }) => self.start_dotnet_format(file, verify, cx),
            Some(LastRun::DotnetPublish { file }) => self.start_dotnet_publish(file, cx),
            Some(LastRun::DotnetEf { file, startup, framework, args }) => {
                self.start_dotnet_ef(file, startup, framework, args, cx);
            }
            None => self.start_build(BuildKind::Build, None, None, cx),
        }
    }

    /// store.ts:564 selectBuildNode.
    pub fn select_node(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        if self.selected != key {
            self.selected = key;
            cx.notify();
        }
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let running = self.is_running();
        let control = |id: &str, label: String, focus: &FocusHandle, enabled: bool| {
            div()
                .id(gpui_kit::SharedString::from(format!("build-toolbar-{id}")))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(focus)
                .aria_label(label.clone())
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.control))
                .text_color(theme.ink_secondary())
                .when(!enabled, |b| b.opacity(0.4))
                .when(enabled, |b| b.hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink())))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
        };
        let root = root_node(&self.title, self.status.unwrap_or(BuildStatus::Running), &self.messages);
        let _ = root;
        div()
            .id("build-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .h(px(30.0))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                control("rerun", t.tx("Rerun", &[]), &self.rerun_focus.clone(), true)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.rerun_build(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.rerun_build(cx);
                        }
                    })),
            )
            .child(
                control("stop", t.tx("Cancel", &[]), &self.stop_focus.clone(), running)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.stop_build(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.stop_build(cx);
                        }
                    })),
            )
            .child(div().id("build-status-slot").ml_auto().child(self.status_title(cx)))
    }

    /// The root's title text: title plus duration and counts
    /// (BuildView.tsx's root row).
    fn status_title(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let mut text = self.title.clone();
        if let Some(duration) = self.duration_ms
            && self.status != Some(BuildStatus::Running)
        {
            text = format!("{text} ({})", super::model::format_duration(duration));
        }
        if let Some(status) = self.status {
            let errors = self.messages.iter().filter(|m| m.severity == Severity::Error).count();
            let warnings = self.messages.iter().filter(|m| m.severity == Severity::Warning).count();
            if status == BuildStatus::Failed || warnings > 0 {
                let parts = [
                    (errors > 0).then(|| t.tx("{count} errors", &[("count", &errors.to_string())])),
                    (warnings > 0).then(|| t.tx("{count} warnings", &[("count", &warnings.to_string())])),
                ];
                let joined = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
                if !joined.is_empty() {
                    text = format!("{text}: {joined}");
                }
            }
        }
        div().id("build-status-title").child(
            Label::new(text)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_tiny))
                .text_color(theme.ink_faint()),
        )
    }
}

impl Render for BuildPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        // Translated up front: `t` borrows `cx`, the element tree needs `&mut self`.
        let (tx_building, tx_success, tx_failed, tx_cancelled, tx_empty) = {
            let t = i18n::text_catalogs(cx);
            (
                t.tx("Building", &[]),
                t.tx("Build completed successfully", &[]),
                t.tx("Build failed", &[]),
                t.tx("Build cancelled", &[]),
                t.tx("No build output", &[]),
            )
        };
        // The build → file → message tree (BuildView.tsx), rendered as
        // rows above the console.
        let mut tree = div().id("build-tree").flex().flex_col().flex_none();
        let root = root_node(&self.title, self.status.unwrap_or(BuildStatus::Running), &self.messages);
        if let super::model::BuildNode::Root { title, status, errors, warnings, .. } = &root {
            let status_text = match status {
                BuildStatus::Running => tx_building.clone(),
                BuildStatus::Success => tx_success.clone(),
                BuildStatus::Failed => tx_failed.clone(),
                BuildStatus::Cancelled => tx_cancelled.clone(),
            };
            let mut label = title.clone();
            if *status != BuildStatus::Running {
                let t = i18n::text_catalogs(cx);
                let counts = [
                    (*errors > 0).then(|| t.tx("{count} errors", &[("count", &errors.to_string())])),
                    (*warnings > 0).then(|| t.tx("{count} warnings", &[("count", &warnings.to_string())])),
                ];
                let joined = counts.into_iter().flatten().collect::<Vec<_>>().join(", ");
                if !joined.is_empty() {
                    label = format!("{label}: {joined}");
                }
            }
            tree = tree.child(
                div()
                    .id("build-tree-root")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .h(px(24.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .when(*status == BuildStatus::Running, |row| {
                        row.child(
                            Label::new(status_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        )
                    }),
            );
            for child in root_children(&self.messages) {
                match &child {
                    super::model::BuildNode::File { path, messages, .. } => {
                        tree = tree.child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("build-tree-file-{path}")))
                                .pl(px(IslandsTheme::SPACING.four))
                                .h(px(22.0))
                                .flex()
                                .items_center()
                                .child(
                                    Label::new(path.rsplit('/').next().unwrap_or(path).to_string())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                                .child(
                                    Label::new(format!(" ({})", messages.len()))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_tiny))
                                        .text_color(theme.ink_faint()),
                                ),
                        );
                        for leaf in super::model::file_children(&child) {
                            if let super::model::BuildNode::Message { key, message } = &leaf {
                                let selected = self.selected.as_deref() == Some(key.as_str());
                                tree = tree.child(
                                    div()
                                        .id(gpui_kit::SharedString::from(format!("build-tree-msg-{key}")))
                                        .pl(px(IslandsTheme::SPACING.three))
                                        .h(px(22.0))
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
                                        .child(
                                            Label::new(message.text.clone())
                                                .font_family(typography.font_ui)
                                                .text_size(px(typography.fs_small))
                                                .text_color(if message.severity == Severity::Error {
                                                    theme.danger()
                                                } else {
                                                    theme.ink_secondary()
                                                }),
                                        ),
                                );
                            }
                        }
                    }
                    super::model::BuildNode::Message { key, message } => {
                        let selected = self.selected.as_deref() == Some(key.as_str());
                        tree = tree.child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("build-tree-msg-{key}")))
                                .pl(px(IslandsTheme::SPACING.four))
                                .h(px(22.0))
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
                                .child(
                                    Label::new(message.text.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(if message.severity == Severity::Error {
                                            theme.danger()
                                        } else {
                                            theme.ink_secondary()
                                        }),
                                ),
                        );
                    }
                    super::model::BuildNode::Root { .. } => {}
                }
            }
        }
        let mut console = div()
            .id("build-console")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        for line in &self.lines {
            console = console.child(
                Label::new(line.text.clone())
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(match line.kind {
                        LineKind::Out => theme.ink(),
                        LineKind::Err => theme.danger(),
                        LineKind::System => theme.ink_secondary(),
                    }),
            );
        }
        let empty = self.lines.is_empty() && self.messages.is_empty();
        div()
            .id("build-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(self.toolbar(cx))
            .when(empty, |pane| {
                pane.child(
                    div().id("build-empty").flex_1().flex().items_center().justify_center().child(
                        Label::new(tx_empty)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    ),
                )
            })
            .when(!empty, |pane| pane.child(tree).child(console))
    }
}
