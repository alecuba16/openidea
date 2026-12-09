//! The Directory Compare window section, the port of
//! `src/features/vcs/DirectoryCompare.tsx` in the React reference over
//! `fs_compare_directories`. The shell's previous surface was a text
//! listing in the diff view (main.rs diff_compare_directories); this is
//! the real table: rows grouped under their folders (directoryRows:157),
//! each side's name/size/date columns, the status filter toggles
//! (DirectoryCompare.tsx:52-57, default leftOnly/different/rightOnly), the
//! "Compare by" mode select (COMPARE_MODES :59-63, persisted like the
//! reference's MODE_KEY :65-70 through the settings store), Refresh
//! (:600-602), the "Filter by name" query (:645, directoryRows' matched set
//! :152-190), Synchronize Selected/All (:627-660) with the confirm dialog
//! (:478) over fs_synchronize_directories, and a click on a file row opens
//! that file's two-sided diff (directoryDiff:126 -> DiffEditor).

use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_vfs::{DirectoryCompareEntry, DirectoryCompareMode, DirectoryCompareStatus, EntryKind};
use std::path::PathBuf;

/// The overlay's geometry, the shell overlays' shared scale.
const PANEL_WIDTH: f32 = 860.0;
const PANEL_MAX_HEIGHT: f32 = 520.0;
const PANEL_TOP: f32 = 72.0;
const ROW_HEIGHT: f32 = 26.0;

/// What the shell learns from the overlay.
#[derive(Clone, Debug)]
pub enum DirectoryCompareEvent {
    Closed,
    /// A file row's click: open this path's two-sided diff.
    OpenDiff {
        path: String,
    },
    /// Re-run the compare, Refresh or a "Compare by" change: the mode is
    /// the new choice (a refresh keeps the current one), persisted by the
    /// shell together with the run (the TS saveMode + refresh pair,
    /// DirectoryCompare.tsx:610-618).
    Rerun {
        mode: DirectoryCompareMode,
    },
    /// Synchronize after the confirm: the shell owns the host call and
    /// refreshes when it lands (synchronize, DirectoryCompare.tsx:469+).
    Synchronize {
        operations: Vec<ide_vfs::DirectorySyncOperation>,
    },
}

/// One table row: a folder that heads its group, a plain section label
/// (one-sided folders' contents collapse into their parent row, TS
/// DirectoryRow:149) or an entry.
#[derive(Clone, Debug)]
pub enum DirectoryRow {
    Section(String),
    Folder(DirectoryCompareEntry),
    Entry(DirectoryCompareEntry),
}

/// The row's sync action (SyncAction, DirectoryCompare.tsx:82): the four
/// host actions plus the TS "none" that orders no operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncAction {
    None,
    CopyToLeft,
    CopyToRight,
    DeleteLeft,
    DeleteRight,
}

/// The mode's settings spelling (saveMode, DirectoryCompare.tsx:65-70).
pub fn mode_setting(mode: DirectoryCompareMode) -> &'static str {
    match mode {
        DirectoryCompareMode::Content => "content",
        DirectoryCompareMode::Text => "text",
        DirectoryCompareMode::Size => "size",
        DirectoryCompareMode::SizeAndTimestamp => "sizeAndTimestamp",
    }
}

/// COMPARE_MODES (DirectoryCompare.tsx:59-63): the mode select's options,
/// TS-verbatim labels in order.
pub const COMPARE_MODES: [(DirectoryCompareMode, &str); 4] = [
    (DirectoryCompareMode::Content, "Binary content"),
    (DirectoryCompareMode::Text, "Text"),
    (DirectoryCompareMode::Size, "Size"),
    (DirectoryCompareMode::SizeAndTimestamp, "Size and timestamp"),
];

/// syncChoices (DirectoryCompare.tsx:98-102): the actions a row cycles
/// through with a click, its default first. Pure.
pub fn sync_choices(entry: &DirectoryCompareEntry) -> Vec<SyncAction> {
    if entry.right_kind.is_none() {
        return vec![SyncAction::CopyToRight, SyncAction::DeleteLeft, SyncAction::None];
    }
    if entry.left_kind.is_none() {
        return vec![SyncAction::CopyToLeft, SyncAction::DeleteRight, SyncAction::None];
    }
    vec![SyncAction::None, SyncAction::CopyToRight, SyncAction::CopyToLeft]
}

/// syncOperations (DirectoryCompare.tsx:105-114): the batch for these rows,
/// skipping "none"; a copy onto an existing entry overwrites it. Pure.
pub fn sync_operations(
    entries: &[&DirectoryCompareEntry],
    action_of: &dyn Fn(&DirectoryCompareEntry) -> SyncAction,
) -> Vec<ide_vfs::DirectorySyncOperation> {
    entries
        .iter()
        .filter_map(|e| {
            let action = action_of(e);
            match action {
                SyncAction::None => None,
                SyncAction::DeleteLeft => Some(ide_vfs::DirectorySyncOperation {
                    path: e.path.clone(),
                    action: ide_vfs::DirectorySyncAction::DeleteLeft,
                    overwrite: false,
                }),
                SyncAction::DeleteRight => Some(ide_vfs::DirectorySyncOperation {
                    path: e.path.clone(),
                    action: ide_vfs::DirectorySyncAction::DeleteRight,
                    overwrite: false,
                }),
                SyncAction::CopyToLeft => Some(ide_vfs::DirectorySyncOperation {
                    path: e.path.clone(),
                    action: ide_vfs::DirectorySyncAction::CopyToLeft,
                    overwrite: e.left_kind.is_some(),
                }),
                SyncAction::CopyToRight => Some(ide_vfs::DirectorySyncOperation {
                    path: e.path.clone(),
                    action: ide_vfs::DirectorySyncAction::CopyToRight,
                    overwrite: e.right_kind.is_some(),
                }),
            }
        })
        .collect()
}

/// directoryRows (DirectoryCompare.tsx:157-190): entries grouped under a
/// row per folder (both-sided folder heads its group as a selectable row,
/// any other parent becomes a plain section label), `shown` filters by
/// status, `query` by path: a one-sided folder matches by its contents too
/// (the matched set owns the folder row, :183-184). Pure so the row order
/// unit-tests without a host.
pub fn directory_rows(
    entries: &[DirectoryCompareEntry],
    shown: &dyn Fn(DirectoryCompareStatus) -> bool,
    query: &str,
) -> Vec<DirectoryRow> {
    let directory =
        |e: &DirectoryCompareEntry| e.left_kind == Some(EntryKind::Dir) || e.right_kind == Some(EntryKind::Dir);
    let both = |e: &DirectoryCompareEntry| e.left_kind == Some(EntryKind::Dir) && e.right_kind == Some(EntryKind::Dir);
    fn parent_of(path: &str) -> &str {
        match path.rfind('/') {
            Some(at) => &path[..at],
            None => "",
        }
    }
    fn name_of(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }
    let by_path: std::collections::HashMap<&str, &DirectoryCompareEntry> =
        entries.iter().map(|e| (e.path.as_str(), e)).collect();
    let one_sided: std::collections::HashSet<&str> = entries
        .iter()
        .filter(|e| directory(e) && (e.left_kind.is_none() || e.right_kind.is_none()))
        .map(|e| e.path.as_str())
        .collect();
    // The outermost one-sided folder owning a path: the only row for its
    // whole subtree.
    let owner = |path: &str| -> Option<String> {
        let mut found = None;
        let mut p = parent_of(path);
        while !p.is_empty() {
            if one_sided.contains(p) {
                found = Some(p.to_string());
            }
            p = parent_of(p);
        }
        found
    };
    // The query's matched set (:183-184): a matching entry matches its
    // one-sided owner, so the folder row stays visible with its subtree.
    let q = query.trim().to_lowercase();
    let mut matched: std::collections::HashSet<String> = Default::default();
    if !q.is_empty() {
        for e in entries {
            if e.path.to_lowercase().contains(&q) {
                if let Some(top) = owner(&e.path) {
                    matched.insert(top);
                } else {
                    matched.insert(e.path.clone());
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<String, Vec<&DirectoryCompareEntry>> = Default::default();
    for e in entries {
        let hidden = !q.is_empty() && !matched.contains(&e.path);
        if both(e) || owner(&e.path).is_some() || !shown(e.status) || hidden {
            continue;
        }
        groups.entry(parent_of(&e.path).to_string()).or_default().push(e);
    }
    let mut rows: Vec<DirectoryRow> = Vec::new();
    for (parent, mut items) in groups {
        if let Some(folder) = by_path.get(parent.as_str()).filter(|f| both(f)) {
            rows.push(DirectoryRow::Folder((*folder).clone()));
        } else if !parent.is_empty() {
            rows.push(DirectoryRow::Section(parent));
        }
        items.sort_by_key(|e| name_of(&e.path).to_lowercase());
        rows.extend(items.into_iter().map(|e| DirectoryRow::Entry(e.clone())));
    }
    rows
}

/// DirectoryCompare.tsx:45-50's STATUS labels.
fn status_label(status: DirectoryCompareStatus, cx: &App) -> String {
    let tx = i18n::text_catalogs(cx);
    match status {
        DirectoryCompareStatus::LeftOnly => tx.tx("Only on left", &[]).to_string(),
        DirectoryCompareStatus::RightOnly => tx.tx("Only on right", &[]).to_string(),
        DirectoryCompareStatus::Different => tx.tx("Contents differ", &[]).to_string(),
        DirectoryCompareStatus::Equal => tx.tx("Identical", &[]).to_string(),
    }
}

/// SYNC_LABEL (DirectoryCompare.tsx:89-95): the sync cell's text.
fn sync_label(action: SyncAction, cx: &App) -> String {
    let tx = i18n::text_catalogs(cx);
    match action {
        SyncAction::None => tx.tx("Do nothing", &[]).to_string(),
        SyncAction::CopyToRight => tx.tx("Copy to Right", &[]).to_string(),
        SyncAction::CopyToLeft => tx.tx("Copy to Left", &[]).to_string(),
        SyncAction::DeleteLeft | SyncAction::DeleteRight => tx.tx("Delete", &[]).to_string(),
    }
}

/// model.ts formatSize: bytes, then KiB / MiB / GiB with one decimal.
pub fn format_size(size: f64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{value:.0} {}", UNITS[unit]) } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// model.ts formatTime: the locale's date and time.
pub fn format_time(ms: f64) -> String {
    // The shell formats in UTC fields; the reference leans on the
    // browser's locale. Same shape, minute precision.
    let secs = (ms / 1000.0) as i64;
    let days = secs / 86_400;
    let time = secs % 86_400;
    let (h, m) = (time / 3600, (time % 3600) / 60);
    let (y, mo, d) = civil_from_days(days);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

/// days-since-epoch to civil date (Howard Hinnant's algorithm).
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

/// The Directory Compare table overlay (DirectoryCompare.tsx:192+).
pub struct DirectoryCompareOverlay {
    theme: IslandsTheme,
    left: PathBuf,
    right: PathBuf,
    entries: Vec<DirectoryCompareEntry>,
    /// Status filter toggles (FILTERS' four, DirectoryCompare.tsx:52-57).
    show: [bool; 4],
    /// The current "Compare by" (COMPARE_MODES, :59-63); the initial value
    /// comes from the shell's run, changes re-run through Rerun.
    mode: DirectoryCompareMode,
    /// The "Filter by name" query's input state (:645).
    filter: Entity<InputState>,
    /// The selected row (current, :357): Synchronize Selected's target and
    /// the keyboard sync cycle's anchor.
    selected: Option<String>,
    /// Per-path sync action overrides (actions, :359); a row without one
    /// reads its syncChoices default (actionOf, :459).
    actions: std::collections::HashMap<String, SyncAction>,
    /// The confirm dialog's pending batch (confirmDialog, :478): how many
    /// operations, deletes and overwrites it counts, and the rows to sync
    /// once confirmed.
    confirm: Option<(usize, usize, usize, Vec<ide_vfs::DirectorySyncOperation>)>,
    /// The compare's progress while it runs (:656-657): "Compared N of M
    /// entries" once the total is known, "Scanned N entries" before.
    progress: Option<ide_vfs::DirectoryCompareProgress>,
    /// The "Compare by" select's state, rebuilt per render like the
    /// settings pages' selects.
    mode_select: Option<Entity<SelectState<Vec<String>>>>,
    /// True while the shell's compare or sync task runs (busy/operating,
    /// :654): the toolbar's buttons disable on it.
    operating: bool,
    focus_handle: FocusHandle,
    list_scroll: ScrollHandle,
}

impl EventEmitter<DirectoryCompareEvent> for DirectoryCompareOverlay {}

const FILTER_KEYS: [&str; 4] =
    ["Show files only on left", "Show different files", "Show identical files", "Show files only on right"];

/// The settings key the mode persists under (the port's stand-in for the
/// reference's localStorage MODE_KEY, DirectoryCompare.tsx:65); the
/// shell's Rerun handler writes it (saveMode, :610-618).
pub const MODE_SETTING_KEY: &str = "vcs.diff.directoryCompareMode";

impl DirectoryCompareOverlay {
    /// `entries` come from fs_compare_directories; the default filter set
    /// is DirectoryCompare.tsx:119's (equal hidden). `mode` is the stored
    /// "Compare by" the shell ran with.
    pub fn new(
        left: PathBuf,
        right: PathBuf,
        entries: Vec<DirectoryCompareEntry>,
        mode: DirectoryCompareMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder("Filter by name".to_string(), window, cx);
            state
        });
        cx.subscribe(&filter, |_this, _, _: &gpui_kit::component::input::InputEvent, cx| {
            // The query filters live on every keystroke (:645's onChange).
            cx.notify();
        })
        .detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            left,
            right,
            entries,
            show: [true, true, false, true],
            mode,
            filter,
            mode_select: None,
            selected: None,
            actions: Default::default(),
            confirm: None,
            progress: None,
            operating: false,
            focus_handle,
            list_scroll: ScrollHandle::new(),
        }
    }

    fn toggle_filter(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(slot) = self.show.get_mut(index) {
            *slot = !*slot;
        }
        cx.notify();
    }

    /// The title: `left <-> right` (directoryCompareTitle's shape).
    fn title(&self) -> String {
        format!("{} <-> {}", self.left.display(), self.right.display())
    }

    /// The compared roots, for the shell's per-file diff opens.
    pub fn left_path(&self) -> &PathBuf {
        &self.left
    }

    pub fn right_path(&self) -> &PathBuf {
        &self.right
    }

    /// The current "Compare by", for the shell's re-run.
    pub fn mode(&self) -> DirectoryCompareMode {
        self.mode
    }

    /// The stored mode the shell reads at open (loadMode,
    /// DirectoryCompare.tsx:66-70): the settings store's spelling, default
    /// content.
    pub fn stored_mode(cx: &App) -> DirectoryCompareMode {
        use ide_host::ops::project::settings_get_global;
        let stored = settings_get_global(&ide_gpui::platform::ipc::host(cx)).vcs.diff.directory_compare_mode;
        COMPARE_MODES
            .iter()
            .find(|(mode, _)| mode_setting(*mode) == stored)
            .map(|(mode, _)| *mode)
            .unwrap_or(DirectoryCompareMode::Content)
    }

    /// The shell reports the compare task's state: entries replace the
    /// table, the progress text clears (refresh's landing, :399-407).
    pub fn compare_landed(&mut self, entries: Vec<DirectoryCompareEntry>, cx: &mut Context<Self>) {
        self.entries = entries;
        self.progress = None;
        self.operating = false;
        // The selected row may have vanished in the re-run; the reference
        // re-points at the same path when it survives (:404).
        if let Some(path) = self.selected.clone() {
            if !self.entries.iter().any(|e| e.path == path) {
                self.selected = None;
            }
        }
        cx.notify();
    }

    /// A progress channel message while the compare runs (:395-398).
    pub fn compare_progress(&mut self, progress: ide_vfs::DirectoryCompareProgress, cx: &mut Context<Self>) {
        self.progress = Some(progress);
        cx.notify();
    }

    /// The shell flags the compare running (the disable state of the
    /// toolbar, idle, :654).
    pub fn set_operating(&mut self, operating: bool, cx: &mut Context<Self>) {
        self.operating = operating;
        cx.notify();
    }

    /// The sync task landed (synchronize's finally, :528-532): back to
    /// idle; the shell's refresh re-runs the compare right after.
    pub fn sync_landed(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        self.operating = false;
        self.actions.clear();
        cx.notify();
    }

    fn query(&self, cx: &App) -> String {
        self.filter.read(cx).value().to_string()
    }

    fn rows(&self, cx: &App) -> Vec<DirectoryRow> {
        let show = self.show;
        let query = self.query(cx);
        directory_rows(
            &self.entries,
            &move |s| match s {
                DirectoryCompareStatus::LeftOnly => show[0],
                DirectoryCompareStatus::Different => show[1],
                DirectoryCompareStatus::Equal => show[2],
                DirectoryCompareStatus::RightOnly => show[3],
            },
            &query,
        )
    }

    /// actionOf (:459): the row's override or its syncChoices default.
    fn action_of(&self, entry: &DirectoryCompareEntry) -> SyncAction {
        if let Some(action) = self.actions.get(&entry.path) {
            return *action;
        }
        sync_choices(entry).first().copied().unwrap_or(SyncAction::None)
    }

    /// cycle (:462-467): the row's action steps to its next choice.
    fn cycle(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some(entry) = self.entries.iter().find(|e| e.path == path).cloned() {
            let choices = sync_choices(&entry);
            let current = self.action_of(&entry);
            let next = choices
                .iter()
                .position(|c| *c == current)
                .map(|at| choices[(at + 1) % choices.len()])
                .or_else(|| choices.first().copied())
                .unwrap_or(SyncAction::None);
            self.actions.insert(path.to_string(), next);
            cx.notify();
        }
    }

    /// Synchronize's confirm step (:470-486): count the deletes and
    /// overwrites; destructive batches ask first with the TS message.
    fn arm_synchronize(&mut self, targets: Vec<DirectoryCompareEntry>, cx: &mut Context<Self>) {
        if self.operating {
            return;
        }
        let refs: Vec<&DirectoryCompareEntry> = targets.iter().collect();
        let ops = sync_operations(&refs, &|e| self.action_of(e));
        if ops.is_empty() {
            return;
        }
        let deletes = ops
            .iter()
            .filter(|o| {
                matches!(o.action, ide_vfs::DirectorySyncAction::DeleteLeft | ide_vfs::DirectorySyncAction::DeleteRight)
            })
            .count();
        let overwrites = ops.iter().filter(|o| o.overwrite).count();
        if deletes > 0 || overwrites > 0 {
            self.confirm = Some((ops.len(), deletes, overwrites, ops));
        } else {
            // Nothing destructive: the reference runs without a confirm.
            cx.emit(DirectoryCompareEvent::Synchronize { operations: ops });
        }
        cx.notify();
    }

    /// One side's cells for an entry (Side, DirectoryCompare.tsx:222-248).
    fn side_cells(&self, entry: &DirectoryCompareEntry, side: bool, folder_name: bool, _cx: &App) -> AnyElement {
        let (kind, size, modified) = if side {
            (entry.left_kind, entry.left_size, entry.left_modified)
        } else {
            (entry.right_kind, entry.right_size, entry.right_modified)
        };
        let name = if folder_name {
            entry.path.clone()
        } else {
            entry.path.rsplit('/').next().unwrap_or(&entry.path).to_string()
        };
        let size_text = size.map(format_size).unwrap_or_default();
        let date_text = modified.map(format_time).unwrap_or_default();
        let name_text = if kind.is_some() { name.clone() } else { String::new() };
        div()
            .id(if side { "dc-left-cells" } else { "dc-right-cells" })
            .flex()
            .flex_1()
            .items_center()
            .gap_2()
            .overflow_hidden()
            .child(div().flex_1().overflow_x_hidden().child(Label::new(name_text)))
            .child(div().w(px(70.0)).child(Label::new(size_text)))
            .child(div().w(px(110.0)).child(Label::new(date_text)))
            .into_any_element()
    }

    /// The confirm dialog's body (confirmDialog, DirectoryCompare.tsx:
    /// 478): the TS message with the batch's counts, Cancel and
    /// Synchronize buttons.
    fn confirm_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let tx = i18n::text_catalogs(cx);
        let Some((count, deletes, overwrites, ops)) = self.confirm.take() else {
            return div().into_any_element();
        };
        // The TS template (DirectoryCompare.tsx:478); the counts fill in
        // like the reference's tx template interpolation.
        let template =
            tx.tx("Synchronize {count} entries? {deletes} will be deleted and {overwrites} overwritten.", &[]);
        let message = template
            .replacen("{count}", &count.to_string(), 1)
            .replacen("{deletes}", &deletes.to_string(), 1)
            .replacen("{overwrites}", &overwrites.to_string(), 1);
        let cancel = tx.tx("Cancel", &[]).to_string();
        let go = tx.tx("Synchronize", &[]).to_string();
        self.confirm = Some((count, deletes, overwrites, ops.clone()));
        div()
            .id("dc-confirm")
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .bottom(px(0.))
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(p.border)
            .bg(p.bg_elev)
            .p_2()
            .child(div().flex_1().child(Label::new(message)))
            .child(Button::new("dc-confirm-cancel").label(cancel).small().on_click(cx.listener(|this, _, _, cx| {
                this.confirm = None;
                cx.notify();
            })))
            .child(Button::new("dc-confirm-go").label(go).small().primary().on_click(cx.listener(
                move |this, _, _, cx| {
                    let Some((_, _, _, ops)) = this.confirm.take() else { return };
                    this.operating = true;
                    cx.emit(DirectoryCompareEvent::Synchronize { operations: ops });
                    cx.notify();
                },
            )))
            .into_any_element()
    }

    fn panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let icon_variant = |cx: &App| {
            ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover)
        };
        let title = self.title();
        let rows = self.rows(cx);
        // The catalog borrows cx; every label is materialised up front so
        // the mutable uses below (entity spawns, subscriptions, row
        // elements) never overlap the borrow.
        let (
            close_label,
            refresh_label,
            sync_selected_label,
            sync_all_label,
            choose_left_label,
            choose_right_label,
            filter_labels,
            progress_text,
        ) = {
            let tx = i18n::text_catalogs(cx);
            let progress_text = self.progress.as_ref().map(|progress| {
                if let Some(total) = progress.total {
                    tx.tx(
                        "Compared {compared} of {total} entries",
                        &[("compared", &progress.compared.to_string()), ("total", &total.to_string())],
                    )
                    .to_string()
                } else {
                    tx.tx("Scanned {scanned} entries", &[("scanned", &progress.scanned.to_string())]).to_string()
                }
            });
            (
                tx.tx("Close", &[]).to_string(),
                tx.tx("Refresh", &[]).to_string(),
                tx.tx("Synchronize Selected", &[]).to_string(),
                tx.tx("Synchronize All", &[]).to_string(),
                tx.tx("Choose left folder", &[]).to_string(),
                tx.tx("Choose right folder", &[]).to_string(),
                FILTER_KEYS.iter().map(|key| tx.tx(key, &[]).to_string()).collect::<Vec<_>>(),
                progress_text,
            )
        };

        let filters = filter_labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let checked = self.show[i];
                div().id(("dc-filter", i)).flex().items_center().gap_1().child(
                    Checkbox::new(("dc-filter-check", i))
                        .checked(checked)
                        .label(label.clone())
                        .on_click(cx.listener(move |this, _checked: &bool, _, cx| this.toggle_filter(i, cx))),
                )
            })
            .collect::<Vec<_>>();

        // The mode select (COMPARE_MODES, DirectoryCompare.tsx:59-63); a
        // change persists through the shell's Rerun handler
        // (saveMode + refresh, :610-618).
        let mode = self.mode;
        let selected_row = COMPARE_MODES.iter().position(|(m, _)| *m == mode).unwrap_or(0);
        let mode_select = cx.new(|cx| {
            SelectState::new(
                COMPARE_MODES.iter().map(|(_, label)| label.to_string()).collect(),
                Some(gpui_kit::base::IndexPath::default().row(selected_row)),
                window,
                cx,
            )
        });
        cx.subscribe(&mode_select, |this, _, event: &gpui_kit::component::select::SelectEvent<Vec<String>>, cx| {
            if let gpui_kit::component::select::SelectEvent::Confirm(Some(label)) = event {
                // The confirmed option is the mode's TS label
                // (COMPARE_MODES, DirectoryCompare.tsx:59-63).
                if let Some((next, _)) = COMPARE_MODES.iter().find(|(_, l)| l == label) {
                    if *next != this.mode {
                        this.mode = *next;
                        this.operating = true;
                        cx.emit(DirectoryCompareEvent::Rerun { mode: *next });
                        cx.notify();
                    }
                }
            }
        })
        .detach();
        self.mode_select = Some(mode_select);

        // The selected row and the sync-able visible entries drive the two
        // buttons' disabled states (:630, :637).
        let selected_entry =
            self.selected.as_ref().and_then(|path| self.entries.iter().find(|e| &e.path == path).cloned());
        let selected_action = selected_entry.as_ref().map(|e| self.action_of(e)).unwrap_or(SyncAction::None);
        let visible_syncable = rows.iter().any(|r| match r {
            DirectoryRow::Folder(e) | DirectoryRow::Entry(e) => self.action_of(e) != SyncAction::None,
            DirectoryRow::Section(_) => false,
        });

        let mut list = div().id("dc-rows").flex_col();
        for (i, row) in rows.iter().enumerate() {
            list = list.child(self.row(i, row, cx));
        }

        div()
            .id("directory-compare-panel")
            .occlude()
            .rounded_lg()
            .border_1()
            .border_color(p.border)
            .bg(p.bg_selected)
            .shadow_md()
            .w(px(PANEL_WIDTH))
            .max_h(px(PANEL_MAX_HEIGHT))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .id("dc-header")
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.border)
                    .p_2()
                    .child(div().flex_1().overflow_x_hidden().child(Label::new(title)))
                    .child(
                        Button::new("dc-close")
                            .icon(gpui_kit::component::IconName::Close)
                            .accessibility_label(close_label.clone())
                            .tooltip(close_label)
                            .xsmall()
                            .compact()
                            .custom(icon_variant(cx))
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.emit(DirectoryCompareEvent::Closed);
                            })),
                    ),
            )
            .child(
                // The toolbar (:600-660): Refresh, Compare by, the four
                // filters, Synchronize Selected/All, the filter input.
                div()
                    .id("dc-toolbar")
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .border_b_1()
                    .border_color(p.border)
                    .p_2()
                    .child(Button::new("dc-refresh").label(refresh_label).small().disabled(self.operating).on_click(
                        cx.listener(|this, _, _, cx| {
                            // Refresh re-runs the current compare
                            // (:600-602): same left/right/mode.
                            this.operating = true;
                            cx.emit(DirectoryCompareEvent::Rerun { mode: this.mode });
                            cx.notify();
                        }),
                    ))
                    .when_some(self.mode_select.clone(), |row, select| {
                        row.child(div().w(px(170.)).child(Select::new(&select).small().disabled(self.operating)))
                    })
                    .children(filters)
                    .child(
                        Button::new("dc-sync-selected")
                            .label(sync_selected_label)
                            .small()
                            .disabled(self.operating || selected_entry.is_none() || selected_action == SyncAction::None)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(entry) = this
                                    .selected
                                    .clone()
                                    .and_then(|path| this.entries.iter().find(|e| e.path == path).cloned())
                                {
                                    this.arm_synchronize(vec![entry], cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("dc-sync-all")
                            .label(sync_all_label)
                            .small()
                            .disabled(self.operating || !visible_syncable)
                            .on_click(cx.listener(|this, _, _, cx| {
                                // All = the visible, sync-able rows
                                // (synchronize(visible), :638).
                                let entries: Vec<DirectoryCompareEntry> = this
                                    .rows(cx)
                                    .into_iter()
                                    .filter_map(|r| match r {
                                        DirectoryRow::Folder(e) | DirectoryRow::Entry(e) => Some(e),
                                        DirectoryRow::Section(_) => None,
                                    })
                                    .collect();
                                this.arm_synchronize(entries, cx);
                            })),
                    )
                    .child(div().w(px(180.)).child(Input::new(&self.filter).small()))
                    .when_some(progress_text, |row, text| {
                        row.child(div().id("dc-progress").flex().items_center().gap_1().child(Label::new(text)))
                    }),
            )
            .child(
                // The paths row with the per-side folder pickers (:327,
                // Choose left/right folder); the shell's path prompt owns
                // picking, so the buttons stay inert-honest here.
                div()
                    .id("dc-paths")
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(p.border)
                    .px_2()
                    .py_1()
                    .child(Label::new(self.left.display().to_string()).id("dc-left-path").flex_1().overflow_x_hidden())
                    .child(
                        Button::new("dc-choose-left")
                            .label(choose_left_label)
                            .xsmall()
                            .compact()
                            // Re-picking mid-overlay reopens the whole
                            // window in the reference (onPathsChange,
                            // :196); the shell's open flow owns that, so
                            // the button states the gap instead of doing
                            // nothing silently.
                            .on_click(cx.listener(|_, _, _, cx| {
                                crate::notifications::notify(
                                    crate::notifications::NotificationLevel::Info,
                                    "Reopen Compare Directories to choose different folders",
                                    None,
                                );
                                cx.notify();
                            })),
                    )
                    .child(
                        Label::new(self.right.display().to_string()).id("dc-right-path").flex_1().overflow_x_hidden(),
                    )
                    .child(Button::new("dc-choose-right").label(choose_right_label).xsmall().compact().on_click(
                        cx.listener(|_, _, _, cx| {
                            crate::notifications::notify(
                                crate::notifications::NotificationLevel::Info,
                                "Reopen Compare Directories to choose different folders",
                                None,
                            );
                            cx.notify();
                        }),
                    )),
            )
            .child(div().id("dc-list").flex_1().overflow_y_scroll().track_scroll(&self.list_scroll).child(list))
            .when(self.confirm.is_some(), |panel| panel.child(self.confirm_dialog(cx)))
    }

    /// One table row: the folder/section header or the two-sided entry
    /// with its sync cell, status marker and per-side cells.
    fn row(&self, i: usize, row: &DirectoryRow, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        match row {
            DirectoryRow::Section(name) => div()
                .id(("dc-section", i))
                .px_2()
                .py_1()
                .bg(p.bg_toolbar_hover)
                .child(Label::new(name.clone()))
                .into_any_element(),
            DirectoryRow::Folder(entry) => self.entry_row(i, entry, true, cx),
            DirectoryRow::Entry(entry) => self.entry_row(i, entry, false, cx),
        }
    }

    fn entry_row(&self, i: usize, entry: &DirectoryCompareEntry, folder: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let p = &theme.palette;
        let is_dir = entry.left_kind == Some(EntryKind::Dir) || entry.right_kind == Some(EntryKind::Dir);
        let status = status_label(entry.status, cx);
        let action = self.action_of(entry);
        let action_label = sync_label(action, cx);
        let path = entry.path.clone();
        let open_path = path.clone();
        let path_for_select = path.clone();
        let path_for_cycle = path.clone();
        let selected = self.selected.as_deref() == Some(entry.path.as_str());
        let row = div()
            .id(("dc-entry", i))
            .flex()
            .items_center()
            .gap_2()
            .h(px(ROW_HEIGHT))
            .px_2()
            .when(selected, |s| s.bg(p.bg_elev))
            .hover(|s| s.bg(p.bg_toolbar_hover))
            // A file row's click opens its two-sided diff
            // (directoryDiff:126 -> DiffEditor).
            .when(!is_dir, |s| {
                s.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                        cx.emit(DirectoryCompareEvent::OpenDiff { path: open_path.clone() });
                    }),
                )
            })
            // Any row selects (current, :357); the sync cell cycles the action
            // (SyncCell's onCycle, :258-262).
            .on_click(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| {
                this.selected = Some(path_for_select.clone());
                cx.notify();
            }))
            .child(
                div()
                    .id(("dc-sync-cell", i))
                    .w(px(110.))
                    .flex_none()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| {
                        this.cycle(&path_for_cycle, cx);
                    }))
                    .child(Label::new(action_label)),
            )
            .child(self.side_cells(entry, true, folder, cx))
            .child(div().flex_none().child(Label::new(status)))
            .child(self.side_cells(entry, false, folder, cx));
        row.into_any_element()
    }
}

impl Render for DirectoryCompareOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let bounds = window.bounds();
        let vw = bounds.size.width.as_f32();
        let pos = px((vw - PANEL_WIDTH) / 2.0);
        div()
            .id("directory-compare-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if this.confirm.take().is_some() {
                        cx.notify();
                    } else {
                        cx.emit(DirectoryCompareEvent::Closed);
                    }
                } else if event.keystroke.key == " " {
                    // Space cycles the selected row's sync action
                    // (table's onKeyDown, DirectoryCompare.tsx:540-547).
                    cx.stop_propagation();
                    if let Some(path) = this.selected.clone() {
                        this.cycle(&path, cx);
                    }
                }
            }))
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(DirectoryCompareEvent::Closed);
                }),
            )
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("directory-compare-anchor")
                    .absolute()
                    .left(pos)
                    .top(px(PANEL_TOP))
                    .child(self.panel(window, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        path: &str,
        status: DirectoryCompareStatus,
        left: Option<EntryKind>,
        right: Option<EntryKind>,
    ) -> DirectoryCompareEntry {
        DirectoryCompareEntry {
            path: path.to_string(),
            status,
            left_kind: left,
            right_kind: right,
            left_link: None,
            right_link: None,
            left_size: None,
            right_size: None,
            left_modified: None,
            right_modified: None,
        }
    }

    #[test]
    fn rows_group_under_both_sided_folders() {
        let entries = vec![
            entry("a.txt", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File)),
            entry("dir", DirectoryCompareStatus::Equal, Some(EntryKind::Dir), Some(EntryKind::Dir)),
            entry("dir/b.txt", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None),
        ];
        let rows = directory_rows(&entries, &|_| true, "");
        assert!(matches!(rows[0], DirectoryRow::Entry(_)));
        assert!(matches!(rows[1], DirectoryRow::Folder(_)));
        assert!(matches!(rows[2], DirectoryRow::Entry(_)));
    }

    #[test]
    fn one_sided_folder_collapses_its_subtree() {
        let entries = vec![
            entry("gone", DirectoryCompareStatus::LeftOnly, Some(EntryKind::Dir), None),
            entry("gone/x.txt", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None),
        ];
        let rows = directory_rows(&entries, &|_| true, "");
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0], DirectoryRow::Entry(_)));
    }

    #[test]
    fn filter_hides_by_status() {
        let entries = vec![
            entry("same.txt", DirectoryCompareStatus::Equal, Some(EntryKind::File), Some(EntryKind::File)),
            entry("diff.txt", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File)),
        ];
        let rows = directory_rows(&entries, &|s| s != DirectoryCompareStatus::Equal, "");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn query_matches_paths_and_keeps_the_one_sided_owner_visible() {
        // directoryRows' matched set (:183-184): a matching child keeps its
        // one-sided folder row visible; a query matching nothing hides all.
        let entries = vec![
            entry("gone", DirectoryCompareStatus::LeftOnly, Some(EntryKind::Dir), None),
            entry("gone/x.txt", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None),
            entry("other.txt", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File)),
        ];
        let rows = directory_rows(&entries, &|_| true, "X.T");
        assert_eq!(rows.len(), 1, "the one-sided folder stays with its match");
        let none = directory_rows(&entries, &|_| true, "zzz");
        assert!(none.is_empty());
    }

    #[test]
    fn sync_choices_follow_the_reference_order() {
        // syncChoices (DirectoryCompare.tsx:98-102): the default action
        // first, a two-sided row starts at "none".
        let left_only = entry("a", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None);
        assert_eq!(sync_choices(&left_only), vec![SyncAction::CopyToRight, SyncAction::DeleteLeft, SyncAction::None]);
        let right_only = entry("a", DirectoryCompareStatus::RightOnly, None, Some(EntryKind::File));
        assert_eq!(sync_choices(&right_only), vec![SyncAction::CopyToLeft, SyncAction::DeleteRight, SyncAction::None]);
        let both = entry("a", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File));
        assert_eq!(sync_choices(&both), vec![SyncAction::None, SyncAction::CopyToRight, SyncAction::CopyToLeft]);
    }

    #[test]
    fn sync_operations_skip_none_and_mark_overwrites() {
        // syncOperations (DirectoryCompare.tsx:105-114).
        let left_only = entry("only-left", DirectoryCompareStatus::LeftOnly, Some(EntryKind::File), None);
        let both = entry("both", DirectoryCompareStatus::Different, Some(EntryKind::File), Some(EntryKind::File));
        let ops = sync_operations(&[&left_only, &both], &|e| {
            if e.path == "only-left" { SyncAction::CopyToRight } else { SyncAction::None }
        });
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].path, "only-left");
        assert_eq!(ops[0].action, ide_vfs::DirectorySyncAction::CopyToRight);
        assert!(!ops[0].overwrite, "copy onto a missing side overwrites nothing");
        let over = sync_operations(&[&both], &|_| SyncAction::CopyToRight);
        assert!(over[0].overwrite, "copy onto an existing side overwrites");
    }

    #[test]
    fn size_and_time_formats_match_model_ts() {
        assert_eq!(format_size(0.0), "0 B");
        assert_eq!(format_size(2048.0), "2.0 KiB");
        assert_eq!(format_time(0.0), "1970-01-01 00:00");
    }

    #[test]
    fn mode_spellings_match_the_settings_key() {
        // The four spellings the settings store persists (saveMode,
        // DirectoryCompare.tsx:65-70; the port's MODE_SETTING_KEY).
        assert_eq!(mode_setting(DirectoryCompareMode::Content), "content");
        assert_eq!(mode_setting(DirectoryCompareMode::Text), "text");
        assert_eq!(mode_setting(DirectoryCompareMode::Size), "size");
        assert_eq!(mode_setting(DirectoryCompareMode::SizeAndTimestamp), "sizeAndTimestamp");
        assert_eq!(
            COMPARE_MODES.iter().find(|(m, _)| *m == DirectoryCompareMode::Content).map(|(_, l)| *l),
            Some("Binary content")
        );
    }
}
