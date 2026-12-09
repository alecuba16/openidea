//! The deployment Sync dialog (deployment/SyncDialog.tsx): local and
//! deployed files side by side, one chosen action per row (the TS
//! `choices`), the "N of M files will change" count and Synchronize All.
//!
//! The TS dialog renders an embedded per-file diff under the file
//! table (SyncPreview over `createDeploymentComparison`); the port
//! keeps the file table and the step semantics (model.ts's
//! defaultSyncAction / syncChoices / syncSteps and store.ts's
//! patchSync: choices default per status, each row's picker only
//! offers the actions its sides exist for, Synchronize All sends the
//! non-skip rows to `deploy_sync`). Content comparison ("Compare by:
//! Binary Content") and the per-row diff preview stay un-ported: they
//! need a remote file read op the host does not expose
//! (`ide-remote` reads through `with_deployment` only inside
//! transfer flows), an honest gap, not a stub.
//!
//! Keyboard: up/down move within the file list, space cycles the
//! selected row's choice, Enter synchronizes the selected row's step,
//! Escape closes; the footer buttons are tabbable.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Window, div, px};
use ide_remote::deploy::{SyncAction, SyncEntry, SyncStatus};
use std::collections::BTreeMap;

const LIST_HEIGHT: f32 = 320.0;

/// One row's chosen operation (model.ts's `SyncChoice`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncChoice {
    Skip,
    Upload,
    Download,
    DeleteRemote,
    DeleteLocal,
}

impl SyncChoice {
    /// The TS picker's visible pair (CHOICES, SyncDialog.tsx:40-46).
    fn symbol(self) -> &'static str {
        match self {
            SyncChoice::Skip => "—",
            SyncChoice::Upload => "→",
            SyncChoice::Download => "←",
            SyncChoice::DeleteRemote => "× →",
            SyncChoice::DeleteLocal => "← ×",
        }
    }

    fn label_key(self) -> &'static str {
        match self {
            SyncChoice::Skip => "Skip",
            SyncChoice::Upload => "Upload",
            SyncChoice::Download => "Download",
            SyncChoice::DeleteRemote => "Delete remote",
            SyncChoice::DeleteLocal => "Delete local",
        }
    }

    /// The op sent to `deploy_sync`; Skip stays out of the batch
    /// (syncSteps, model.ts:87-91).
    fn action(self) -> Option<SyncAction> {
        match self {
            SyncChoice::Skip => None,
            SyncChoice::Upload => Some(SyncAction::Upload),
            SyncChoice::Download => Some(SyncAction::Download),
            SyncChoice::DeleteRemote => Some(SyncAction::DeleteRemote),
            SyncChoice::DeleteLocal => Some(SyncAction::DeleteLocal),
        }
    }
}

/// defaultSyncAction (model.ts:58-70): the row's preselected choice.
pub fn default_sync_action(status: SyncStatus) -> SyncChoice {
    match status {
        SyncStatus::LocalOnly | SyncStatus::LocalNewer | SyncStatus::Different => SyncChoice::Upload,
        SyncStatus::RemoteOnly | SyncStatus::RemoteNewer => SyncChoice::Download,
        SyncStatus::Same => SyncChoice::Skip,
    }
}

/// syncChoices (model.ts:73-80): actions that make sense for a row —
/// deleting needs the file on that side.
pub fn sync_choices(entry: &SyncEntry) -> Vec<SyncChoice> {
    let mut out = vec![SyncChoice::Skip];
    if entry.local.is_some() {
        out.push(SyncChoice::Upload);
    }
    if entry.remote.is_some() {
        out.push(SyncChoice::Download);
        out.push(SyncChoice::DeleteRemote);
    }
    if entry.local.is_some() {
        out.push(SyncChoice::DeleteLocal);
    }
    out
}

/// syncSteps (model.ts:87-91): the non-skip rows in path order.
pub fn sync_steps(entries: &[SyncEntry], choices: &BTreeMap<String, SyncChoice>) -> Vec<ide_remote::deploy::SyncStep> {
    entries
        .iter()
        .filter_map(|entry| {
            let choice = *choices.get(&entry.path)?;
            let action = choice.action()?;
            Some(ide_remote::deploy::SyncStep { path: entry.path.clone(), action })
        })
        .collect()
}

/// STATUS (SyncDialog.tsx:32-39): the row's status title.
fn status_key(status: SyncStatus) -> &'static str {
    match status {
        SyncStatus::LocalOnly => "Local only",
        SyncStatus::RemoteOnly => "Remote only",
        SyncStatus::LocalNewer => "Local is newer",
        SyncStatus::RemoteNewer => "Remote is newer",
        SyncStatus::Different => "Contents differ",
        SyncStatus::Same => "Identical",
    }
}

/// formatSize (model.ts:221-231).
fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut v = bytes as f64 / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let n = if v < 10.0 { format!("{v:.1}") } else { format!("{}", v.round() as u64) };
    format!("{n} {}", UNITS[i])
}

/// How the dialog resolves: the shell runs the transfer and closes.
#[derive(Clone, Debug, PartialEq)]
pub enum SyncDialogEvent {
    /// Synchronize All: the non-skip steps (runSync's "all" mode closes
    /// the dialog after the batch, actions.tsx:457).
    SynchronizeAll { steps: Vec<ide_remote::deploy::SyncStep> },
    /// Cancel / Escape / the close button (closeSync, actions.tsx:375).
    Closed,
}

/// The Sync dialog's state (store.ts's SyncDialogState, the fields the
/// table renders: server name, entries, per-path choices, error).
pub struct SyncDialog {
    server_id: String,
    server_name: String,
    entries: Vec<SyncEntry>,
    /// Per-path chosen operation, defaulting per status
    /// (initialSyncChoices, model.ts:82-84).
    choices: BTreeMap<String, SyncChoice>,
    error: Option<String>,
    selected: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    list_focus_handle: FocusHandle,
}

impl SyncDialog {
    pub fn new(server_id: String, server_name: String, entries: Vec<SyncEntry>, cx: &mut Context<Self>) -> Self {
        let choices = entries.iter().map(|entry| (entry.path.clone(), default_sync_action(entry.status))).collect();
        let selected = entries.first().map(|entry| entry.path.clone());
        Self {
            server_id,
            server_name,
            entries,
            choices,
            error: None,
            selected,
            focus_handle: cx.focus_handle(),
            close_focus_handle: cx.focus_handle(),
            list_focus_handle: cx.focus_handle(),
        }
    }

    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.list_focus_handle, cx);
        cx.notify();
    }

    /// One row's picker: the next choice in the row's own order
    /// (SyncDialog.tsx:238's space cycling).
    fn cycle_choice(&mut self, cx: &mut Context<Self>) {
        let Some(selected) = self.selected.clone() else { return };
        let Some(entry) = self.entries.iter().find(|e| e.path == selected) else { return };
        let order = sync_choices(entry);
        let current = self.choices.get(&selected).copied().unwrap_or(SyncChoice::Skip);
        let index = order.iter().position(|c| *c == current).unwrap_or(0);
        let next = order[(index + 1) % order.len()];
        self.choices.insert(selected, next);
        cx.notify();
    }

    fn steps(&self) -> Vec<ide_remote::deploy::SyncStep> {
        sync_steps(&self.entries, &self.choices)
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.entries.is_empty() {
            return;
        }
        let index = self.entries.iter().position(|e| Some(&e.path) == self.selected.as_ref());
        let next = match index {
            Some(i) => {
                if down {
                    (i + 1).min(self.entries.len() - 1)
                } else {
                    i.saturating_sub(1)
                }
            }
            None => 0,
        };
        self.selected = Some(self.entries[next].path.clone());
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SyncDialogEvent::Closed);
    }

    /// The selected row's step, if it carries an operation (the TS
    /// Synchronize Selected arm's `selectedSteps`).
    fn selected_step(&self) -> Option<ide_remote::deploy::SyncStep> {
        let selected = self.selected.as_ref()?;
        let entry = self.entries.iter().find(|e| &e.path == selected)?;
        let action = self.choices.get(&entry.path)?.action()?;
        Some(ide_remote::deploy::SyncStep { path: entry.path.clone(), action })
    }

    fn row(&mut self, entry: &SyncEntry, index: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let path = entry.path.clone();
        let selected = self.selected.as_ref() == Some(&path);
        let choice = self.choices.get(&entry.path).copied().unwrap_or(SyncChoice::Skip);
        let status_title = tx.tx(status_key(entry.status), &[]).to_string();
        let status_color = match entry.status {
            SyncStatus::Same => theme.ink_faint(),
            SyncStatus::LocalOnly | SyncStatus::LocalNewer | SyncStatus::Different => theme.ink(),
            SyncStatus::RemoteOnly | SyncStatus::RemoteNewer => theme.ink_secondary(),
        };
        let local_size = entry.local.map(|s| format_size(s.size)).unwrap_or_default();
        let remote_size = entry.remote.map(|s| format_size(s.size)).unwrap_or_default();
        let choice_label = format!("{} {}", choice.symbol(), tx.tx(choice.label_key(), &[]));
        let status_label = status_title.clone();
        div()
            .id(SharedString::from(format!("sync-row-{index}")))
            .flex()
            .items_center()
            .gap(px(spacing.two))
            .h(px(26.0))
            .px(px(spacing.two))
            .when(selected, |s| s.bg(theme.palette.bg_stripe_hover))
            .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
            .on_click({
                let path = path.clone();
                cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.selected = Some(path.clone());
                    cx.notify();
                })
            })
            .child(
                Label::new(path.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(status_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(status_color),
            )
            .child(div().id(format!("sync-row-local-{index}")).flex_1())
            .child(
                Label::new(local_size)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
            .child(
                Label::new(choice_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(remote_size)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_tiny))
                    .text_color(theme.ink_muted()),
            )
            .into_any_element()
    }
}

impl Focusable for SyncDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EventEmitter<SyncDialogEvent> for SyncDialog {}

impl Render for SyncDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let steps_now = self.steps();
        let title =
            tx.tx("Diff Between 'local files' and 'files on {server}'", &[("server", &self.server_name)]).to_string();
        let note = tx
            .tx(
                "{n} of {total} files will change",
                &[("n", &steps_now.len().to_string()), ("total", &self.entries.len().to_string())],
            )
            .to_string();
        let close_label = tx.tx("Cancel", &[]).to_string();
        let sync_label = tx.tx("Synchronize All", &[]).to_string();
        let empty_label = tx.tx("No matching differences", &[]).to_string();
        let close_top_label = tx.tx("Close", &[]).to_string();
        let close_focus = self.close_focus_handle.clone();
        let list_focus = self.list_focus_handle.clone();
        let entries = self.entries.clone();
        let steps = self.steps();
        let has_steps = !steps.is_empty();
        let error = self.error.clone();

        let mut items: Vec<gpui_kit::AnyElement> = Vec::new();
        for (index, entry) in entries.iter().enumerate() {
            items.push(self.row(entry, index, cx));
        }

        let list = div()
            .id("sync-files")
            .flex()
            .flex_col()
            .h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .px(px(spacing.one))
            .track_focus(&list_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| match event.keystroke.key.as_str() {
                "escape" => {
                    cx.stop_propagation();
                    this.close(cx);
                }
                "down" => {
                    cx.stop_propagation();
                    this.move_selection(true, cx);
                }
                "up" => {
                    cx.stop_propagation();
                    this.move_selection(false, cx);
                }
                "space" => {
                    cx.stop_propagation();
                    this.cycle_choice(cx);
                }
                "enter" => {
                    // Enter synchronizes the selected file (the TS
                    // Synchronize Selected arm); the shell runs the one
                    // step and refreshes the row.
                    cx.stop_propagation();
                    if let Some(step) = this.selected_step() {
                        cx.emit(SyncDialogEvent::SynchronizeAll { steps: vec![step] });
                    }
                }
                _ => {}
            }))
            .when(items.is_empty(), |s| {
                s.child(
                    div().id("sync-empty").flex().items_center().h(px(24.0)).px(px(spacing.two)).child(
                        Label::new(empty_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_faint()),
                    ),
                )
            })
            .children(items);

        let cancel_button = div()
            .id("sync-cancel")
            .role(Role::Button)
            .aria_label(close_label.clone())
            .track_focus(&tabbable(cx))
            .tab_index(0)
            .h(px(28.0))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .bg(theme.palette.bg_tree_hover)
            .hover(|s| s.bg(theme.palette.bg_stripe_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.close(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    this.close(cx);
                }
            }))
            .child(
                Label::new(close_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );

        let sync_button = div()
            .id("sync-all")
            .role(Role::Button)
            .aria_label(sync_label.clone())
            .track_focus(&tabbable(cx))
            .tab_index(0)
            .h(px(28.0))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .bg(theme.accent())
            .hover(|s| s.opacity(0.9))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .when(!has_steps, |s| s.opacity(0.5))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if has_steps {
                    cx.emit(SyncDialogEvent::SynchronizeAll { steps: this.steps() });
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && has_steps {
                    cx.stop_propagation();
                    cx.emit(SyncDialogEvent::SynchronizeAll { steps: this.steps() });
                }
            }))
            .child(
                Label::new(sync_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.palette.fg_on_accent),
            );

        let panel = div()
            .id("sync-panel")
            .w(px(640.0))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("sync-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("sync-close")
                            .role(Role::Button)
                            .aria_label(close_top_label.clone())
                            .track_focus(&close_focus)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.close(cx)))
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                    cx.stop_propagation();
                                    this.close(cx);
                                }
                            }))
                            .child(
                                Label::new(close_top_label.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            .child(
                div()
                    .id("sync-body")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.two))
                    .p(px(spacing.two))
                    .children(
                        error
                            .map(|message| {
                                div().id("sync-error").child(
                                    Label::new(message)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.danger()),
                                )
                            })
                            .into_iter()
                            .collect::<Vec<_>>(),
                    )
                    .child(list)
                    .child(
                        div().id("sync-note").child(
                            Label::new(note)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink_muted()),
                        ),
                    ),
            )
            .child(
                div()
                    .id("sync-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.one))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(div().id("sync-footer-spacer").flex_1())
                    .child(cancel_button)
                    .child(sync_button),
            );

        let overlay_focus = self.focus_handle.clone();
        div()
            .id("sync-overlay")
            .absolute()
            .size_full()
            .top_0()
            .left_0()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.four * 2.0))
            .bg(theme.frame().opacity(0.5))
            .track_focus(&overlay_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key.as_str() == "escape" {
                    cx.stop_propagation();
                    this.close(cx);
                }
            }))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_remote::deploy::FileStamp;

    fn entry(path: &str, status: SyncStatus, local: bool, remote: bool) -> SyncEntry {
        let stamp = FileStamp { size: 10, mtime: Some(100) };
        SyncEntry {
            path: path.into(),
            remote_path: format!("/srv/{path}"),
            local: local.then_some(stamp),
            remote: remote.then_some(stamp),
            status,
        }
    }

    /// defaultSyncAction (model.ts:58-70).
    #[test]
    fn defaults_follow_the_ts_status_map() {
        assert_eq!(default_sync_action(SyncStatus::LocalOnly), SyncChoice::Upload);
        assert_eq!(default_sync_action(SyncStatus::LocalNewer), SyncChoice::Upload);
        assert_eq!(default_sync_action(SyncStatus::Different), SyncChoice::Upload);
        assert_eq!(default_sync_action(SyncStatus::RemoteOnly), SyncChoice::Download);
        assert_eq!(default_sync_action(SyncStatus::RemoteNewer), SyncChoice::Download);
        assert_eq!(default_sync_action(SyncStatus::Same), SyncChoice::Skip);
    }

    /// syncChoices (model.ts:73-80): each side's actions in TS order.
    #[test]
    fn choices_need_the_side_to_exist() {
        assert_eq!(
            sync_choices(&entry("a", SyncStatus::LocalOnly, true, false)),
            vec![SyncChoice::Skip, SyncChoice::Upload, SyncChoice::DeleteLocal]
        );
        assert_eq!(
            sync_choices(&entry("b", SyncStatus::RemoteOnly, false, true)),
            vec![SyncChoice::Skip, SyncChoice::Download, SyncChoice::DeleteRemote]
        );
        assert_eq!(
            sync_choices(&entry("c", SyncStatus::Different, true, true)),
            vec![
                SyncChoice::Skip,
                SyncChoice::Upload,
                SyncChoice::Download,
                SyncChoice::DeleteRemote,
                SyncChoice::DeleteLocal
            ]
        );
    }

    /// syncSteps (model.ts:87-91): skip left out, path order kept.
    #[test]
    fn steps_skip_the_skipped_rows() {
        let entries = vec![
            entry("keep", SyncStatus::LocalOnly, true, false),
            entry("same", SyncStatus::Same, true, true),
            entry("gone", SyncStatus::RemoteOnly, false, true),
        ];
        let choices: BTreeMap<_, _> = entries.iter().map(|e| (e.path.clone(), default_sync_action(e.status))).collect();
        let steps = sync_steps(&entries, &choices);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].path, "keep");
        assert_eq!(steps[0].action, SyncAction::Upload);
        assert_eq!(steps[1].path, "gone");
        assert_eq!(steps[1].action, SyncAction::Download);
    }

    /// formatSize (model.ts:221-231).
    #[test]
    fn sizes_format_like_the_ts() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_size(15 * 1024 * 1024), "15 MB");
    }
}
