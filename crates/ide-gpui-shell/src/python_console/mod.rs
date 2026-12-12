//! Python Console: the interactive interpreter of the project's Python,
//! the GPUI port of src/features/python-console (store.ts, protocol.ts,
//! selection.ts, ConsoleView.tsx). The driver rides the Run process host:
//! `run_start` over a `python -u -c <driver>` config, code in through
//! `run_stdin`, results out as `\x1e` JSON lines on stdout.
//!
//! Deferred, honestly: the Django environment (store.ts `djangoEnv` over
//! `findManage`), the Docker container interpreter fallback and ANSI
//! colored spans (the plain-text output list stands in for the reference's
//! AnsiSpan model).

use crate::run::session::{RunSession, send_stdin, start_run, stop_run};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use ide_core::IdeEvent;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_run::OutputChunk;
use regex::Regex;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// store.ts:21 `MAX_CHARS = 1_000_000` caps styled spans in the reference;
/// the plain-text port keeps the last OUTPUT_MAX_LINES lines instead.
const OUTPUT_MAX_LINES: usize = 2_000;
/// store.ts: history cap (`slice(-200)`).
const HISTORY_MAX: usize = 200;
/// The output queue's drain cadence, the run pane's DRAIN_INTERVAL.
const DRAIN_INTERVAL: Duration = Duration::from_millis(16);
/// protocol.ts:6 `RS = "\x1e"`, the record separator of a driver message.
const RS: char = '\x1e';

/// console.py, the driver the config runs (`console.py?raw`, verbatim).
const DRIVER: &str = r#"# The Python Console's driver. Reads one JSON request per stdin line ({"code": ...}),
# runs it in IPython when installed, else in a plain namespace, and after each run writes
# a record-separator line (\x1e + JSON) with the console's variables.
import json
import os
import reprlib
import signal
import sys
import textwrap
import types

RS = "\x1e"
# In a container (`docker compose run` has no `--init`) the driver is PID 1, which ignores
# SIGTERM without a handler: Stop would wait for docker's SIGKILL after 10 s.
signal.signal(signal.SIGTERM, lambda *_: os._exit(128 + signal.SIGTERM))
_out = sys.stdout
_repr = reprlib.Repr()
_repr.maxstring = _repr.maxother = 200
_hidden = set()


def _send(message):
    sys.stdout.flush()
    sys.stderr.flush()
    _out.write(RS + json.dumps(message) + "\n")
    _out.flush()


def _variables(namespace):
    rows = []
    for name, value in list(namespace.items()):
        if name.startswith("_") or name in _hidden or isinstance(value, types.ModuleType):
            continue
        if name in _auto and _auto[name] is value:
            continue
        try:
            text = _repr.repr(value)
        except Exception as error:  # a broken __repr__ must not break the console
            text = "<repr failed: %s>" % type(error).__name__
        rows.append({"name": name, "type": type(value).__name__, "value": text})
    rows.sort(key=lambda row: row["name"])
    return rows


try:
    from IPython.core.interactiveshell import InteractiveShell
    import IPython

    _shell = InteractiveShell.instance(colors="Neutral")  # readable on light and dark themes
    namespace = _shell.user_ns
    _hidden = set(_shell.user_ns_hidden)  # what IPython put there itself (%who hides it too)
    flavour = "IPython " + IPython.__version__
    # exit() / quit() ask the shell to end, which only the terminal shell implements.
    _shell.ask_exit = lambda: setattr(_shell, "exit_now", True)

    def run(code):
        _shell.run_cell(code, store_history=True)
        return _shell.exit_now

except ImportError:
    import ast
    import code as _code

    # The console's own __main__, so its classes pickle and `import __main__` sees its names.
    _main = types.ModuleType("__main__")
    sys.modules["__main__"] = _main
    namespace = _main.__dict__
    _console = _code.InteractiveInterpreter(namespace)
    flavour = None

    def run(code):
        # Like a notebook cell: a trailing expression prints its value, as at the >>> prompt.
        try:
            tree = ast.parse(code, "<console>")
        except (SyntaxError, ValueError, OverflowError):
            _console.showsyntaxerror("<console>")
            return
        last = tree.body[-1:] if tree.body and isinstance(tree.body[-1], ast.Expr) else []
        body = tree.body[: len(tree.body) - len(last)]
        try:
            exec(compile(ast.Module(body=body, type_ignores=[]), "<console>", "exec"), namespace)
            if last:
                exec(compile(ast.Interactive(body=last), "<console>", "single"), namespace)
        except SystemExit:
            raise
        except BaseException:
            _console.showtraceback()


ready = {"version": sys.version.split()[0], "ipython": flavour}
# Names `manage.py shell` imports, hidden from the variables while they keep their value.
_auto = {}
# A Django project (PyCharm's Django Console): set Django up and import what `manage.py shell` does.
if os.environ.get("OPENIDEA_DJANGO_DIR"):
    if os.environ["OPENIDEA_DJANGO_DIR"] not in sys.path:
        sys.path.insert(0, os.environ["OPENIDEA_DJANGO_DIR"])  # where manage.py imports the settings from
    if not os.environ.get("DJANGO_SETTINGS_MODULE") and os.environ.get("OPENIDEA_DJANGO_SETTINGS"):
        os.environ["DJANGO_SETTINGS_MODULE"] = os.environ["OPENIDEA_DJANGO_SETTINGS"]  # as manage.py: the environment's wins
if os.environ.get("OPENIDEA_DJANGO_DIR") and os.environ.get("DJANGO_SETTINGS_MODULE"):
    try:
        import django

        django.setup()
        ready["django"] = django.get_version()
        try:
            from django.core.management.commands.shell import Command

            # Django 5.2+: the models; 6.0+ also settings, timezone, models, functions…
            _auto = Command().get_namespace()
        except Exception:
            pass
        namespace.update(_auto)
    except Exception:
        import traceback

        traceback.print_exc()
_send({"ready": ready})
while True:
    line = sys.stdin.readline()
    if not line:
        break
    try:
        request = json.loads(line)
    except ValueError:
        request = None
    if not isinstance(request, dict) or not isinstance(request.get("code"), str):
        continue  # input typed while code ran that nothing read
    try:
        if run(textwrap.dedent(request["code"])):
            break
    except SystemExit:
        raise  # the console ends with the code's exit status
    except BaseException:
        import traceback

        traceback.print_exc()
    _send({"done": {"variables": _variables(namespace)}})
"#;

/// protocol.ts:7 ConsoleVariable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleVariable {
    pub name: String,
    pub type_: String,
    pub value: String,
}

/// protocol.ts:8-9 ConsoleMessage, the driver's ready/done records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleMessage {
    Ready { version: String, ipython: Option<String>, django: Option<String> },
    Done { variables: Vec<ConsoleVariable> },
}

impl ConsoleMessage {
    /// The `\x1e{json}\n` record's payload decodes by its single key.
    fn decode(line: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        if let Some(ready) = value.get("ready") {
            let f = |key: &str| ready.get(key).and_then(|v| v.as_str()).map(str::to_string);
            return Some(ConsoleMessage::Ready {
                version: f("version").unwrap_or_default(),
                ipython: f("ipython").filter(|s| !s.is_empty()),
                django: f("django"),
            });
        }
        if let Some(done) = value.get("done") {
            let variables = done
                .get("variables")
                .and_then(|v| v.as_array())?
                .iter()
                .map(|row| {
                    let g = |key: &str| row.get(key).and_then(|v| v.as_str()).map(str::to_string).unwrap_or_default();
                    ConsoleVariable { name: g("name"), type_: g("type"), value: g("value") }
                })
                .collect::<Vec<_>>();
            return Some(ConsoleMessage::Done { variables });
        }
        None
    }
}

/// protocol.ts:22 stdoutParser: splits stdout into the text to show and the
/// driver's messages; a message cut across chunks waits for the rest.
#[derive(Default)]
pub struct StdoutParser {
    pending: String,
}

impl StdoutParser {
    pub fn parse(&mut self, chunk: &str) -> (String, Vec<ConsoleMessage>) {
        let mut rest = format!("{}{}", self.pending, chunk);
        self.pending = String::new();
        let mut text = String::new();
        let mut messages = Vec::new();
        while let Some(first) = rest.find(RS) {
            let Some(end) = rest[first..].find('\n').map(|i| first + i) else {
                self.pending = rest[first..].to_string();
                rest = rest[..first].to_string();
                break;
            };
            // A message starts a line's last \x1e: an earlier one there is
            // output that didn't end its line (protocol.ts:36).
            let start = rest[..end].rfind(RS).unwrap_or(first);
            text.push_str(&rest[..start]);
            match ConsoleMessage::decode(&rest[start + RS.len_utf8()..end]) {
                Some(message) => messages.push(message),
                None => text.push_str(&rest[start..end + 1]),
            }
            rest = rest[end + 1..].to_string();
        }
        text.push_str(&rest);
        (text, messages)
    }
}

/// protocol.ts:52 `request`: the stdin line that asks the driver to run
/// `code`.
pub fn request(code: &str) -> String {
    format!("{}\n", serde_json::json!({ "code": code }))
}

/// selection.ts:4 selectionCode over the shell's editor reads (the kit
/// gives the selection text and the caret line separately): the caret's
/// line when nothing is selected, a selection that starts after a line's
/// indentation gets that indentation back so its lines dedent together.
pub fn selection_code(selected: &str, empty: bool, lead: &str, line_text: &str) -> String {
    if empty {
        return line_text.to_string();
    }
    let lead_ok = !lead.is_empty() && lead.chars().all(|c| c == ' ' || c == '\t');
    format!("{}{}", if lead_ok { lead } else { "" }, selected)
}

/// store.ts:55 `settingsModule`: the module `manage.py` sets as
/// DJANGO_SETTINGS_MODULE.
pub fn settings_module(manage: &str) -> Option<String> {
    let re = Regex::new(r#"(?m)^[^#\n]*DJANGO_SETTINGS_MODULE["']\s*(?:,|\]\s*=)\s*["']([\w.]+)["']"#).ok()?;
    re.captures(manage).and_then(|c| c.get(1)).map(|m| m.as_str().to_string())
}

/// store.ts:34 `echo`: ">>> " on the first line, "... " on the rest.
pub fn echo_text(code: &str) -> String {
    let trimmed = code.trim_end_matches('\n');
    let lines: Vec<&str> = trimmed.split('\n').collect();
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| format!("{}{}", if i == 0 { ">>> " } else { "... " }, line))
        .collect::<Vec<_>>()
        .join("\n")
}

/// store.ts:15 ConsoleStatus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleStatus {
    Stopped,
    Starting,
    Idle,
    Busy,
}

/// The pane's fold of one parsed message batch (store.ts onMessage).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneEvent {
    /// The header or variables changed (the pane re-renders).
    Updated,
}

impl EventEmitter<PaneEvent> for PythonConsolePane {}

/// The Python Console tool window pane (ConsoleView.tsx).
pub struct PythonConsolePane {
    theme: IslandsTheme,
    status: ConsoleStatus,
    header: Option<String>,
    output: Vec<String>,
    variables: Vec<ConsoleVariable>,
    history: Vec<String>,
    queue: Vec<String>,
    parser: StdoutParser,
    session: Option<RunSession>,
    /// runStart's join handle while the config starts.
    _start: Option<Task<()>>,
    /// The output drain and the exit watch, kept alive by the pane.
    _drain: Option<Task<()>>,
    _exit_watch: Option<ipc::Subscription>,
    /// Exit codes that arrived before the start call returned
    /// (store.ts:20 earlyExits).
    early_exit: Arc<Mutex<Option<Option<i32>>>>,
    exit_notify: Arc<tokio::sync::Notify>,
    no_interpreter: bool,
    generation: u64,
    console_counter: u64,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    input: Entity<TextareaState>,
    restart_focus: FocusHandle,
    stop_focus: FocusHandle,
    clear_focus: FocusHandle,
}

impl PythonConsolePane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx));
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            status: ConsoleStatus::Stopped,
            header: None,
            output: Vec::new(),
            variables: Vec::new(),
            history: Vec::new(),
            queue: Vec::new(),
            parser: StdoutParser::default(),
            session: None,
            _start: None,
            _drain: None,
            _exit_watch: None,
            early_exit: Arc::new(Mutex::new(None)),
            exit_notify: Arc::new(tokio::sync::Notify::new()),
            no_interpreter: false,
            generation: 0,
            console_counter: 0,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            input,
            restart_focus: crate::tabbable(cx),
            stop_focus: crate::tabbable(cx),
            clear_focus: crate::tabbable(cx),
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        use gpui_kit::gpui::Focusable;
        self.focus_handle.contains_focused(window, cx)
            || self.input.read(cx).focus_handle(cx).contains_focused(window, cx)
    }

    fn host(cx: &App) -> Arc<ide_host::Host> {
        ipc::host(cx)
    }

    fn append(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
            self.output.push(line.trim_end_matches('\n').to_string());
        }
        if self.output.len() > OUTPUT_MAX_LINES {
            self.output.drain(..self.output.len() - OUTPUT_MAX_LINES);
        }
    }

    fn note(&mut self, text: &str) {
        self.append(text);
    }

    /// store.ts:98 onMessage: the header on ready, the variables on done.
    fn on_message(&mut self, message: ConsoleMessage, cx: &mut Context<Self>) {
        match message {
            ConsoleMessage::Ready { version, ipython, django } => {
                let extras = [ipython, django.map(|d| format!("Django {d}"))]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(", ");
                self.header = Some(if extras.is_empty() {
                    format!("Python {version}")
                } else {
                    format!("Python {version} ({extras})")
                });
                self.status = ConsoleStatus::Idle;
            }
            ConsoleMessage::Done { variables } => {
                self.variables = variables;
                self.status = ConsoleStatus::Idle;
            }
        }
        self.next(cx);
        cx.notify();
    }

    /// store.ts:79 `next`: sends the queued code, echo first.
    fn next(&mut self, cx: &App) {
        let Some(session) = self.session.as_ref().map(|s| s.id()) else { return };
        let Some(code) = self.queue.first().cloned() else { return };
        self.queue.remove(0);
        self.status = ConsoleStatus::Busy;
        let echoed = echo_text(&code);
        self.append(&format!("{echoed}\n"));
        let host = Self::host(cx);
        send_stdin(&host, &host.runtime.clone(), session, request(&code));
    }

    /// store.ts:112 startConsole: resolves the interpreter, starts the
    /// driver over `run_start`, then folds its output.
    pub fn start_console(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.status != ConsoleStatus::Stopped {
            return;
        }
        self.generation += 1;
        let mine = self.generation;
        self.status = ConsoleStatus::Starting;
        self.no_interpreter = false;
        self.header = None;
        self.variables = Vec::new();
        *self.early_exit.lock().unwrap() = None;
        let host = Self::host(cx);
        let runtime = host.runtime.clone();
        let start = cx.spawn(async move |this, cx| {
            let python = runtime
                .spawn(async move {
                    ide_host::ops::sdk::sdk_python_effective(&host, WindowRegistry::MAIN, None).await.ok().flatten()
                })
                .await
                .unwrap_or(None);
            let _ = this.update(cx, |pane, cx| pane.resolved(python, mine, cx));
        });
        self._start = Some(start);
    }

    fn resolved(&mut self, python: Option<ide_core::IpcPath>, mine: u64, cx: &mut Context<Self>) {
        if mine != self.generation {
            return;
        }
        let Some(python) = python else {
            self.queue.clear();
            self.status = ConsoleStatus::Stopped;
            self.no_interpreter = true;
            cx.notify();
            return;
        };
        let Ok(project) = Self::host(cx).project(WindowRegistry::MAIN) else {
            self.status = ConsoleStatus::Stopped;
            cx.notify();
            return;
        };
        self.console_counter += 1;
        // store.ts:76 config: the "python" kind puts the source roots on
        // PYTHONPATH and unbuffers output.
        let config = ide_run::RunConfig {
            id: format!("python-console:main:{}", self.console_counter),
            name: "Python Console".to_string(),
            kind: "python".to_string(),
            command: python.display().to_string(),
            args: vec!["-u".to_string(), "-c".to_string(), DRIVER.to_string()],
            cwd: Some(ide_core::IpcPath(project.root.clone())),
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: Default::default(),
        };
        let start_handle = start_run(cx, config);
        let early = self.early_exit.clone();
        let start = cx.spawn(async move |this, cx| {
            let outcome = start_handle.await.unwrap_or_else(|e| Err(e.to_string()));
            let _ = this.update(cx, |pane, cx| pane.started(outcome, early, cx));
        });
        self._start = Some(start);
    }

    fn started(
        &mut self,
        outcome: Result<RunSession, String>,
        early: Arc<Mutex<Option<Option<i32>>>>,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Ok(session) => {
                let queued = session.queue.take();
                let id = session.id();
                self.session = Some(session);
                self.status = ConsoleStatus::Starting;
                for chunk in queued {
                    self.feed(chunk, cx);
                }
                self.watch_exit(id, early, cx);
                self.start_drain(cx);
                // The driver may be ready before the start call returned
                // (store.ts:135); the queue drains regardless.
            }
            Err(message) => {
                self.queue.clear();
                self.status = ConsoleStatus::Stopped;
                self.note(&format!("{message}\n"));
            }
        }
        cx.notify();
    }

    /// One output chunk through the parser (store.ts:124-131).
    fn feed(&mut self, chunk: OutputChunk, cx: &mut Context<Self>) {
        match chunk {
            OutputChunk::Stdout { text } => {
                let (text, messages) = self.parser.parse(&text);
                self.append(&text);
                for message in messages {
                    self.on_message(message, cx);
                }
            }
            OutputChunk::Stderr { text } => self.append(&text),
            // System chunks echo the command line, which is the driver's
            // source here (store.ts:129-130).
            OutputChunk::System { .. } => {}
        }
    }

    /// The run pane's notify-driven drain, folded through the parser.
    fn start_drain(&mut self, cx: &mut Context<Self>) {
        let Some(session) = &self.session else { return };
        let queue = session.queue.clone();
        let drain = cx.spawn(async move |this, cx| {
            loop {
                queue.notified().await;
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = queue.take();
                let stopped = this.update(cx, |pane: &mut PythonConsolePane, cx| {
                    if pane.status == ConsoleStatus::Stopped {
                        return true;
                    }
                    for chunk in chunks {
                        pane.feed(chunk, cx);
                    }
                    cx.notify();
                    false
                });
                if stopped.unwrap_or(true) {
                    break;
                }
            }
        });
        self._drain = Some(drain);
    }

    /// store.ts:105 onExit, over the runExited event (run/pane.rs's watch).
    fn watch_exit(&mut self, id: ide_core::RunId, early: Arc<Mutex<Option<Option<i32>>>>, cx: &mut Context<Self>) {
        let notify = self.exit_notify.clone();
        let early_store = early.clone();
        let watch = cx.global::<ipc::EventBus>().subscribe(
            WindowRegistry::MAIN,
            "runExited",
            Arc::new(move |event: &IdeEvent| {
                let IdeEvent::RunExited { run, code } = event else { return };
                if *run == id {
                    *early_store.lock().unwrap() = Some(*code);
                    notify.notify_one();
                }
            }),
        );
        let exit_notify = self.exit_notify.clone();
        let early_take = early;
        let drain = cx.spawn(async move |this, cx| {
            loop {
                exit_notify.notified().await;
                let Some(code) = early_take.lock().unwrap().take() else { continue };
                let _ = this.update(cx, |pane, cx| {
                    if pane.status == ConsoleStatus::Stopped {
                        return;
                    }
                    pane.queue.clear();
                    pane.status = ConsoleStatus::Stopped;
                    pane.session = None;
                    let code_text = code.map(|c| c.to_string()).unwrap_or_else(|| "?".to_string());
                    let t = i18n::text_catalogs(cx);
                    pane.note(&t.tx("[Process finished with exit code {code}]", &[("code", &code_text)]));
                    pane.note("\n");
                    cx.emit(PaneEvent::Updated);
                    cx.notify();
                });
            }
        });
        self._exit_watch = Some(watch);
        self._drain = Some(drain);
    }

    /// store.ts:139 `execute`: runs `code` now, or after the statement in
    /// progress (starting the console first if needed).
    pub fn execute(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        if code.trim().is_empty() {
            return;
        }
        if self.history.last().map(|h| h != code).unwrap_or(true) {
            self.history.push(code.to_string());
            if self.history.len() > HISTORY_MAX {
                self.history.drain(..self.history.len() - HISTORY_MAX);
            }
        }
        self.queue.push(code.to_string());
        match self.status {
            ConsoleStatus::Stopped => self.start_console(window, cx),
            ConsoleStatus::Idle => self.next(cx),
            _ => {}
        }
        cx.notify();
    }

    /// python.console.executeSelection's drain (index.ts:34): the code the
    /// editor selection gives.
    pub fn execute_selection(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        if code.trim().is_empty() {
            return;
        }
        self.start_if_stopped(window, cx);
        self.execute(code, window, cx);
    }

    /// start_console when the pane has a window (the execute path).
    pub fn start_if_stopped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.status == ConsoleStatus::Stopped {
            self.start_console(window, cx);
        }
    }

    /// store.ts:147 sendInput: a line typed while code runs, what its
    /// `input()` reads.
    pub fn send_input(&mut self, line: &str, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_ref().map(|s| s.id()) else { return };
        self.append(&format!("{line}\n"));
        let data = format!("{line}\n");
        let host = Self::host(cx);
        send_stdin(&host, &host.runtime.clone(), session, data);
        cx.notify();
    }

    /// store.ts:155 stopConsole.
    pub fn stop_console(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.queue.clear();
        if let Some(session) = self.session.take() {
            stop_run(&Self::host(cx), &Self::host(cx).runtime, session.id());
        }
        self.status = ConsoleStatus::Stopped;
        self.variables = Vec::new();
        cx.notify();
    }

    /// store.ts:161 restartConsole.
    pub fn restart_console(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_console(cx);
        self.output.clear();
        self.start_console(window, cx);
    }

    /// clearOutput (store.ts:165).
    pub fn clear_output(&mut self, cx: &mut Context<Self>) {
        self.output.clear();
        cx.notify();
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS;
        let spacing = IslandsTheme::SPACING;
        let t = i18n::text_catalogs(cx);
        let busy = self.status != ConsoleStatus::Stopped;
        let control = |id: &str, label: String, focus: &FocusHandle, enabled: bool| {
            div()
                .id(gpui_kit::SharedString::from(format!("python-console-toolbar-{id}")))
                .role(Role::Button)
                .tab_index(0)
                .track_focus(focus)
                .aria_label(label.clone())
                .flex()
                .items_center()
                .h(px(24.0))
                .px(px(spacing.two))
                .rounded(px(radius.control))
                .text_color(theme.ink_secondary())
                .when(!enabled, |b| b.opacity(0.4))
                .when(enabled, |b| b.hover(|s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink())))
                .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
        };
        let header = self.header.clone().unwrap_or_else(|| {
            if self.status == ConsoleStatus::Starting { t.tx("Starting…", &[]) } else { String::new() }
        });
        div()
            .id("python-console-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .h(px(30.0))
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                control("restart", t.tx("Restart Console", &[]), &self.restart_focus.clone(), true)
                    .on_click(
                        cx.listener(|pane, _e: &gpui_kit::ClickEvent, window, cx| pane.restart_console(window, cx)),
                    )
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.restart_console(window, cx);
                        }
                    })),
            )
            .child(
                control("stop", t.tx("Stop Console", &[]), &self.stop_focus.clone(), busy)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| pane.stop_console(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.stop_console(cx);
                        }
                    })),
            )
            .child(
                control("clear", t.tx("Clear", &[]), &self.clear_focus.clone(), true)
                    .on_click(cx.listener(|pane, _e: &gpui_kit::ClickEvent, _window, cx| pane.clear_output(cx)))
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                        if event.keystroke.key == "enter" || event.keystroke.key == " " {
                            pane.clear_output(cx);
                        }
                    })),
            )
            .child(
                div().id("python-console-header").ml_auto().pr(px(spacing.two)).child(
                    Label::new(header)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            )
    }

    fn variables_pane(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let label = t.tx("Console variables", &[]);
        if self.variables.is_empty() {
            return div()
                .id("python-console-variables")
                .w(px(240.0))
                .flex_none()
                .border_l_1()
                .border_color(theme.hairline())
                .p(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(t.tx("No variables", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .aria_label(gpui_kit::SharedString::from(label))
                .into_any_element();
        }
        let mut rows = div().id("python-console-variables-list").flex().flex_col();
        for variable in &self.variables {
            rows = rows.child(
                div()
                    .id(gpui_kit::SharedString::from(format!("python-console-var-{}", variable.name)))
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .h(px(22.0))
                    .child(
                        Label::new(variable.name.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .child(
                        Label::new(variable.type_.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(theme.ink_faint()),
                    )
                    .child(
                        div().id("python-console-var-value").ml_auto().overflow_hidden().child(
                            Label::new(variable.value.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_secondary()),
                        ),
                    ),
            );
        }
        div()
            .id("python-console-variables")
            .w(px(240.0))
            .flex_none()
            .border_l_1()
            .border_color(theme.hairline())
            .overflow_y_scroll()
            .pt(px(IslandsTheme::SPACING.one))
            .aria_label(gpui_kit::SharedString::from(label))
            .child(rows)
            .into_any_element()
    }
}

impl Render for PythonConsolePane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let status = self.status;
        // The no-interpreter empty state (ConsoleView.tsx:22-36).
        if self.no_interpreter && status == ConsoleStatus::Stopped {
            return div()
                .id("python-console-empty")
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
        let busy = status == ConsoleStatus::Busy;
        let mut list = div()
            .id("python-console-output")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island());
        for line in &self.output {
            list = list.child(
                Label::new(line.clone())
                    .font_family(typography.font_mono)
                    .text_size(px(typography.fs_code))
                    .text_color(theme.ink()),
            );
        }
        let input_label = t.tx(if busy { "Input for the running code" } else { "Python Console input" }, &[]);
        let pane_input = self.input.clone();
        div()
            .id("python-console-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(self.toolbar(cx))
            .child(
                div()
                    .id("python-console-main")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div().id("python-console-console").flex().flex_1().min_h_0().flex_col().child(list).child(
                            div()
                                .id("python-console-input-row")
                                .flex_none()
                                .border_t_1()
                                .border_color(theme.hairline())
                                .p(px(IslandsTheme::SPACING.one))
                                .on_key_down(cx.listener(move |pane, event: &KeyDownEvent, window, cx| {
                                    // Enter runs the input (or answers
                                    // input()); Shift+Enter adds a line
                                    // (ConsoleInput.tsx:128-137).
                                    if event.keystroke.key == "enter"
                                        && !event.keystroke.modifiers.shift
                                        && !event.keystroke.modifiers.control
                                        && !event.keystroke.modifiers.platform
                                    {
                                        cx.stop_propagation();
                                        let text = pane_input.read(cx).value().to_string();
                                        if text.trim().is_empty() {
                                            return;
                                        }
                                        pane_input.update(cx, |state, cx| state.set_value(String::new(), window, cx));
                                        if busy {
                                            pane.send_input(&text, cx);
                                        } else {
                                            pane.execute(&text, window, cx);
                                        }
                                    }
                                }))
                                .child(
                                    gpui_kit::component::input::Textarea::new(&self.input)
                                        .h(px(52.0))
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_code))
                                        .aria_label(gpui_kit::SharedString::from(input_label)),
                                ),
                        ),
                    )
                    .child(self.variables_pane(cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parser_splits_text_and_messages() {
        let mut parser = StdoutParser::default();
        let (text, messages) = parser.parse("hello\n");
        assert_eq!(text, "hello\n");
        assert!(messages.is_empty());
        let (text, messages) =
            parser.parse(&format!("{RS}{{\"ready\":{{\"version\":\"3.12.1\",\"ipython\":null}}}}\n"));
        assert_eq!(text, "");
        assert_eq!(messages, vec![ConsoleMessage::Ready { version: "3.12.1".into(), ipython: None, django: None }]);
    }

    #[test]
    fn parser_waits_for_a_cut_message() {
        let mut parser = StdoutParser::default();
        let (text, messages) = parser.parse(&format!("out {RS}{{\"done\":"));
        assert_eq!(text, "out ");
        assert!(messages.is_empty());
        let (text, messages) = parser.parse("{\"variables\":[]}}\n");
        assert_eq!(text, "");
        assert_eq!(messages, vec![ConsoleMessage::Done { variables: Vec::new() }]);
    }

    #[test]
    fn parser_falls_back_on_bad_json() {
        let mut parser = StdoutParser::default();
        let (text, messages) = parser.parse(&format!("{RS}not json\n"));
        assert_eq!(text, format!("{RS}not json\n"));
        assert!(messages.is_empty());
    }

    #[test]
    fn parser_uses_the_last_separator_of_a_line() {
        let mut parser = StdoutParser::default();
        let (text, messages) = parser.parse(&format!("a{RS}b{RS}{{\"done\":{{\"variables\":[]}}}}\n"));
        assert_eq!(text, format!("a{RS}b"));
        assert_eq!(messages, vec![ConsoleMessage::Done { variables: Vec::new() }]);
    }

    #[test]
    fn request_is_one_json_line() {
        assert_eq!(request("1+1"), "{\"code\":\"1+1\"}\n");
    }

    #[test]
    fn selection_code_takes_the_caret_line_when_empty() {
        assert_eq!(selection_code("", true, "", "print('hi')"), "print('hi')");
    }

    #[test]
    fn selection_code_restores_the_indentation() {
        assert_eq!(selection_code("x = 1", false, "    ", ""), "    x = 1");
        // A selection starting mid-word keeps nothing back.
        assert_eq!(selection_code("x = 1", false, "x ", ""), "x = 1");
    }

    #[test]
    fn settings_module_reads_the_assignment() {
        let manage = "os.environ.setdefault(\"DJANGO_SETTINGS_MODULE\", \"myapp.settings\")\n";
        assert_eq!(settings_module(manage).as_deref(), Some("myapp.settings"));
        assert_eq!(settings_module("DJANGO_SETTINGS_MODULE = 'x.y'"), None);
    }

    #[test]
    fn echo_prompts_like_the_repl() {
        assert_eq!(echo_text("a\nb\n"), ">>> a\n... b");
        assert_eq!(echo_text("a"), ">>> a");
    }
}
