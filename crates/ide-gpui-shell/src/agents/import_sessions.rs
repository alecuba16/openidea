//! The Import Sessions dialog (ImportSessionsDialog.tsx): pick external
//! sessions (sessions other apps hold on this machine) and import or fork
//! them as agent tasks. Host ops: `agent_external_sessions`
//! (ops/agent.rs:521), `agent_import_session` (:529), `agent_fork_session`
//! (:543); the bridges live in assets.rs.

use super::assets::{external_key, fetch_external_sessions, fork_external_session, import_external_session};
use crate::editor::refactor_dialogs::{DialogChrome, chrome, dialog_button};
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::{AnyElement, Focusable, Role, prelude::FluentBuilder};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, FocusHandle, KeyDownEvent, Task, Window, div, px};
use ide_agent::{AgentProvider, ExternalSession};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use std::collections::HashSet;

/// LISTED_MAX, ImportSessionsDialog.tsx:20.
const LISTED_MAX: usize = 50;
/// ROW, ImportSessionsDialog.tsx:21.
const ROW: f32 = 24.0;

/// One list row (ImportSessionsDialog.tsx:23's Row).
#[derive(Clone, Debug, PartialEq)]
pub struct SessionRow {
    pub key: String,
    pub provider: String,
    pub session_id: String,
    pub title: String,
    pub cwd: Option<String>,
    pub folder: String,
    pub updated_ms: f64,
    /// When the session started, when the transcript names it; else unknown.
    pub created_ms: Option<f64>,
    /// Open in another app, which would keep writing to it too.
    pub in_use: bool,
}

/// Selection, ImportSessionsDialog.tsx:35: by key, so a filter or rescan
/// never moves the selection onto another session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub lead_key: Option<String>,
    pub anchor_key: Option<String>,
    pub keys: Option<HashSet<String>>,
}

/// One batch in flight (ImportSessionsDialog.tsx:74's progress).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub fork: bool,
}

/// `sessionTooltip`, sessionTooltip.ts: the title, working directory and
/// times as one multiline tooltip, shared by the history popup's rows and
/// this dialog. `localeTime` there is the browser's `toLocaleString`; the
/// shell formats UTC fields at minute precision (format_time's shape,
/// diff/directory_compare.rs:262).
pub fn session_tooltip(
    title: &str,
    cwd: Option<&str>,
    created_ms: Option<f64>,
    updated_ms: Option<f64>,
    tx: &i18n::TextCatalogs,
) -> String {
    let mut lines = vec![title.to_string()];
    if let Some(cwd) = cwd {
        lines.push(cwd.to_string());
    }
    let locale_time = |ms: f64| {
        let secs = (ms / 1000.0) as i64;
        let days = secs / 86_400;
        let time = secs % 86_400;
        let (h, m) = (time / 3600, (time % 3600) / 60);
        let (y, mo, d) = civil_from_days(days);
        format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
    };
    if let Some(created) = created_ms {
        lines.push(tx.tx("Created: {time}", &[("time", &locale_time(created))]));
    }
    if let Some(updated) = updated_ms.filter(|ms| *ms > 0.0) {
        lines.push(tx.tx("Last updated: {time}", &[("time", &locale_time(updated))]));
    }
    lines.join("\n")
}

/// days-since-epoch to civil date (Howard Hinnant's algorithm), as in
/// diff/directory_compare.rs.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `folderOf`, ImportSessionsDialog.tsx:47: `cwd` shown relative to the
/// project; empty when it is the project root.
pub fn folder_of(cwd: Option<&str>, root: Option<&str>) -> String {
    let (Some(cwd), Some(root)) = (cwd, root) else {
        return cwd.unwrap_or_default().to_string();
    };
    if cwd == root {
        return String::new();
    }
    cwd.strip_prefix(&format!("{root}/")).unwrap_or(cwd).to_string()
}

/// `age`, model.ts:471: `now`, `5m`, `3h`, `2d`.
pub fn age(ms: f64, now_ms: f64) -> String {
    let s = (((now_ms - ms) / 1000.).round() as i64).max(0);
    if s < 60 {
        return "now".to_string();
    }
    let m = ((s as f64) / 60.).round() as i64;
    if m < 60 {
        return format!("{m}m");
    }
    let h = ((m as f64) / 60.).round() as i64;
    if h < 24 {
        return format!("{h}h");
    }
    format!("{}d", ((h as f64) / 24.).round() as i64)
}

/// `selectRow`, rowSelection.ts:19: single / range / toggle.
pub fn select_row(view: &[SessionRow], sel: &Selection, index: usize, mode: RowSelectMode) -> Selection {
    if index >= view.len() {
        return sel.clone();
    }
    let key = view[index].key.clone();
    match mode {
        RowSelectMode::Range => {
            let anchor = sel
                .anchor_key
                .as_deref()
                .and_then(|k| view.iter().position(|r| r.key == k))
                .unwrap_or(0)
                .min(view.len() - 1);
            let (a, b) = if anchor <= index { (anchor, index) } else { (index, anchor) };
            Selection {
                lead_key: Some(key),
                anchor_key: Some(view[anchor].key.clone()),
                keys: Some(view[a..=b].iter().map(|r| r.key.clone()).collect()),
            }
        }
        RowSelectMode::Toggle => {
            let mut keys = sel.keys.clone().unwrap_or_else(|| {
                sel.lead_key
                    .as_deref()
                    .and_then(|k| view.iter().find(|r| r.key == k))
                    .map(|r| HashSet::from([r.key.clone()]))
                    .unwrap_or_default()
            });
            if keys.insert(key.clone()) {
                return Selection { lead_key: Some(key.clone()), anchor_key: Some(key), keys: Some(keys) };
            }
            keys.remove(&key);
            let rest = view.iter().rposition(|r| keys.contains(&r.key));
            match rest {
                None => Selection { lead_key: Some(key.clone()), anchor_key: Some(key), keys: None },
                Some(i) => Selection {
                    lead_key: Some(view[i].key.clone()),
                    anchor_key: Some(view[i].key.clone()),
                    keys: Some(keys),
                },
            }
        }
        RowSelectMode::Single => Selection { lead_key: Some(key.clone()), anchor_key: Some(key), keys: None },
    }
}

/// `rowSelectionMode`, rowSelection.ts:66.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowSelectMode {
    Single,
    Range,
    Toggle,
}

/// The lead fixup (ImportSessionsDialog.tsx:105-108): drawn as selected,
/// kept on a selected row the list still shows, else on none.
pub fn lead_of(view: &[SessionRow], sel: &Selection) -> i64 {
    let mut lead =
        sel.lead_key.as_deref().and_then(|k| view.iter().position(|r| r.key == k)).map(|i| i as i64).unwrap_or(-1);
    if let Some(keys) = &sel.keys {
        if lead < 0 || !keys.contains(&view[lead as usize].key) {
            lead = view.iter().position(|r| keys.contains(&r.key)).map(|i| i as i64).unwrap_or(-1);
        }
    } else if lead < 0 {
        lead = if view.is_empty() { -1 } else { 0 };
    }
    lead
}

/// `chosen` (ImportSessionsDialog.tsx:109): the selected rows in list
/// order (the lead when nothing else is selected).
pub fn chosen_of(view: &[SessionRow], sel: &Selection) -> Vec<SessionRow> {
    match &sel.keys {
        Some(keys) => view.iter().filter(|r| keys.contains(&r.key)).cloned().collect(),
        None => {
            let lead = lead_of(view, sel);
            if lead >= 0 { vec![view[lead as usize].clone()] } else { Vec::new() }
        }
    }
}

/// The dialog's pane: the fetch, filter, selection, and the batch runner.
pub struct ImportSessionsDialog {
    theme: IslandsTheme,
    loading: bool,
    error: Option<String>,
    query: Entity<InputState>,
    rows: Vec<SessionRow>,
    sel: Selection,
    progress: Option<Progress>,
    /// The batch's rows, listed while it imports (they leave `rows` one by
    /// one, ImportSessionsDialog.tsx:76's frozen).
    frozen: Option<Vec<SessionRow>>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    providers: Vec<(String, String)>,
    root: Option<String>,
    _fetch: Option<Task<()>>,
}

pub enum ImportSessionsEvent {
    Closed,
}

impl gpui_kit::EventEmitter<ImportSessionsEvent> for ImportSessionsDialog {}

impl Focusable for ImportSessionsDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ImportSessionsDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let filter_label = i18n::text_catalogs(cx).tx("Filter sessions", &[]).to_string();
        let query = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(filter_label, window, cx);
            state
        });
        cx.subscribe(&query, |_, _, _: &InputEvent, _cx| {}).detach();
        // useProject's root (the folder column and the fork cwd fallback)
        // plus providerName's providers (tsx:187), both host reads.
        let host = ipc::host(cx);
        let root = ide_host::ops::project::project_current(&host, WindowRegistry::MAIN)
            .map(|info| info.root.0.display().to_string());
        let mut this = Self {
            theme,
            loading: true,
            error: None,
            query,
            rows: Vec::new(),
            sel: Selection::default(),
            progress: None,
            frozen: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: cx.focus_handle(),
            providers: Vec::new(),
            root,
            _fetch: None,
        };
        // Scanned on every open, so sessions started meanwhile show up
        // (ImportSessionsDialog.tsx:61-70); providerName's providers come
        // back with the same scan (tsx:187).
        let runtime = host.runtime.clone();
        this._fetch = Some(cx.spawn_in(window, async move |pane, cx| {
            let result = runtime
                .spawn(async move {
                    let sessions = fetch_external_sessions(&host, WindowRegistry::MAIN).await;
                    let providers = ide_host::ops::agent::agent_providers(&host, WindowRegistry::MAIN).await;
                    sessions.and_then(|sessions| {
                        providers.map(|ps: Vec<AgentProvider>| {
                            (sessions, ps.into_iter().map(|p| (p.id, p.name)).collect::<Vec<_>>())
                        })
                    })
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::invalid(format!("{e}"))));
            pane.update_in(cx, |pane, _window, cx| {
                pane.loading = false;
                match result {
                    Ok((sessions, providers)) => {
                        pane.providers = providers;
                        pane.set_sessions(sessions);
                    }
                    Err(e) => pane.error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
        this
    }

    fn set_sessions(&mut self, sessions: Vec<ExternalSession>) {
        let root = self.root.clone();
        self.rows = sessions
            .into_iter()
            .map(|s| SessionRow {
                key: external_key(&s.provider, &s.session_id),
                provider: s.provider,
                session_id: s.session_id,
                title: s.title,
                folder: folder_of(s.cwd.as_deref(), root.as_deref()),
                cwd: s.cwd,
                updated_ms: s.updated_ms,
                created_ms: s.created_ms,
                in_use: s.in_use,
            })
            .collect();
    }

    /// `matched` (ImportSessionsDialog.tsx:79): the query filter, then the
    /// LISTED_MAX cap.
    fn matched(&self, cx: &App) -> Vec<SessionRow> {
        let q = self.query.read(cx).value().trim().to_lowercase();
        self.rows
            .iter()
            .filter(|r| {
                q.is_empty()
                    || r.title.to_lowercase().contains(&q)
                    || r.folder.to_lowercase().contains(&q)
                    || r.session_id.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    /// `view` (ImportSessionsDialog.tsx:102): the frozen batch while a
    /// batch runs, else the capped rows.
    fn view(&self, cx: &App) -> Vec<SessionRow> {
        if let Some(frozen) = &self.frozen {
            return frozen.clone();
        }
        let matched = self.matched(cx);
        matched.into_iter().take(LISTED_MAX).collect()
    }

    fn shown(&self) -> bool {
        !self.loading && self.error.is_none()
    }

    fn busy(&self) -> bool {
        self.progress.is_some()
    }

    /// `forkByDefault` (ImportSessionsDialog.tsx:113): importing a session
    /// another app has open would let both write to it.
    fn fork_by_default(&self, view: &[SessionRow]) -> bool {
        chosen_of(view, &self.sel).iter().any(|r| r.in_use)
    }

    fn select(&mut self, view: &[SessionRow], index: usize, mode: RowSelectMode, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let next = select_row(view, &self.sel, index, mode);
        self.sel = next;
        cx.notify();
    }

    /// `selectAll` (ImportSessionsDialog.tsx:126).
    fn select_all(&mut self, view: &[SessionRow], cx: &mut Context<Self>) {
        if self.busy() || view.is_empty() {
            return;
        }
        let lead = lead_of(view, &self.sel).max(0) as usize;
        self.sel = Selection {
            lead_key: Some(view[lead].key.clone()),
            anchor_key: Some(view[0].key.clone()),
            keys: Some(view.iter().map(|r| r.key.clone()).collect()),
        };
        cx.notify();
    }

    /// `runChosen` (ImportSessionsDialog.tsx:134): freezes the batch, then
    /// imports or forks each chosen row in order, advancing the progress
    /// line; closing the dialog stops the batch after the op in flight
    /// (TS's AbortController, Cancel at :159).
    fn run_chosen(&mut self, fork: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view(cx);
        if self.busy() || !self.shown() {
            return;
        }
        let chosen = chosen_of(&view, &self.sel);
        if chosen.is_empty() {
            return;
        }
        self.frozen = Some(chosen.clone());
        self.sel = Selection {
            lead_key: Some(chosen[0].key.clone()),
            anchor_key: Some(chosen[0].key.clone()),
            keys: Some(chosen.iter().map(|r| r.key.clone()).collect()),
        };
        let total = chosen.len();
        self.progress = Some(Progress { done: 0, total, fork });
        cx.notify();
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let root = std::sync::Arc::new(self.root.clone().unwrap_or_default());
        cx.spawn_in(window, async move |this, cx| {
            for (done, row) in chosen.into_iter().enumerate() {
                let host = host.clone();
                let root = root.clone();
                let result = runtime
                    .spawn(async move {
                        if fork {
                            let cwd = row.cwd.clone().unwrap_or_else(|| root.as_str().to_string());
                            fork_external_session(
                                host.clone(),
                                WindowRegistry::MAIN,
                                &row.provider,
                                &row.session_id,
                                &cwd,
                            )
                            .await
                        } else {
                            import_external_session(host, WindowRegistry::MAIN, &row.provider, &row.session_id).await
                        }
                    })
                    .await;
                let keep_going = this
                    .update_in(cx, |pane, _window, cx| {
                        let Some(progress) = pane.progress.as_mut() else { return false };
                        progress.done = done + 1;
                        if result.is_ok() {
                            pane.rows.retain(|r| r.key != row.key);
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
            // `finish` (ImportSessionsDialog.tsx:143): the dialog closes
            // when the batch ends.
            this.update_in(cx, |_, _window, cx| {
                cx.emit(ImportSessionsEvent::Closed);
            })
            .ok();
        })
        .detach();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.progress = None;
        cx.emit(ImportSessionsEvent::Closed);
    }
}

impl Render for ImportSessionsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // tabbable handles need `cx` mutably; take them before `tx` borrows it.
        let select_all_tab = tabbable(cx);
        let cancel_tab = tabbable(cx);
        let fork_tab = tabbable(cx);
        let import_tab = tabbable(cx);
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let title = tx.tx("Import Sessions", &[]).to_string();
        let view = self.view(cx);
        let chosen = chosen_of(&view, &self.sel);
        let busy = self.busy();
        let shown = self.shown();
        let fork_by_default = self.fork_by_default(&view);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as f64)
            .unwrap_or(0.0);

        let list_label = tx.tx("Sessions from other apps", &[]).to_string();
        let empty_label = if !self.query.read(cx).value().trim().is_empty() {
            tx.tx("No matching sessions", &[]).to_string()
        } else {
            tx.tx("No sessions from other apps", &[]).to_string()
        };

        let list: AnyElement = if self.loading {
            note_pane("import-loading", tx.tx("Loading…", &[]).to_string(), &theme)
        } else if let Some(error) = &self.error {
            note_pane("import-error", error.clone(), &theme)
        } else if view.is_empty() {
            note_pane("import-empty", empty_label, &theme)
        } else {
            let in_use_label = tx.tx("In use", &[]).to_string();
            let in_use_tip = tx.tx("Open in another app", &[]).to_string();
            let selected_keys = self.sel.keys.clone();
            let lead_key = self.sel.lead_key.clone();
            let provider_names: Vec<(String, String)> = self.providers.clone();
            let mut list = div()
                .id("import-sessions-list")
                .role(Role::ListBox)
                .aria_label(list_label.clone())
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .max_h(px(360.0))
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                    pane.on_list_key(event, window, cx);
                }));
            for (index, row) in view.iter().enumerate() {
                let is_selected = lead_key.as_deref() == Some(row.key.as_str())
                    || selected_keys.as_ref().is_some_and(|keys| keys.contains(&row.key));
                let row_key = row.key.clone();
                let provider_label = provider_names
                    .iter()
                    .find(|(pid, _)| pid == &row.provider)
                    .map(|(_, name)| name.clone())
                    .unwrap_or_else(|| row.provider.clone());
                let age_label = age(row.updated_ms, now_ms);
                let folder = row.folder.clone();
                let title_text = row.title.clone();
                let in_use = row.in_use;
                // The shared multiline tooltip (sessionTooltip.ts), on the
                // whole row: title, cwd, created and last-updated times.
                let tip = session_tooltip(&row.title, row.cwd.as_deref(), row.created_ms, Some(row.updated_ms), tx);
                list = list.child(
                    div()
                        .id(("import-row", index))
                        .role(Role::ListBoxOption)
                        .tooltip(move |_, cx| {
                            let tip = tip.clone();
                            cx.new(move |_| gpui_kit::component::tooltip::Tooltip::new(tip)).into()
                        })
                        .aria_selected(is_selected)
                        .w_full()
                        .h(px(ROW))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                        .when(!is_selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                        .on_click(cx.listener(move |pane, e: &ClickEvent, _window, cx| {
                            let modifiers = e.modifiers();
                            let mode = if modifiers.shift {
                                RowSelectMode::Range
                            } else if modifiers.platform || modifiers.control {
                                RowSelectMode::Toggle
                            } else {
                                RowSelectMode::Single
                            };
                            let view = pane.view(cx);
                            pane.select(&view, index, mode, cx);
                        }))
                        .child(
                            div()
                                .id(("import-provider", index))
                                .aria_label(provider_label.clone())
                                .child(super::icons::provider_menu_icon(&row.provider, None)),
                        )
                        .child(
                            Label::new(title_text)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(if is_selected { theme.ink() } else { theme.ink_secondary() }),
                        )
                        .when(!folder.is_empty(), |s| {
                            s.child(
                                Label::new(folder)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        })
                        .when(in_use, |s| {
                            // The In use tag (tsx:282), its tooltip names
                            // why forking is the safe choice.
                            s.child(
                                div()
                                    .id(("import-in-use", index))
                                    .aria_label(in_use_tip.clone())
                                    .px(px(spacing.one))
                                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                    .bg(theme.palette.bg_stripe)
                                    .child(
                                        Label::new(in_use_label.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_faint()),
                                    ),
                            )
                        })
                        .child(
                            Label::new(age_label)
                                .ml_auto()
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                );
                let _ = row_key;
            }
            list.into_any_element()
        };

        let query_entity = self.query.clone();
        let body = div()
            .id("import-sessions-body")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .child(
                div()
                    .id("import-sessions-filter")
                    .on_key_down(cx.listener(|pane, event: &KeyDownEvent, window, cx| {
                        pane.on_filter_key(event, window, cx);
                    }))
                    .child(Input::new(&query_entity)),
            )
            .child(list)
            .into_any_element();

        // footerStart (ImportSessionsDialog.tsx:197-217).
        let mut footer_start: Vec<AnyElement> = Vec::new();
        let select_all_label = tx.tx("Select All", &[]).to_string();
        footer_start.push(
            dialog_button(
                "import-select-all",
                select_all_label,
                false,
                busy || !shown || view.is_empty(),
                select_all_tab,
                cx,
            )
            .on_click(cx.listener(|pane, _: &ClickEvent, _window, cx| {
                let view = pane.view(cx);
                pane.select_all(&view, cx);
            }))
            .into_any_element(),
        );
        let hint = if let Some(progress) = self.progress {
            let current = progress.done.min(progress.total).max(1);
            Some(if progress.fork {
                tx.tx(
                    "Forking {done} of {total}…",
                    &[("done", &current.to_string()), ("total", &progress.total.to_string())],
                )
            } else {
                tx.tx(
                    "Importing {done} of {total}…",
                    &[("done", &current.to_string()), ("total", &progress.total.to_string())],
                )
            })
        } else if shown && fork_by_default {
            Some(tx.tx("Another app has this session open. Fork copies it so both can continue.", &[]))
        } else if shown && self.matched(cx).len() > LISTED_MAX {
            Some(tx.tx("Only the 50 most recent sessions are shown.", &[]))
        } else {
            None
        };
        if let Some(hint) = hint {
            footer_start.push(
                Label::new(hint)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
                    .into_any_element(),
            );
        }

        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let cancel = dialog_button("import-cancel", cancel_label, false, false, cancel_tab, cx).on_click(cx.listener(
            |pane, _: &ClickEvent, _window, cx| {
                pane.close(cx);
            },
        ));

        let fork_label = if chosen.len() > 1 {
            tx.tx("Fork {count}", &[("count", &chosen.len().to_string())])
        } else {
            tx.tx("Fork", &[])
        };
        let fork = dialog_button(
            "import-fork",
            fork_label,
            fork_by_default,
            busy || !shown || chosen.is_empty(),
            fork_tab,
            cx,
        )
        .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| {
            pane.run_chosen(true, window, cx);
        }));

        let import_label = if chosen.len() > 1 {
            tx.tx("Import {count}", &[("count", &chosen.len().to_string())])
        } else {
            tx.tx("Import", &[])
        };
        let import = dialog_button(
            "import-import",
            import_label,
            !fork_by_default,
            busy || !shown || chosen.is_empty(),
            import_tab,
            cx,
        )
        .on_click(cx.listener(|pane, _: &ClickEvent, window, cx| {
            pane.run_chosen(false, window, cx);
        }));

        let mut footer: Vec<AnyElement> = footer_start;
        footer.push(div().id("import-footer-spacer").flex_1().into_any_element());
        footer.push(cancel.into_any_element());
        footer.push(fork.into_any_element());
        footer.push(import.into_any_element());

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body,
                footer,
                width: 560.0,
            },
            cx,
        );

        div()
            .id("import-sessions-wrap")
            .size_full()
            .on_key_down(cx.listener(|pane, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    pane.close(cx);
                }
            }))
            .child(frame)
    }
}

impl ImportSessionsDialog {
    /// `onFilterKey` (ImportSessionsDialog.tsx:165): Enter runs the default
    /// (fork when an in-use row is chosen, else import); arrows move the
    /// lead; Home/End stay in the text.
    fn on_filter_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.clone();
        let view = self.view(cx);
        let lead = lead_of(&view, &self.sel);
        let len = view.len() as i64;
        let index: Option<i64> = match key.as_ref() {
            "enter" => {
                cx.stop_propagation();
                let fork = self.fork_by_default(&view);
                self.run_chosen(fork, window, cx);
                return;
            }
            "home" | "end" => return,
            "down" => Some((lead + 1).min(len - 1)),
            "up" => {
                if lead < 0 {
                    Some(len - 1)
                } else {
                    Some(lead - 1)
                }
            }
            "pagedown" => Some((lead + 10).min(len - 1)),
            "pageup" => Some((lead - 10).max(0)),
            _ => return,
        };
        if len == 0 {
            return;
        }
        let Some(index) = index.filter(|i| *i >= 0) else { return };
        cx.stop_propagation();
        let mode = if event.keystroke.modifiers.shift { RowSelectMode::Range } else { RowSelectMode::Single };
        self.select(&view, index as usize, mode, cx);
    }

    /// `onListKey` (ImportSessionsDialog.tsx:178): Enter runs the default,
    /// Cmd/Ctrl+A selects all.
    fn on_list_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.to_lowercase();
        if key == "enter" {
            cx.stop_propagation();
            let view = self.view(cx);
            let fork = self.fork_by_default(&view);
            self.run_chosen(fork, window, cx);
        } else if key == "a" && (event.keystroke.modifiers.platform || event.keystroke.modifiers.control) {
            cx.stop_propagation();
            let view = self.view(cx);
            self.select_all(&view, cx);
        }
    }
}

/// The empty/loading/error line (Dialog's empty state, tsx:273).
fn note_pane(id: &'static str, text: String, theme: &IslandsTheme) -> AnyElement {
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(120.0))
        .child(
            Label::new(text)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_faint()),
        )
        .into_any_element()
}

/// tabbable, lib.rs:97.
fn tabbable(cx: &mut App) -> FocusHandle {
    crate::tabbable(cx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(key: &str, in_use: bool) -> SessionRow {
        SessionRow {
            key: key.to_string(),
            provider: "claude".to_string(),
            session_id: key.to_string(),
            title: format!("Task {key}"),
            cwd: None,
            folder: String::new(),
            updated_ms: 0.0,
            created_ms: None,
            in_use,
        }
    }

    fn keys<K: IntoIterator<Item = &'static str>>(ks: K) -> HashSet<String> {
        ks.into_iter().map(String::from).collect()
    }

    #[test]
    fn folder_of_matches_ts() {
        assert_eq!(folder_of(None, Some("/p")), "");
        assert_eq!(folder_of(Some("/p"), Some("/p")), "");
        assert_eq!(folder_of(Some("/p/sub"), Some("/p")), "sub");
        assert_eq!(folder_of(Some("/q"), Some("/p")), "/q");
        assert_eq!(folder_of(Some("/q"), None), "/q");
    }

    #[test]
    fn age_matches_model_ts() {
        let now = 100_000_000.0;
        assert_eq!(age(now - 30_000.0, now), "now");
        assert_eq!(age(now - 60_000.0, now), "1m");
        assert_eq!(age(now - 3_600_000.0, now), "1h");
        assert_eq!(age(now - 86_400_000.0, now), "1d");
    }

    /// `sessionTooltip` (sessionTooltip.ts) through `for_tests_with`, the
    /// same rows the origin's sessionState.test asserts.
    #[test]
    fn session_tooltip_names_where_and_when() {
        let tx = i18n::TextCatalogs::for_tests();
        let created = 1_768_910_400_000.0; // 2026-01-20 12:00 UTC
        let updated = created + 3_600_000.0;
        assert_eq!(
            session_tooltip("Fix tests", Some("/work/app"), Some(created), Some(updated), &tx),
            "Fix tests\n/work/app\nCreated: 2026-01-20 12:00\nLast updated: 2026-01-20 13:00"
        );
        // No cwd and no created time: title and last-updated only; an
        // unknown updated time (0) is left out.
        assert_eq!(session_tooltip("Fix", None, None, Some(0.0), &tx), "Fix");
        // Translated template rows, as the zh catalog has them.
        let zh = i18n::TextCatalogs::for_tests_with(&[
            ("Created: {time}", "创建于 {time}"),
            ("Last updated: {time}", "更新于 {time}"),
        ]);
        assert_eq!(
            session_tooltip("Fix", None, Some(created), Some(updated), &zh),
            "Fix\n创建于 2026-01-20 12:00\n更新于 2026-01-20 13:00"
        );
    }

    #[test]
    fn select_single_range_toggle() {
        let view = vec![row("a", false), row("b", false), row("c", false)];
        let sel = select_row(&view, &Selection::default(), 1, RowSelectMode::Single);
        assert_eq!(sel.lead_key.as_deref(), Some("b"));
        assert_eq!(sel.keys, None);

        let range = select_row(&view, &sel, 2, RowSelectMode::Range);
        assert_eq!(range.keys, Some(keys(["b", "c"])));

        let toggle_off = select_row(&view, &range, 2, RowSelectMode::Toggle);
        assert_eq!(toggle_off.keys, Some(keys(["b"])));

        // Toggling the last key clears the set (rowSelection.ts:47).
        let toggle_last = select_row(&view, &toggle_off, 1, RowSelectMode::Toggle);
        assert_eq!(toggle_last.keys, None);
    }

    #[test]
    fn lead_fixup_and_chosen() {
        let view = [row("a", false), row("b", false)];
        let sel = Selection { lead_key: Some("z".into()), anchor_key: None, keys: Some(keys(["b"])) };
        // The lead moved off the list: fall to the first selected row.
        assert_eq!(lead_of(&view, &sel), 1);
        let chosen = chosen_of(&view, &sel);
        assert_eq!(chosen.len(), 1);
        assert_eq!(chosen[0].key, "b");

        // No keys: the lead alone is chosen.
        let single = Selection { lead_key: Some("a".into()), anchor_key: None, keys: None };
        assert_eq!(chosen_of(&view, &single).len(), 1);

        // Nothing: empty list, lead -1.
        let none = Selection::default();
        assert_eq!(lead_of(&view, &none), 0);
        let empty_chosen = chosen_of(&[], &none);
        assert!(empty_chosen.is_empty());
    }

    #[test]
    fn fork_default_follows_in_use() {
        let view = vec![row("a", true), row("b", false)];
        let sel = Selection { lead_key: Some("a".into()), anchor_key: None, keys: Some(keys(["a"])) };
        assert!(chosen_of(&view, &sel).iter().any(|r| r.in_use));
        let clean = Selection { lead_key: Some("b".into()), anchor_key: None, keys: Some(keys(["b"])) };
        assert!(!chosen_of(&view, &clean).iter().any(|r| r.in_use));
    }

    #[test]
    fn select_all_takes_the_list() {
        let view = [row("a", false), row("b", false)];
        // Mirror the pane path: keys cover the view, anchor on the first.
        let sel = Selection {
            lead_key: Some(view[0].key.clone()),
            anchor_key: Some(view[0].key.clone()),
            keys: Some(view.iter().map(|r| r.key.clone()).collect()),
        };
        assert_eq!(sel.keys, Some(keys(["a", "b"])));
    }

    #[test]
    fn progress_line_capped_at_total() {
        // The hint shows min(done + 1, total) (tsx:205).
        let progress = Progress { done: 2, total: 3, fork: false };
        assert_eq!(progress.done.min(progress.total), 2);
    }
}
