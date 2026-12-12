//! The notebook surface (features/notebook): the editor an `.ipynb` tab
//! mounts (toolbar, cells, outputs, uncommitted-edits disclosure) and the
//! Jupyter Variables tool window. The pane talks to the real host ops
//! (`ide_host::ops::notebook`: open, edit, save, undo/redo, restart,
//! interrupt, execute, variables); the rows whose behaviour the port has
//! no surface for yet are inert with a comment naming the gap.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, FocusHandle, ParentElement, Render, Role, Styled, Window, div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::{i18n, ipc, window::WindowRegistry};
use ide_host::ops::Channel;
use ide_notebook::{NotebookCell, NotebookEdit, NotebookSnapshot};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type SnapshotCell = (String, String);

/// An `.ipynb` path opens the notebook editor (NotebookEditor.tsx:28-31,
/// fileKinds.ts: the notebook kind wins over every viewer).
pub fn is_notebook_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ipynb"))
}

// ---------------------------------------------------------------------------
// The notebook editor pane
// ---------------------------------------------------------------------------

pub struct NotebookPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    host: Arc<ide_host::Host>,
    path: PathBuf,
    /// The last snapshot the host reported (NotebookSession's `state.snapshot`).
    snapshot: Option<NotebookSnapshot>,
    loading: bool,
    error: Option<String>,
    running: bool,
    /// The selected cell id (session.selectedCell); the first code cell by
    /// default, matching NotebookEditor.tsx:56.
    selected: Option<String>,
    /// The source editor of every cell, keyed by cell id.
    sources: std::collections::BTreeMap<String, Entity<TextareaState>>,
    /// Cells whose outputs the user hid (session.hiddenOutputs).
    hidden_outputs: std::collections::BTreeSet<String>,
    /// Cells the user collapsed (session.collapsedCells).
    collapsed: std::collections::BTreeSet<String>,
    /// The current execute's request id, so its stream can be cancelled
    /// (kernel_interrupt has its own op, this only cancels the drain).
    execute_request: Option<RequestId>,
    /// The pending source edits not yet committed to the host
    /// (session.pendingSources, fed by the stream's dirty flag here).
    pending: Vec<(String, String)>,
    /// Whether the uncommitted-edits disclosure is open.
    pending_open: bool,
    /// The fsChanged subscription of reloadExternal (session.ts:342-347);
    /// held so it unsubscribes with the pane.
    _fs_sub: Option<ipc::Subscription>,
}

impl NotebookPane {
    pub fn new(path: PathBuf, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let host = ipc::host(cx);
        let mut this = Self {
            theme,
            focus_handle: cx.focus_handle(),
            host,
            path,
            snapshot: None,
            loading: true,
            error: None,
            running: false,
            selected: None,
            sources: Default::default(),
            hidden_outputs: Default::default(),
            collapsed: Default::default(),
            execute_request: None,
            pending: Default::default(),
            pending_open: false,
            _fs_sub: None,
        };
        this.load(cx);
        this.listen_fs(cx);
        this
    }

    /// Another program wrote the file (session.ts:342-347): a created or
    /// modified event on the pane's path takes the change from disk
    /// through reloadExternal, whose own guards (unsaved changes, a run
    /// in flight) decide whether anything is taken.
    fn listen_fs(&mut self, cx: &mut Context<Self>) {
        // The uitest harness constructs panes without the IPC globals; no
        // host means no events to hear either (the tree's guard).
        if !cx.has_global::<ipc::EventBus>() {
            return;
        }
        let path = self.path.clone();
        let bus = cx.global::<ipc::EventBus>();
        let notify = Arc::new(tokio::sync::Notify::new());
        let fs_notify = notify.clone();
        self._fs_sub = Some(bus.subscribe(
            WindowRegistry::MAIN,
            "fsChanged",
            Arc::new(move |event: &ide_core::IdeEvent| {
                if let ide_core::IdeEvent::FsChanged { created, modified, .. } = event {
                    let touched = created.iter().chain(modified).any(|p| p.as_ref() == path);
                    if touched {
                        fs_notify.notify_one();
                    }
                }
            }),
        ));
        cx.spawn(async move |this, cx| {
            loop {
                notify.notified().await;
                let _ = this.update(cx, |pane, cx| pane.reload_external(cx));
            }
        })
        .detach();
    }

    /// reloadExternal (session.ts:367-379): only a clean, idle notebook
    /// takes the change; the backend checks again under its lock, and a
    /// `None` answer means nothing was taken.
    fn reload_external(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else { return };
        let dirty = snapshot.dirty
            || snapshot.cells.iter().filter(|c| c.cell_type == "code").any(|c| self.pending_source(c, cx).is_some());
        if self.loading || self.running || dirty {
            return;
        }
        let host = self.host.clone();
        let id = snapshot.id.clone();
        cx.spawn(async move |this, cx| {
            let reloaded = ide_host::ops::notebook::notebook_reload_external(&host, WindowRegistry::MAIN, id)
                .await
                .unwrap_or(None);
            let _ = this.update(cx, |pane, cx| {
                if let Some(reloaded) = reloaded
                    && let Some(snapshot) = &pane.snapshot
                    && snapshot.id == reloaded.id
                {
                    pane.loaded(reloaded, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The path the tab shows.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The active notebook's snapshot id, for the Variables window.
    pub fn notebook_id(&self) -> Option<String> {
        self.snapshot.as_ref().map(|s| s.id.clone())
    }

    /// Whether the kernel finished its last run (VariablesView.tsx:36
    /// `settled`: not running, kernel idle). The port has no separate
    /// kernel status; a finished execute means idle.
    pub fn kernel_idle(&self) -> bool {
        !self.running && self.snapshot.is_some()
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let host = self.host.clone();
        let path = self.path.clone();
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::notebook::notebook_open(
                &host,
                WindowRegistry::MAIN,
                path.to_string_lossy().into_owned(),
            )
            .await;
            let _ = this.update(cx, |pane, cx| {
                match result {
                    Ok(snapshot) => pane.loaded(snapshot, cx),
                    Err(error) => {
                        pane.loading = false;
                        pane.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn loaded(&mut self, snapshot: NotebookSnapshot, cx: &mut Context<Self>) {
        self.loading = false;
        self.error = None;
        // Drop editors of cells that no longer exist.
        let live: Vec<&str> = snapshot.cells.iter().map(|c| c.id.as_str()).collect();
        self.sources.retain(|id, _| live.contains(&id.as_str()));
        self.selected = self
            .selected
            .clone()
            .or_else(|| snapshot.cells.iter().find(|c| c.cell_type == "code").map(|c| c.id.clone()));
        self.snapshot = Some(snapshot);
        let _ = cx;
    }

    /// One cell's source editor, created on first sight (CellEditor's mount).
    fn source_of(&mut self, cell: &NotebookCell, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(state) = self.sources.get(&cell.id) {
            return state.clone();
        }
        let state = cx.new(|cx| {
            let mut state = TextareaState::new(window, cx);
            state.set_value(cell.source.clone(), window, cx);
            state
        });
        self.sources.insert(cell.id.clone(), state.clone());
        state
    }

    /// notebook_edit through the by-name op, then the returned snapshot
    /// lands through `loaded` (session.edit's resolve, session.ts).
    fn edit(&mut self, edit: NotebookEdit, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else { return };
        let host = self.host.clone();
        let id = snapshot.id.clone();
        let version = snapshot.version;
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::notebook::notebook_edit(&host, WindowRegistry::MAIN, id, version, edit).await;
            let _ = this.update(cx, |pane, cx| {
                match result {
                    Ok(snapshot) => pane.loaded(snapshot, cx),
                    Err(error) => pane.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// notebook_save / notebook_undo / notebook_redo / notebook_restart /
    /// notebook_interrupt: the one-op commands whose only result is the
    /// snapshot (or nothing for interrupt).
    fn simple_op(&mut self, op: SimpleNotebookOp, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else { return };
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let id = snapshot.id.clone();
        if matches!(op, SimpleNotebookOp::Interrupt) {
            self.running = false;
            cx.notify();
        }
        if matches!(op, SimpleNotebookOp::Restart) {
            self.running = false;
        }
        cx.spawn(async move |this, cx| {
            let result: Result<Option<NotebookSnapshot>, ide_core::IdeError> = match op {
                SimpleNotebookOp::Save => {
                    ide_host::ops::notebook::notebook_save(&host, WindowRegistry::MAIN, id.clone()).await.map(Some)
                }
                SimpleNotebookOp::Undo => {
                    ide_host::ops::notebook::notebook_undo(&host, WindowRegistry::MAIN, id.clone()).await.map(Some)
                }
                SimpleNotebookOp::Redo => {
                    ide_host::ops::notebook::notebook_redo(&host, WindowRegistry::MAIN, id.clone()).await.map(Some)
                }
                SimpleNotebookOp::Restart => runtime
                    .spawn(async move {
                        ide_host::ops::notebook::notebook_restart(&host, WindowRegistry::MAIN, id).await.map(Some)
                    })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string()))),
                SimpleNotebookOp::Interrupt => runtime
                    .spawn(async move {
                        ide_host::ops::notebook::notebook_interrupt(&host, WindowRegistry::MAIN, id)
                            .await
                            .map(|_: ()| None)
                    })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string()))),
            };
            let _ = this.update(cx, |pane, cx| {
                match result {
                    Ok(snapshot) => {
                        if let Some(snapshot) = snapshot {
                            pane.loaded(snapshot, cx);
                        }
                    }
                    Err(error) => pane.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// notebook_execute (runCell.ts -> session.execute): `cells` empty runs
    /// every code cell (Run All), one id runs that cell. Outputs stream on
    /// the channel and land in the snapshot's cells as they arrive; the
    /// drain takes the final snapshot the op returns.
    fn execute(&mut self, cells: Vec<String>, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else { return };
        let host = self.host.clone();
        let id = snapshot.id.clone();
        let request = ipc::next_request_id();
        // The channel's delivery rides the ipc Stream registry under the
        // request id (Channel::new's wiring); the stream handle itself is
        // not needed beyond registration.
        let _ = ipc::Stream::new(cx, request);
        let (events, channel) = notebook_event_stream(request);
        self.execute_request = Some(request);
        self.running = true;
        let drain_events = events.clone();
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::notebook::notebook_execute(
                &host,
                WindowRegistry::MAIN,
                id,
                cells,
                // The kernel drop-down's choice; the port has no interpreter
                // picker yet, so the project's interpreter resolves
                // (kernel_target's `None` arm, ops/notebook.rs:157-165).
                None,
                request,
                channel,
            )
            .await;
            // Fold in whatever streamed before the op resolved.
            let streamed = events.take();
            let _ = this.update(cx, |pane, cx| {
                pane.running = false;
                pane.execute_request = None;
                for event in streamed {
                    pane.apply_output_event(event, cx);
                }
                match result {
                    Ok(snapshot) => pane.loaded(snapshot, cx),
                    Err(error) => pane.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        // The channel delivers while the op runs; the queue is drained on
        // every render tick (the run console's queue shape).
        let drain = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
                let streamed = drain_events.take();
                if streamed.is_empty() {
                    if this.read_with(cx, |pane, _| pane.execute_request.is_none()).unwrap_or(true) {
                        return;
                    }
                    continue;
                }
                let _ = this.update(cx, |pane, cx| {
                    for event in streamed {
                        pane.apply_output_event(event, cx);
                    }
                    cx.notify();
                });
            }
        });
        // The drain self-ends once the execute resolved; keeping it would
        // leak a timer per run.
        drain.detach();
    }

    /// One streamed NotebookOutputEvent (NotebookOutputEvent.kinds: the
    /// TS session folds them into the same snapshot the op returns). The
    /// final snapshot already carries the merged outputs, so the stream
    /// only refreshes the snapshot's version/dirty fields early.
    fn apply_output_event(&mut self, event: ide_host::notebook::NotebookOutputEvent, cx: &mut Context<Self>) {
        if let Some(snapshot) = &mut self.snapshot
            && snapshot.id == event.id
        {
            snapshot.version = event.version;
            snapshot.dirty = event.dirty;
        }
        // Output content itself lands with the next full snapshot; the
        // intermediate render keeps the last one (honest: no fake text).
        let _ = cx;
    }

    /// The committed source of a cell, or None when unchanged (the dirty
    /// diff the uncommitted-edits disclosure lists, session.pendingSources).
    #[allow(dead_code)]
    fn pending_source(&mut self, cell: &NotebookCell, cx: &App) -> Option<(String, String)> {
        let state = self.sources.get(&cell.id)?;
        let text = state.read(cx).text().to_string();
        (text != cell.source).then(|| (cell.id.clone(), text))
    }
}

#[derive(Clone, Copy)]
enum SimpleNotebookOp {
    Save,
    Undo,
    Redo,
    Restart,
    Interrupt,
}

// Identity checks use matches!; Copy and Clone keep the spawn cheap.

/// The shared queue a notebook_execute stream pushes into (the database
/// ExecutionStream shape: a queue plus the ops Channel).
#[derive(Clone)]
struct NotebookEvents(std::sync::Arc<OutputQueue>);

#[derive(Default)]
struct OutputQueue(parking_lot::Mutex<Vec<ide_host::notebook::NotebookOutputEvent>>);

impl OutputQueue {
    fn push(&self, event: ide_host::notebook::NotebookOutputEvent) {
        self.0.lock().push(event);
    }
    fn take(&self) -> Vec<ide_host::notebook::NotebookOutputEvent> {
        std::mem::take(&mut *self.0.lock())
    }
}

fn notebook_event_stream(request: RequestId) -> (NotebookEvents, Channel<ide_host::notebook::NotebookOutputEvent>) {
    let queue = std::sync::Arc::new(OutputQueue::default());
    let channel_queue = queue.clone();
    let channel = Channel::new(move |event: ide_host::notebook::NotebookOutputEvent| {
        channel_queue.push(event);
    });
    let _ = request;
    (NotebookEvents(queue), channel)
}

impl NotebookEvents {
    fn take(&self) -> Vec<ide_host::notebook::NotebookOutputEvent> {
        self.0.take()
    }
}

impl Render for NotebookPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // Resolve every label first: the renderers below take `cx`
        // mutably, and `tx` borrows it.
        let loading_label = i18n::text_catalogs(cx).tx("Loading notebook…", &[]);
        let unavailable_label = i18n::text_catalogs(cx).tx("Notebook unavailable", &[]);
        let ipykernel_label = i18n::text_catalogs(cx).tx(
            "Install ipykernel in the selected Python environment, then restart the kernel. No packages are installed automatically.",
            &[],
        );
        let retry_label = i18n::text_catalogs(cx).tx("Retry", &[]);
        let toolbar = self.toolbar(cx);
        let body = if self.loading && self.snapshot.is_none() {
            Label::new(loading_label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted())
                .into_any_element()
        } else if let Some(error) = &self.error {
            // The error row (NotebookEditor.tsx:272-303): the message, the
            // ipykernel hint, the uncommitted-edits disclosure and the
            // retry buttons.
            let mut col = div().id("notebook-error").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two)).child(
                Label::new(error.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.danger()),
            );
            if error.contains("ipykernel") {
                col = col.child(
                    Label::new(ipykernel_label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                );
            }
            if !self.pending.is_empty() {
                col = col.child(self.pending_disclosure(cx));
            }
            if self.snapshot.is_none() {
                col = col.child(self.text_button("notebook-retry", retry_label, cx, |pane, _w, cx| {
                    pane.load(cx);
                }));
            }
            col.into_any_element()
        } else if let Some(snapshot) = self.snapshot.clone() {
            self.cell_list(&snapshot, window, cx).into_any_element()
        } else {
            Label::new(unavailable_label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_muted())
                .into_any_element()
        };
        div()
            .id("notebook-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(div().id("notebook-body").flex_1().min_h_0().overflow_y_scroll().child(body))
            .into_any_element()
    }
}

/// The small helpers every toolbar and cell header share.
impl NotebookPane {
    /// A text button (Button size="small"): a role=button row with the
    /// label, gated by the caller's own state.
    fn text_button(
        &mut self,
        id: &'static str,
        label: String,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |pane, _e: &ClickEvent, window, cx| on_click(pane, window, cx)))
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
    }

    /// An icon-only toolbar button with its aria-label (IconButton's title
    /// is the accessible name).
    fn icon_button(
        &mut self,
        id: &'static str,
        label: String,
        disabled: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
            .when(!disabled, |b| {
                b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |pane, _e: &ClickEvent, window, cx| on_click(pane, window, cx)))
            })
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
    }
}

/// Toolbar and cell rendering.
impl NotebookPane {
    /// The toolbar (NotebookEditor.tsx:174-271, role="toolbar").
    fn toolbar(&mut self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        // Resolve every label first: the button builders take `cx`
        // mutably, and `tx` borrows it.
        let tx = i18n::text_catalogs(cx);
        let run_cell_label = tx.tx("Run Cell", &[]);
        let run_all_label = tx.tx("Run All", &[]);
        let debug_label = tx.tx("Debug Cell", &[]);
        let interrupt_label = tx.tx("Interrupt Kernel", &[]);
        let restart_label = tx.tx("Restart Kernel", &[]);
        let interpreter_label = tx.tx("Select Python interpreter", &[]);
        let busy_label = tx.tx("busy", &[]);
        let idle_label = tx.tx("idle", &[]);
        let collapse_all_label = tx.tx("Collapse All Cells", &[]);
        let expand_all_label = tx.tx("Expand All Cells", &[]);
        let undo_label = tx.tx("Undo", &[]);
        let redo_label = tx.tx("Redo", &[]);
        let save_label = tx.tx("Save", &[]);
        let reload_label = tx.tx("Reload Notebook from Disk", &[]);
        let toolbar_label = tx.tx("Notebook toolbar", &[]);
        let _ = tx;
        let kernel_label = if self.running { busy_label } else { idle_label };
        let cells_empty = self.snapshot.as_ref().is_none_or(|s| s.cells.is_empty());
        let has_code = self.snapshot.as_ref().is_some_and(|s| s.cells.iter().any(|c| c.cell_type == "code"));
        let disabled = self.running || self.snapshot.is_none();
        let run_cell = self.text_button("notebook-run-cell", run_cell_label, cx, |pane, _w, cx| {
            if let Some(id) = pane.selected.clone() {
                pane.execute(vec![id], cx);
            }
        });
        let run_all = self.text_button("notebook-run-all", run_all_label, cx, |pane, _w, cx| {
            pane.execute(Vec::new(), cx);
        });
        // Debug Cell (NotebookEditor.tsx:184-191) has no port surface yet:
        // notebook_debug_start exists but the shell has no debug-session
        // wiring for notebook kernels, so the row is inert (REGISTERED-INERT
        // shape: rendered, disabled, gap named).
        let debug_cell = self
            .icon_button("notebook-debug-cell", debug_label, true, cx, |_, _, _| {
                // notebook_debug_start: no notebook debugger surface in the
                // port yet (the debug tool window does not attach to kernel
                // sessions); the row stays disabled until that lands.
            })
            .when(true, |b| b);
        let interrupt = self.icon_button("notebook-interrupt", interrupt_label, !self.running, cx, |pane, _w, cx| {
            pane.simple_op(SimpleNotebookOp::Interrupt, cx)
        });
        let restart =
            self.icon_button("notebook-restart", restart_label, self.snapshot.is_none(), cx, |pane, _w, cx| {
                pane.simple_op(SimpleNotebookOp::Restart, cx)
            });
        // The interpreter select (NotebookEditor.tsx:213-227) lists the
        // detected SDKs and saved Jupyter servers; the port has no picker
        // surface in the toolbar yet, so the row reports the honest state:
        // the project interpreter resolves server-side.
        let interpreter = {
            let typography = IslandsTheme::TYPOGRAPHY;
            Label::new(interpreter_label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint())
        };
        // The kernel status (NotebookEditor.tsx:234-237): busy while
        // running, the finished state otherwise.
        let kernel = {
            let typography = IslandsTheme::TYPOGRAPHY;
            Label::new(kernel_label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_muted())
        };
        let collapse_all =
            self.icon_button("notebook-collapse-all", collapse_all_label, cells_empty, cx, |pane, _w, cx| {
                if let Some(snapshot) = pane.snapshot.clone() {
                    for cell in &snapshot.cells {
                        pane.collapsed.insert(cell.id.clone());
                    }
                }
                cx.notify();
            });
        let expand_all = self.icon_button("notebook-expand-all", expand_all_label, cells_empty, cx, |pane, _w, cx| {
            pane.collapsed.clear();
            cx.notify();
        });
        let can_undo = self.snapshot.as_ref().is_some_and(|s| s.can_undo);
        let can_redo = self.snapshot.as_ref().is_some_and(|s| s.can_redo);
        let undo = self.icon_button("notebook-undo", undo_label, !can_undo, cx, |pane, _w, cx| {
            pane.simple_op(SimpleNotebookOp::Undo, cx)
        });
        let redo = self.icon_button("notebook-redo", redo_label, !can_redo, cx, |pane, _w, cx| {
            pane.simple_op(SimpleNotebookOp::Redo, cx)
        });
        let save = self.icon_button("notebook-save", save_label, self.snapshot.is_none(), cx, |pane, _w, cx| {
            pane.simple_op(SimpleNotebookOp::Save, cx)
        });
        // Reload Notebook from Disk (NotebookEditor.tsx:265-270) opens a
        // confirm dialog in TS; the port has no notebook dialog surface
        // yet, so the row is inert and names the gap.
        let reload = self.icon_button("notebook-reload", reload_label, true, cx, |_, _, _| {
            // notebook_reload exists; the discard-and-reload confirm
            // dialog (Dialog, NotebookEditor.tsx:389-407) has no port
            // surface, so the row stays disabled until it lands.
        });
        let _ = (disabled, has_code);
        div()
            .id("notebook-toolbar")
            .role(Role::Toolbar)
            .aria_label(toolbar_label)
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.one))
            .py(px(spacing.half))
            .border_b_1()
            .border_color(theme.palette.border)
            .child(run_cell)
            .child(debug_cell)
            .child(run_all)
            .child(interrupt)
            .child(restart)
            .child(interpreter)
            .child(kernel)
            .child(div().flex_1())
            .child(collapse_all)
            .child(expand_all)
            .child(undo)
            .child(redo)
            .child(save)
            .child(reload)
    }

    /// The cells list plus the add bar (NotebookEditor.tsx:313-387).
    fn cell_list(
        &mut self,
        snapshot: &NotebookSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        // Resolve every label first: the cell and button renderers take
        // `cx` mutably, and `tx` borrows it.
        let tx = i18n::text_catalogs(cx);
        let add_code_label = tx.tx("Add Code Cell", &[]);
        let add_markdown_label = tx.tx("Add Markdown Cell", &[]);
        let no_cells_label = tx.tx("This notebook has no cells", &[]);
        let _ = tx;
        let disabled = self.running;
        let mut list = div().id("notebook-cells").flex().flex_col().p(px(spacing.two));
        if snapshot.cells.is_empty() {
            // The empty state (NotebookEditor.tsx:320-332).
            let add = self.text_button("notebook-add-first", add_code_label.clone(), cx, |pane, _w, cx| {
                pane.edit(NotebookEdit::InsertCell { after: None, cell_type: "code".into() }, cx)
            });
            list = list
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Label::new(no_cells_label)
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .child(add);
        } else {
            for (index, cell) in snapshot.cells.clone().into_iter().enumerate() {
                list = list.child(self.cell_view(&cell, index, snapshot, window, cx));
            }
        }
        let add_code = self.text_button("notebook-add-code", add_code_label.clone(), cx, |pane, _w, cx| {
            let after = pane.snapshot.as_ref().and_then(|s| s.cells.last().map(|c| c.id.clone())).or(None);
            pane.edit(NotebookEdit::InsertCell { after, cell_type: "code".into() }, cx);
        });
        let add_markdown = self.text_button("notebook-add-markdown", add_markdown_label, cx, |pane, _w, cx| {
            let after = pane.snapshot.as_ref().and_then(|s| s.cells.last().map(|c| c.id.clone())).or(None);
            pane.edit(NotebookEdit::InsertCell { after, cell_type: "markdown".into() }, cx);
        });
        div()
            .id("notebook-cell-list")
            .flex()
            .flex_col()
            .child(list)
            .child(
                div()
                    .id("notebook-add-bar")
                    .flex()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .child(add_code)
                    .child(add_markdown),
            )
            .when(disabled, |b| b.opacity(0.6))
    }

    /// One cell (NotebookCellView, NotebookEditor.tsx:459-609).
    fn cell_view(
        &mut self,
        cell: &NotebookCell,
        index: usize,
        _snapshot: &NotebookSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        // Resolve every label first: the button builders take `cx`
        // mutably, and `tx` borrows it.
        let collapsed = self.collapsed.contains(&cell.id);
        let tx = i18n::text_catalogs(cx);
        let toggle_label = tx.tx(if collapsed { "Expand Cell" } else { "Collapse Cell" }, &[]);
        let run_label = tx.tx("Run Cell", &[]);
        let move_up_label = tx.tx("Move Cell Up", &[]);
        let move_down_label = tx.tx("Move Cell Down", &[]);
        let insert_below_label = tx.tx("Insert Code Cell Below", &[]);
        let delete_label = tx.tx("Delete Cell", &[]);
        let raw_notice_label = tx.tx("Raw or unknown cell; original content is preserved read-only.", &[]);
        let cell_word = tx.tx("Cell", &[]);
        let empty_cell_label = tx.tx("Empty cell", &[]);
        let one_output_label = tx.tx("1 output", &[]);
        let outputs_word = tx.tx("outputs", &[]);
        let one_output_hidden_label = tx.tx("1 output hidden", &[]);
        let outputs_hidden_word = tx.tx("outputs hidden", &[]);
        let outputs_toggle_label =
            tx.tx(if self.hidden_outputs.contains(&cell.id) { "Show Output" } else { "Hide Output" }, &[]);
        // The borrow of `cx` ends here: the button builders below take it
        // mutably.
        let _ = tx;
        let selected = self.selected.as_deref() == Some(cell.id.as_str());
        let cell_id = cell.id.clone();
        let known = matches!(cell.cell_type.as_str(), "code" | "markdown");
        let structural_disabled = self.running;

        let toggle_cell_id = cell_id.clone();
        let header = div()
            .id("notebook-cell-header")
            .flex()
            .items_center()
            .gap(px(spacing.half))
            .child(self.icon_button(
                "notebook-cell-toggle",
                toggle_label,
                structural_disabled,
                cx,
                move |pane, _w, cx| {
                    if !pane.collapsed.remove(&toggle_cell_id) {
                        pane.collapsed.insert(toggle_cell_id.clone());
                    }
                    cx.notify();
                },
            ))
            .child(
                // The execution count (NotebookEditor.tsx:482-484):
                // `[n]` for code, the 1-based index otherwise.
                Label::new(if cell.cell_type == "code" {
                    format!("[{}]", cell.execution_count.map(|n| n.to_string()).unwrap_or_else(|| " ".into()))
                } else {
                    format!("{}", index + 1)
                })
                .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(cell.cell_type.clone())
                    .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                // Run Cell in the header (NotebookEditor.tsx:500-510).
                self.icon_button("notebook-cell-run", run_label, self.running, cx, {
                    let id = cell.id.clone();
                    move |pane, _w, cx| pane.execute(vec![id.clone()], cx)
                }),
            )
            .child(self.icon_button("notebook-cell-move-up", move_up_label, structural_disabled || index == 0, cx, {
                let id = cell.id.clone();
                move |pane, _w, cx| {
                    let before =
                        pane.snapshot.as_ref().and_then(|s| s.cells.get(index.saturating_sub(1))).map(|c| c.id.clone());
                    if let (Some(cell), Some(before)) = (Some(id.clone()), before) {
                        pane.edit(NotebookEdit::MoveCell { cell, before: Some(before) }, cx);
                    }
                }
            }))
            .child(self.icon_button("notebook-cell-move-down", move_down_label, structural_disabled, cx, {
                let id = cell.id.clone();
                let down_index = index + 1;
                move |pane, _w, cx| {
                    let before = pane
                        .snapshot
                        .as_ref()
                        .and_then(|s| s.cells.get(down_index + 1).or_else(|| s.cells.get(down_index)))
                        .map(|c| c.id.clone());
                    pane.edit(NotebookEdit::MoveCell { cell: id.clone(), before }, cx);
                }
            }))
            .child(self.icon_button("notebook-cell-insert-below", insert_below_label, structural_disabled, cx, {
                let id = cell.id.clone();
                move |pane, _w, cx| {
                    pane.edit(NotebookEdit::InsertCell { after: Some(id.clone()), cell_type: "code".into() }, cx);
                }
            }))
            .child(self.icon_button("notebook-cell-delete", delete_label, structural_disabled, cx, {
                let id = cell.id.clone();
                move |pane, _w, cx| pane.edit(NotebookEdit::DeleteCell { cell: id.clone() }, cx)
            }))
            .when(cell.cell_type == "code" && !cell.outputs.is_empty(), |b| {
                let cell_id = cell.id.clone();
                b.child(self.icon_button(
                    "notebook-cell-toggle-outputs",
                    outputs_toggle_label,
                    false,
                    cx,
                    move |pane, _w, cx| {
                        if !pane.hidden_outputs.remove(&cell_id) {
                            pane.hidden_outputs.insert(cell_id.clone());
                        }
                        cx.notify();
                    },
                ))
            });

        let mut section = div()
            .id(gpui_kit::SharedString::from(format!("notebook-cell-{}", cell.id)))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .p(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.control))
            .border_1()
            .border_color(if selected { theme.accent() } else { theme.palette.border })
            .on_click(cx.listener({
                let id = cell.id.clone();
                move |pane, _e: &ClickEvent, _w, cx| {
                    pane.selected = Some(id.clone());
                    cx.notify();
                }
            }))
            .child(header);

        if collapsed {
            // The folded cell (CollapsedCell, NotebookEditor.tsx:612-642):
            // its first non-blank line and its output count.
            let first = cell
                .source
                .lines()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().trim_start_matches('#').trim().to_string())
                .filter(|l| !l.is_empty())
                .unwrap_or(empty_cell_label);
            let outputs = cell.outputs.len();
            section = section.child(
                Label::new(if outputs == 0 {
                    first
                } else if outputs == 1 {
                    format!("{first} - {one_output_label}")
                } else {
                    format!("{first} - {outputs} {outputs_word}")
                })
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                .text_color(theme.ink_secondary()),
            );
        } else if !known {
            // A raw or unknown cell is preserved read-only
            // (NotebookEditor.tsx:571-575).
            section = section
                .child(
                    Label::new(raw_notice_label)
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(cell.source.clone())
                        .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small)),
                );
        } else {
            let source = self.source_of(cell, window, cx);
            let this = cx.entity();
            let subscribe_cell_id = cell_id.clone();
            cx.subscribe(&source, move |_, state: Entity<TextareaState>, _: &InputEvent, cx| {
                let text = state.read(cx).text().to_string();
                this.update(cx, |pane, cx| {
                    let Some(snapshot) = pane.snapshot.clone() else { return };
                    let Some(cell) = snapshot.cells.iter().find(|c| c.id == subscribe_cell_id) else { return };
                    pane.pending.retain(|(id, _)| id != &cell_id);
                    if text != cell.source {
                        pane.pending.push((cell_id.clone(), text));
                    }
                    cx.notify();
                });
            })
            .detach();
            section = section.child(Textarea::new(&source).w_full().h(px(96.)).aria_label(format!(
                "{} {}: {}",
                cell_word,
                index + 1,
                cell.cell_type
            )));
        }

        // The outputs (CellOutputs, OutputView.tsx:126-164): text/plain,
        // images and errors render; other kinds get the honest notice.
        if cell.cell_type == "code" && !cell.outputs.is_empty() && !collapsed {
            if self.hidden_outputs.contains(&cell.id) {
                let count = cell.outputs.len();
                section = section.child(
                    div().id("notebook-cell-outputs-hidden").role(Role::Button).tab_index(0).child(
                        Label::new(if count == 1 {
                            one_output_hidden_label
                        } else {
                            format!("{count} {outputs_hidden_word}")
                        })
                        .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.ink_muted()),
                    ),
                );
            } else {
                for (i, output) in cell.outputs.iter().enumerate() {
                    section = section.child(self.output_view(output, i, cx));
                }
            }
        }
        section.into_any_element()
    }

    /// One output (OutputView.tsx:88-163): the stream/error plain text and
    /// the MIME bundle's text/plain and image arms; the rest report the
    /// preserved data honestly.
    fn output_view(&mut self, output: &serde_json::Value, index: usize, cx: &App) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let kind = output.get("output_type").and_then(|v| v.as_str()).unwrap_or("");
        let text_of = |v: &serde_json::Value| -> String {
            match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Array(parts) => {
                    parts.iter().map(|p| p.as_str().unwrap_or_default()).collect::<String>()
                }
                _ => String::new(),
            }
        };
        let notice = |text: String| {
            Label::new(text)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_muted())
                .into_any_element()
        };
        let frame = div()
            .id(gpui_kit::SharedString::from(format!("notebook-output-{index}")))
            .flex()
            .flex_col()
            .px(px(IslandsTheme::SPACING.two))
            .border_l_2()
            .border_color(theme.palette.border);
        match kind {
            "stream" => {
                let text = text_of(output.get("text").unwrap_or(&serde_json::Value::Null));
                let stderr = output.get("name").and_then(|v| v.as_str()) == Some("stderr");
                frame
                    .child(
                        Label::new(text)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(if stderr { theme.danger() } else { theme.ink() }),
                    )
                    .into_any_element()
            }
            "error" => {
                let text = if let Some(traceback) = output.get("traceback").and_then(|v| v.as_array()) {
                    traceback.iter().map(text_of).collect::<Vec<_>>().join("\n")
                } else {
                    format!(
                        "{}: {}",
                        text_of(output.get("ename").unwrap_or(&serde_json::Value::Null)),
                        text_of(output.get("evalue").unwrap_or(&serde_json::Value::Null))
                    )
                };
                frame
                    .child(
                        Label::new(text)
                            .font_family(typography.font_mono)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    )
                    .into_any_element()
            }
            "display_data" | "execute_result" => {
                let data = output.get("data").cloned().unwrap_or_default();
                let plain = data.get("text/plain").map(text_of).unwrap_or_default();
                if data.get("image/png").is_some()
                    || data.get("image/jpeg").is_some()
                    || data.get("image/svg+xml").is_some()
                {
                    // An image output: the port has no in-element image
                    // decode here yet, so the row reports the image's
                    // MIME kind honestly instead of pretending.
                    frame
                        .child(notice(format!(
                            "{} ({})",
                            tx.tx("Notebook image output", &[]),
                            if data.get("image/png").is_some() { "image/png" } else { "image" }
                        )))
                        .into_any_element()
                } else if !plain.is_empty() {
                    frame
                        .child(
                            Label::new(plain)
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        .into_any_element()
                } else {
                    let kinds =
                        data.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
                    frame
                        .child(notice(format!(
                            "{} {kinds}",
                            tx.tx("Unsupported output MIME type; original data is preserved.", &[])
                        )))
                        .into_any_element()
                }
            }
            _ => frame
                .child(notice(format!("{} {kind}", tx.tx("Unsupported output type; original data is preserved.", &[]))))
                .into_any_element(),
        }
    }

    /// The uncommitted-edits disclosure (NotebookEditor.tsx:283-290): the
    /// summary row opens the sources; Retry Pending Edits re-flushes them.
    fn pending_disclosure(&mut self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        // Resolve the labels first: the retry button takes `cx` mutably.
        let tx = i18n::text_catalogs(cx);
        let pending_title = tx.tx("Uncommitted source edits", &[]);
        let retry_label = tx.tx("Retry Pending Edits", &[]);
        let pending = self.pending.clone();
        let open = self.pending_open;
        let mut col = div().id("notebook-pending").flex().flex_col().gap(px(spacing.half)).child(
            div()
                .id("notebook-pending-summary")
                .role(Role::Button)
                .tab_index(0)
                .on_click(cx.listener(|pane, _e: &ClickEvent, _w, cx| {
                    pane.pending_open = !pane.pending_open;
                    cx.notify();
                }))
                .child(
                    Label::new(pending_title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
        );
        if open {
            for (cell, source) in &pending {
                col = col.child(
                    Label::new(source.clone())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted())
                        .id(gpui_kit::SharedString::from(format!("notebook-pending-{cell}"))),
                );
            }
            col = col.child(self.text_button("notebook-retry-pending", retry_label, cx, |pane, _w, cx| {
                // session.flush re-sends the pending sources; each
                // lands as its own SetSource edit.
                for (cell, source) in pane.pending.clone() {
                    pane.edit(NotebookEdit::SetSource { cell, source }, cx);
                }
                pane.pending.clear();
                cx.notify();
            }));
        }
        col.into_any_element()
    }
}

// ---------------------------------------------------------------------------
// Convert to Python File / Convert to Jupyter Notebook (convert.ts, script.ts)
// ---------------------------------------------------------------------------

fn commented(text: &str) -> String {
    text.split('\n')
        .map(|line| if line.is_empty() { "#".into() } else { format!("# {line}") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// codeCell (script.ts:23-29): a cell magic comments the whole cell, a
/// line a plain python can't run (magics, shell escapes, help) is commented.
fn code_cell(source: &str) -> String {
    if source.trim_start().starts_with("%%") {
        return commented(source);
    }
    source
        .split('\n')
        .map(|line| {
            if line.starts_with('%') || line.starts_with('!') || line.starts_with('?') {
                format!("# {line}")
            } else {
                line.into()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn notebook_to_script(cells: &[SnapshotCell]) -> String {
    let parts: Vec<String> = cells
        .iter()
        .map(|(cell_type, source)| {
            let source = source.replace("\r\n", "\n");
            let source = source.trim_end_matches('\n');
            if cell_type == "code" {
                return if source.is_empty() { "# %%".into() } else { format!("# %%\n{}", code_cell(source)) };
            }
            let kind = if cell_type == "markdown" { "markdown" } else { "raw" };
            if source.is_empty() { format!("# %% [{kind}]") } else { format!("# %% [{kind}]\n{}", commented(source)) }
        })
        .collect();
    if parts.is_empty() { String::new() } else { format!("{}\n", parts.join("\n\n")) }
}

fn uncommented(lines: Vec<&str>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| {
            if let Some(rest) = line.strip_prefix("# ") {
                rest.into()
            } else if line == "#" {
                String::new()
            } else {
                line.into()
            }
        })
        .collect()
}

fn trim_blank(lines: &[String]) -> String {
    let start = lines.iter().position(|l| !l.trim().is_empty());
    let end = lines.iter().rposition(|l| !l.trim().is_empty());
    match (start, end) {
        (Some(s), Some(e)) => lines[s..=e].join("\n"),
        _ => String::new(),
    }
}

pub fn script_to_cells(text: &str) -> Vec<SnapshotCell> {
    let mut cells = Vec::new();
    let mut kind = "code".to_string();
    let mut lines: Vec<&str> = Vec::new();
    let mut marked = false;
    // The `# %%` marker line, its bracketed kind when present (MARKER, script.ts:4).
    let flush = |kind: &mut String, lines: &mut Vec<&str>, marked: &mut bool, cells: &mut Vec<SnapshotCell>| {
        let body: Vec<String> = if *kind == "code" {
            lines.iter().map(|l| l.to_string()).collect()
        } else {
            uncommented(std::mem::take(lines))
        };
        let source = trim_blank(&body);
        if *marked || !source.is_empty() {
            cells.push((kind.clone(), source));
        }
        *marked = true;
    };
    let normalized = text.replace("\r\n", "\n");
    for line in normalized.split('\n') {
        let marker = line
            .strip_prefix("#")
            .and_then(|rest| rest.strip_prefix(" %%").or_else(|| (rest.starts_with("%%")).then(|| &rest[1..])))
            .map(str::trim);
        let Some(rest) = marker else {
            lines.push(line);
            continue;
        };
        flush(&mut kind, &mut lines, &mut marked, &mut cells);
        // script.ts:59: the marker branch resets the buffer after flushing.
        lines.clear();
        let rest = rest.to_lowercase();
        let lower = rest.trim_start_matches('[');
        kind = if lower.starts_with("markdown") || lower.starts_with("md") {
            "markdown".into()
        } else if lower.starts_with("raw") {
            "raw".into()
        } else {
            "code".into()
        };
    }
    flush(&mut kind, &mut lines, &mut marked, &mut cells);
    cells
}

fn source_lines(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.split('\n').collect();
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| if i < lines.len() - 1 { format!("{line}\n") } else { (*line).into() })
        .collect()
}

pub fn script_to_notebook(text: &str) -> String {
    let cells: Vec<serde_json::Value> = script_to_cells(text)
        .into_iter()
        .map(|(cell_type, source)| {
            let mut cell = serde_json::json!({
                "cell_type": cell_type,
                "id": format!("cell-{}", uuid::Uuid::new_v4()),
                "metadata": {},
                "source": source_lines(&source),
            });
            if cell_type == "code" {
                cell["execution_count"] = serde_json::Value::Null;
                cell["outputs"] = serde_json::json!([]);
            }
            cell
        })
        .collect();
    serde_json::json!({
        "cells": cells,
        "metadata": {
            "kernelspec": { "display_name": "Python 3", "language": "python", "name": "python3" },
            "language_info": { "name": "python" },
        },
        "nbformat": 4,
        "nbformat_minor": 5,
    })
    .to_string()
        + "\n"
}

/// Cells of an `.ipynb` file's text; Err unless it is nbformat 4
/// (notebookCells, script.ts:107).
pub fn notebook_cells_of(text: &str) -> Result<Vec<SnapshotCell>, String> {
    const ONLY_NBFORMAT_4: &str = "Only nbformat 4 notebooks can be converted";
    let root: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if root.get("nbformat").and_then(|v| v.as_u64()) != Some(4) {
        return Err(ONLY_NBFORMAT_4.into());
    }
    let Some(cells) = root.get("cells").and_then(|v| v.as_array()) else {
        return Err(ONLY_NBFORMAT_4.into());
    };
    Ok(cells
        .iter()
        .map(|cell| {
            let cell_type = cell.get("cell_type").and_then(|v| v.as_str()).unwrap_or("raw").to_string();
            let source = match cell.get("source") {
                Some(serde_json::Value::Array(lines)) => {
                    lines.iter().map(|l| l.as_str().unwrap_or_default()).collect::<String>()
                }
                Some(serde_json::Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            (cell_type, source)
        })
        .collect())
}

// ---------------------------------------------------------------------------
// The Jupyter Variables tool window
// ---------------------------------------------------------------------------

/// The pane: the variables of the notebook the editor last showed
/// (VariablesView.tsx:15-26), with the same four empty states.
pub struct JupyterVariablesPane {
    theme: IslandsTheme,
    focus_handle: FocusHandle,
    host: Arc<ide_host::Host>,
    /// The notebook the editor pane reported active (main.rs owns the
    /// cross-surface hop; this pane never guesses).
    notebook: Option<(String, PathBuf)>,
    rows: Option<Result<Vec<ide_host::notebook::NotebookVariable>, String>>,
    error: Option<String>,
}

/// What the editor pane tells the variables window.
#[derive(Clone, Debug)]
pub enum JupyterVariablesTarget {
    /// The active notebook, with the id notebook_open returned.
    Notebook { id: String, path: PathBuf },
    /// No notebook tab active: the empty state.
    None,
}

pub fn jupyter_variables_pane(window: &mut Window, cx: &mut App) -> Entity<JupyterVariablesPane> {
    cx.new(|cx| JupyterVariablesPane::new(window, cx))
}

impl JupyterVariablesPane {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            focus_handle: cx.focus_handle(),
            host: ipc::host(cx),
            notebook: None,
            rows: None,
            error: None,
        }
    }

    /// The pane's root focus handle.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    /// The active notebook changed (the editor pane's open/close). `idle`
    /// is the editor's settled state; a busy kernel keeps the last list
    /// (VariablesView.tsx:46-48).
    pub fn set_target(&mut self, target: JupyterVariablesTarget, idle: bool, cx: &mut Context<Self>) {
        let (id, path) = match target {
            JupyterVariablesTarget::Notebook { id, path } => (id, path),
            JupyterVariablesTarget::None => {
                self.notebook = None;
                self.rows = None;
                self.error = None;
                cx.notify();
                return;
            }
        };
        let changed = self.notebook.as_ref().is_none_or(|(old, _)| *old != id);
        self.notebook = Some((id, path));
        if !changed || !idle {
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let id = self.notebook.as_ref().map(|(id, _)| id.clone()).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(
                    async move { ide_host::ops::notebook::notebook_variables(&host, WindowRegistry::MAIN, id).await },
                )
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update(cx, |pane, cx| {
                match result {
                    Ok(rows) => {
                        pane.rows = rows.map(Ok);
                        pane.error = None;
                    }
                    Err(error) => pane.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn empty_state(&mut self, title: &str, cx: &App) -> gpui_kit::AnyElement {
        let typography = IslandsTheme::TYPOGRAPHY;
        Label::new(i18n::text_catalogs(cx).tx(title, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(self.theme.ink_muted())
            .into_any_element()
    }
}

impl Render for JupyterVariablesPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let body = if self.notebook.is_none() {
            self.empty_state("No notebook open", cx)
        } else if let Some(error) = &self.error {
            // Could not read the variables (VariablesView.tsx:62-67): the
            // error message under the title.
            div()
                .id("jupyter-variables-error")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(tx.tx("Could not read the variables", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink_muted()),
                )
                .child(
                    Label::new(error.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                )
                .into_any_element()
        } else {
            match &self.rows {
                None => self.empty_state("No kernel running", cx),
                Some(Ok(rows)) if rows.is_empty() => self.empty_state("No variables", cx),
                Some(Ok(rows)) => {
                    let mut list = div()
                        .id("jupyter-variables-list")
                        .role(Role::List)
                        .aria_label(tx.tx("Jupyter variables", &[]))
                        .flex()
                        .flex_col()
                        .p(px(spacing.one));
                    for row in rows {
                        list = list.child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("jupyter-variable-{}", row.name)))
                                .role(Role::ListItem)
                                .flex()
                                .items_center()
                                .gap(px(spacing.one))
                                .h(px(24.0))
                                .child(
                                    Label::new(row.name.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink()),
                                )
                                .child(
                                    Label::new(row.type_name.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_faint()),
                                )
                                .child(
                                    Label::new(row.value.clone())
                                        .font_family(typography.font_mono)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary())
                                        .truncate(),
                                ),
                        );
                    }
                    list.into_any_element()
                }
                Some(Err(_)) => self.empty_state("No kernel running", cx),
            }
        };
        div()
            .id("jupyter-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod convert_tests {
    use super::*;

    #[test]
    fn notebook_to_script_marks_cells() {
        let cells = vec![("code".into(), "print(1)\n".into()), ("markdown".into(), "Title\n".into())];
        assert_eq!(notebook_to_script(&cells), "# %%\nprint(1)\n\n# %% [markdown]\n# Title\n");
    }

    #[test]
    fn notebook_to_script_comments_ipython_lines() {
        let cells = vec![("code".into(), "%matplotlib inline\n!ls".into())];
        assert_eq!(notebook_to_script(&cells), "# %%\n# %matplotlib inline\n# !ls\n");
    }

    #[test]
    fn script_round_trip() {
        // script.test.ts:33-38: reads the cells notebookToScript writes.
        let cells = vec![("code".into(), "print(1)".into()), ("markdown".into(), "Hello".into())];
        assert_eq!(script_to_cells(&notebook_to_script(&cells)), cells);
    }

    #[test]
    fn script_to_notebook_is_nbformat4() {
        let notebook: serde_json::Value = serde_json::from_str(&script_to_notebook("print(1)")).unwrap();
        assert_eq!(notebook["nbformat"], 4);
        let cell = &notebook["cells"][0];
        assert_eq!(cell["cell_type"], "code");
        assert_eq!(cell["source"][0], "print(1)");
        assert!(cell["outputs"].is_array());
    }

    #[test]
    fn notebook_cells_of_rejects_other_formats() {
        let text = "{\"nbformat\": 3, \"cells\": []}";
        assert!(notebook_cells_of(text).is_err());
        let text = "{\"nbformat\": 4, \"cells\": [{\"cell_type\": \"markdown\", \"source\": [\"Hi\", \" there\"]}]}";
        assert_eq!(notebook_cells_of(text).unwrap()[0], ("markdown".into(), "Hi there".into()));
    }
}
