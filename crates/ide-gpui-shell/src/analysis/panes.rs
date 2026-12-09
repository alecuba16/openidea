//! The Inspection and Duplicates tool window panes, the ports of
//! src/features/analysis/InspectionView.tsx and DuplicatesView.tsx: the
//! severity → kind → file → problem tree, and the duplicate group list
//! with a fragment preview.

use super::duplicates::{DEFAULT_DUPLICATE_OPTIONS, DuplicatesState, fragment_lines};
use super::inspect::{InspectionState, ScopeChoice};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_analysis::duplicates::DuplicateOptions;
use ide_core::RequestId;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The inspection events' publish cadence (inspect.ts publish's 150 ms).
const PUBLISH_INTERVAL: Duration = Duration::from_millis(150);

/// The Inspection tool window pane.
pub struct InspectionPane {
    theme: IslandsTheme,
    state: InspectionState,
    request: Option<RequestId>,
    _task: Option<Task<()>>,
    _publish: Option<Task<()>>,
    queue: Arc<Mutex<Vec<ide_host::ops::analysis::InspectEvent>>>,
    focus_handle: FocusHandle,
    rerun_focus: FocusHandle,
    stop_focus: FocusHandle,
    scroll: ScrollHandle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InspectionPaneEvent {
    /// The run started or stopped (the shell can update its stripes).
    Running(bool),
}

impl EventEmitter<InspectionPaneEvent> for InspectionPane {}

impl InspectionPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: InspectionState::default(),
            request: None,
            _task: None,
            _publish: None,
            queue: Arc::new(Mutex::new(Vec::new())),
            focus_handle: cx.focus_handle(),
            rerun_focus: crate::tabbable(cx),
            stop_focus: crate::tabbable(cx),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    fn host(cx: &App) -> Arc<ide_host::Host> {
        ipc::host(cx)
    }

    fn project_root(cx: &App) -> String {
        Self::host(cx).project(WindowRegistry::MAIN).map(|p| p.root.display().to_string()).unwrap_or_default()
    }

    /// inspect.ts runInspection over `choice`; the current file resolves
    /// the `file` scope.
    pub fn run(&mut self, choice: ScopeChoice, current_file: Option<&str>, cx: &mut Context<Self>) {
        let root = Self::project_root(cx);
        let scope = match choice.resolve(current_file) {
            Ok(scope) => scope,
            Err(message) => {
                self.state.error = Some(message);
                cx.notify();
                return;
            }
        };
        self.cancel(cx);
        let request = ipc::next_request_id();
        self.request = Some(request);
        let mut state = InspectionState { running: true, ..Default::default() };
        state.scope_label = Some(choice.describe(&scope, &root, current_file));
        // Rerun repeats this run's scope: "Current file" stays the file
        // inspected now (inspect.ts runInspection's `last`).
        state.last = Some(match &choice {
            ScopeChoice::File { .. } => ScopeChoice::File { file: current_file.map(str::to_string) },
            other => other.clone(),
        });
        self.state = state;
        cx.emit(InspectionPaneEvent::Running(true));
        cx.notify();
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let queue = self.queue.clone();
        let stream = ipc::Stream::new(cx, request);
        let events = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            if let Ok(event) = serde_json::from_value::<ide_host::ops::analysis::InspectEvent>(value.clone()) {
                events.lock().unwrap().push(event);
            }
        }));
        let channel = stream.ops_channel::<ide_host::ops::analysis::InspectEvent>();
        let task = cx.spawn(async move |this, cx| {
            let _subscription = subscription;
            let result = runtime
                .spawn(async move {
                    ide_host::ops::analysis::inspect_code(&host, WindowRegistry::MAIN, request, scope, channel).await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("inspect join failed")));
            let _ = this.update(cx, |pane, cx| {
                if pane.request != Some(request) {
                    return;
                }
                pane.request = None;
                match result {
                    Ok(()) => {}
                    Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled => {}
                    Err(e) => pane.state.error = Some(e.message.clone()),
                }
                pane.state.running = false;
                cx.emit(InspectionPaneEvent::Running(false));
                cx.notify();
            });
        });
        self._task = Some(task);
        self.start_publish(cx);
    }

    /// The debounced publish: files fold into the state every 150 ms while
    /// they stream (inspect.ts publish).
    fn start_publish(&mut self, cx: &mut Context<Self>) {
        let queue = self.queue.clone();
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PUBLISH_INTERVAL).await;
                let events = queue.lock().unwrap();
                let batch = events.clone();
                drop(events);
                let quit = this
                    .update(cx, |pane, cx| {
                        if pane.request.is_none() {
                            return true;
                        }
                        for event in &batch {
                            pane.state.apply(event);
                        }
                        if !batch.is_empty() {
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
        self._publish = Some(task);
    }

    /// inspect.ts cancelInspection.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            ipc::host(cx).cancel_request(request);
            self.state.running = false;
            cx.emit(InspectionPaneEvent::Running(false));
            cx.notify();
        }
    }

    /// inspect.ts rerunInspection.
    pub fn rerun(&mut self, current_file: Option<&str>, cx: &mut Context<Self>) {
        let last = self.state.last.clone();
        if let Some(choice) = last {
            self.run(choice, current_file, cx);
        }
    }
}

impl Render for InspectionPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let running = self.state.running;
        let control = |id: &str, label: String, focus: &FocusHandle, enabled: bool| {
            div()
                .id(gpui_kit::SharedString::from(format!("inspection-toolbar-{id}")))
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
        let mut list = div()
            .id("inspection-tree")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        let groups = self.state.groups();
        let mut body: gpui_kit::AnyElement = if groups.is_empty() {
            let empty = match (&self.state.error, self.state.running) {
                (Some(error), _) => error.clone(),
                (None, true) => t.tx("Inspecting…", &[]),
                _ => t.tx("No problems found", &[]),
            };
            div()
                .id("inspection-empty")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Label::new(empty)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if self.state.error.is_some() { theme.danger() } else { theme.ink_muted() }),
                )
                .into_any_element()
        } else {
            let mut tree = div().id("inspection-groups").flex().flex_col().w_full();
            for group in &groups {
                tree = tree.child(
                    div()
                        .id(gpui_kit::SharedString::from(format!("inspection-sev-{}", group.severity.label())))
                        .h(px(24.0))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .child(
                            Label::new(group.severity.label().to_string())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(match group.severity {
                                    super::inspect::SeverityKey::Error => theme.danger(),
                                    super::inspect::SeverityKey::Warning => theme.accent(),
                                    super::inspect::SeverityKey::Info => theme.ink_secondary(),
                                }),
                        )
                        .child(
                            Label::new(group.count.to_string())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                );
                for kind in &group.kinds {
                    tree = tree.child(
                        div()
                            .id(gpui_kit::SharedString::from(format!("inspection-kind-{}", kind.kind)))
                            .pl(px(spacing.three))
                            .h(px(22.0))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .child(
                                Label::new(kind.kind.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Label::new(kind.count.to_string())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                    for file in &kind.files {
                        tree = tree.child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("inspection-file-{}", file.path)))
                                .pl(px(spacing.four))
                                .h(px(22.0))
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .child(
                                    Label::new(file.rel_path.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        );
                        for problem in &file.problems {
                            let position =
                                format!("{}:{}", problem.d.range.start.line + 1, problem.d.range.start.col + 1);
                            tree = tree.child(
                                div()
                                    .id(gpui_kit::SharedString::from(format!(
                                        "inspection-problem-{}",
                                        super::inspect::problem_id(problem)
                                    )))
                                    .pl(px(spacing.three))
                                    .pr(px(spacing.two))
                                    .h(px(22.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(spacing.one))
                                    .overflow_hidden()
                                    .child(
                                        Label::new(position)
                                            .font_family(typography.font_mono)
                                            .text_size(px(typography.fs_tiny))
                                            .text_color(theme.ink_faint()),
                                    )
                                    .child(
                                        Label::new(problem.d.message.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    ),
                            );
                        }
                    }
                }
            }
            tree.into_any_element()
        };
        if running {
            let done = self.state.done;
            let total = self.state.total;
            let progress = format!(
                "{} {done}/{}",
                t.tx("Inspecting…", &[]),
                if total > 0 { total.to_string() } else { "?".to_string() }
            );
            body = div()
                .id("inspection-body")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .id("inspection-progress")
                        .h(px(24.0))
                        .flex()
                        .items_center()
                        .px(px(spacing.two))
                        .border_b_1()
                        .border_color(theme.hairline())
                        .child(
                            Label::new(progress)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                )
                .child(body)
                .into_any_element();
        }
        let _ = &mut list;
        div()
            .id("inspection-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(
                div()
                    .id("inspection-toolbar")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(30.0))
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        control("rerun", t.tx("Rerun Inspection", &[]), &self.rerun_focus.clone(), true)
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.rerun(None, cx)))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                    pane.rerun(None, cx);
                                }
                            })),
                    )
                    .child(
                        control("stop", t.tx("Cancel", &[]), &self.stop_focus.clone(), running)
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.cancel(cx)))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                    pane.cancel(cx);
                                }
                            })),
                    )
                    .children(self.state.scope_label.clone().map(|label| {
                        div().id("inspection-scope").ml_auto().pr(px(spacing.two)).child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        )
                    })),
            )
            .child(body)
    }
}

/// The Duplicates tool window pane.
pub struct DuplicatesPane {
    theme: IslandsTheme,
    state: DuplicatesState,
    options: DuplicateOptions,
    request: Option<RequestId>,
    _task: Option<Task<()>>,
    focus_handle: FocusHandle,
    rerun_focus: FocusHandle,
    stop_focus: FocusHandle,
    scroll: ScrollHandle,
}

impl DuplicatesPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: DuplicatesState::default(),
            options: DEFAULT_DUPLICATE_OPTIONS,
            request: None,
            _task: None,
            focus_handle: cx.focus_handle(),
            rerun_focus: crate::tabbable(cx),
            stop_focus: crate::tabbable(cx),
            scroll: ScrollHandle::new(),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// duplicates.ts locateDuplicates over `choice`.
    pub fn run(&mut self, choice: ScopeChoice, current_file: Option<&str>, cx: &mut Context<Self>) {
        let options = self.options.clone();
        self.run_with_options(choice, current_file, options, cx)
    }

    /// runDuplicates over the dialog's options (duplicates.ts
    /// runDuplicates' options argument).
    pub fn run_with_options(
        &mut self,
        choice: ScopeChoice,
        current_file: Option<&str>,
        options: ide_analysis::duplicates::DuplicateOptions,
        cx: &mut Context<Self>,
    ) {
        let root = InspectionPane::project_root(cx);
        let scope = match choice.resolve(current_file) {
            Ok(scope) => scope,
            Err(message) => {
                self.state.error = Some(message);
                cx.notify();
                return;
            }
        };
        self.cancel(cx);
        let request = ipc::next_request_id();
        self.request = Some(request);
        let mut state = DuplicatesState { running: true, ..Default::default() };
        state.scope_label = Some(choice.describe(&scope, &root, current_file));
        state.last = Some(choice);
        self.state = state;
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    ide_host::ops::analysis::analysis_locate_duplicates(
                        &host,
                        WindowRegistry::MAIN,
                        request,
                        scope,
                        options,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|_| Err(ide_core::IdeError::internal("duplicates join failed")));
            let _ = this.update(cx, |pane, cx| {
                if pane.request != Some(request) {
                    return;
                }
                pane.request = None;
                pane.state.running = false;
                match result {
                    Ok(report) => {
                        pane.state.selected = (!report.groups.is_empty()).then_some(0);
                        pane.state.report = Some(report);
                    }
                    Err(e) if e.kind == ide_core::error::ErrorKind::Cancelled => pane.state.error = None,
                    Err(e) => pane.state.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        });
        self._task = Some(task);
    }

    /// duplicates.ts cancelDuplicates.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request.take() {
            ipc::host(cx).cancel_request(request);
            self.state.running = false;
            cx.notify();
        }
    }

    /// duplicates.ts rerunDuplicates.
    pub fn rerun(&mut self, current_file: Option<&str>, cx: &mut Context<Self>) {
        let last = self.state.last.clone();
        if let Some(choice) = last {
            self.run(choice, current_file, cx);
        }
    }

    pub fn select_group(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.selected = Some(index);
        cx.notify();
    }
}

impl Render for DuplicatesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let running = self.state.running;
        let control = |id: &str, label: String, focus: &FocusHandle, enabled: bool| {
            div()
                .id(gpui_kit::SharedString::from(format!("duplicates-toolbar-{id}")))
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
        let mut list = div()
            .id("duplicates-list")
            .w(px(280.0))
            .flex_none()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .border_r_1()
            .border_color(theme.hairline())
            .bg(theme.island());
        let groups = self.state.report.as_ref().map(|r| r.groups.clone()).unwrap_or_default();
        if groups.is_empty() {
            let empty = match (&self.state.error, running) {
                (Some(error), _) => error.clone(),
                (None, true) => t.tx("Inspecting…", &[]),
                _ => t.tx("No duplicates found", &[]),
            };
            list = list.child(
                div().id("duplicates-empty").p(px(spacing.two)).child(
                    Label::new(empty)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(if self.state.error.is_some() { theme.danger() } else { theme.ink_muted() }),
                ),
            );
        }
        for (i, group) in groups.iter().enumerate() {
            let selected = self.state.selected == Some(i);
            let label = format!("{} {}", group.tokens, t.tx("tokens", &[]));
            let index = i;
            list = list.child(
                div()
                    .id(gpui_kit::SharedString::from(format!("duplicates-group-{i}")))
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.palette.bg_tree_selected))
                    .hover(|row| row.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.select_group(index, cx)))
                    .child(
                        Label::new(format!("{} {}", group.tokens, t.tx("tokens", &[])))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        Label::new(group.language.as_str().to_string())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_muted()),
                    ),
            );
        }
        // The selected group's fragments (DuplicatesView.tsx preview).
        let mut preview = div()
            .id("duplicates-preview")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .bg(theme.island())
            .p(px(spacing.one));
        if let Some(group) = self.state.selected_group() {
            for (i, fragment) in group.fragments.iter().enumerate() {
                preview = preview
                    .child(
                        div()
                            .id(gpui_kit::SharedString::from(format!("duplicates-fragment-path-{i}")))
                            .px(px(spacing.one))
                            .py(px(spacing.one))
                            .child(
                                Label::new(format!("{}:{}", fragment.rel_path, fragment.range.start.line + 1))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .child(
                        div()
                            .id(gpui_kit::SharedString::from(format!("duplicates-fragment-code-{i}")))
                            .mb(px(spacing.two))
                            .p(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .border_1()
                            .border_color(theme.hairline())
                            .bg(theme.palette.bg_stripe)
                            .children(fragment_lines(&fragment.text, fragment.range.start.line).into_iter().map(
                                |(_no, line)| {
                                    Label::new(line)
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_code))
                                        .text_color(theme.ink())
                                        .pl(px(spacing.three))
                                },
                            )),
                    );
            }
        }
        div()
            .id("duplicates-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(
                div()
                    .id("duplicates-toolbar")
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
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.rerun(None, cx)))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                    pane.rerun(None, cx);
                                }
                            })),
                    )
                    .child(
                        control("stop", t.tx("Cancel", &[]), &self.stop_focus.clone(), running)
                            .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _w, cx| pane.cancel(cx)))
                            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _w, cx| {
                                if event.keystroke.key == "enter" || event.keystroke.key == " " {
                                    pane.cancel(cx);
                                }
                            })),
                    )
                    .child(
                        div().id("duplicates-summary").ml_auto().pr(px(spacing.two)).child(
                            Label::new(self.state.summary_text())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_faint()),
                        ),
                    ),
            )
            .child(div().id("duplicates-main").flex().flex_1().min_h_0().child(list).child(preview))
    }
}
