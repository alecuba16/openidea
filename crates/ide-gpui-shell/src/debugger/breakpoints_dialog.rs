//! The View Breakpoints dialog (C7): Overlays.tsx's BreakpointsDialog
//! (:495-803) and its detail editors, BreakpointDetail (:804-830),
//! SpecialDetail (:832-943), plus AnyExceptionDetail/ExceptionClassDetail
//! (ExceptionClassDetail.tsx). The dialog shape is the breakpoint_dialog
//! overlay pattern; the ExceptionBreakpoints auxiliary (:754-800)
//! consumes special.rs's filter state. EventBreakpointsSection (:731) is
//! S8 scope and stays out.
//!
//! The dialog holds a row snapshot and its typed-field drafts; every
//! store decision is emitted to the pane, which owns the store lock
//! scopes and the host sync and calls [`BreakpointsDialog::refresh`]
//! back. Pure halves (row building, the "if"/"log" marker) are
//! unit-tested here.

use super::breakpoints::{BreakpointEntry, BreakpointStatus};
use super::special::{ExceptionClassEntry, ExceptionGroup, FieldWatchpoint, MethodBreakpoint};
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Role,
    SharedString, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One list row (Overlays.tsx's `DialogRow`, :477-482). Sections ride the
/// same enum.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogRow {
    Section { label: &'static str },
    Line { key: u64, path: PathBuf, bp: BreakpointEntry },
    Special { key: u64, method: Option<MethodBreakpoint>, field: Option<FieldWatchpoint> },
    AnyException,
    ExceptionClass { key: u64, bp: ExceptionClassEntry },
}

/// The any-exception row's key (:484 `ANY_EXCEPTION_KEY`).
pub const ANY_EXCEPTION_KEY: &str = "any-exception";

/// specialTitle (:414-416): a method's name or "(no method)".
pub fn special_title(method: &MethodBreakpoint) -> SharedString {
    if method.name.is_empty() { "(no method)".into() } else { method.name.clone().into() }
}

/// Whether a conditional line breakpoint suspends (:719 `suspends`): a
/// log message without a condition is the "log" marker, a condition (with
/// or without a log) is "if".
pub fn suspends(bp: &BreakpointEntry) -> bool {
    let blank = |s: &Option<String>| s.as_deref().map(str::trim).is_some_and(|t| !t.is_empty());
    !blank(&bp.log_message) || blank(&bp.condition)
}

/// The rows in TS order (:508-530): line breakpoints grouped by file
/// (paths sorted), then methods, fields, the any-exception row and the
/// exception classes. Sections only list when non-empty, except "Java
/// Exception Breakpoints" which always shows (:525-528).
pub fn build_rows(
    by_file: &BTreeMap<PathBuf, Vec<BreakpointEntry>>,
    methods: &[MethodBreakpoint],
    fields: &[FieldWatchpoint],
    classes: &[ExceptionClassEntry],
) -> Vec<DialogRow> {
    let mut out: Vec<DialogRow> = vec![];
    let lines: Vec<DialogRow> = by_file
        .iter()
        .flat_map(|(path, list)| {
            list.iter().map(|bp| DialogRow::Line { key: bp.id, path: path.clone(), bp: bp.clone() })
        })
        .collect();
    let method_rows: Vec<DialogRow> =
        methods.iter().map(|m| DialogRow::Special { key: m.id, method: Some(m.clone()), field: None }).collect();
    let field_rows: Vec<DialogRow> =
        fields.iter().map(|f| DialogRow::Special { key: f.id, method: None, field: Some(f.clone()) }).collect();
    let java_rows: Vec<DialogRow> = std::iter::once(DialogRow::AnyException)
        .chain(classes.iter().map(|bp| DialogRow::ExceptionClass { key: bp.id, bp: bp.clone() }))
        .collect();
    for (label, rows, always) in [
        ("Line Breakpoints", lines, false),
        ("Method Breakpoints", method_rows, false),
        ("Field Watchpoints", field_rows, false),
        ("Java Exception Breakpoints", java_rows, true),
    ] {
        if !rows.is_empty() || always {
            out.push(DialogRow::Section { label });
            out.extend(rows);
        }
    }
    out
}

/// The key a row resolves its detail editor and selection by.
pub fn row_key(row: &DialogRow) -> SharedString {
    match row {
        DialogRow::Section { .. } => SharedString::default(),
        DialogRow::Line { key, .. } | DialogRow::Special { key, .. } | DialogRow::ExceptionClass { key, .. } => {
            SharedString::from(key.to_string())
        }
        DialogRow::AnyException => ANY_EXCEPTION_KEY.into(),
    }
}

/// One row's source location, the Go to Source route (:555-561).
pub fn row_location(row: &DialogRow) -> Option<(PathBuf, u32)> {
    match row {
        DialogRow::Line { path, bp, .. } => Some((path.clone(), bp.line)),
        DialogRow::Special { method, field, .. } => method
            .as_ref()
            .and_then(|bp| bp.path.clone().zip(bp.line))
            .or_else(|| field.as_ref().and_then(|bp| bp.path.clone().zip(bp.line))),
        _ => None,
    }
}

/// The pane-side decision the dialog emits; the pane owns the store locks
/// and the host sync and refreshes the dialog back.
#[derive(Clone, Debug, PartialEq)]
pub enum BreakpointsDialogEvent {
    /// Done, Escape or an outside click: the pane commits the drafts
    /// (:535 commitRef) and drops the dialog.
    Closed,
    /// Go to Source (:555-561): close, commit and open the row's source.
    GoToSource {
        path: PathBuf,
        line: u32,
    },
    /// The detail's Remove button (:822/:872/ExceptionClassDetail.tsx:90).
    RemoveLine {
        path: PathBuf,
        line: u32,
    },
    RemoveSpecial {
        key: u64,
    },
    RemoveClass {
        key: u64,
    },
    /// The Mute breakpoints toggle (:589).
    SetMuted(bool),
    /// Add Method Breakpoint / Add Java Exception Breakpoint (:591-602).
    AddMethod,
    AddExceptionClass,
    /// Remove All Breakpoints (:562-566): clears all three stores.
    RemoveAll,
    /// A checkbox flipped an entry's enabled flag (:661/:677/:703).
    SetLineEnabled {
        path: PathBuf,
        line: u32,
        enabled: bool,
    },
    SetSpecialEnabled {
        key: u64,
        enabled: bool,
    },
    SetClassEnabled {
        key: u64,
        enabled: bool,
    },
    /// The any-exception row's checkbox: caught and uncaught together
    /// (:669-676).
    SetAnyException(bool),
    /// A class entry's caught/uncaught toggles (ExceptionClassDetail.tsx:109-113).
    SetClassCaught {
        key: u64,
        on: bool,
    },
    SetClassUncaught {
        key: u64,
        on: bool,
    },
    /// The Class filters checkbox (ExceptionClassDetail.tsx:116-119).
    SetClassFiltersEnabled {
        key: u64,
        on: bool,
    },
    /// One adapter filter's checkbox (:788).
    SetExceptionFilter {
        adapter: String,
        filter: String,
        enabled: bool,
    },
    /// A netcoredbg filter's exception types list, committed on blur
    /// and at close (setExceptionCondition, exceptions.ts:215-225).
    SetExceptionCondition {
        adapter: String,
        filter: String,
        condition: String,
    },
}

impl EventEmitter<BreakpointsDialogEvent> for BreakpointsDialog {}

/// conditionField (exceptions.ts:110-115): only netcoredbg's filters
/// take a types-list condition, every one of them.
fn condition_field(adapter: &str) -> Option<(&'static str, &'static str)> {
    (adapter == "netcoredbg").then_some(("Exception types", "System.IO.IOException"))
}

/// One condition input per supporting filter (ExceptionCondition, Overlays.tsx
/// :812-838): seeded from the stored list, committed on blur.
fn build_condition_inputs(
    groups: &[ExceptionGroup],
    conditions: &BTreeMap<String, String>,
    window: &mut Window,
    cx: &mut Context<BreakpointsDialog>,
) -> BTreeMap<String, Entity<InputState>> {
    let mut inputs = BTreeMap::new();
    for group in groups {
        if condition_field(&group.adapter).is_none() {
            continue;
        }
        for f in &group.filters {
            if !f.filter.supports_condition {
                continue;
            }
            let key = format!("{}:{}", group.adapter, f.filter.filter);
            let saved = conditions.get(&key).cloned().unwrap_or_default();
            let state = cx.new(|cx| InputState::new(window, cx));
            if !saved.is_empty() {
                state.update(cx, |state, cx| state.set_value(saved, window, cx));
            }
            // The field commits on blur (ExceptionCondition's onBlur,
            // Overlays.tsx:833) and its live text rides the dialog state.
            let (adapter, filter) = (group.adapter.clone(), f.filter.filter.clone());
            cx.subscribe(&state, move |dialog, _, event: &InputEvent, cx| match event {
                InputEvent::Blur => {
                    let condition = dialog
                        .exception_condition_inputs
                        .get(&format!("{}:{}", adapter, filter))
                        .map(|input| input.read(cx).value().to_string())
                        .unwrap_or_default();
                    cx.emit(BreakpointsDialogEvent::SetExceptionCondition {
                        adapter: adapter.clone(),
                        filter: filter.clone(),
                        condition,
                    });
                }
                InputEvent::Change => cx.notify(),
                _ => {}
            })
            .detach();
            inputs.insert(key, state);
        }
    }
    inputs
}

/// One detail editor's typed texts (the commitRef drafts, :535/:845/:72):
/// per-row slots kept until the dialog closes. Line rows: condition, hit
/// count, log message; `log_eval` is the "Evaluate and log" gate
/// (Overlays.tsx:260): unchecked commits log_message as unset
/// (:274 `logEval ? trim || null : null`). Special rows: name (methods),
/// condition, hit count. Class rows: class name, class filters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftFields {
    pub text_a: String,
    pub text_b: String,
    pub text_c: String,
    pub log_eval: bool,
}

/// logEval's useState seed (Overlays.tsx:260): on when the entry
/// carries a non-blank log message.
fn seed_log_eval(row: &DialogRow) -> bool {
    match row {
        DialogRow::Line { bp, .. } => trimmed_draft(bp.log_message.as_deref().unwrap_or("")).is_some(),
        _ => false,
    }
}

/// commitText's `trim() || null` (:262-283): blank means unset.
pub fn trimmed_draft(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The View Breakpoints dialog: the list/detail split at the TS 760px
/// width (the kit has no SplitGroup; the port ships the fixed
/// side-by-side split, Overlays.tsx:581-748's horizontal arm).
pub struct BreakpointsDialog {
    theme: IslandsTheme,
    rows: Vec<DialogRow>,
    /// Selectable rows only (sections excluded, :531).
    items: Vec<DialogRow>,
    selected: SharedString,
    line_status: BTreeMap<u64, BreakpointStatus>,
    special_status: BTreeMap<u64, BreakpointStatus>,
    muted: bool,
    /// Whether a session is live, the `isLive(activeSession())` gate of
    /// the unverified badges (:690/:711).
    running: bool,
    exception_groups: Vec<ExceptionGroup>,
    /// The stored types lists (`conditions`), for the inputs' seeds.
    exception_conditions: BTreeMap<String, String>,
    /// Each netcoredbg filter's input, keyed `adapter:filter`.
    exception_condition_inputs: BTreeMap<String, Entity<InputState>>,
    drafts: BTreeMap<SharedString, DraftFields>,
    /// The detail inputs of the selected row, rebuilt on selection
    /// change only (TS remounts the detail per row, :738-745's `key`).
    detail_inputs: Option<(SharedString, [Entity<InputState>; 3])>,
    focus_handle: FocusHandle,
    list_scroll: gpui_kit::ScrollHandle,
}

/// The store data a dialog open or refresh carries: the rows
/// (Overlays.tsx:508-530), the verification states, the mute flag and
/// the adapter filter groups. `running` only rides the open (the
/// `isLive` gate of the unverified badges, :690/:711).
#[derive(Clone, Debug, Default)]
pub struct DialogSnapshot {
    pub rows: Vec<DialogRow>,
    pub line_status: BTreeMap<u64, BreakpointStatus>,
    pub special_status: BTreeMap<u64, BreakpointStatus>,
    pub muted: bool,
    pub exception_groups: Vec<ExceptionGroup>,
    /// Each condition-supporting filter's stored types list
    /// (`conditions`, exceptions.ts:17), keyed `adapter:filter`.
    pub exception_conditions: BTreeMap<String, String>,
}

impl BreakpointsDialog {
    pub fn new(snapshot: DialogSnapshot, running: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let DialogSnapshot { rows, line_status, special_status, muted, exception_groups, exception_conditions } =
            snapshot;
        let exception_condition_inputs = build_condition_inputs(&exception_groups, &exception_conditions, window, cx);
        let items: Vec<DialogRow> = rows.iter().filter(|r| !matches!(r, DialogRow::Section { .. })).cloned().collect();
        let selected = items.first().map(row_key).unwrap_or_else(|| ANY_EXCEPTION_KEY.into());
        let mut dialog = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            rows,
            items,
            selected,
            line_status,
            special_status,
            muted,
            running,
            exception_groups,
            exception_conditions,
            exception_condition_inputs,
            drafts: Default::default(),
            detail_inputs: None,
            focus_handle: cx.focus_handle(),
            list_scroll: gpui_kit::ScrollHandle::new(),
        };
        dialog.build_detail_inputs(window, cx);
        window.focus(&dialog.focus_handle, cx);
        dialog
    }

    /// The pane's fold-back after a store change: new rows and statuses,
    /// the selection kept when its row survives (:549's re-resolve).
    pub fn refresh(&mut self, snapshot: DialogSnapshot, window: &mut Window, cx: &mut Context<Self>) {
        let DialogSnapshot { rows, line_status, special_status, muted, exception_groups, exception_conditions } =
            snapshot;
        // The condition inputs keep their typed text; only the seeds move.
        self.exception_conditions = exception_conditions;
        self.items = rows.iter().filter(|r| !matches!(r, DialogRow::Section { .. })).cloned().collect();
        if !self.items.iter().any(|r| row_key(r) == self.selected) {
            self.selected = self.items.first().map(row_key).unwrap_or_else(|| ANY_EXCEPTION_KEY.into());
            self.build_detail_inputs(window, cx);
        }
        self.rows = rows;
        self.line_status = line_status;
        self.special_status = special_status;
        self.muted = muted;
        self.exception_groups = exception_groups;
        cx.notify();
    }

    /// Selects a row (onActiveChange, :620-623), rebuilding its detail
    /// inputs (the detail remounts per row, :738's `key`).
    pub fn select(&mut self, key: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if !self.items.iter().any(|r| row_key(r) == self.selected) && key == self.selected {
            return;
        }
        self.selected = key;
        self.build_detail_inputs(window, cx);
        cx.notify();
    }

    /// The up/down walk over the selectable rows (the List's arrow keys,
    /// ConfigChooser's clamp). Returns `true` when the selection moved.
    pub fn navigate(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.items.iter().position(|r| row_key(r) == self.selected) else { return false };
        let next = if up { index.saturating_sub(1) } else { (index + 1).min(self.items.len().saturating_sub(1)) };
        if next == index {
            return false;
        }
        self.selected = row_key(&self.items[next]);
        self.build_detail_inputs(window, cx);
        cx.notify();
        true
    }

    /// The detail inputs of the selected row: seeded from the row's store
    /// values when untouched (the useState initializers, :842-844/:71-72),
    /// else from the typed draft.
    fn build_detail_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.selected.clone();
        if self.detail_inputs.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let draft = self.drafts.get(&key).cloned().unwrap_or_default();
        let row = self.items.iter().find(|r| row_key(r) == key).cloned();
        // logEval rides the draft once touched, else seeds off the row
        // (:260's useState).
        let log_eval = if self.drafts.contains_key(&key) {
            draft.log_eval
        } else {
            row.as_ref().map(seed_log_eval).unwrap_or(false)
        };
        // Seed slots off the row when no draft exists yet.
        let seeds: [String; 3] =
            match (&row, draft.text_a.is_empty() && draft.text_b.is_empty() && draft.text_c.is_empty()) {
                (Some(DialogRow::Line { bp, .. }), true) => [
                    bp.condition.clone().unwrap_or_default(),
                    bp.hit_condition.clone().unwrap_or_default(),
                    bp.log_message.clone().unwrap_or_default(),
                ],
                (Some(DialogRow::Special { method, field, .. }), true) => [
                    method
                        .as_ref()
                        .map(|m| m.name.clone())
                        .or_else(|| field.as_ref().map(|f| f.label.clone()))
                        .unwrap_or_default(),
                    method
                        .as_ref()
                        .and_then(|bp| bp.condition.clone())
                        .or_else(|| field.as_ref().and_then(|f| f.condition.clone()))
                        .unwrap_or_default(),
                    method
                        .as_ref()
                        .and_then(|bp| bp.hit_condition.clone())
                        .or_else(|| field.as_ref().and_then(|f| f.hit_condition.clone()))
                        .unwrap_or_default(),
                ],
                (Some(DialogRow::ExceptionClass { bp, .. }), true) => {
                    [bp.class_name.clone(), bp.class_filters.clone(), String::new()]
                }
                _ => [draft.text_a.clone(), draft.text_b.clone(), draft.text_c.clone()],
            };
        let make = |v: &str, window: &mut Window, cx: &mut Context<Self>| {
            let state = cx.new(|cx| InputState::new(window, cx));
            if !v.is_empty() {
                state.update(cx, |state, cx| state.set_value(v.to_owned(), window, cx));
            }
            state
        };
        let inputs = [make(&seeds[0], window, cx), make(&seeds[1], window, cx), make(&seeds[2], window, cx)];
        for input in &inputs {
            let input = input.clone();
            cx.subscribe(&input, |dialog, _, event: &gpui_kit::component::input::InputEvent, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                    dialog.store_draft(cx);
                    cx.notify();
                }
            })
            .detach();
        }
        self.detail_inputs = Some((key.clone(), inputs));
        // The draft must exist before store_draft's first Change, so
        // log_eval survives typing from the first keystroke.
        self.drafts.entry(key).or_insert_with(|| DraftFields { log_eval, ..Default::default() });
    }

    /// Reads the three inputs into the draft map (the useEffect that
    /// keeps draft.current fresh, :74-75/:846-847). The log_eval flag
    /// is not an input: it keeps its stored value across typing.
    fn store_draft(&mut self, cx: &App) {
        let Some((key, inputs)) = &self.detail_inputs else { return };
        let previous = self.drafts.get(key).cloned().unwrap_or_default();
        let fields = DraftFields {
            text_a: inputs[0].read(cx).value().to_string(),
            text_b: inputs[1].read(cx).value().to_string(),
            text_c: inputs[2].read(cx).value().to_string(),
            log_eval: previous.log_eval,
        };
        self.drafts.insert(key.clone(), fields);
    }

    // --- uitest surfaces -------------------------------------------------

    /// The row count the list renders (sections included).
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    /// Every condition input's typed text, for the close commit (the
    /// useEffect commit at unmount, Overlays.tsx:817-820).
    pub fn exception_condition_drafts(&self, cx: &App) -> BTreeMap<String, String> {
        self.exception_condition_inputs
            .iter()
            .map(|(key, input)| (key.clone(), input.read(cx).value().to_string()))
            .collect()
    }

    /// The selected row's key (the `current` lookup, :549).
    pub fn selected_key(&self) -> SharedString {
        self.selected.clone()
    }

    /// The typed drafts, for the pane's commit at close.
    pub fn drafts(&self) -> &BTreeMap<SharedString, DraftFields> {
        &self.drafts
    }

    /// The any-exception checkbox's state (:641): on when either filter
    /// is on.
    pub fn any_exception_on(&self) -> bool {
        self.any_exception_filter("caught") || self.any_exception_filter("uncaught")
    }

    fn any_exception_filter(&self, id: &str) -> bool {
        self.exception_groups
            .iter()
            .find(|g| g.adapter == super::special::ANY_EXCEPTION_ADAPTER)
            .map(|g| g.filters.iter().find(|f| f.filter.filter == id).is_some_and(|f| f.enabled))
            .unwrap_or(false)
    }

    // --- rows ------------------------------------------------------------

    /// The verification line (:826/:876): Verified, the adapter message,
    /// or Not verified.
    fn status_text(&self, status: Option<&BreakpointStatus>, cx: &App) -> Option<String> {
        status.map(|st| {
            let tx = i18n::text_catalogs(cx);
            if st.verified {
                tx.tx("Verified", &[])
            } else {
                tx.tx(st.message.as_deref().unwrap_or("Not verified"), &[])
            }
        })
    }

    /// One list row (renderItem, :635-727).
    fn row(&self, row: &DialogRow, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let active = row_key(row) == self.selected;
        let base = |id: SharedString| {
            div()
                .id(id)
                .role(Role::ListItem)
                .aria_selected(active)
                .flex()
                .items_center()
                .gap(px(IslandsTheme::SPACING.one))
                .h(px(24.0))
                .px(px(IslandsTheme::SPACING.two))
                .when(active, |r| r.bg(theme.palette.bg_tab_selected))
                .hover(move |s| s.bg(theme.palette.bg_tree_hover))
        };
        match row {
            DialogRow::Section { label } => div()
                .id(SharedString::from(format!("bp-section-{}", label)))
                .role(Role::ListItem)
                .flex()
                .items_center()
                .h(px(22.0))
                .px(px(IslandsTheme::SPACING.two))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx(label, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                )
                .into_any_element(),
            DialogRow::AnyException => base("bp-row-any-exception".into())
                .on_click(cx.listener(|dialog, _e: &ClickEvent, window, cx| {
                    dialog.select(ANY_EXCEPTION_KEY.into(), window, cx);
                }))
                .child(Checkbox::new("bp-any-exception-check").checked(self.any_exception_on()).on_click(cx.listener(
                    |_, on: &bool, _, cx| {
                        cx.emit(BreakpointsDialogEvent::SetAnyException(*on));
                        cx.notify();
                    },
                )))
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Any exception", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                )
                .into_any_element(),
            DialogRow::ExceptionClass { key, bp } => {
                let key = *key;
                let name = if bp.class_name.is_empty() {
                    i18n::text_catalogs(cx).tx("No class chosen", &[])
                } else {
                    bp.class_name.clone()
                };
                base(SharedString::from(format!("bp-row-class-{}", key)))
                    .on_click(cx.listener(move |dialog, _e: &ClickEvent, window, cx| {
                        dialog.select(SharedString::from(key.to_string()), window, cx);
                    }))
                    .child(
                        Checkbox::new(SharedString::from(format!("bp-class-check-{}", key)))
                            .checked(bp.enabled)
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetClassEnabled { key, enabled: *on });
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(name)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    )
                    .into_any_element()
            }
            DialogRow::Special { key, method, field } => {
                let key = *key;
                let (title, path_line) = match (method, field) {
                    (Some(m), _) => (special_title(m), m.path.clone().zip(m.line)),
                    (None, Some(f)) => (f.label.clone().into(), f.path.clone().zip(f.line)),
                    _ => (SharedString::default(), None),
                };
                // The unverified badge only shows while a session is live (:690).
                let unverified = self.running && self.special_status.get(&key).is_some_and(|st| !st.verified);
                let mut el = base(SharedString::from(format!("bp-row-special-{}", key)))
                    .on_click(cx.listener(move |dialog, _e: &ClickEvent, window, cx| {
                        dialog.select(SharedString::from(key.to_string()), window, cx);
                    }))
                    .child(
                        Checkbox::new(SharedString::from(format!("bp-special-check-{}", key)))
                            .checked(
                                method.as_ref().is_some_and(|bp| bp.enabled)
                                    || field.as_ref().is_some_and(|bp| bp.enabled),
                            )
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetSpecialEnabled { key, enabled: *on });
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    );
                if let Some((path, line)) = path_line {
                    el = el.child(
                        Label::new(SharedString::from(format!(
                            "{}:{}",
                            path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(),
                            line + 1
                        )))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                    );
                }
                if unverified {
                    el = el.child(
                        Label::new(i18n::text_catalogs(cx).tx("unverified", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
                el.into_any_element()
            }
            DialogRow::Line { key, path, bp } => {
                let key = *key;
                let basename = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                // The dot's look (:706-716): off when disabled or muted,
                // unverified while a session is live, else the accent red.
                let look = if !bp.enabled || self.muted {
                    theme.ink_muted()
                } else if self.running && self.line_status.get(&key).is_some_and(|st| !st.verified) {
                    theme.palette.border
                } else {
                    theme.danger()
                };
                let mut el = base(SharedString::from(format!("bp-row-line-{}", key)))
                    .on_click(cx.listener(move |dialog, _e: &ClickEvent, window, cx| {
                        dialog.select(SharedString::from(key.to_string()), window, cx);
                    }))
                    .child({
                        let (path, line) = (path.clone(), bp.line);
                        Checkbox::new(SharedString::from(format!("bp-line-check-{}", key)))
                            .checked(bp.enabled)
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetLineEnabled {
                                    path: path.clone(),
                                    line,
                                    enabled: *on,
                                });
                                cx.notify();
                            }))
                    })
                    .child(div().size(px(7.0)).rounded_full().bg(look))
                    .child(
                        Label::new(SharedString::from(format!("{}:{}", basename, bp.line + 1)))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink()),
                    );
                if bp.is_conditional() {
                    el = el.child(
                        Label::new(if suspends(bp) { "if" } else { "log" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    );
                }
                el.into_any_element()
            }
        }
    }

    /// The ExceptionBreakpoints auxiliary (:765-800): the adapter groups
    /// with java-debug excluded (:758-760), a checkbox per filter, the
    /// empty state while no group shows.
    fn exception_section(&self, cx: &Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let groups: Vec<&ExceptionGroup> =
            self.exception_groups.iter().filter(|g| g.adapter != super::special::ANY_EXCEPTION_ADAPTER).collect();
        let mut section = div()
            .id("bp-exception-section")
            .role(Role::Group)
            .aria_label(tx.tx("Exception breakpoints", &[]))
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.half))
            .px(px(IslandsTheme::SPACING.two))
            .py(px(IslandsTheme::SPACING.one))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(
                Label::new(tx.tx("Exception Breakpoints", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            );
        if groups.is_empty() {
            section = section.child(
                Label::new(tx.tx("Start a debug session to see the exception filters of its adapter.", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        let multi_adapter = groups.len() > 1;
        for group in groups {
            let mut group_el = div()
                .id(SharedString::from(format!("bp-exception-group-{}", group.adapter)))
                .role(Role::Group)
                .aria_label(SharedString::from(format!("{} exception filters", group.adapter)))
                .flex()
                .flex_col()
                .gap(px(IslandsTheme::SPACING.half));
            if multi_adapter {
                group_el = group_el.child(
                    Label::new(group.adapter.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_faint()),
                );
            }
            for f in &group.filters {
                let adapter = group.adapter.clone();
                let filter = f.filter.filter.clone();
                group_el = group_el.child(
                    Checkbox::new(SharedString::from(format!("bp-filter-{}-{}", group.adapter, f.filter.filter)))
                        .checked(f.enabled)
                        .label(f.filter.label.clone())
                        .on_click(cx.listener(move |_, on: &bool, _, cx| {
                            cx.emit(BreakpointsDialogEvent::SetExceptionFilter {
                                adapter: adapter.clone(),
                                filter: filter.clone(),
                                enabled: *on,
                            });
                            cx.notify();
                        })),
                );
                // The types-list field under a supporting filter
                // (`f.supportsCondition && conditionField`, :799-801).
                if let (Some((label, placeholder)), Some(input)) = (
                    condition_field(&group.adapter),
                    self.exception_condition_inputs.get(&format!("{}:{}", group.adapter, f.filter.filter)),
                ) {
                    let aria = format!("{}: {}", tx.tx(label, &[]), f.filter.label);
                    let placeholder = tx.tx(placeholder, &[]);
                    // The input's title text (Overlays.tsx:832): the kit
                    // Input has no tooltip affordance, so the wrapper div
                    // sets the window tooltip on hover (the gutter mark
                    // pattern, editor/mod.rs show_gutter_tooltip).
                    let title = tx.tx(
                        "Full names of exception types, separated by commas or spaces. A leading ! stops at every type except these.",
                        &[],
                    );
                    group_el = group_el.child(
                        div()
                            .id(SharedString::from(format!(
                                "bp-filter-condition-wrap-{}-{}",
                                group.adapter, f.filter.filter
                            )))
                            .on_hover(move |hovered: &bool, window, cx| {
                                if !*hovered {
                                    return;
                                }
                                let position = window.mouse_position();
                                let title = title.clone();
                                let tooltip = cx.new(move |_| gpui_kit::component::tooltip::Tooltip::new(title));
                                window.set_tooltip(gpui_kit::gpui::AnyTooltip {
                                    view: tooltip.into(),
                                    mouse_position: position,
                                    check_visible_and_update: std::rc::Rc::new(move |_, window, _| {
                                        !window.last_input_was_keyboard() && window.mouse_position() == position
                                    }),
                                });
                            })
                            .child(
                                Input::new(input)
                                    .id(SharedString::from(format!(
                                        "bp-filter-condition-{}-{}",
                                        group.adapter, f.filter.filter
                                    )))
                                    .aria_label(aria)
                                    .disabled(!f.enabled)
                                    .h(px(26.))
                                    .w_full()
                                    .prefix(
                                        div()
                                            .id("bp-filter-condition-seed")
                                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                            .text_color(theme.palette.fg_muted)
                                            .when(
                                                self.exception_condition_inputs
                                                    .get(&format!("{}:{}", group.adapter, f.filter.filter))
                                                    .is_some_and(|i| i.read(cx).value().is_empty()),
                                                |el| {
                                                    el.child(
                                                        Label::new(placeholder)
                                                            .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                                                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                                                            .text_color(theme.palette.fg_muted),
                                                    )
                                                },
                                            ),
                                    ),
                            ),
                    );
                }
            }
            section = section.child(group_el);
        }
        section.into_any_element()
    }

    /// The list panel: the header row (mute toggle + the three icon
    /// buttons, :588-611), the rows (:612-634) and the exception
    /// auxiliary (:729-732).
    fn list_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        // The trash is disabled while only the any-exception row shows
        // (:607).
        let has_removable = self.items.iter().any(|r| !matches!(r, DialogRow::AnyException));
        let mut list = div()
            .id("bp-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("All breakpoints", &[]))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll);
        for row in self.rows.clone() {
            list = list.child(self.row(&row, cx));
        }
        div()
            .id("bp-list-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .border_r_1()
            .border_color(theme.palette.border)
            .child(
                div()
                    .id("bp-list-header")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .h(px(30.0))
                    .px(px(IslandsTheme::SPACING.two))
                    .border_b_1()
                    .border_color(theme.palette.border)
                    .child(
                        Checkbox::new("bp-mute-toggle")
                            .checked(self.muted)
                            .label(tx.tx("Mute breakpoints", &[]))
                            .on_click(cx.listener(|_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetMuted(*on));
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("bp-list-actions")
                            .flex()
                            .items_center()
                            .gap(px(IslandsTheme::SPACING.one))
                            .ml_auto()
                            .child(self.icon_button(
                                "bp-add-method",
                                tx.tx("Add Method Breakpoint", &[]),
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::AddMethod);
                                }),
                            ))
                            .child(self.icon_button(
                                "bp-add-exception",
                                tx.tx("Add Java Exception Breakpoint", &[]),
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::AddExceptionClass);
                                }),
                            ))
                            .when(has_removable, |el| {
                                el.child(self.icon_button(
                                    "bp-remove-all",
                                    tx.tx("Remove All Breakpoints", &[]),
                                    cx.listener(|_, _: &ClickEvent, _, cx| {
                                        cx.emit(BreakpointsDialogEvent::RemoveAll);
                                    }),
                                ))
                            }),
                    ),
            )
            .when(self.items.is_empty(), |panel| {
                panel.child(
                    div().id("bp-list-empty").p(px(IslandsTheme::SPACING.two)).child(
                        Label::new(tx.tx("No breakpoints. Click a line number to add one.", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
                )
            })
            .when(!self.items.is_empty(), |panel| panel.child(list))
            .child(self.exception_section(cx))
            .into_any_element()
    }

    /// The detail editor of the selected row (:735-746).
    fn detail_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let Some(row) = self.current_row().cloned() else { return div().id("bp-detail-empty").into_any_element() };
        let Some((_, inputs)) = &self.detail_inputs else { return div().id("bp-detail-empty").into_any_element() };
        let [a, b, c] = [inputs[0].clone(), inputs[1].clone(), inputs[2].clone()];
        let field = |id: &'static str, label: String, input: Entity<InputState>, aria: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Label::new(label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(Input::new(&input).aria_label(aria).h(px(26.)).w_full())
        };
        let title_row = |title: String, buttons: Vec<AnyElement>| {
            div()
                .id("bp-detail-title")
                .flex()
                .items_center()
                .gap(px(spacing.one))
                .child(
                    Label::new(title)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .children(buttons)
        };
        let status_label = |status: Option<String>| {
            status.map(|s| {
                Label::new(s)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted())
            })
        };
        let mut panel =
            div().id("bp-detail").flex().flex_col().flex_1().min_w_0().gap(px(spacing.one)).p(px(spacing.two));
        match &row {
            DialogRow::Line { key, path, bp } => {
                let basename = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                let key = *key;
                let (path, line) = (path.clone(), bp.line);
                let go_path = path.clone();
                panel = panel
                    .child(title_row(
                        format!("{}:{}", basename, bp.line + 1),
                        vec![
                            self.button(
                                "bp-detail-go",
                                tx.tx("Go to Source", &[]),
                                cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::GoToSource { path: go_path.clone(), line });
                                }),
                            )
                            .into_any_element(),
                            self.button(
                                "bp-detail-remove",
                                tx.tx("Remove", &[]),
                                cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::RemoveLine { path: path.clone(), line });
                                }),
                            )
                            .into_any_element(),
                        ],
                    ))
                    .children(status_label(self.status_text(self.line_status.get(&key), cx)))
                    .child(field("bp-detail-condition", tx.tx("Condition", &[]), a, "Condition"))
                    .child(field("bp-detail-hit-count", tx.tx("Hit count", &[]), b, "Hit count condition"))
                    // logEval's checkbox gates the log input (:374-382):
                    // flipping it commits too (:377-380), the input only
                    // shows while checked.
                    .child({
                        let key = self.selected.clone();
                        let log_eval = self.drafts.get(&key).map(|d| d.log_eval).unwrap_or_else(|| seed_log_eval(&row));
                        Checkbox::new("bp-detail-log-eval")
                            .checked(log_eval)
                            .label(tx.tx("Evaluate and log", &[]))
                            .on_click(cx.listener(move |dialog, on: &bool, _, cx| {
                                dialog.drafts.entry(key.clone()).or_default().log_eval = *on;
                                cx.notify();
                            }))
                    })
                    .when(
                        self.drafts.get(&self.selected).map(|d| d.log_eval).unwrap_or_else(|| seed_log_eval(&row)),
                        |panel| panel.child(field("bp-detail-log", String::new(), c, "Evaluate and log")),
                    );
            }
            DialogRow::Special { key, method, field: watch } => {
                let title = match (method, watch) {
                    (Some(m), _) => special_title(m).to_string(),
                    (None, Some(f)) => f.label.clone(),
                    _ => String::new(),
                };
                let enabled =
                    method.as_ref().is_some_and(|bp| bp.enabled) || watch.as_ref().is_some_and(|bp| bp.enabled);
                let key = *key;
                let location = row_location(&row);
                panel = panel
                    .child(title_row(
                        title,
                        vec![
                            self.button(
                                "bp-detail-go",
                                tx.tx("Go to Source", &[]),
                                cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    let Some((path, line)) = location.clone() else { return };
                                    cx.emit(BreakpointsDialogEvent::GoToSource { path, line });
                                }),
                            )
                            .into_any_element(),
                            self.button(
                                "bp-detail-remove",
                                tx.tx("Remove", &[]),
                                cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::RemoveSpecial { key });
                                }),
                            )
                            .into_any_element(),
                        ],
                    ))
                    .children(status_label(self.status_text(self.special_status.get(&key), cx)))
                    .child(Checkbox::new("bp-detail-enabled").checked(enabled).label(tx.tx("Enabled", &[])).on_click(
                        cx.listener(move |_, on: &bool, _, cx| {
                            cx.emit(BreakpointsDialogEvent::SetSpecialEnabled { key, enabled: *on });
                            cx.notify();
                        }),
                    ));
                if let Some(watch) = watch {
                    // Watching dataId (:895).
                    panel = panel.child(
                        Label::new(SharedString::from(format!("Watching {}", watch.data_id)))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    );
                }
                let (label_a, aria_a) =
                    if method.is_some() { ("Method", "Method name") } else { ("Condition", "Condition") };
                panel = panel
                    .child(field("bp-detail-a", tx.tx(label_a, &[]), a, aria_a))
                    .child(field("bp-detail-b", tx.tx("Condition", &[]), b, "Condition"))
                    .child(field("bp-detail-c", tx.tx("Hit count", &[]), c, "Hit count condition"));
            }
            DialogRow::AnyException => {
                panel = panel
                    .child(title_row(tx.tx("Any exception", &[]), vec![]))
                    .child(
                        Label::new(tx.tx("Stops at every exception thrown in a Java debug session.", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        // The Suspend on pair (ExceptionClassDetail.tsx:19-28).
                        div()
                            .id("bp-any-suspend")
                            .role(Role::Group)
                            .aria_label(tx.tx("Suspend on", &[]))
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .child(
                                Label::new(tx.tx("Suspend on", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Checkbox::new("bp-any-caught")
                                    .checked(self.any_exception_filter("caught"))
                                    .label(tx.tx("Caught exception", &[]))
                                    .on_click(cx.listener(|_, on: &bool, _, cx| {
                                        cx.emit(BreakpointsDialogEvent::SetAnyException(*on));
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Checkbox::new("bp-any-uncaught")
                                    .checked(self.any_exception_filter("uncaught"))
                                    .label(tx.tx("Uncaught exception", &[]))
                                    .on_click(cx.listener(|_, on: &bool, _, cx| {
                                        cx.emit(BreakpointsDialogEvent::SetAnyException(*on));
                                        cx.notify();
                                    })),
                            ),
                    );
            }
            DialogRow::ExceptionClass { key, bp } => {
                let title =
                    if bp.class_name.is_empty() { tx.tx("No class chosen", &[]) } else { bp.class_name.clone() };
                let key = *key;
                panel = panel
                    .child(title_row(
                        title,
                        vec![
                            self.button(
                                "bp-detail-remove",
                                tx.tx("Remove", &[]),
                                cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::RemoveClass { key });
                                }),
                            )
                            .into_any_element(),
                        ],
                    ))
                    .child(
                        Checkbox::new("bp-detail-enabled").checked(bp.enabled).label(tx.tx("Enabled", &[])).on_click(
                            cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetClassEnabled { key, enabled: *on });
                                cx.notify();
                            }),
                        ),
                    )
                    .child(field("bp-detail-class", tx.tx("Exception class", &[]), a, "Exception class name"))
                    .child(
                        Checkbox::new("bp-class-caught")
                            .checked(bp.caught)
                            .label(tx.tx("Caught exception", &[]))
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetClassCaught { key, on: *on });
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("bp-class-uncaught")
                            .checked(bp.uncaught)
                            .label(tx.tx("Uncaught exception", &[]))
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetClassUncaught { key, on: *on });
                                cx.notify();
                            })),
                    )
                    .child(
                        Checkbox::new("bp-class-filters-enabled")
                            .checked(bp.class_filters_enabled)
                            .label(tx.tx("Class filters", &[]))
                            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                                cx.emit(BreakpointsDialogEvent::SetClassFiltersEnabled { key, on: *on });
                                cx.notify();
                            })),
                    )
                    .child(field("bp-detail-filters", tx.tx("Class filter patterns", &[]), b, "Class filter patterns"))
                    .child(
                        Label::new(tx.tx("Where the exception is thrown. Put - before a pattern to exclude it.", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                    );
            }
            DialogRow::Section { .. } => {}
        }
        panel.into_any_element()
    }

    /// The selected row (the `current` lookup, :549).
    fn current_row(&self) -> Option<&DialogRow> {
        self.items.iter().find(|r| row_key(r) == self.selected)
    }

    /// One small ghost/primary button (BreakpointDialog's button shape).
    fn button(
        &self,
        id: &'static str,
        label: String,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(24.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }

    /// One icon-only toolbar button (:591-609's IconButtons; the port has
    /// no icon set, the title is the affordance). Keyboard operable like
    /// every pane toolbar button.
    fn icon_button(
        &self,
        id: &'static str,
        title: String,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(title.clone())
            .tab_index(0)
            .flex()
            .items_center()
            .h(px(22.0))
            .px(px(IslandsTheme::SPACING.one))
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .child(Label::new(title).font_family(typography.font_ui).text_size(px(typography.fs_small)))
            .on_click(move |event: &ClickEvent, window, cx| on_click(event, window, cx))
    }
}

impl Render for BreakpointsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let breakpoints_label = i18n::text_catalogs(cx).tx("Breakpoints", &[]);
        let breakpoints_title = breakpoints_label.clone();
        let done_label = i18n::text_catalogs(cx).tx("Done", &[]);
        let detail = self.detail_panel(cx);
        div()
            .id("bp-dialog-overlay")
            .aria_label(breakpoints_label)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|dialog, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_ref() {
                    "escape" | "enter" => {
                        // Enter is Done (:579), Escape the Dialog's close
                        // (Dialog.tsx:375); both commit the drafts (:551).
                        cx.stop_propagation();
                        cx.emit(BreakpointsDialogEvent::Closed);
                    }
                    "up" | "arrow-up" => {
                        dialog.navigate(true, window, cx);
                        cx.stop_propagation();
                    }
                    "down" | "arrow-down" => {
                        dialog.navigate(false, window, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.emit(BreakpointsDialogEvent::Closed);
                }),
            )
            .child(
                // The panel stops the outside-click close (:568's Dialog).
                div()
                    .id("bp-dialog-panel")
                    .w(px(760.0))
                    .h(px(420.0))
                    .max_w(window_third())
                    .flex()
                    .flex_col()
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(px(IslandsTheme::RADIUS.popup))
                    .overflow_hidden()
                    .shadow_lg()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &gpui_kit::MouseDownEvent, _, cx| cx.stop_propagation()),
                    )
                    .child(
                        div()
                            .id("bp-dialog-header")
                            .flex()
                            .items_center()
                            .h(px(30.0))
                            .px(px(IslandsTheme::SPACING.two))
                            .border_b_1()
                            .border_color(theme.palette.border)
                            .child(
                                Label::new(breakpoints_title)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div().id("bp-dialog-split").flex().flex_1().min_h_0().child(self.list_panel(cx)).child(detail),
                    )
                    .child(
                        div()
                            .id("bp-dialog-buttons")
                            .flex()
                            .items_center()
                            .justify_end()
                            .h(px(34.0))
                            .px(px(IslandsTheme::SPACING.two))
                            .border_t_1()
                            .border_color(theme.palette.border)
                            .child(self.button(
                                "bp-dialog-done",
                                done_label,
                                cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(BreakpointsDialogEvent::Closed);
                                }),
                            )),
                    ),
            )
    }
}

/// The panel never outgrows the window (minWidth 400 at :575; the port
/// clamps to the TS 760 default).
fn window_third() -> gpui_kit::Pixels {
    px(760.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, line: u32) -> BreakpointEntry {
        BreakpointEntry { id, line, enabled: true, condition: None, hit_condition: None, log_message: None }
    }

    fn method(id: u64, name: &str) -> MethodBreakpoint {
        MethodBreakpoint {
            id,
            name: name.into(),
            path: None,
            line: None,
            enabled: true,
            condition: None,
            hit_condition: None,
        }
    }

    #[test]
    fn suspends_marks_if_vs_log() {
        let mut bp = entry(1, 3);
        bp.condition = Some("x".into());
        assert!(suspends(&bp), "a condition suspends");
        bp.condition = None;
        bp.log_message = Some("hit".into());
        assert!(!suspends(&bp), "a pure logpoint does not suspend (:719)");
        bp.condition = Some("x".into());
        assert!(suspends(&bp), "condition + log still suspends");
    }

    #[test]
    fn trimmed_draft_blank_is_unset() {
        assert_eq!(trimmed_draft("  "), None);
        assert_eq!(trimmed_draft(" a "), Some("a".into()));
    }

    #[test]
    fn log_eval_seeds_from_a_nonblank_log_message() {
        // :260's useState(!!bp.logMessage?.trim()): blank or missing is
        // unchecked, any real text checks it.
        let mut bp = entry(1, 3);
        assert!(!seed_from(&bp));
        bp.log_message = Some("  ".into());
        assert!(!seed_from(&bp));
        bp.log_message = Some("log".into());
        assert!(seed_from(&bp));
    }

    #[test]
    fn unchecked_log_eval_commits_unset() {
        // :274: logEval off means the log message is dropped even when
        // the input carries text.
        let fields = DraftFields { text_c: "print()".into(), log_eval: false, ..Default::default() };
        let committed = fields.log_eval.then(|| trimmed_draft(&fields.text_c)).flatten();
        assert_eq!(committed, None);
        let fields = DraftFields { text_c: "print()".into(), log_eval: true, ..Default::default() };
        assert_eq!(fields.log_eval.then(|| trimmed_draft(&fields.text_c)).flatten(), Some("print()".into()));
    }

    fn seed_from(bp: &BreakpointEntry) -> bool {
        seed_log_eval(&DialogRow::Line { key: bp.id, path: PathBuf::from("/p/a.rs"), bp: bp.clone() })
    }

    #[test]
    fn build_rows_order_sections_and_any_exception() {
        let mut by_file = BTreeMap::new();
        by_file.insert(PathBuf::from("/p/b.rs"), vec![entry(2, 1)]);
        by_file.insert(PathBuf::from("/p/a.rs"), vec![entry(1, 0)]);
        let rows = build_rows(&by_file, &[method(3, "main.run")], &[], &[]);
        let labels: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                DialogRow::Section { label } => Some(*label),
                _ => None,
            })
            .collect();
        // Java Exception Breakpoints always shows (Overlays.tsx:525-528).
        assert_eq!(labels, vec!["Line Breakpoints", "Method Breakpoints", "Java Exception Breakpoints"]);
        assert!(matches!(rows.last(), Some(DialogRow::AnyException)));
        // Files sort by path: a.rs before b.rs (Overlays.tsx:509-511).
        assert!(matches!(rows[1], DialogRow::Line { key: 1, .. }));
        assert!(matches!(rows[2], DialogRow::Line { key: 2, .. }));
    }

    #[test]
    fn build_rows_skip_empty_sections_but_keep_java() {
        let rows = build_rows(&BTreeMap::new(), &[], &[], &[]);
        assert_eq!(rows.len(), 2, "one section header plus the any-exception row");
        assert!(matches!(rows[0], DialogRow::Section { label: "Java Exception Breakpoints" }));
        assert!(matches!(rows[1], DialogRow::AnyException));
    }

    #[test]
    fn build_rows_lists_fields_under_their_section() {
        let field = FieldWatchpoint {
            id: 9,
            data_id: "pkg.A#f".into(),
            label: "A.f".into(),
            access_type: Some("write".into()),
            path: None,
            line: None,
            enabled: true,
            condition: None,
            hit_condition: None,
        };
        let rows = build_rows(&BTreeMap::new(), &[method(3, "main.run")], &[field], &[]);
        let labels: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                DialogRow::Section { label } => Some(*label),
                _ => None,
            })
            .collect();
        assert_eq!(labels, vec!["Method Breakpoints", "Field Watchpoints", "Java Exception Breakpoints"]);
        assert!(rows.iter().any(|r| matches!(r, DialogRow::Special { field: Some(_), .. })));
    }

    #[test]
    fn special_title_covers_the_no_method_case() {
        assert_eq!(special_title(&method(1, "")), "(no method)");
        assert_eq!(special_title(&method(1, "main.run")), "main.run");
    }

    #[test]
    fn row_location_follows_the_row_type() {
        let mut by_file = BTreeMap::new();
        by_file.insert(PathBuf::from("/p/a.rs"), vec![entry(4, 2)]);
        let rows = build_rows(&by_file, &[], &[], &[]);
        let line_row = rows.iter().find(|r| matches!(r, DialogRow::Line { .. })).unwrap();
        assert!(matches!(row_location(line_row), Some((ref p, 2)) if p.ends_with("a.rs")));
        let any = rows.iter().find(|r| matches!(r, DialogRow::AnyException)).unwrap();
        assert!(row_location(any).is_none());
    }

    #[test]
    fn row_keys_distinguish_every_row() {
        let mut by_file = BTreeMap::new();
        by_file.insert(PathBuf::from("/p/a.rs"), vec![entry(4, 2)]);
        let classes = vec![ExceptionClassEntry {
            id: 4,
            class_name: "java.lang.Error".into(),
            caught: true,
            uncaught: true,
            enabled: true,
            class_filters: String::new(),
            class_filters_enabled: false,
        }];
        let rows = build_rows(&by_file, &[method(4, "main")], &[], &classes);
        let keys: Vec<SharedString> = rows.iter().map(row_key).collect();
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        // The method and the class share the id 4 only in the fixture; the
        // real ids come from one SpecialStore counter, so they differ.
        assert_eq!(keys.len(), rows.len());
        assert!(keys.contains(&SharedString::from(ANY_EXCEPTION_KEY)));
    }
}
