//! Attach to Process (S5): the popup model (filter + groups by debugger,
//! Overlays.tsx's AttachPopup rows) and the attach request each debugger
//! needs. React reference: src/features/debugger/attach.ts (`KIND_LABELS`,
//! `matchesFilter`:34, `attachRows`:45, `attachDetail`:56, `attachConfig`:66)
//! and src/features/debugger/attachPopup.ts (`openAttachPopup`, the
//! latest-request-only rule). Remote JVM Debug in listen mode rides the
//! same host op TS calls (`debugListenForJvm`, actions.ts:345
//! `listenForJvm`): the listener is cancellable and hands back the
//! loopback port java-debug attaches to.
//!
//! Model-first like pane.rs: the pure half (kind ordering, the filter, the
//! row building, the attach request mapping, the notice mapping) is
//! unit-tested here without a window; the host fetches (`debug_attachable_processes`,
//! `debug_unity_processes`) run on the host runtime and fold back on the
//! main thread.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton,
    ParentElement, Render, ScrollHandle, SharedString, Styled, Task, Window, div, px,
};
use ide_dap::LaunchConfig;
use ide_dap::attach::{AttachKind, AttachableProcess};
use ide_gpui::platform::{i18n, ipc};
use ide_host::Host;
use std::path::Path;
use std::sync::Arc;

/// The debugger a group of processes attaches through, `KIND_LABELS`
/// (attach.ts:11) over `KIND_ORDER` (attach.ts:20): a header per debugger,
/// its processes under it.
pub fn kind_label(kind: AttachKind) -> &'static str {
    match kind {
        AttachKind::Unity => "Unity Editor",
        AttachKind::Java => "Java (JDWP)",
        AttachKind::Node => "Node.js",
        AttachKind::Python => "Python (debugpy)",
        AttachKind::Dotnet => ".NET (netcoredbg)",
        AttachKind::Go => "Go (Delve)",
        AttachKind::Native => "Native (LLDB)",
    }
}

/// The popup's group order (`KIND_ORDER`, attach.ts:20): Unity, Java,
/// Node, Python, .NET, Go, native last.
pub const KIND_ORDER: [AttachKind; 7] = [
    AttachKind::Unity,
    AttachKind::Java,
    AttachKind::Node,
    AttachKind::Python,
    AttachKind::Dotnet,
    AttachKind::Go,
    AttachKind::Native,
];

/// Case-insensitive match on pid, name and command line; every word must
/// match (`matchesFilter`, attach.ts:34-41).
pub fn matches_filter(p: &AttachableProcess, filter: &str) -> bool {
    let lower = filter.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if words.is_empty() {
        return true;
    }
    let hay = format!("{} {} {}", p.pid, p.name, p.command_line).to_lowercase();
    words.iter().all(|w| hay.contains(w))
}

/// One row of the popup's grid: a group header, or a process
/// (`AttachRow`, attach.ts:26-28).
#[derive(Clone, Debug, PartialEq)]
pub enum AttachRow {
    Group { kind: AttachKind, label: String, count: usize },
    Process { key: String, process: AttachableProcess },
}

/// Rows of the popup: a header per debugger, then its processes
/// (`attachRows`, attach.ts:45-54). Processes outside KIND_ORDER are not
/// surfaced, exactly like the TS order loop.
pub fn attach_rows(list: &[AttachableProcess], filter: &str) -> Vec<AttachRow> {
    let mut rows = Vec::new();
    for kind in KIND_ORDER {
        let items = list.iter().filter(|p| p.kind == kind && matches_filter(p, filter)).collect::<Vec<_>>();
        if items.is_empty() {
            continue;
        }
        rows.push(AttachRow::Group { kind, label: kind_label(kind).to_string(), count: items.len() });
        for p in items {
            rows.push(AttachRow::Process { key: format!("{kind:?}:{}", p.pid), process: p.clone() });
        }
    }
    rows
}

/// A short description of how the process will be attached to
/// (`attachDetail`, attach.ts:56-59).
pub fn attach_detail(p: &AttachableProcess) -> String {
    match p.port {
        Some(port) => format!("{}:{port}", p.host.as_deref().unwrap_or("localhost")),
        None => format!("pid {}", p.pid),
    }
}

/// The attach request for `p` (`attachConfig`, attach.ts:66-104): the
/// adapter's DAP attach arguments as extra JSON, the project root as cwd.
/// `root` is the project root (sources, java module).
pub fn attach_config(p: &AttachableProcess, root: &Path) -> LaunchConfig {
    let base = |extra: serde_json::Value| LaunchConfig {
        name: format!("{} ({})", p.name, p.pid),
        adapter: p.adapter.clone(),
        request: "attach".into(),
        program: None,
        args: Vec::new(),
        cwd: Some(root.to_string_lossy().into_owned().into()),
        env: Default::default(),
        extra_json: Some(extra.to_string()),
    };
    let skip = true; // workflowSettings().debugger.skipLibraryCode's default.
    match p.kind {
        AttachKind::Unity => base(serde_json::json!({
            "name": format!("Unity Editor ({})", p.pid),
            "__exceptionOptions": [],
        })),
        AttachKind::Java => base(serde_json::json!({
            "hostName": p.host.clone().unwrap_or_else(|| "localhost".into()),
            "port": p.port.unwrap_or(0),
            "timeout": 30_000,
        })),
        AttachKind::Node => {
            let address = match p.port {
                Some(port) => serde_json::json!({
                    "type": "pwa-node",
                    "address": p.host.clone().unwrap_or_else(|| "localhost".into()),
                    "port": port,
                    "skipFiles": if skip {
                        serde_json::json!(["<node_internals>/**", "**/node_modules/**"])
                    } else {
                        serde_json::json!([])
                    },
                    // Without `--inspect`, js-debug enables the inspector
                    // by signalling the process (attach.ts:89-90).
                    "continueOnAttach": true,
                }),
                None => serde_json::json!({
                    "type": "pwa-node",
                    "processId": p.pid.to_string(),
                    "skipFiles": if skip {
                        serde_json::json!(["<node_internals>/**", "**/node_modules/**"])
                    } else {
                        serde_json::json!([])
                    },
                    "continueOnAttach": true,
                }),
            };
            base(address)
        }
        AttachKind::Python => match p.port {
            // `debugpy --listen` runs its own adapter on that port: talk
            // DAP to it directly (attach.ts:95-97).
            Some(port) => base(serde_json::json!({ "debugServer": port, "justMyCode": skip })),
            None => base(serde_json::json!({ "processId": p.pid, "justMyCode": skip })),
        },
        AttachKind::Dotnet => base(serde_json::json!({ "processId": p.pid, "justMyCode": skip })),
        AttachKind::Go => base(serde_json::json!({ "mode": "local", "processId": p.pid })),
        AttachKind::Native => base(serde_json::json!({ "pid": p.pid })),
    }
}

/// Remote JVM Debug in listen mode (`listenForJvm`, actions.ts:345-365):
/// waits, cancellable through `request`, for the remote JVM to connect to
/// `host:port` and hands back the loopback port java-debug attaches to.
/// `None` is a cancel. The sticky notification the TS side shows is the
/// pane's System console line here (the pane owns the notice surface).
pub async fn listen_for_jvm(host: &Arc<Host>, request: ide_core::RequestId, jvm_host: &str, port: u16) -> Option<u16> {
    ide_host::ops::debug::debug_listen_for_jvm(
        host,
        crate::debugger::session::MAIN_WINDOW,
        request,
        jvm_host.to_string(),
        port,
    )
    .await
    .ok()
}

/// The missingAdapter notice mapping (`missingAdapter`, missingAdapter.ts:59-95):
/// which adapter failures carry an install offer and what the notice
/// reads. The shell pane renders it as a notice state (the pane's body);
/// the one-click install itself is the tools lane's action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingAdapter {
    pub tool: &'static str,
    pub title: &'static str,
    /// `true` when there is nothing to install: the notice only opens the
    /// tool's settings (`manual`, missingAdapter.ts:52).
    pub manual: bool,
}

/// The install offer for a failed start, or `None` when the failure is
/// something else. `kind` is the shell-side mirror of `IpcError.kind`:
/// only `unavailable` failures map.
pub fn missing_adapter(adapter: &str, unavailable: bool, message: &str) -> Option<MissingAdapter> {
    if !unavailable {
        return None;
    }
    if adapter == "lldb-dap" && message.starts_with("No C/C++ debugger found") {
        return Some(MissingAdapter { tool: "codelldb", title: "No C/C++ debugger found", manual: false });
    }
    let entry = match adapter {
        "unity" => ("unity-debug", "Unity Debugger is not installed"),
        "kotlin-debug-adapter" => ("kotlin-debug-adapter", "The Kotlin debugger is not installed"),
        "netcoredbg" => ("netcoredbg", "netcoredbg is not installed"),
        "debugpy" => ("debugpy", "debugpy is not installed"),
        "js-debug" => ("js-debug", "The JavaScript debugger (vscode-js-debug) is not installed"),
        "delve" => ("delve", "Delve is not installed"),
        "codelldb" => ("codelldb", "CodeLLDB is not installed"),
        "php-debug" => ("php-debug", "PHP Debug (Xdebug) is not installed"),
        "bash-debug" => ("bash-debug", "Bash Debug is not installed"),
        _ => return None,
    };
    // Every mapped adapter's unavailable failure names its tool, whatever
    // the exact wording (`missingAdapter` checks `debug adapter not
    // found` for the generic tail; the delve-too-old variant needs the
    // Go version from the message and stays a plain notice).
    let manual = adapter == "netcoredbg" && message.contains("no prebuilt netcoredbg");
    Some(MissingAdapter { tool: entry.0, title: entry.1, manual })
}

/// Which process list the popup fetches (`openAttachPopup`'s `mode`,
/// attachPopup.ts:9): the user's processes, or Unity Editor processes
/// only (`debug_unity_processes`). The JVM listen mode rides the pane's
/// remote-JVM surface, not this popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachMode {
    All,
    Unity,
}

/// The Attach to Process popup (Overlays.tsx:1197 AttachPopup over the
/// RecentProjectsPopup pattern): the filter auto-focused, rows grouped
/// by debugger, up/down/enter/esc all live. The pane drains
/// `AttachPopupEvent` (Attach starts the session, Closed drops it).
pub struct AttachPopup {
    theme: crate::theme::IslandsTheme,
    mode: AttachMode,
    /// The popup's own model half: the fetched list (`None` while
    /// loading, Overlays.tsx:1290 `Loading processes…`) or the error the
    /// fetch hit (`state.error`, Overlays.tsx:1300).
    processes: Result<Option<Vec<AttachableProcess>>, String>,
    filter_input: Entity<InputState>,
    active: usize,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _fetch: Option<Task<()>>,
}

/// The AttachPopup's decisions, drained by the pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachEvent {
    /// Enter or the Attach button on a selected process.
    Attach,
    /// Escape or an outside click.
    Closed,
}

impl EventEmitter<AttachEvent> for AttachPopup {}

impl AttachPopup {
    pub fn new(mode: AttachMode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(i18n::text_catalogs(cx).tx("Filter by name, PID or command line", &[]))
        });
        cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.active = 0;
                cx.notify();
            }
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            mode,
            processes: Ok(None),
            filter_input,
            active: 0,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _fetch: None,
        }
    }

    /// autoFocus on the filter input (Overlays.tsx:1286 data-autofocus).
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.filter_input.update(cx, |state, cx| state.focus(window, cx));
    }

    /// Fetches the process list (`openAttachPopup`, attachPopup.ts:19-27):
    /// `debug_attachable_processes` or `debug_unity_processes` on the host
    /// runtime; a closed or refreshed popup never sees the stale answer
    /// (only the entity's latest fetch task lands, `pending`'s rule).
    pub fn fetch_processes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let mode = self.mode;
        self.processes = Ok(None);
        self.active = 0;
        cx.notify();
        self._fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let runtime = host.runtime.clone();
            let result = runtime
                .spawn(async move {
                    let inner = host.clone();
                    match mode {
                        AttachMode::All => ide_host::ops::debug::debug_attachable_processes().await.map(Some),
                        AttachMode::Unity => {
                            ide_host::ops::debug::debug_unity_processes(&inner, crate::debugger::session::MAIN_WINDOW)
                                .await
                                .map(Some)
                        }
                    }
                })
                .await;
            let _ = this.update_in(cx, |popup, _window, cx| {
                popup.processes = match result {
                    Ok(Ok(list)) => Ok(list),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(e) => Err(e.to_string()),
                };
                popup.active = 0;
                cx.notify();
            });
        }));
    }

    /// The rows the popup renders right now (attach_rows over the fetched
    /// list and the filter).
    fn rows(&self, cx: &App) -> Vec<AttachRow> {
        match &self.processes {
            Ok(Some(list)) => attach_rows(list, self.filter_text(cx).as_str()),
            _ => Vec::new(),
        }
    }

    fn filter_text(&self, cx: &App) -> String {
        self.filter_input.read(cx).value().to_string()
    }

    /// The process the Attach starts: the active row when it is a
    /// process, else the first process row (`activeIndex`'s fallback,
    /// Overlays.tsx:1205-1206). Owned so the pane can move it into the
    /// attach config without borrowing the popup.
    pub fn selected_process(&self, cx: &App) -> Option<AttachableProcess> {
        let rows = self.rows(cx);
        let first = rows.iter().position(|r| matches!(r, AttachRow::Process { .. }));
        let index = if rows.get(self.active).is_some_and(|r| matches!(r, AttachRow::Process { .. })) {
            self.active
        } else {
            first?
        };
        match rows.into_iter().nth(index) {
            Some(AttachRow::Process { process, .. }) => Some(process),
            _ => None,
        }
    }

    /// How many process rows the popup lists (for the uitest verb).
    pub fn process_count(&self, cx: &App) -> usize {
        self.rows(cx).iter().filter(|r| matches!(r, AttachRow::Process { .. })).count()
    }

    /// The up/down walk that skips group headers (Overlays.tsx:1230-1238
    /// `move`).
    fn move_active(&mut self, dir: i64, cx: &App) -> bool {
        let rows = self.rows(cx);
        let len = rows.len() as i64;
        if len == 0 {
            return false;
        }
        let mut i = self.active as i64 + dir;
        while i >= 0 && i < len {
            if matches!(rows[i as usize], AttachRow::Process { .. }) {
                self.active = i as usize;
                return true;
            }
            i += dir;
        }
        false
    }

    /// Enter attaches, Escape closes, up/down walk (the input's own
    /// onKeyDown, Overlays.tsx:1273-1284, plus the Dialog's Escape).
    fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        match key {
            "escape" => {
                cx.stop_propagation();
                cx.emit(AttachEvent::Closed);
            }
            "enter" => {
                if self.selected_process(cx).is_some() {
                    cx.stop_propagation();
                    cx.emit(AttachEvent::Attach);
                }
            }
            "down" | "arrow-down" | "up" | "arrow-up" => {
                let dir = if key == "down" || key == "arrow-down" { 1 } else { -1 };
                if self.move_active(dir, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn row(&self, idx: usize, row: &AttachRow, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let active = idx == self.active;
        match row {
            AttachRow::Group { label, count, .. } => div()
                .id(SharedString::from(format!("attach-group-{label}")))
                .flex()
                .items_center()
                .h(px(22.0))
                .px(px(crate::theme::IslandsTheme::SPACING.two))
                .child(
                    Label::new(format!("{label} \u{b7} {count}"))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            AttachRow::Process { key, process } => {
                let pid = process.pid;
                div()
                    .id(SharedString::from(format!("attach-row-{key}")))
                    .role(gpui_kit::Role::ListItem)
                    .aria_label(format!("{} ({pid})", process.name))
                    .aria_selected(active)
                    .flex()
                    .items_center()
                    .gap(px(crate::theme::IslandsTheme::SPACING.two))
                    .h(px(26.0))
                    .px(px(crate::theme::IslandsTheme::SPACING.two))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |popup, _e: &gpui_kit::ClickEvent, _window, cx| {
                        popup.active = idx;
                        cx.notify();
                        cx.emit(AttachEvent::Attach);
                    }))
                    .child(
                        div().id("attach-name").flex_1().min_w_0().overflow_hidden().child(
                            Label::new(process.name.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small)),
                        ),
                    )
                    .child(
                        Label::new(pid.to_string())
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        div().id("attach-command").flex_1().min_w_0().overflow_hidden().child(
                            Label::new(if process.port.is_some() {
                                attach_detail(process)
                            } else {
                                process.command_line.clone()
                            })
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_code))
                            .text_color(theme.ink_faint()),
                        ),
                    )
                    .into_any_element()
            }
        }
    }
}

impl Render for AttachPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let width = 560.0;
        let height = 380.0_f32.min(window.bounds().size.height.as_f32() * 0.7);
        let vw = window.bounds().size.width.as_f32();
        let left = ((vw - width) / 2.0).max(0.0);
        let title = match self.mode {
            AttachMode::Unity => "Attach to Unity Process",
            AttachMode::All => "Attach to Process",
        };
        let mut list = div()
            .id("attach-list")
            .role(gpui_kit::Role::ListBox)
            .aria_label(tx.tx("Processes", &[]))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py(px(crate::theme::IslandsTheme::SPACING.one));
        match &self.processes {
            Ok(None) => {
                list = list.child(
                    div().id("attach-loading").p(px(crate::theme::IslandsTheme::SPACING.two)).child(
                        Label::new(tx.tx("Loading processes…", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
                );
            }
            Err(error) => {
                list = list.child(
                    div().id("attach-error").p(px(crate::theme::IslandsTheme::SPACING.two)).child(
                        Label::new(error.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                );
            }
            Ok(Some(_)) => {
                let rows = self.rows(cx);
                if rows.is_empty() {
                    let empty = if self.filter_text(cx).is_empty() {
                        tx.tx("No attachable processes.", &[])
                    } else {
                        tx.tx("No attachable processes match the filter.", &[])
                    };
                    list = list.child(
                        div().id("attach-empty").p(px(crate::theme::IslandsTheme::SPACING.two)).child(
                            Label::new(empty)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                    );
                } else {
                    for (idx, row) in rows.iter().enumerate() {
                        let element = self.row(idx, row, cx);
                        list = list.child(element);
                    }
                }
            }
        }
        div()
            .id("attach-overlay")
            .aria_label(tx.tx(title, &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|popup, event: &KeyDownEvent, _window, cx| popup.handle_key(event, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(AttachEvent::Closed);
                }),
            )
            .child(
                div().id("attach-anchor").absolute().left(px(left)).top(px(72.0)).child(
                    div()
                        .id("attach-panel")
                        .w(px(width))
                        .h(px(height))
                        .flex()
                        .flex_col()
                        .bg(theme.palette.bg_popup)
                        .border_1()
                        .border_color(theme.hairline())
                        .rounded(px(crate::theme::IslandsTheme::RADIUS.popup))
                        .overflow_hidden()
                        .child(
                            div()
                                .id("attach-header")
                                .flex()
                                .items_center()
                                .h(px(30.0))
                                .px(px(crate::theme::IslandsTheme::SPACING.two))
                                .border_b_1()
                                .border_color(theme.palette.border)
                                .child(
                                    Label::new(tx.tx(title, &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(
                            div()
                                .id("attach-filter-row")
                                .flex()
                                .items_center()
                                .h(px(30.0))
                                .px(px(crate::theme::IslandsTheme::SPACING.two))
                                .border_b_1()
                                .border_color(theme.palette.border)
                                .child(Input::new(&self.filter_input).bordered(false).h(px(26.0))),
                        )
                        .child(list),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, kind: AttachKind, name: &str, command: &str) -> AttachableProcess {
        AttachableProcess {
            pid,
            name: name.into(),
            command_line: command.into(),
            kind,
            adapter: "codelldb".into(),
            host: None,
            port: None,
        }
    }

    #[test]
    fn filter_matches_every_word_on_pid_name_and_command() {
        let p = process(4242, AttachKind::Node, "node", "node --inspect server.js");
        assert!(matches_filter(&p, ""), "empty filter shows all (attach.ts:37)");
        assert!(matches_filter(&p, "NODE"));
        assert!(matches_filter(&p, "4242 server.js"));
        assert!(matches_filter(&p, "node inspect"));
        assert!(!matches_filter(&p, "python"), "one word missing kills the row");
        assert!(!matches_filter(&p, "4243"));
    }

    #[test]
    fn rows_group_by_kind_in_the_reference_order() {
        let list = vec![
            process(1, AttachKind::Native, "app", "app"),
            process(2, AttachKind::Java, "java", "java -agentlib:jdwp=…"),
            process(3, AttachKind::Node, "node", "node --inspect"),
            process(4, AttachKind::Java, "java2", "java2"),
        ];
        let rows = attach_rows(&list, "");
        let kinds = rows
            .iter()
            .filter_map(|r| match r {
                AttachRow::Group { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(kinds, vec![AttachKind::Java, AttachKind::Node, AttachKind::Native], "KIND_ORDER, no empty groups");
        assert_eq!(rows.len(), 7, "3 headers + 4 processes");
        let AttachRow::Group { count, .. } = &rows[0] else { panic!() };
        assert_eq!(*count, 2);
    }

    #[test]
    fn filtered_out_kinds_leave_no_header() {
        let list = vec![process(1, AttachKind::Go, "dlv", "dlv test")];
        let rows = attach_rows(&list, "python");
        assert!(rows.is_empty(), "the filter drops the group too (attachRows)");
    }

    #[test]
    fn attach_detail_names_the_endpoint_or_the_pid() {
        let mut p = process(9, AttachKind::Java, "java", "java");
        assert_eq!(attach_detail(&p), "pid 9", "attach.ts:58-59");
        p.host = Some("10.0.0.2".into());
        p.port = Some(5005);
        assert_eq!(attach_detail(&p), "10.0.0.2:5005");
        p.host = None;
        assert_eq!(attach_detail(&p), "localhost:5005");
    }

    #[test]
    fn attach_configs_per_kind() {
        let root = Path::new("/proj");
        let mut p = process(7, AttachKind::Native, "app", "app");
        let native = attach_config(&p, root);
        assert_eq!(native.request, "attach");
        assert_eq!(native.name, "app (7)");
        let extra: serde_json::Value = serde_json::from_str(&native.extra_json.unwrap()).unwrap();
        assert_eq!(extra["pid"], 7);

        p.kind = AttachKind::Go;
        let go = attach_config(&p, root);
        let extra: serde_json::Value = serde_json::from_str(&go.extra_json.unwrap()).unwrap();
        assert_eq!(extra["mode"], "local");
        assert_eq!(extra["processId"], 7);

        p.kind = AttachKind::Node;
        p.port = Some(9230);
        p.host = Some("127.0.0.1".into());
        let node = attach_config(&p, root);
        let extra: serde_json::Value = serde_json::from_str(&node.extra_json.unwrap()).unwrap();
        assert_eq!(extra["port"], 9230);
        assert_eq!(extra["continueOnAttach"], true, "attach.ts:90");

        p.kind = AttachKind::Python;
        let python = attach_config(&p, root);
        let extra: serde_json::Value = serde_json::from_str(&python.extra_json.unwrap()).unwrap();
        assert_eq!(extra["debugServer"], 9230, "a debugpy --listen port talks DAP directly");
        assert_eq!(extra["justMyCode"], true);
    }

    #[test]
    fn missing_adapter_maps_only_unavailable_failures() {
        assert!(missing_adapter("codelldb", false, "debug adapter `codelldb` not found").is_none());
        let offer = missing_adapter("codelldb", true, "debug adapter `codelldb` not found").unwrap();
        assert_eq!(offer.tool, "codelldb");
        assert_eq!(offer.title, "CodeLLDB is not installed");
        assert!(!offer.manual);
        assert!(missing_adapter("unknown-adapter", true, "debug adapter `unknown-adapter` not found").is_none());
        // The native fallback names the CodeLLDB install (missingAdapter.ts:77-78).
        let native = missing_adapter("lldb-dap", true, "No C/C++ debugger found on this host").unwrap();
        assert_eq!(native.tool, "codelldb");
        // netcoredbg without a prebuilt build has nothing to install (manual).
        let manual = missing_adapter(
            "netcoredbg",
            true,
            "debug adapter `netcoredbg` not found: no prebuilt netcoredbg for this platform",
        )
        .unwrap();
        assert!(manual.manual);
    }
}
