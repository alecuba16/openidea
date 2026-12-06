//! Run Anything (⌃⌃): the port of `src/features/run-anything`
//! (RunAnything.tsx + model.ts, action `runAnything.show`). One command
//! line, the recent commands and the run configurations below it, every
//! word of the typed text must occur in an entry. Enter runs the selected
//! entry — a configuration through the Run tool window's start path (the
//! TS `run.runConfig` action), anything else as a shell command in the
//! project directory. Tab completes the selected entry into the field.
//!
//! The reference's provider registry (registerRunAnythingProvider) is a
//! workbench contribution; the port ships the built-in provider's slice
//! (run/runAnything.ts's run configurations) and the recent-commands
//! group. Plugin providers arrive when plugins can register them. The
//! command history is in-memory on the shell for this slice (the TS kept
//! it in localStorage per project root); persistence is a later lane.
//! shell_run_config's `windows` flag reads the UI binary's OS via
//! cfg!(windows) for now; the host's OS is its eventual source once a
//! host API exposes it.

use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{MouseButton, MouseDownEvent};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent,
    ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_run::RunConfig;

/// History cap, model.ts MAX_HISTORY (30).
pub const MAX_HISTORY: usize = 30;
/// Rows per group, model.ts GROUP_LIMIT (8).
pub const GROUP_LIMIT: usize = 8;
/// The dialog's width, RunAnything.module.css:4 min(670px, …).
const PANEL_WIDTH: f32 = 670.0;
/// The rows list's max height, RunAnything.module.css:64-65.
const LIST_MAX_HEIGHT: f32 = 600.0;
const ROW_HEIGHT: f32 = 24.0;
const INPUT_HEIGHT: f32 = 26.0;
const HEADER_HEIGHT: f32 = 29.0;

/// model.ts matches: case-insensitive, every word of `query` occurs in `text`.
pub fn matches(text: &str, query: &str) -> bool {
    let t = text.to_lowercase();
    query.to_lowercase().split_whitespace().filter(|w| !w.is_empty()).all(|w| t.contains(w))
}

/// Section headings; `key` is the catalog key, resolved at render.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Header {
    Recent,
    Configs,
}

impl Header {
    pub fn key(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Configs => "Run Configurations",
        }
    }
}

/// One runnable entry: a recent command line (Enter runs it as a shell
/// command) or a run configuration (Enter starts it through the Run pane).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Command,
    Config { id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    /// The configuration's kind chip (run/runAnything.ts `detail: c.kind`);
    /// recent commands carry none.
    pub detail: Option<String>,
    pub kind: ItemKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Header(Header),
    Item(Item),
}

impl Row {
    pub fn is_header(&self) -> bool {
        matches!(self, Row::Header(_))
    }
}

/// model.ts buildRows: matching recent commands first, then the run
/// configurations whose name matches, each under its group heading. Empty
/// groups drop out, GROUP_LIMIT caps each.
pub fn build_rows(query: &str, history: &[String], configs: &[RunConfig]) -> Vec<Row> {
    let mut rows = Vec::new();
    let recent: Vec<&String> = history.iter().filter(|h| matches(h, query)).take(GROUP_LIMIT).collect();
    if !recent.is_empty() {
        rows.push(Row::Header(Header::Recent));
        for h in recent {
            rows.push(Row::Item(Item { label: h.clone(), detail: None, kind: ItemKind::Command }));
        }
    }
    let matched: Vec<&RunConfig> = configs.iter().filter(|c| matches(&c.name, query)).take(GROUP_LIMIT).collect();
    if !matched.is_empty() {
        rows.push(Row::Header(Header::Configs));
        for c in matched {
            rows.push(Row::Item(Item {
                label: c.name.clone(),
                detail: Some(c.kind.clone()),
                kind: ItemKind::Config { id: c.id.clone() },
            }));
        }
    }
    rows
}

/// The flat list's first selectable (non-header) index, the reference's
/// firstSelectable.
pub fn first_selectable(rows: &[Row]) -> Option<usize> {
    rows.iter().position(|r| !r.is_header())
}

/// One arrow-key step past headers, wrapping at the ends (listNavigate
/// wrap: true). -1 from the first item lands on the last, past the last
/// back to the first; `None` when the list holds nothing selectable.
pub fn step_selection(rows: &[Row], active: i64, forward: bool) -> Option<usize> {
    if rows.iter().all(|r| r.is_header()) {
        return None;
    }
    let len = rows.len() as i64;
    let mut next = if forward { (active + 1).rem_euclid(len) } else { (active - 1).rem_euclid(len) };
    while rows[next as usize].is_header() {
        next = if forward { (next + 1).rem_euclid(len) } else { (next - 1).rem_euclid(len) };
    }
    Some(next as usize)
}

/// model.ts shellCommand: the program and arguments that run `line`
/// through the platform shell. `windows` is the host's OS, not the UI's.
pub fn shell_command(line: &str, windows: bool) -> (String, Vec<String>) {
    if windows {
        ("cmd.exe".to_string(), vec!["/d".into(), "/s".into(), "/c".into(), line.into()])
    } else {
        ("/bin/sh".to_string(), vec!["-c".into(), line.into()])
    }
}

/// model.ts shellRunConfig: a temporary run configuration for a shell
/// command line, its output in the Run tool window. The name truncates at
/// 60 chars like the reference (`…` after 57).
pub fn shell_run_config(line: &str, cwd: ide_core::IpcPath, windows: bool) -> RunConfig {
    let (command, args) = shell_command(line, windows);
    let name = if line.chars().count() > 60 {
        let cut: String = line.chars().take(57).collect();
        format!("{cut}…")
    } else {
        line.to_string()
    };
    RunConfig {
        id: format!("runAnything:{line}"),
        name,
        kind: "external".to_string(),
        command,
        args,
        cwd: Some(cwd),
        env: Default::default(),
        detected: false,
        is_test: false,
        debug_adapter: None,
        allow_parallel: false,
        extras: Default::default(),
    }
}

/// model.ts pushHistory: `line` first (once) in the scope's history, the
/// cap applied. Pure; the caller owns the list and its persistence.
pub fn push_history(history: &mut Vec<String>, line: &str) {
    let text = line.trim();
    if text.is_empty() {
        return;
    }
    history.retain(|h| h != text);
    history.insert(0, text.to_string());
    history.truncate(MAX_HISTORY);
}

/// What the overlay tells the shell about; both close it. `Config` carries
/// the configuration's id (the pane starts it, the TS `run.runConfig`
/// path); `Command` is the raw line the shell runs as shellRunConfig.
/// `add_to_history` is model.ts's `addToHistory` (configurations add
/// their name, actions would not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunAnythingEvent {
    Accepted { run: RunTarget, add_to_history: Option<String> },
    Closed,
}

impl EventEmitter<RunAnythingEvent> for RunAnythingOverlay {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunTarget {
    Config { id: String },
    Command { line: String },
}

/// The overlay entity the shell spawns and renders over the workbench.
pub struct RunAnythingOverlay {
    theme: IslandsTheme,
    command_input: Entity<InputState>,
    history: Vec<String>,
    configs: Vec<RunConfig>,
    rows: Vec<Row>,
    /// -1 = the plain typed line (the reference's initial `active`); >= 0
    /// selects a row.
    selected: i64,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl RunAnythingOverlay {
    /// `initial` is the reference's `showRunAnything(arg)` line; the run
    /// pane's configs come in as the built-in provider's group.
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        initial: &str,
        history: Vec<String>,
        configs: Vec<RunConfig>,
    ) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let command_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .placeholder(i18n::text_catalogs(cx).tx("Run a command, configuration or goal", &[]));
            state.set_value(initial, window, cx);
            state
        });
        cx.subscribe(&command_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // A typed edit moves the selection back to the plain line,
                // RunAnything.tsx's onChange resets `active` to -1.
                this.selected = -1;
                this.rebuild_rows(cx);
            }
        })
        .detach();
        let mut overlay = Self {
            theme,
            command_input,
            history,
            configs,
            rows: Vec::new(),
            selected: -1,
            focus_handle: cx.focus_handle(),
            list_scroll: ScrollHandle::new(),
        };
        overlay.rebuild_rows(cx);
        overlay
    }

    /// The histories the shell reads back when a run lands (the reference
    /// mutates localStorage itself; the port keeps the list in the shell).
    pub fn history(&self) -> &[String] {
        &self.history
    }

    /// Focuses the command field on open, the reference's data-autofocus.
    pub fn focus_input(&mut self, window: &mut Window, cx: &mut App) {
        self.command_input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn typed(&self, cx: &App) -> String {
        self.command_input.read(cx).value().to_string()
    }

    fn rebuild_rows(&mut self, cx: &App) {
        self.rows = build_rows(self.typed(cx).trim(), &self.history, &self.configs);
        if self.selected >= self.rows.len() as i64 {
            self.selected = -1;
        }
    }

    /// The field shows the selected row's completion (the reference's
    /// `command` value): a configuration's name, a recent command's line.
    fn display_line(&self, cx: &App) -> String {
        let typed = self.typed(cx);
        match self.rows.get(self.selected.max(0) as usize) {
            Some(Row::Item(item)) if self.selected >= 0 => {
                let completion = match &item.kind {
                    ItemKind::Config { .. } => item.label.clone(),
                    ItemKind::Command => item.label.clone(),
                };
                if completion.is_empty() { typed } else { completion }
            }
            _ => typed,
        }
    }

    /// Enter: the selected row's run target, else the typed line as a
    /// shell command (runCommandLine's fallback). A config row adds its
    /// name to the history, a command the line itself (model.ts
    /// addToHistory).
    fn accept(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let (run, add) = match self.rows.get(self.selected.max(0) as usize) {
            Some(Row::Item(item)) if self.selected >= 0 => match &item.kind {
                ItemKind::Config { id } => (RunTarget::Config { id: id.clone() }, Some(item.label.clone())),
                ItemKind::Command => (RunTarget::Command { line: item.label.clone() }, Some(item.label.clone())),
            },
            _ => {
                if typed.trim().is_empty() {
                    return;
                }
                (RunTarget::Command { line: typed.trim().to_string() }, Some(typed.trim().to_string()))
            }
        };
        cx.emit(RunAnythingEvent::Accepted { run, add_to_history: add });
    }

    /// Tab: complete the selected row into the field, the reference's
    /// `complete` (selection back to the plain line afterwards).
    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Row::Item(item)) = self.rows.get(self.selected.max(0) as usize).filter(|_| self.selected >= 0) else {
            if let Some(first) = first_selectable(&self.rows)
                && let Row::Item(item) = &self.rows[first]
            {
                let label = item.label.clone();
                self.command_input.update(cx, |state, cx| state.set_value(label, window, cx));
                self.selected = -1;
                self.rebuild_rows(cx);
            }
            return;
        };
        let label = item.label.clone();
        self.command_input.update(cx, |state, cx| state.set_value(label, window, cx));
        self.selected = -1;
        self.rebuild_rows(cx);
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        if event.keystroke.modifiers.alt || event.keystroke.modifiers.control || event.keystroke.modifiers.platform {
            return;
        }
        match key {
            "escape" => {
                // The overlay owns the key: it closes and consumes it, the
                // same stop the goto dialog's and SE's esc handlers do.
                cx.stop_propagation();
                cx.emit(RunAnythingEvent::Closed);
            }
            "down" | "up" => {
                if !self.rows.is_empty() {
                    let base = if self.selected < 0 {
                        first_selectable(&self.rows).map(|i| i as i64 - if key == "down" { 1 } else { 0 }).unwrap_or(-1)
                    } else {
                        self.selected
                    };
                    if let Some(next) = step_selection(&self.rows, base, key == "down") {
                        self.selected = next as i64;
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }
            "tab" => {
                if !event.keystroke.modifiers.shift && first_selectable(&self.rows).is_some() {
                    cx.stop_propagation();
                    self.complete(window, cx);
                }
            }
            "enter" => {
                cx.stop_propagation();
                self.accept(window, cx);
            }
            _ => {}
        }
    }

    fn clear_history(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.selected = -1;
        self.rebuild_rows(cx);
        cx.notify();
    }

    /// The Clear History link, shown only with history (RunAnything.tsx's
    /// `history.length > 0`).
    fn header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        div()
            .id("run-anything-header")
            .h(px(HEADER_HEIGHT))
            .flex()
            .items_center()
            .justify_between()
            .px(px(spacing.two))
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                Label::new(tx.tx("Run Anything", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .when(!self.history.is_empty(), |header| {
                header.child(
                    div()
                        .id("run-anything-clear")
                        .role(Role::Button)
                        .aria_label(tx.tx("Clear History", &[]))
                        .tab_index(0)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_history(cx)))
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                            if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                this.clear_history(cx);
                            }
                        }))
                        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                        .child(
                            Label::new(tx.tx("Clear History", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                )
            })
    }

    fn row(&self, row: &Row, idx: usize, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let active = self.selected == idx as i64;
        match row {
            Row::Header(header) => div()
                .id(SharedString::from(format!("run-anything-header-{}", header.key())))
                .h(px(ROW_HEIGHT))
                .flex()
                .items_end()
                .px(px(spacing.two))
                .pb(px(spacing.half))
                .child(
                    Label::new(tx.tx(header.key(), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            Row::Item(item) => div()
                .id(SharedString::from(format!("run-anything-row-{idx}")))
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .when(active, |row| row.bg(theme.palette.bg_tab_selected))
                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.selected = idx as i64;
                    this.accept(window, cx);
                }))
                .child(
                    Label::new(item.label.clone())
                        .mr_auto()
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small)),
                )
                .children(item.detail.clone().map(|detail| {
                    Label::new(detail)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint())
                }))
                .into_any_element(),
        }
    }

    fn panel(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let command_label = i18n::text_catalogs(cx).tx("Command line", &[]);
        let footer_hint = i18n::text_catalogs(cx).tx("Tab to complete, Enter to run", &[]);
        let empty_hint = i18n::text_catalogs(cx).tx("Press Enter to run the command in the project directory", &[]);
        let has_rows = first_selectable(&self.rows).is_some();
        let typed = self.typed(cx);
        let display = self.display_line(cx);
        let rows = std::mem::take(&mut self.rows);
        let body = if has_rows {
            div()
                .id("run-anything-list")
                .flex_1()
                .min_h_0()
                .max_h(px(LIST_MAX_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&self.list_scroll)
                .flex()
                .flex_col()
                .py(px(spacing.half))
                .children(rows.iter().enumerate().map(|(idx, row)| self.row(row, idx, cx)))
                .child(
                    div()
                        .id("run-anything-footer")
                        .h(px(spacing.four))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .border_t_1()
                        .border_color(theme.hairline())
                        .child(
                            Label::new(footer_hint.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                )
                .into_any_element()
        } else if !typed.trim().is_empty() {
            div()
                .id("run-anything-empty")
                .p(px(spacing.two))
                .child(
                    Label::new(empty_hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_muted()),
                )
                .into_any_element()
        } else {
            div().id("run-anything-empty").flex_1().into_any_element()
        };
        self.rows = rows;
        div()
            .id("run-anything-panel")
            .w(px(PANEL_WIDTH))
            .max_w(px(PANEL_WIDTH + spacing.two * 2.0))
            .flex()
            .flex_col()
            .bg(theme.palette.bg_popup)
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.popup))
            .overflow_hidden()
            .shadow_lg()
            .child(self.header(cx))
            .child(
                div().id("run-anything-field").p(px(spacing.two)).border_b_1().border_color(theme.hairline()).child(
                    Input::new(&self.command_input)
                        .h(px(INPUT_HEIGHT))
                        .bordered(true)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .aria_label(command_label),
                ),
            )
            .child(body)
            .when(display != typed, |panel| {
                // The selected row's completion shows in the field; the
                // reference swaps the value, the port keeps the typed text
                // as the source of truth for filtering and renders the
                // completion as the field's value is not re-set here.
                panel
            })
    }
}

impl Render for RunAnythingOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        // commandAnchor: horizontally centered, 72px from the top
        // (RunAnything.tsx's innerWidth/2, 72 DOMRect).
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("run-anything-overlay")
            .aria_label(i18n::text_catalogs(cx).tx("Run Anything", &[]))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(RunAnythingEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(div().id("run-anything-anchor").absolute().left(pos).top(px(72.0)).child(self.panel(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_run::RunExtras;

    fn config(id: &str, name: &str, kind: &str) -> RunConfig {
        RunConfig {
            id: id.into(),
            name: name.into(),
            kind: kind.into(),
            command: String::new(),
            args: Vec::new(),
            cwd: None,
            env: Default::default(),
            detected: true,
            is_test: false,
            debug_adapter: None,
            allow_parallel: false,
            extras: RunExtras::default(),
        }
    }

    fn hist(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn matches_requires_every_word_case_insensitively() {
        // model.ts matches: every whitespace-split word occurs in the text.
        assert!(matches("npm run dev", "npm dev"));
        assert!(matches("npm run dev", "NPM"));
        assert!(!matches("npm run dev", "npm test"));
        assert!(matches("anything", ""));
        assert!(matches("anything", "   "));
    }

    #[test]
    fn build_rows_groups_recent_then_configs_and_drops_empty_groups() {
        let history = hist(&["cargo test", "ls -la"]);
        let configs = vec![config("npm:dev", "npm run dev", "npm")];
        let rows = build_rows("", &history, &configs);
        assert_eq!(
            rows,
            vec![
                Row::Header(Header::Recent),
                Row::Item(Item { label: "cargo test".into(), detail: None, kind: ItemKind::Command }),
                Row::Item(Item { label: "ls -la".into(), detail: None, kind: ItemKind::Command }),
                Row::Header(Header::Configs),
                Row::Item(Item {
                    label: "npm run dev".into(),
                    detail: Some("npm".into()),
                    kind: ItemKind::Config { id: "npm:dev".into() }
                }),
            ]
        );
        // A query with no config match drops the Configs group.
        let rows = build_rows("ls", &history, &configs);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], Row::Header(Header::Recent));
        // A query with no recent match keeps only the config.
        let rows = build_rows("npm", &history, &configs);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], Row::Header(Header::Configs));
        // Nothing matches: no rows at all.
        assert!(build_rows("zzz", &history, &configs).is_empty());
    }

    #[test]
    fn group_limit_caps_each_group() {
        let history: Vec<String> = (0..12).map(|i| format!("cmd {i}")).collect();
        let configs: Vec<RunConfig> =
            (0..12).map(|i| config(&format!("c{i}"), &format!("conf {i}"), "shell")).collect();
        let rows = build_rows("", &history, &configs);
        // 1 header + 8 recent, 1 header + 8 configs.
        assert_eq!(rows.len(), 2 * (1 + GROUP_LIMIT));
    }

    #[test]
    fn step_selection_walks_items_and_wraps() {
        let rows = vec![
            Row::Header(Header::Recent),
            Row::Item(Item { label: "a".into(), detail: None, kind: ItemKind::Command }),
            Row::Item(Item { label: "b".into(), detail: None, kind: ItemKind::Command }),
            Row::Header(Header::Configs),
            Row::Item(Item { label: "c".into(), detail: None, kind: ItemKind::Command }),
        ];
        assert_eq!(first_selectable(&rows), Some(1));
        // Forward from -1 lands on the first item.
        assert_eq!(step_selection(&rows, -1, true), Some(1));
        assert_eq!(step_selection(&rows, 1, true), Some(2));
        // Past the last header skips to the wrap target.
        assert_eq!(step_selection(&rows, 4, true), Some(1));
        // Back from the first item wraps to the last.
        assert_eq!(step_selection(&rows, 1, false), Some(4));
        assert_eq!(step_selection(&rows, 2, false), Some(1));
        // Headers-only list has nothing to select.
        let headers = vec![Row::Header(Header::Recent)];
        assert_eq!(first_selectable(&headers), None);
        assert_eq!(step_selection(&headers, 0, true), None);
    }

    #[test]
    fn shell_command_uses_the_platform_shell() {
        assert_eq!(shell_command("ls", false), ("/bin/sh".to_string(), vec!["-c".to_string(), "ls".to_string()]));
        assert_eq!(
            shell_command("dir", true),
            ("cmd.exe".to_string(), vec!["/d".to_string(), "/s".to_string(), "/c".to_string(), "dir".to_string()])
        );
    }

    #[test]
    fn shell_run_config_is_temporary_and_truncates_long_names() {
        let cfg = shell_run_config("cargo test", ide_core::IpcPath::from("/p"), false);
        assert_eq!(cfg.id, "runAnything:cargo test");
        assert_eq!(cfg.name, "cargo test");
        assert_eq!(cfg.kind, "external");
        assert!(!cfg.detected);
        assert_eq!(cfg.command, "/bin/sh");
        let long = "x".repeat(64);
        let cfg = shell_run_config(&long, ide_core::IpcPath::from("/p"), false);
        assert_eq!(cfg.name.chars().count(), 58);
        assert!(cfg.name.ends_with('…'));
    }

    #[test]
    fn push_history_dedupes_front_and_caps() {
        let mut history = hist(&["a", "b", "c"]);
        push_history(&mut history, "b");
        assert_eq!(history, hist(&["b", "a", "c"]));
        let mut long: Vec<String> = (0..MAX_HISTORY).map(|i| format!("h{i}")).collect();
        push_history(&mut long, "new");
        assert_eq!(long.len(), MAX_HISTORY);
        assert_eq!(long[0], "new");
        // Blank lines never land.
        let mut history = hist(&["a"]);
        push_history(&mut history, "   ");
        assert_eq!(history, hist(&["a"]));
    }
}
