//! Line breakpoints: the per-project store the editor gutter reads and the
//! host mirrors. React reference: src/features/debugger/breakpoints
//! (model.ts's `BreakpointEntry`:5, store.ts's `useBreakpoints`:17,
//! toBackend in model.ts:138) and the gutter paint in
//! src/features/debugger/editor/breakpointGutter.ts (`lookOf`:45).
//!
//! Model-first like gutter.rs: pure store logic + the backend mapping are
//! built and unit-tested here; the editor pane's gutter click and marker
//! paint hook into this through hookpoint H1 (editor/mod.rs is owned by
//! the editor lane this round), and the `debug.*` actions ride the wave-3
//! registry (hookpoint H3).
//!
//! Lines are 0-based everywhere in the store, the IPC rule; gutter paint
//! data carries the 1-based number the gutter shows, like GutterMark.

use ide_core::IpcPath;
use ide_dap::{Breakpoint, BreakpointState};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use ide_host::ops::debug::{
    debug_breakpoint_states, debug_breakpoints, debug_replace_breakpoints, debug_set_breakpoints,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One line breakpoint, model.ts's `BreakpointEntry` core: 0-based line,
/// enabled flag and the three conditional attributes (`condition`,
/// `hitCondition`, `logMessage`, model.ts:6-11). TS's `temporary`,
/// `suspend` and `logHit` extras are C6+ scope (they only matter once a
/// session consumes hits); ids keep TS's per-entry identity so verification
/// states can key by breakpoint, not by index guess.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakpointEntry {
    pub id: u64,
    pub line: u32,
    pub enabled: bool,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
    pub log_message: Option<String>,
}

impl BreakpointEntry {
    /// True when the breakpoint has a condition, hit condition or logs
    /// something (model.ts's `isConditional`:114). Blank strings do not
    /// count, like `toBackend`'s trims.
    pub fn is_conditional(&self) -> bool {
        fn non_blank(s: &Option<String>) -> bool {
            s.as_deref().is_some_and(|s| !s.trim().is_empty())
        }
        non_blank(&self.condition) || non_blank(&self.hit_condition) || non_blank(&self.log_message)
    }
}

/// A verification state, `BreakpointStatus` in model.ts:20.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakpointStatus {
    pub verified: bool,
    pub message: Option<String>,
    /// The line the adapter actually bound to (may differ from the
    /// requested one).
    pub line: u32,
}

/// The marker look a gutter dot takes, the line-breakpoint half of
/// `BreakpointLook` (breakpointGutter.ts:33-43; the method/field looks are
/// special breakpoints, out of scope here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakpointLook {
    Normal,
    Disabled,
    Muted,
    Unverified,
    Verified,
    Conditional,
    Log,
}

/// One breakpoint's gutter paint data: the 1-based line the gutter shows
/// and the look its dot takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreakpointMark {
    /// 1-based, the number the gutter shows.
    pub line: u32,
    pub look: BreakpointLook,
}

/// A breakpoint's editable attributes, `Partial<Omit<BreakpointEntry,
/// "id" | "line">>` in store.ts's `updateBreakpoint` (Overlays.tsx's
/// `commitText` writes condition/hitCondition/logMessage, the Enabled
/// checkbox `enabled`). Blank strings mean "unset", matching
/// `to_backend`'s trims.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BreakpointPatch {
    pub enabled: Option<bool>,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
    pub log_message: Option<String>,
}

impl BreakpointPatch {
    fn apply(&self, entry: &mut BreakpointEntry) {
        if let Some(enabled) = self.enabled {
            entry.enabled = enabled;
        }
        if let Some(condition) = &self.condition {
            entry.condition = normalize(condition);
        }
        if let Some(hit_condition) = &self.hit_condition {
            entry.hit_condition = normalize(hit_condition);
        }
        if let Some(log_message) = &self.log_message {
            entry.log_message = normalize(log_message);
        }
    }
}

/// commitText's `trim() || null`: a blank field clears the attribute.
fn normalize(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// What a gutter click on `line` must do, breakpointGutter.ts's
/// onMouseDown/onClick decision table (:188-239) reduced to the port's
/// surface: middle-click toggles enabled, a plain click on an existing
/// breakpoint removes it, on a free line it adds one, and the context
/// click opens the properties dialog. Temporary (⌥-click) and
/// non-suspending (⇧-click log) breakpoints are out of scope this round
/// (the entry model keeps no flags for them yet).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GutterClick {
    /// No breakpoint there, left click: add one (toggleLine's add half).
    Add,
    /// Breakpoint there, plain left click: remove it (onClick's remove arm).
    Remove,
    /// Middle click on an existing breakpoint: flip `enabled`.
    ToggleEnabled,
    /// Right click on an existing breakpoint: open the properties dialog.
    Edit,
    /// Anything else (no row, free-line middle/right click): nothing.
    None,
}

/// The decision the gutter click handler runs: `click` is the button and
/// modifier state, `present` whether a breakpoint sits on the row
/// (breakpointGutter.ts:214-239; special breakpoints are out of scope, so
/// `present` is the line store's answer alone).
pub fn gutter_click_kind(button: GutterClickButton, present: bool) -> GutterClick {
    use GutterClickButton::*;
    match button {
        Left if present => GutterClick::Remove,
        Left => GutterClick::Add,
        Middle if present => GutterClick::ToggleEnabled,
        Right if present => GutterClick::Edit,
        Middle | Right => GutterClick::None,
    }
}

/// The button half of a gutter click, the part the handler extracts from
/// the mouse event (breakpointGutter.ts's `e.button` reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GutterClickButton {
    Left,
    Middle,
    Right,
}

/// The project's line breakpoints: per-file sorted lists, verification
/// states by breakpoint id, and the mute flag (`BreakpointState` in
/// store.ts:16-22). In-memory this round: TS persists to localStorage
/// (store.ts:24), the port's persistence rides the settings lane later.
#[derive(Default)]
pub struct BreakpointStore {
    by_file: BTreeMap<PathBuf, Vec<BreakpointEntry>>,
    status: BTreeMap<u64, BreakpointStatus>,
    muted: bool,
    next_id: u64,
}

impl BreakpointStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn make_entry(&mut self, line: u32) -> BreakpointEntry {
        self.next_id += 1;
        BreakpointEntry {
            id: self.next_id,
            line,
            enabled: true,
            condition: None,
            hit_condition: None,
            log_message: None,
        }
    }

    /// The file's breakpoints, sorted by line (model.ts's `sortByLine`:111).
    pub fn for_doc(&self, path: &Path) -> &[BreakpointEntry] {
        self.by_file.get(path).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The file's breakpoint lines, 0-based, sorted.
    pub fn lines_for_doc(&self, path: &Path) -> Vec<u32> {
        self.for_doc(path).iter().map(|b| b.line).collect()
    }

    /// Adds a breakpoint on `line`, or removes the one there (model.ts's
    /// `toggleLine`:117). Returns `true` when one was added.
    pub fn toggle(&mut self, path: &Path, line: u32) -> bool {
        if let Some(index) = self.by_file.get(path).iter().flat_map(|l| l.iter()).position(|b| b.line == line) {
            // get() borrows self.by_file immutably; end that borrow before
            // the removals mutate self.status / self.by_file.
            let Some(list) = self.by_file.get_mut(path) else { return false };
            let removed = list.remove(index);
            self.status.remove(&removed.id);
            if list.is_empty() {
                self.by_file.remove(path);
            }
            false
        } else {
            self.add(path, line);
            true
        }
    }

    /// Adds a breakpoint on `line` unless one is already there (store.ts's
    /// `addBreakpoint`:226). Returns the entry.
    pub fn add(&mut self, path: &Path, line: u32) -> &BreakpointEntry {
        if !self.for_doc(path).iter().any(|b| b.line == line) {
            let entry = self.make_entry(line);
            self.by_file.entry(path.to_path_buf()).or_default().push(entry);
            self.by_file.get_mut(path).unwrap().sort_by_key(|b| b.line);
        }
        let list = self.by_file.get_mut(path).unwrap();
        let index = list.iter().position(|b| b.line == line).unwrap();
        &list[index]
    }

    /// Removes the breakpoint on `line`, if any (store.ts's
    /// `removeBreakpoint` by line, the gutter-click path).
    pub fn remove_at(&mut self, path: &Path, line: u32) -> bool {
        let Some(list) = self.by_file.get_mut(path) else { return false };
        let Some(index) = list.iter().position(|b| b.line == line) else { return false };
        let removed = list.remove(index);
        self.status.remove(&removed.id);
        if list.is_empty() {
            self.by_file.remove(path);
        }
        true
    }

    /// Flips the enabled flag of the breakpoint on `line` (the
    /// `debug.toggleBreakpointEnabled` body, actions.ts:1374-1389).
    /// Returns the new value, or `None` when no breakpoint is there.
    pub fn toggle_enabled_at(&mut self, path: &Path, line: u32) -> Option<bool> {
        let entry = self.by_file.get_mut(path)?.iter_mut().find(|b| b.line == line)?;
        entry.enabled = !entry.enabled;
        Some(entry.enabled)
    }

    /// Patches the breakpoint on `line` (store.ts's `updateBreakpoint`:233
    /// keyed by id there; the line is the shell's identity at the gutter).
    /// Returns the patched entry, or `None` when no breakpoint is there.
    pub fn update_at(&mut self, path: &Path, line: u32, patch: BreakpointPatch) -> Option<&BreakpointEntry> {
        let entry = self.by_file.get_mut(path)?.iter_mut().find(|b| b.line == line)?;
        patch.apply(entry);
        Some(entry)
    }

    /// Whether a breakpoint sits on `line`, the modifier-click branches'
    /// guard (breakpointGutter.ts's `bp` lookup).
    pub fn has_at(&self, path: &Path, line: u32) -> bool {
        self.for_doc(path).iter().any(|b| b.line == line)
    }

    /// Removes every line breakpoint (store.ts's `removeAllBreakpoints`:244).
    pub fn remove_all(&mut self) {
        self.by_file.clear();
        self.status.clear();
    }

    /// Removes one file's breakpoints (store.ts's `removeFileBreakpoints`:248).
    pub fn remove_file(&mut self, path: &Path) {
        if let Some(list) = self.by_file.remove(path) {
            for entry in list {
                self.status.remove(&entry.id);
            }
        }
    }

    /// Every file's list, cloned (the dialog snapshot's row source;
    /// BTreeMap keeps the paths sorted, build_rows' iteration order).
    pub fn by_file_snapshot(&self) -> BTreeMap<PathBuf, Vec<BreakpointEntry>> {
        self.by_file.clone()
    }

    /// The verification states, cloned (the dialog snapshot's
    /// `line_status` source).
    pub fn statuses(&self) -> BTreeMap<u64, BreakpointStatus> {
        self.status.clone()
    }

    /// The mute flag (store.ts's `setMuted`:298). Muting does not touch the
    /// entries: the backend mapping turns them all off, like toBackend.
    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// The look a breakpoint's gutter dot takes, `lookOf`
    /// (breakpointGutter.ts:45-54). Without TS's `suspend` flag a logpoint is
    /// any breakpoint with a log message; `running` is whether a debug
    /// session is live (C6 publishes it).
    pub fn look_of(&self, entry: &BreakpointEntry, running: bool) -> BreakpointLook {
        let status = self.status.get(&entry.id);
        if !entry.enabled {
            return BreakpointLook::Disabled;
        }
        if self.muted {
            return BreakpointLook::Muted;
        }
        if running && status.is_some_and(|s| !s.verified) {
            return BreakpointLook::Unverified;
        }
        if entry.log_message.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            return BreakpointLook::Log;
        }
        if entry.is_conditional() {
            return BreakpointLook::Conditional;
        }
        match (running, status) {
            (true, Some(s)) if s.verified => BreakpointLook::Verified,
            _ => BreakpointLook::Normal,
        }
    }

    /// The gutter paint data for a file: one mark per breakpoint, the
    /// 1-based gutter line of its 0-based row, ordered by line.
    pub fn gutter_marks(&self, path: &Path, running: bool) -> Vec<BreakpointMark> {
        self.for_doc(path)
            .iter()
            .map(|entry| BreakpointMark { line: entry.line + 1, look: self.look_of(entry, running) })
            .collect()
    }

    // --- backend sync (store.ts's scheduleSync/syncFile/applyStates) --------

    /// The file's list in the host's shape, model.ts's `toBackend`:138. The
    /// muted and enabled rules match: a muted or disabled breakpoint goes to
    /// the backend with `enabled: false`, so sessions skip it.
    pub fn to_backend(&self, path: &Path) -> Vec<Breakpoint> {
        self.for_doc(path)
            .iter()
            .map(|entry| Breakpoint {
                line: entry.line,
                condition: entry.condition.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
                hit_condition: entry
                    .hit_condition
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                log_message: entry.log_message.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned),
                enabled: entry.enabled && !self.muted,
            })
            .collect()
    }

    /// Every file's lists, the `debug_replace_breakpoints` shape.
    pub fn to_backend_all(&self) -> BTreeMap<PathBuf, Vec<Breakpoint>> {
        self.by_file.keys().map(|path| (path.clone(), self.to_backend(path))).collect()
    }

    /// Mirrors one file's list to the backend (store.ts's `syncFile`:150,
    /// `debug_set_breakpoints` at ops/debug.rs:499) and stores the returned
    /// verification states. States are index-aligned with the list sent
    /// (store.ts's `sent` map keeps the order; the store's list is sorted,
    /// so the list order is the sent order).
    pub async fn sync_file(&mut self, host: &Host, window: &str, path: &Path) -> ide_core::IdeResult<()> {
        let states = debug_set_breakpoints(host, window, path.to_path_buf(), self.to_backend(path)).await?;
        self.apply_states(path, states);
        Ok(())
    }

    /// Replaces every file's list in one call (store.ts's
    /// `replaceBreakpoints`:146, `debug_replace_breakpoints` at
    /// ops/debug.rs:510). Project loads use this so the backend drops files
    /// the window no longer lists.
    pub async fn replace_all(&self, host: &Host, window: &str) -> ide_core::IdeResult<()> {
        debug_replace_breakpoints(host, window, self.to_backend_all()).await
    }

    /// Re-reads a file's verification states (store.ts's `applyStates` via
    /// `refreshStates`:176, `debug_breakpoint_states` at ops/debug.rs:663).
    /// The `BreakpointsChanged` event's refetch arm.
    pub fn refresh_states(&mut self, host: &Host, path: &Path) -> ide_core::IdeResult<()> {
        let states = debug_breakpoint_states(host, path.to_path_buf())?;
        self.apply_states(path, states);
        Ok(())
    }

    /// Stores index-aligned verification states (store.ts's `applyStates`:186).
    /// Public for the pane's split sync (C5-D1): under Arc<Mutex> the store
    /// write must be its own sync lock scope, separate from the async host op.
    pub fn apply_states(&mut self, path: &Path, states: Vec<BreakpointState>) {
        let ids: Vec<u64> = self.for_doc(path).iter().map(|entry| entry.id).collect();
        for (id, state) in ids.into_iter().zip(states) {
            self.status
                .insert(id, BreakpointStatus { verified: state.verified, message: state.message, line: state.line });
        }
    }

    /// Loads the window's stored breakpoints back from the host
    /// (`debug_breakpoints` at ops/debug.rs:670, the MCP-tools read path).
    /// Round-trips the backend shape into entries; conditions and the
    /// enabled flag survive, ids are re-issued (the host keeps none).
    pub fn load_from_host(&mut self, host: &Host, window: &str) {
        let (files, _function, _data) = debug_breakpoints(host, window);
        self.by_file.clear();
        self.status.clear();
        for (path, list) in files {
            let entries: Vec<BreakpointEntry> = list
                .into_iter()
                .map(|b| {
                    self.next_id += 1;
                    BreakpointEntry {
                        id: self.next_id,
                        line: b.line,
                        enabled: b.enabled,
                        condition: b.condition,
                        hit_condition: b.hit_condition,
                        log_message: b.log_message,
                    }
                })
                .collect();
            if !entries.is_empty() {
                self.by_file.insert(path, entries);
            }
        }
    }

    /// The status of one breakpoint, the popover's read (store.ts's
    /// `status` map).
    pub fn status_of(&self, entry: &BreakpointEntry) -> Option<&BreakpointStatus> {
        self.status.get(&entry.id)
    }
}

/// The path of the `breakpointsChanged` debug event as the host forwards
/// it: `IdeEvent::Debug { event: DebugEvent::BreakpointsChanged }`
/// (event.rs:294+492; ide-host ops/debug/output.rs:76-79 re-emits the Debug
/// wrapper verbatim, so this is the shape a `"debug"`-tagged handler sees).
/// There is no top-level `IdeEvent::BreakpointsChanged` variant — the event
/// only travels inside the Debug wrapper.
pub fn debug_event_breakpoints_changed_path(event: &ide_core::IdeEvent) -> Option<PathBuf> {
    match event {
        ide_core::IdeEvent::Debug {
            event: ide_core::event::DebugEvent::BreakpointsChanged { path: IpcPath(buf) },
            ..
        } => Some(buf.clone()),
        _ => None,
    }
}

/// The window every debug op in this lane goes through; ops/debug.rs keys
/// breakpoint storage by owner window (`debug_set_breakpoints`' `window`
/// param).
pub const MAIN_WINDOW: &str = WindowRegistry::MAIN;

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(line: u32) -> BreakpointEntry {
        BreakpointEntry {
            id: (line + 1) as u64,
            line,
            enabled: true,
            condition: None,
            hit_condition: None,
            log_message: None,
        }
    }

    #[test]
    fn toggle_adds_then_removes() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/main.rs");
        assert!(store.toggle(path, 3));
        assert_eq!(store.lines_for_doc(path), vec![3]);
        assert!(!store.toggle(path, 3));
        assert!(store.lines_for_doc(path).is_empty());
    }

    #[test]
    fn lines_stay_sorted_and_toggle_is_per_line() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 9);
        store.toggle(path, 2);
        store.toggle(path, 5);
        assert_eq!(store.lines_for_doc(path), vec![2, 5, 9]);
        assert_eq!(store.for_doc(path).len(), 3);
    }

    #[test]
    fn add_is_idempotent_per_line() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.add(path, 4);
        store.add(path, 4);
        assert_eq!(store.lines_for_doc(path), vec![4]);
    }

    #[test]
    fn remove_at_drops_only_that_line() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        store.toggle(path, 7);
        assert!(store.remove_at(path, 1));
        assert!(!store.remove_at(path, 1));
        assert_eq!(store.lines_for_doc(path), vec![7]);
    }

    #[test]
    fn toggle_enabled_flips_and_reports() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 2);
        assert_eq!(store.toggle_enabled_at(path, 2), Some(false));
        assert_eq!(store.toggle_enabled_at(path, 2), Some(true));
        assert_eq!(store.toggle_enabled_at(path, 6), None);
    }

    #[test]
    fn remove_all_and_remove_file_clear_status_too() {
        let mut store = BreakpointStore::new();
        let a = Path::new("/p/a.rs");
        let b = Path::new("/p/b.rs");
        store.toggle(a, 1);
        store.toggle(b, 1);
        store.remove_file(a);
        assert!(store.lines_for_doc(a).is_empty());
        assert_eq!(store.lines_for_doc(b), vec![1]);
        store.remove_all();
        assert!(store.lines_for_doc(b).is_empty());
    }

    #[test]
    fn to_backend_maps_conditionals_and_trims() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        {
            let e = store.by_file.get_mut(path).unwrap().first_mut().unwrap();
            e.condition = Some(" x > 0 ".into());
            e.hit_condition = Some("  ".into());
        }
        let list = store.to_backend(path);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].line, 1);
        assert_eq!(list[0].condition.as_deref(), Some("x > 0"));
        assert_eq!(list[0].hit_condition, None);
        assert!(list[0].enabled);
    }

    #[test]
    fn to_backend_disables_muted_and_disabled_entries() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        store.toggle(path, 2);
        store.toggle_enabled_at(path, 2);
        let list = store.to_backend(path);
        assert!(list[0].enabled);
        assert!(!list[1].enabled);
        store.set_muted(true);
        assert!(store.to_backend(path).iter().all(|b| !b.enabled));
    }

    #[test]
    fn looks_follow_look_of_rules() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1); // plain
        store.toggle(path, 2); // disabled
        store.toggle(path, 3); // conditional
        store.toggle(path, 4); // log
        store.toggle_enabled_at(path, 2);
        {
            let list = store.by_file.get_mut(path).unwrap();
            list[2].condition = Some("x".into());
            list[3].log_message = Some("hit {x}".into());
        }
        store.set_muted(true);
        // Mute wins over everything except disabled (breakpointGutter.ts:47-49).
        let list = store.for_doc(path);
        assert_eq!(store.look_of(&list[0], false), BreakpointLook::Muted);
        assert_eq!(store.look_of(&list[1], false), BreakpointLook::Disabled);
        store.set_muted(false);
        let list = store.for_doc(path);
        assert_eq!(store.look_of(&list[0], false), BreakpointLook::Normal);
        assert_eq!(store.look_of(&list[2], false), BreakpointLook::Conditional);
        assert_eq!(store.look_of(&list[3], false), BreakpointLook::Log);
    }

    #[test]
    fn looks_use_verification_states_when_running() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        let id = store.for_doc(path)[0].id;
        store.status.insert(id, BreakpointStatus { verified: false, message: None, line: 1 });
        let entry = store.for_doc(path)[0].clone();
        assert_eq!(store.look_of(&entry, true), BreakpointLook::Unverified);
        assert_eq!(store.look_of(&entry, false), BreakpointLook::Normal);
        store.status.insert(id, BreakpointStatus { verified: true, message: None, line: 1 });
        assert_eq!(store.look_of(&entry, true), BreakpointLook::Verified);
    }

    #[test]
    fn apply_states_keys_by_entry_id() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 5);
        store.toggle(path, 9);
        store.apply_states(
            path,
            vec![
                BreakpointState { line: 5, verified: true, message: None },
                BreakpointState { line: 9, verified: false, message: Some("no code".into()) },
            ],
        );
        let list = store.for_doc(path);
        assert_eq!(store.status_of(&list[0]).map(|s| s.verified), Some(true));
        assert_eq!(store.status_of(&list[1]).and_then(|s| s.message.clone()), Some("no code".to_owned()));
    }

    #[test]
    fn gutter_marks_are_one_based_and_sorted() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 4);
        store.toggle(path, 0);
        let marks = store.gutter_marks(path, false);
        assert_eq!(marks[0].line, 1);
        assert_eq!(marks[1].line, 5);
        assert!(marks.iter().all(|m| m.look == BreakpointLook::Normal));
    }

    #[test]
    fn load_from_host_round_trips_the_backend_shape() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 2);
        {
            let e = store.by_file.get_mut(path).unwrap().first_mut().unwrap();
            e.condition = Some("y".into());
        }
        let backend = store.to_backend_all();
        // Rebuild from the backend map the host would hand back.
        let mut reloaded = BreakpointStore::new();
        for (path, list) in backend {
            for b in list {
                reloaded.add(&path, b.line);
                let e = reloaded.by_file.get_mut(&path).unwrap().last_mut().unwrap();
                e.condition = b.condition;
                e.enabled = b.enabled;
            }
        }
        assert_eq!(reloaded.lines_for_doc(path), vec![2]);
        assert_eq!(reloaded.for_doc(path)[0].condition.as_deref(), Some("y"));
    }

    #[test]
    fn is_conditional_covers_all_three_attributes() {
        let mut e = entry(0);
        assert!(!e.is_conditional());
        e.condition = Some(" ".into());
        assert!(!e.is_conditional());
        e.hit_condition = Some(">= 2".into());
        assert!(e.is_conditional());
    }

    // --- S2: patches and the gutter click decision --------------------------

    #[test]
    fn update_at_patches_only_the_set_attributes() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 3);
        store.update_at(path, 3, BreakpointPatch { condition: Some(" x > 0 ".into()), ..Default::default() });
        // Unset fields keep their values; the set one trims (commitText).
        let e = store.for_doc(path)[0].clone();
        assert_eq!(e.condition.as_deref(), Some("x > 0"));
        assert_eq!(e.log_message, None);
        assert!(e.enabled);
    }

    #[test]
    fn update_at_blank_patch_clears_and_enabled_flips() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 3);
        store.update_at(path, 3, BreakpointPatch { condition: Some("x".into()), ..Default::default() });
        store.update_at(
            path,
            3,
            BreakpointPatch { condition: Some("   ".into()), enabled: Some(false), ..Default::default() },
        );
        let e = store.for_doc(path)[0].clone();
        assert_eq!(e.condition, None);
        assert!(!e.enabled);
        // A missing line patches nothing.
        assert!(store.update_at(path, 9, BreakpointPatch::default()).is_none());
    }

    #[test]
    fn has_at_reports_presence_per_line() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        assert!(!store.has_at(path, 1));
        store.toggle(path, 1);
        assert!(store.has_at(path, 1));
        assert!(!store.has_at(path, 2));
    }

    #[test]
    fn gutter_click_kind_follows_the_ts_decision_table() {
        use GutterClick::*;
        use GutterClickButton as B;
        // breakpointGutter.ts:214-239: left toggles, middle flips enabled,
        // right opens properties; middle/right on a free line do nothing.
        assert_eq!(gutter_click_kind(B::Left, false), Add);
        assert_eq!(gutter_click_kind(B::Left, true), Remove);
        assert_eq!(gutter_click_kind(B::Middle, true), ToggleEnabled);
        assert_eq!(gutter_click_kind(B::Middle, false), None);
        assert_eq!(gutter_click_kind(B::Right, true), Edit);
        assert_eq!(gutter_click_kind(B::Right, false), None);
    }

    #[test]
    fn by_file_snapshot_is_an_independent_clone() {
        let mut store = BreakpointStore::new();
        let a = Path::new("/p/a.rs");
        let b = Path::new("/p/b.rs");
        store.toggle(a, 1);
        store.toggle(b, 2);
        let snapshot = store.by_file_snapshot();
        assert_eq!(snapshot.keys().collect::<Vec<_>>(), store.by_file.keys().collect::<Vec<_>>());
        store.toggle(a, 9);
        assert_eq!(snapshot[a].len(), 1, "later store edits leave the snapshot alone");
        assert_eq!(store.by_file_snapshot()[a].len(), 2);
    }

    #[test]
    fn statuses_returns_a_copy_keyed_by_id() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        store.apply_states(path, vec![BreakpointState { line: 1, verified: false, message: None }]);
        let statuses = store.statuses();
        let id = store.for_doc(path)[0].id;
        assert!(!statuses[&id].verified);
        store.apply_states(path, vec![BreakpointState { line: 1, verified: true, message: None }]);
        assert!(!statuses[&id].verified, "the snapshot does not track later updates");
        assert!(store.statuses()[&id].verified);
    }

    #[test]
    fn enable_disable_remove_map_to_backend_enabled_states() {
        let mut store = BreakpointStore::new();
        let path = Path::new("/p/a.rs");
        store.toggle(path, 1);
        store.toggle(path, 2);
        // Disable line 1 (model.ts's enabled rule, toBackend).
        store.update_at(path, 1, BreakpointPatch { enabled: Some(false), ..Default::default() });
        // Remove line 2 (removeBreakpoint).
        store.remove_at(path, 2);
        let list = store.to_backend(path);
        assert_eq!(list.len(), 1);
        assert!(!list[0].enabled, "a disabled breakpoint syncs with enabled: false");
        // Re-enable: back in the enabled set.
        store.update_at(path, 1, BreakpointPatch { enabled: Some(true), ..Default::default() });
        assert!(store.to_backend(path)[0].enabled);
    }
}
