//! Exception breakpoints (the adapter filters plus the Java class list) and
//! the special breakpoints: method breakpoints (DAP function breakpoints)
//! and field watchpoints (DAP data breakpoints).
//!
//! React reference: src/features/debugger/breakpoints/exceptions.ts (filter
//! choices, `BUILTIN_FILTERS`:70, `isFilterEnabled`:96, `exceptionGroups`:110,
//! `mergeKnown`:122), breakpoints/exceptionClasses.ts (`parseClassFilters`:50,
//! `toExceptionClassBreakpoints`:59) and breakpoints/special.ts
//! (`toFunctionBreakpoints`:85, `toDataBreakpoints`:92, `syncSpecial`:101,
//! `toggleMethodAt`/`toggleFieldAt`:228/236). The data-breakpoint-info request
//! shaping mirrors VariablesView.tsx:777's
//! `debugDataBreakpointInfo(session, node.container, node.name, frame)`.
//!
//! Model-first like breakpoints.rs: pure list/choice logic is unit-tested
//! here; the pane renders the groups and the variables context menu calls
//! the watchpoint helpers (hookpoints reported to the coordinator).

use ide_core::DebugSessionId;
use ide_dap::{DataBreakpoint, DataBreakpointInfo, ExceptionClassBreakpoint, ExceptionFilter, FunctionBreakpoint};
use ide_host::Host;
use ide_host::ops::debug::{debug_data_breakpoint_info, debug_exception_filters};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::breakpoints::BreakpointStatus;

// --- exception filters (exceptions.ts) -----------------------------------

/// The adapter whose all-exception filters are IDEA's "Any exception" Java
/// exception breakpoint (`ANY_EXCEPTION_ADAPTER`, exceptions.ts:94).
pub const ANY_EXCEPTION_ADAPTER: &str = "java-debug";

/// Choice key of an adapter's filter (adapters reuse ids such as `uncaught`,
/// `choiceKey`, exceptions.ts:90).
pub fn choice_key(adapter: &str, filter: &str) -> String {
    format!("{adapter}:{filter}")
}

/// Effective state: the adapter-scoped choice, a legacy unscoped one, else
/// the filter's default (`isFilterEnabled`, exceptions.ts:96).
pub fn is_filter_enabled(filter: &ExceptionFilter, choices: &BTreeMap<String, bool>, adapter: &str) -> bool {
    choices
        .get(&choice_key(adapter, &filter.filter))
        .copied()
        .or_else(|| choices.get(&filter.filter).copied())
        .unwrap_or(filter.default)
}

/// What a filter is for when its label doesn't say (`filterHint`,
/// exceptions.ts:82; the literal is in both locale catalogs).
pub fn filter_hint(adapter: &str, filter: &str) -> Option<&'static str> {
    (adapter == "js-debug" && filter == "all")
        .then_some("Also stops at errors a framework catches, such as one thrown in an event handler. Library code is skipped while \"Do not step into library scripts\" is on.")
}

fn seed(filter: &str, label: &str, default: bool) -> ExceptionFilter {
    seed_with_condition(filter, label, default, false)
}

fn seed_with_condition(filter: &str, label: &str, default: bool, condition: bool) -> ExceptionFilter {
    ExceptionFilter {
        filter: filter.to_owned(),
        label: label.to_owned(),
        description: None,
        default,
        supports_condition: condition,
    }
}

/// Filters of the supported adapters before any session reported its own
/// (`BUILTIN_FILTERS`, exceptions.ts:70): the dialog shows them right away,
/// like IDEA's per-language exception breakpoints.
pub fn builtin_filters(adapter: &str) -> Vec<ExceptionFilter> {
    match adapter {
        "debugpy" => vec![
            seed("raised", "Raised Exceptions", false),
            seed("uncaught", "Uncaught Exceptions", true),
            seed("userUnhandled", "User Uncaught Exceptions", false),
        ],
        "java-debug" => {
            vec![seed("caught", "Caught Exceptions", false), seed("uncaught", "Uncaught Exceptions", false)]
        }
        "js-debug" => vec![seed("all", "Caught Exceptions", false), seed("uncaught", "Uncaught Exceptions", false)],
        "netcoredbg" => vec![
            seed_with_condition("user-unhandled", "User-Unhandled Exceptions", false, true),
            seed_with_condition("all", "All Exceptions", false, true),
        ],
        "codelldb" => vec![
            seed("rust_panic", "Rust: on panic", true),
            seed("cpp_throw", "C++: on throw", false),
            seed("cpp_catch", "C++: on catch", false),
        ],
        _ => vec![],
    }
}

/// The adapters `builtin_filters` knows (the dialog's pre-session groups).
pub fn builtin_adapters() -> Vec<&'static str> {
    vec!["codelldb", "debugpy", "java-debug", "js-debug", "netcoredbg"]
}

/// One adapter's group in the dialog: the filters with their effective state
/// (`ExceptionGroup`, exceptions.ts:108).
#[derive(Clone, Debug, PartialEq)]
pub struct ExceptionGroup {
    pub adapter: String,
    pub filters: Vec<ExceptionFilterState>,
}

/// A filter plus the enabled flag the dialog's checkbox shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ExceptionFilterState {
    pub filter: ExceptionFilter,
    pub enabled: bool,
}

/// Filters grouped by adapter (sorted), with their effective state
/// (`exceptionGroups`, exceptions.ts:110).
pub fn exception_groups(
    known: &BTreeMap<String, Vec<ExceptionFilter>>,
    choices: &BTreeMap<String, bool>,
) -> Vec<ExceptionGroup> {
    known
        .iter()
        .map(|(adapter, filters)| ExceptionGroup {
            adapter: adapter.clone(),
            filters: filters
                .iter()
                .map(|f| ExceptionFilterState { filter: f.clone(), enabled: is_filter_enabled(f, choices, adapter) })
                .collect(),
        })
        .collect()
}

/// Merges filters reported by live sessions into the per-adapter cache
/// (`mergeKnown`, exceptions.ts:122; empty lists are skipped).
pub fn merge_known(
    known: BTreeMap<String, Vec<ExceptionFilter>>,
    sessions: &[(String, Vec<ExceptionFilter>)],
) -> BTreeMap<String, Vec<ExceptionFilter>> {
    let mut next = known;
    for (adapter, filters) in sessions {
        if filters.is_empty() {
            continue;
        }
        if next.get(adapter).is_none_or(|list| list != filters) {
            next.insert(adapter.clone(), filters.clone());
        }
    }
    next
}

/// "Any exception": java-debug's `caught` / `uncaught` filters, under the
/// choices they always had (`anyException`, exceptions.ts:98).
pub fn any_exception(known: &BTreeMap<String, Vec<ExceptionFilter>>, choices: &BTreeMap<String, bool>) -> (bool, bool) {
    let filters = known.get(ANY_EXCEPTION_ADAPTER).cloned().unwrap_or_else(|| builtin_filters(ANY_EXCEPTION_ADAPTER));
    let on = |id: &str| {
        filters.iter().find(|f| f.filter == id).is_some_and(|f| is_filter_enabled(f, choices, ANY_EXCEPTION_ADAPTER))
    };
    (on("caught"), on("uncaught"))
}

// --- exception classes (exceptionClasses.ts) ------------------------------

/// One "Java Exception Breakpoint": a chosen class plus the caught/uncaught
/// toggles and IDEA's class filter field (`ExceptionClassEntry`,
/// exceptionClasses.ts:11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionClassEntry {
    pub id: u64,
    /// Fully qualified binary name; its subclasses stop too.
    pub class_name: String,
    pub caught: bool,
    pub uncaught: bool,
    pub enabled: bool,
    /// As typed: patterns for the class whose code throws, `-` before the
    /// excluded ones.
    pub class_filters: String,
    pub class_filters_enabled: bool,
}

/// IDEA's class filter field: patterns split by spaces, commas or semicolons
/// (`parseClassFilters`, exceptionClasses.ts:50).
pub fn parse_class_filters(text: &str) -> (Vec<String>, Vec<String>) {
    let mut include = vec![];
    let mut exclude = vec![];
    for token in text.split([' ', ',', ';']) {
        if let Some(pattern) = token.strip_prefix('-') {
            if !pattern.is_empty() {
                exclude.push(pattern.to_owned());
            }
        } else if !token.is_empty() {
            include.push(token.to_owned());
        }
    }
    (include, exclude)
}

/// The backend list; one without a class yet is left out, muting disables
/// the rest (`toExceptionClassBreakpoints`, exceptionClasses.ts:59).
pub fn to_exception_class_breakpoints(list: &[ExceptionClassEntry], muted: bool) -> Vec<ExceptionClassBreakpoint> {
    list.iter()
        .filter(|b| !b.class_name.trim().is_empty())
        .map(|b| {
            let (filters, exclusion) =
                if b.class_filters_enabled { parse_class_filters(&b.class_filters) } else { (vec![], vec![]) };
            ExceptionClassBreakpoint {
                id: b.id.to_string(),
                class_name: b.class_name.trim().to_owned(),
                caught: b.caught,
                uncaught: b.uncaught,
                enabled: b.enabled && !muted,
                class_filters: filters,
                class_exclusion_filters: exclusion,
            }
        })
        .collect()
}

// --- method breakpoints and field watchpoints (special.ts) ----------------

/// A method breakpoint (DAP function breakpoint). `name` uses the adapter's
/// syntax (`pkg.Class#method`, `main.run`, `parse`); the source location
/// keeps the gutter icon (`MethodBreakpoint`, special.ts:20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MethodBreakpoint {
    pub id: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub line: Option<u32>,
    pub enabled: bool,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

/// A field watchpoint (DAP data breakpoint) on a `dataId` from
/// [`ide_dap::DataBreakpointInfo`] (`FieldWatchpoint`, special.ts:30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldWatchpoint {
    pub id: u64,
    pub data_id: String,
    /// What the user sees (`Order.total`).
    pub label: String,
    /// `read`, `write` or `readWrite` (adapter default when unset).
    pub access_type: Option<String>,
    pub path: Option<PathBuf>,
    pub line: Option<u32>,
    pub enabled: bool,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

fn trimmed(text: &Option<String>) -> Option<String> {
    text.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// The backend method list; muting disables everything without touching the
/// stored flags (`toFunctionBreakpoints`, special.ts:85).
pub fn to_function_breakpoints(list: &[MethodBreakpoint], muted: bool) -> Vec<FunctionBreakpoint> {
    list.iter()
        .map(|m| FunctionBreakpoint {
            name: m.name.trim().to_owned(),
            condition: trimmed(&m.condition),
            hit_condition: trimmed(&m.hit_condition),
            enabled: m.enabled && !muted,
        })
        .collect()
}

/// The backend watchpoint list (`toDataBreakpoints`, special.ts:92).
pub fn to_data_breakpoints(list: &[FieldWatchpoint], muted: bool) -> Vec<DataBreakpoint> {
    list.iter()
        .map(|f| DataBreakpoint {
            data_id: f.data_id.clone(),
            access_type: f.access_type.clone(),
            condition: trimmed(&f.condition),
            hit_condition: trimmed(&f.hit_condition),
            enabled: f.enabled && !muted,
        })
        .collect()
}

/// The project's special breakpoints: method breakpoints, field watchpoints,
/// the exception filter choices/cache and the exception class list. In-memory
/// this round like BreakpointStore (TS persists to localStorage; the port's
/// persistence rides the settings lane later).
#[derive(Default)]
pub struct SpecialStore {
    methods: Vec<MethodBreakpoint>,
    fields: Vec<FieldWatchpoint>,
    classes: Vec<ExceptionClassEntry>,
    status: BTreeMap<u64, BreakpointStatus>,
    exception_choices: BTreeMap<String, bool>,
    /// A condition-supporting filter's typed types list (conditions,
    /// exceptions.ts:215-225): keyed like the choices, blank/absent unset.
    exception_conditions: BTreeMap<String, String>,
    exception_known: BTreeMap<String, Vec<ExceptionFilter>>,
    next_id: u64,
}

impl SpecialStore {
    pub fn new() -> Self {
        let mut store = Self::default();
        store.seed_builtin_filters();
        store
    }

    fn make_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The cache starts from the builtin adapters so the dialog shows them
    /// before any session reports its own (`useExceptionBreakpoints`'s
    /// initial `known`, exceptions.ts:76).
    fn seed_builtin_filters(&mut self) {
        for adapter in builtin_adapters() {
            self.exception_known.insert(adapter.to_owned(), builtin_filters(adapter));
        }
    }

    /// The method list, insertion order (special.ts's `methods`).
    pub fn methods(&self) -> &[MethodBreakpoint] {
        &self.methods
    }

    /// The watchpoint list, insertion order (special.ts's `fields`).
    pub fn fields(&self) -> &[FieldWatchpoint] {
        &self.fields
    }

    /// The exception class list (exceptionClasses.ts's `list`).
    pub fn classes(&self) -> &[ExceptionClassEntry] {
        &self.classes
    }

    /// The dialog's groups: the known filters with their effective state.
    pub fn exception_groups(&self) -> Vec<ExceptionGroup> {
        exception_groups(&self.exception_known, &self.exception_choices)
    }

    /// The status of one special breakpoint, index-aligned with what
    /// [`Self::sync`] stored.
    pub fn status_of(&self, id: u64) -> Option<&BreakpointStatus> {
        self.status.get(&id)
    }

    /// The verification states, cloned (the dialog snapshot's
    /// `special_status` source).
    pub fn statuses(&self) -> BTreeMap<u64, BreakpointStatus> {
        self.status.clone()
    }

    /// The choices map `debugSetExceptionBreakpoints` pushes
    /// (exceptions.ts:159-168), adapter-scoped keys (`choice_key` shape).
    pub fn exception_choices(&self) -> &BTreeMap<String, bool> {
        &self.exception_choices
    }

    /// The stored conditions (push's second half, exceptions.ts:190).
    pub fn exception_conditions(&self) -> &BTreeMap<String, String> {
        &self.exception_conditions
    }

    /// Merges verification states by id: the sync-free half of
    /// [`Self::sync`], for callers that hold the states from their own host
    /// call (the shell owns the async discipline).
    pub fn merge_statuses(&mut self, statuses: BTreeMap<u64, BreakpointStatus>) {
        self.status.extend(statuses);
    }

    // --- method breakpoints (special.ts's add/toggle) ----------------------

    /// Adds a method breakpoint, name trimmed (`addMethodBreakpoint`,
    /// special.ts:152). Returns the entry.
    pub fn add_method(&mut self, name: &str, at: Option<(&Path, u32)>) -> MethodBreakpoint {
        let bp = MethodBreakpoint {
            id: self.make_id(),
            name: name.trim().to_owned(),
            path: at.map(|(p, _)| p.to_path_buf()),
            line: at.map(|(_, l)| l),
            enabled: true,
            condition: None,
            hit_condition: None,
        };
        self.methods.push(bp.clone());
        bp
    }

    /// The dialog's Add Method Breakpoint button (`addMethodBreakpoint("")`,
    /// Overlays.tsx:591): a blank entry the detail editor fills in. Returns
    /// the id so the dialog can select it.
    pub fn add_method_blank(&mut self) -> u64 {
        self.add_method("", None).id
    }

    /// Toggles the method breakpoint on `path:line` (adds `name` when there
    /// is none, `toggleMethodAt`, special.ts:228). Returns `true` when one
    /// was added.
    pub fn toggle_method_at(&mut self, path: &Path, line: u32, name: &str) -> bool {
        if self.methods.iter().any(|m| m.path.as_deref() == Some(path) && m.line == Some(line)) {
            let index =
                self.methods.iter().position(|m| m.path.as_deref() == Some(path) && m.line == Some(line)).unwrap();
            let removed = self.methods.remove(index);
            self.status.remove(&removed.id);
            false
        } else {
            self.add_method(name, Some((path, line)));
            true
        }
    }

    // --- field watchpoints (special.ts's addFieldWatchpoint) ---------------

    /// Adds a watchpoint on `dataId`, or returns the existing one
    /// (`addFieldWatchpoint`, special.ts:167).
    pub fn add_field(
        &mut self,
        data_id: &str,
        label: &str,
        access_type: Option<&str>,
        at: Option<(&Path, u32)>,
    ) -> &FieldWatchpoint {
        if let Some(index) = self.fields.iter().position(|f| f.data_id == data_id) {
            return &self.fields[index];
        }
        let bp = FieldWatchpoint {
            id: self.make_id(),
            data_id: data_id.to_owned(),
            label: label.to_owned(),
            access_type: access_type.map(str::to_owned),
            path: at.map(|(p, _)| p.to_path_buf()),
            line: at.map(|(_, l)| l),
            enabled: true,
            condition: None,
            hit_condition: None,
        };
        self.fields.push(bp);
        self.fields.last().unwrap()
    }

    /// Toggles the watchpoint on `path:line` (`toggleFieldAt`, special.ts:236
    /// with accessType `"write"`). Returns `true` when one was added.
    pub fn toggle_field_at(&mut self, path: &Path, line: u32, data_id: &str, label: &str) -> bool {
        if self.fields.iter().any(|f| f.path.as_deref() == Some(path) && f.line == Some(line)) {
            let index =
                self.fields.iter().position(|f| f.path.as_deref() == Some(path) && f.line == Some(line)).unwrap();
            let removed = self.fields.remove(index);
            self.status.remove(&removed.id);
            false
        } else {
            self.add_field(data_id, label, Some("write"), Some((path, line)));
            true
        }
    }

    // --- shared list edits (updateSpecial / removeSpecial / removeAll) -----

    /// Flips the enabled flag of one special breakpoint (the dialog's
    /// Enabled checkbox, `updateSpecial`, special.ts:196).
    pub fn toggle_enabled(&mut self, id: u64) -> Option<bool> {
        if let Some(m) = self.methods.iter_mut().find(|m| m.id == id) {
            m.enabled = !m.enabled;
            return Some(m.enabled);
        }
        if let Some(f) = self.fields.iter_mut().find(|f| f.id == id) {
            f.enabled = !f.enabled;
            return Some(f.enabled);
        }
        None
    }

    /// Patches a method breakpoint (`updateSpecial`, Overlays.tsx:682).
    /// Returns the patched entry, or `None` when there is no such one.
    pub fn update_method(&mut self, id: u64, patch: MethodPatch) -> Option<&MethodBreakpoint> {
        let entry = self.methods.iter_mut().find(|m| m.id == id)?;
        patch.apply(entry);
        Some(entry)
    }

    /// Patches a field watchpoint the same way.
    pub fn update_field(&mut self, id: u64, patch: FieldPatch) -> Option<&FieldWatchpoint> {
        let entry = self.fields.iter_mut().find(|f| f.id == id)?;
        patch.apply(entry);
        Some(entry)
    }

    /// Removes one special breakpoint either list (`removeSpecial`,
    /// special.ts:201). Returns `true` when one was there.
    pub fn remove(&mut self, id: u64) -> bool {
        if let Some(index) = self.methods.iter().position(|m| m.id == id) {
            self.methods.remove(index);
            self.status.remove(&id);
            return true;
        }
        if let Some(index) = self.fields.iter().position(|f| f.id == id) {
            self.fields.remove(index);
            self.status.remove(&id);
            return true;
        }
        false
    }

    /// Removes every method breakpoint and watchpoint (`removeAllSpecial`,
    /// special.ts:206). Exception classes have their own `remove_all_classes`.
    pub fn remove_all(&mut self) {
        self.methods.clear();
        self.fields.clear();
        for id in self.status.keys().copied().collect::<Vec<_>>() {
            if !self.classes.iter().any(|c| c.id == id) {
                self.status.remove(&id);
            }
        }
    }

    /// Clears every list: methods, watchpoints and exception classes (the
    /// dialog's Remove All Breakpoints, Overlays.tsx:562-566). The shell
    /// then syncs the three empty lists; exception choices are untouched.
    pub fn remove_all_special(&mut self) {
        self.remove_all();
        self.remove_all_classes();
    }

    /// The method breakpoints / watchpoints whose gutter icon is in `path`
    /// (`specialAt`, special.ts:223).
    pub fn at(&self, path: &Path) -> Vec<u32> {
        let mut lines: Vec<u32> =
            self.methods.iter().filter(|m| m.path.as_deref() == Some(path)).filter_map(|m| m.line).collect();
        lines.extend(self.fields.iter().filter(|f| f.path.as_deref() == Some(path)).filter_map(|f| f.line));
        lines.sort_unstable();
        lines
    }

    // --- exception filters (setExceptionFilter / refreshExceptionFilters) -

    /// Sets one filter's choice (`setExceptionFilter`, exceptions.ts:136).
    /// Returns `true` when the choice changed.
    pub fn set_exception_filter(&mut self, adapter: &str, filter: &str, enabled: bool) -> bool {
        let key = choice_key(adapter, filter);
        if self.exception_choices.get(&key).copied() == Some(enabled) {
            return false;
        }
        self.exception_choices.insert(key, enabled);
        true
    }

    /// Sets one condition-supporting filter's types list
    /// (`setExceptionCondition`, exceptions.ts:215-225): trimmed, blank
    /// deletes. Returns `true` when the value changed.
    pub fn set_exception_condition(&mut self, adapter: &str, filter: &str, condition: &str) -> bool {
        let key = choice_key(adapter, filter);
        let value = condition.trim();
        if value.is_empty() {
            return self.exception_conditions.remove(&key).is_some();
        }
        if self.exception_conditions.get(&key).map(String::as_str) == Some(value) {
            return false;
        }
        self.exception_conditions.insert(key, value.to_owned());
        true
    }

    /// One filter's stored types list, `""` when unset (ExceptionCondition's
    /// `saved`, Overlays.tsx:813).
    pub fn exception_condition(&self, adapter: &str, filter: &str) -> String {
        self.exception_conditions.get(&choice_key(adapter, filter)).cloned().unwrap_or_default()
    }

    /// The any-exception checkbox sets both filters together (Overlays.tsx's
    /// `anyException` handler, :638-642). Returns `true` when either choice
    /// changed.
    pub fn set_any_exception(&mut self, on: bool) -> bool {
        let a = self.set_exception_filter(ANY_EXCEPTION_ADAPTER, "caught", on);
        let b = self.set_exception_filter(ANY_EXCEPTION_ADAPTER, "uncaught", on);
        a || b
    }

    /// Pulls the filters of live sessions into the cache
    /// (`refreshExceptionFilters`, exceptions.ts:144). Returns the changed
    /// adapters, the dialog's re-render signal.
    pub fn refresh_exception_filters(&mut self, host: &Host, window: &str) -> ide_core::IdeResult<Vec<String>> {
        let sessions = debug_exception_filters(host, window)?;
        let reports: Vec<(String, Vec<ExceptionFilter>)> =
            sessions.into_iter().map(|s| (s.adapter, s.filters)).collect();
        let mut changed = vec![];
        for (adapter, filters) in &reports {
            if self.exception_known.get(adapter).is_none_or(|list| list != filters) {
                changed.push(adapter.clone());
            }
        }
        self.exception_known = merge_known(std::mem::take(&mut self.exception_known), &reports);
        Ok(changed)
    }

    // --- exception classes (addExceptionClass et al.) -----------------------

    /// Adds a class breakpoint, name trimmed (`addExceptionClass`,
    /// exceptionClasses.ts:110).
    pub fn add_class(&mut self, class_name: &str) -> ExceptionClassEntry {
        let bp = ExceptionClassEntry {
            id: self.make_id(),
            class_name: class_name.trim().to_owned(),
            caught: true,
            uncaught: true,
            enabled: true,
            class_filters: String::new(),
            class_filters_enabled: false,
        };
        self.classes.push(bp.clone());
        bp
    }

    /// The dialog's Add Java Exception Breakpoint button
    /// (`addExceptionClass("")`, exceptionClasses.ts:126). Returns the id so
    /// the dialog can select it.
    pub fn add_class_blank(&mut self) -> u64 {
        self.add_class("").id
    }

    /// Flips caught/uncaught/enabled of one class entry (`updateExceptionClass`'s
    /// patches). Returns `None` when there is no such entry.
    pub fn update_class(&mut self, id: u64, patch: ExceptionClassPatch) -> Option<&ExceptionClassEntry> {
        let entry = self.classes.iter_mut().find(|c| c.id == id)?;
        patch.apply(entry);
        Some(entry)
    }

    /// Removes one class entry (`removeExceptionClass`). Returns `true` when
    /// one was there.
    pub fn remove_class(&mut self, id: u64) -> bool {
        let Some(index) = self.classes.iter().position(|c| c.id == id) else { return false };
        self.classes.remove(index);
        true
    }

    /// Removes every class entry (`removeAllExceptionClasses`).
    pub fn remove_all_classes(&mut self) {
        self.classes.clear();
    }

    // --- sync payloads (the shell sends them; the host call stays out) ----

    /// The methods payload for `debug_set_function_breakpoints`; the shell
    /// owns the call and stores the returned states via
    /// [`Self::merge_statuses`].
    pub fn sync_methods(&self, muted: bool) -> Vec<FunctionBreakpoint> {
        to_function_breakpoints(&self.methods, muted)
    }

    /// The watchpoints payload for `debug_set_data_breakpoints`.
    pub fn sync_fields(&self, muted: bool) -> Vec<DataBreakpoint> {
        to_data_breakpoints(&self.fields, muted)
    }

    /// The class list payload for `debug_set_exception_class_breakpoints`.
    pub fn sync_classes(&self, muted: bool) -> Vec<ExceptionClassBreakpoint> {
        to_exception_class_breakpoints(&self.classes, muted)
    }

    /// The choices map for `debug_set_exception_breakpoints`
    /// (exceptions.ts:159-168).
    pub fn sync_exception_choices(&self) -> BTreeMap<String, bool> {
        self.exception_choices.clone()
    }

    /// Both halves of the push (exceptions.ts:190): the choices and the
    /// conditions ride one `debugSetExceptionBreakpoints` call.
    pub fn sync_exception_state(&self) -> (BTreeMap<String, bool>, BTreeMap<String, String>) {
        (self.exception_choices.clone(), self.exception_conditions.clone())
    }
}

/// The editable attributes of a method breakpoint (`updateSpecial`,
/// Overlays.tsx:682): `Partial<Omit<MethodBreakpoint, "id">>` minus the
/// source location. Blank strings mean "unset", like commitText's trim.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodPatch {
    pub enabled: Option<bool>,
    pub name: Option<String>,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

impl MethodPatch {
    fn apply(&self, entry: &mut MethodBreakpoint) {
        if let Some(enabled) = self.enabled {
            entry.enabled = enabled;
        }
        if let Some(name) = &self.name {
            entry.name = name.trim().to_owned();
        }
        if let Some(condition) = &self.condition {
            entry.condition = normalize_text(condition);
        }
        if let Some(hit_condition) = &self.hit_condition {
            entry.hit_condition = normalize_text(hit_condition);
        }
    }
}

/// The editable attributes of a field watchpoint: `enabled` and the two
/// conditions (the data id is what the watch identifies).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldPatch {
    pub enabled: Option<bool>,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
}

impl FieldPatch {
    fn apply(&self, entry: &mut FieldWatchpoint) {
        if let Some(enabled) = self.enabled {
            entry.enabled = enabled;
        }
        if let Some(condition) = &self.condition {
            entry.condition = normalize_text(condition);
        }
        if let Some(hit_condition) = &self.hit_condition {
            entry.hit_condition = normalize_text(hit_condition);
        }
    }
}

/// commitText's `trim() || null`: a blank field clears the attribute.
fn normalize_text(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The editable attributes of a class entry, `Partial<Omit<
/// ExceptionClassEntry, "id">>` in `updateExceptionClass`
/// (exceptionClasses.ts:117). Blank filter text with the flag set is the
/// "no filters" state, like `parseClassFilters("")`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExceptionClassPatch {
    /// The class name as typed and trimmed by the detail's commit
    /// (ExceptionClassDetail.tsx:77 `className.trim()`).
    pub class_name: Option<String>,
    pub caught: Option<bool>,
    pub uncaught: Option<bool>,
    pub enabled: Option<bool>,
    pub class_filters: Option<String>,
    pub class_filters_enabled: Option<bool>,
}

impl ExceptionClassPatch {
    fn apply(&self, entry: &mut ExceptionClassEntry) {
        if let Some(class_name) = &self.class_name {
            entry.class_name = class_name.trim().to_owned();
        }
        if let Some(caught) = self.caught {
            entry.caught = caught;
        }
        if let Some(uncaught) = self.uncaught {
            entry.uncaught = uncaught;
        }
        if let Some(enabled) = self.enabled {
            entry.enabled = enabled;
        }
        if let Some(class_filters) = &self.class_filters {
            entry.class_filters = class_filters.trim().to_owned();
        }
        if let Some(enabled) = self.class_filters_enabled {
            entry.class_filters_enabled = enabled;
        }
    }
}

// --- data breakpoint info (VariablesView.tsx's context menu) --------------

/// The `debug_data_breakpoint_info` request the variables context menu
/// sends: which variable (`container` + `name`) in which frame
/// (VariablesView.tsx:777's
/// `debugDataBreakpointInfo(session, node.container, node.name, frame)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataBreakpointRequest {
    pub session: DebugSessionId,
    pub container: i64,
    pub frame_id: Option<i64>,
}

/// Shapes the request for the variable the user watched (the pure half; the
/// host call is the pane's). `frame_id` is `None` on the top frame, matching
/// the menu's "current frame" read.
pub fn data_breakpoint_request(
    session: DebugSessionId,
    container: i64,
    name: &str,
    frame_id: Option<i64>,
) -> (DataBreakpointRequest, String) {
    (DataBreakpointRequest { session, container, frame_id }, name.to_owned())
}

/// Pulls the info from the host, the pane-callable half of the context
/// menu's watch action.
pub async fn fetch_data_breakpoint_info(
    host: &Host,
    request: DataBreakpointRequest,
    name: &str,
) -> ide_core::IdeResult<DataBreakpointInfo> {
    debug_data_breakpoint_info(host, request.session, request.container, name.to_owned(), request.frame_id).await
}

/// The watchpoint an info answer creates, or `None` when the value cannot
/// be watched (`dataId: null`) or `access_type` is not one the adapter
/// offered (`accessTypes`). The menu adds it with the label the info
/// describes.
pub fn watchpoint_from_info(
    info: &DataBreakpointInfo,
    label: Option<&str>,
    access_type: Option<&str>,
) -> Option<(String, String, Option<String>)> {
    let data_id = info.data_id.as_deref()?;
    let access = match access_type {
        Some(t) if info.access_types.iter().any(|a| a == t) => Some(t.to_owned()),
        // No explicit choice: the adapter's first offered access type, its
        // default (DAP leaves the choice to the adapter when unset).
        _ => info.access_types.first().cloned(),
    };
    Some((data_id.to_owned(), label.unwrap_or(&info.description).to_owned(), access))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filter(id: &str, default: bool) -> ExceptionFilter {
        ExceptionFilter {
            filter: id.to_owned(),
            label: id.to_owned(),
            description: None,
            default,
            supports_condition: false,
        }
    }

    // --- exception filters ---------------------------------------------------

    #[test]
    fn choice_key_scopes_by_adapter() {
        assert_eq!(choice_key("js-debug", "uncaught"), "js-debug:uncaught");
    }

    #[test]
    fn is_filter_enabled_reads_scoped_then_legacy_then_default() {
        let mut choices = BTreeMap::new();
        let uncaught = filter("uncaught", false);
        assert!(!is_filter_enabled(&uncaught, &choices, "java-debug"), "no choice: default");
        // Legacy unscoped choice (choices migrated from before adapter scoping).
        choices.insert("uncaught".to_owned(), true);
        assert!(is_filter_enabled(&uncaught, &choices, "java-debug"));
        // Adapter-scoped wins over the legacy one.
        choices.insert("js-debug:uncaught".to_owned(), false);
        assert!(!is_filter_enabled(&uncaught, &choices, "js-debug"));
        assert!(is_filter_enabled(&uncaught, &choices, "java-debug"));
    }

    #[test]
    fn builtin_filters_carry_the_ts_labels_and_defaults() {
        let debugpy = builtin_filters("debugpy");
        assert_eq!(debugpy.len(), 3);
        assert_eq!(debugpy[0].label, "Raised Exceptions");
        assert!(debugpy[1].default, "debugpy uncaught defaults on");
        assert!(!debugpy[0].default);
        let codelldb = builtin_filters("codelldb");
        assert_eq!(codelldb[0].label, "Rust: on panic");
        assert!(codelldb[0].default);
        assert!(builtin_filters("unknown").is_empty());
        // netcoredbg's filters take a types-list condition
        // (exceptions.ts:87-90, both seeds true).
        let netcoredbg = builtin_filters("netcoredbg");
        assert_eq!(netcoredbg.len(), 2);
        assert!(netcoredbg.iter().all(|f| f.supports_condition));
        assert!(!netcoredbg.iter().any(|f| f.default));
    }

    #[test]
    fn filter_hint_only_for_js_debug_caught() {
        assert!(filter_hint("js-debug", "all").is_some());
        assert!(filter_hint("js-debug", "uncaught").is_none());
        assert!(filter_hint("java-debug", "all").is_none());
    }

    #[test]
    fn exception_groups_are_sorted_with_effective_states() {
        let mut known = BTreeMap::new();
        known.insert("js-debug".to_owned(), vec![filter("all", false)]);
        known.insert("codelldb".to_owned(), vec![filter("rust_panic", true)]);
        let mut choices = BTreeMap::new();
        choices.insert("codelldb:rust_panic".to_owned(), false);
        let groups = exception_groups(&known, &choices);
        assert_eq!(groups[0].adapter, "codelldb");
        assert!(!groups[0].filters[0].enabled, "explicit choice turns the default off");
        assert_eq!(groups[1].adapter, "js-debug");
        assert!(!groups[1].filters[0].enabled);
    }

    #[test]
    fn merge_known_replaces_only_changed_lists() {
        let mut known = BTreeMap::new();
        known.insert("js-debug".to_owned(), vec![filter("all", false)]);
        let same = vec![("js-debug".to_owned(), vec![filter("all", false)])];
        let next = merge_known(known.clone(), &same);
        assert_eq!(next, known, "identical list is kept as-is");
        let live = vec![("js-debug".to_owned(), vec![filter("all", true), filter("uncaught", false)])];
        let next = merge_known(known, &live);
        assert_eq!(next["js-debug"].len(), 2);
        // Empty reports are skipped.
        let next = merge_known(next.clone(), &[("codelldb".to_owned(), vec![])]);
        assert!(!next.contains_key("codelldb"));
    }

    #[test]
    fn any_exception_follows_the_java_debug_choices() {
        let store = SpecialStore::new();
        assert_eq!(any_exception(&store.exception_known, &BTreeMap::new()), (false, false));
        let mut choices = BTreeMap::new();
        choices.insert("java-debug:uncaught".to_owned(), true);
        choices.insert("java-debug:caught".to_owned(), true);
        assert_eq!(any_exception(&store.exception_known, &choices), (true, true));
    }

    #[test]
    fn set_exception_filter_reports_changes_and_keys_scoped() {
        let mut store = SpecialStore::new();
        assert!(store.set_exception_filter("js-debug", "all", true));
        assert!(!store.set_exception_filter("js-debug", "all", true), "same choice is a no-op");
        assert!(store.set_exception_filter("js-debug", "all", false));
        // rust_panic defaults on: turning it off is a change.
        assert!(store.set_exception_filter("codelldb", "rust_panic", false));
        assert!(!store.set_exception_filter("codelldb", "rust_panic", false));
    }

    #[test]
    fn builtin_filters_seed_the_known_cache() {
        let store = SpecialStore::new();
        assert_eq!(store.exception_known.len(), 5);
        assert!(store.exception_known.contains_key("codelldb"));
        assert!(store.exception_known.contains_key("netcoredbg"));
        let groups = store.exception_groups();
        assert!(groups.iter().all(|g| !g.filters.is_empty()));
    }

    #[test]
    fn set_exception_condition_trims_and_blank_deletes() {
        let mut store = SpecialStore::new();
        assert!(store.set_exception_condition("netcoredbg", "all", " System.IO.IOException "));
        assert_eq!(store.exception_condition("netcoredbg", "all"), "System.IO.IOException");
        assert!(!store.set_exception_condition("netcoredbg", "all", "System.IO.IOException"), "same value is a no-op");
        assert!(store.set_exception_condition("netcoredbg", "all", "   "), "blank deletes");
        assert_eq!(store.exception_condition("netcoredbg", "all"), "");
    }

    // --- exception classes ---------------------------------------------------

    #[test]
    fn parse_class_filters_splits_and_honours_exclusions() {
        let (include, exclude) = parse_class_filters("com.acme.*  -lib.*, *Test;skip");
        assert_eq!(include, vec!["com.acme.*", "*Test", "skip"]);
        assert_eq!(exclude, vec!["lib.*"]);
        assert_eq!(parse_class_filters(" - "), (vec![], vec![]));
    }

    #[test]
    fn to_exception_class_breakpoints_skips_blank_and_applies_mute() {
        let mut store = SpecialStore::new();
        store.add_class(" java.lang.IllegalStateException ");
        let no_class = store.add_class("   ");
        let list = to_exception_class_breakpoints(store.classes(), false);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].class_name, "java.lang.IllegalStateException");
        assert!(list[0].caught && list[0].uncaught && list[0].enabled);
        let muted = to_exception_class_breakpoints(store.classes(), true);
        assert!(muted.iter().all(|b| !b.enabled));
        assert!(no_class.class_name.is_empty());
    }

    #[test]
    fn class_filters_map_through_the_patch_and_the_backend_list() {
        let mut store = SpecialStore::new();
        let bp = store.add_class("java.io.IOException");
        store.update_class(
            bp.id,
            ExceptionClassPatch {
                caught: Some(false),
                class_filters: Some(" com.acme.* -test.* ".into()),
                class_filters_enabled: Some(true),
                ..Default::default()
            },
        );
        let list = to_exception_class_breakpoints(store.classes(), false);
        assert!(!list[0].caught, "patched caught");
        assert!(list[0].uncaught, "unset fields keep their values");
        assert_eq!(list[0].class_filters, vec!["com.acme.*"]);
        assert_eq!(list[0].class_exclusion_filters, vec!["test.*"]);
        store.update_class(bp.id, ExceptionClassPatch { enabled: Some(false), ..Default::default() });
        assert!(!store.classes()[0].enabled);
    }

    #[test]
    fn class_removal_round_trips() {
        let mut store = SpecialStore::new();
        let a = store.add_class("java.lang.Error");
        let b = store.add_class("java.lang.Exception");
        assert!(store.remove_class(a.id));
        assert!(!store.remove_class(a.id));
        assert_eq!(store.classes().len(), 1);
        assert_eq!(store.classes()[0].id, b.id);
        store.remove_all_classes();
        assert!(store.classes().is_empty());
    }

    // --- method breakpoints / watchpoints -------------------------------------

    #[test]
    fn to_function_breakpoints_trims_and_applies_mute() {
        let mut store = SpecialStore::new();
        let bp = store.add_method("  main.run ", None);
        assert_eq!(bp.name, "main.run", "name is trimmed on add");
        store.methods.last_mut().unwrap().condition = Some(" n == 1 ".into());
        store.methods.last_mut().unwrap().hit_condition = Some("  ".into());
        let list = to_function_breakpoints(store.methods(), false);
        assert_eq!(list[0].name, "main.run");
        assert_eq!(list[0].condition.as_deref(), Some("n == 1"));
        assert_eq!(list[0].hit_condition, None, "blank hit condition is dropped");
        assert!(list[0].enabled);
        assert!(to_function_breakpoints(store.methods(), true).iter().all(|b| !b.enabled));
    }

    #[test]
    fn to_data_breakpoints_passes_ids_and_access() {
        let mut store = SpecialStore::new();
        store.add_field("com.acme.Order#total", "Order.total", Some("write"), None);
        store.fields[0].access_type = None;
        let list = to_data_breakpoints(store.fields(), false);
        assert_eq!(list[0].data_id, "com.acme.Order#total");
        assert_eq!(list[0].access_type, None);
        assert!(list[0].enabled);
        assert!(to_data_breakpoints(store.fields(), true).iter().all(|b| !b.enabled));
    }

    #[test]
    fn add_field_is_idempotent_per_data_id() {
        let mut store = SpecialStore::new();
        store.add_field("com.acme.Order#total", "Order.total", None, None);
        store.add_field("com.acme.Order#total", "again", None, None);
        assert_eq!(store.fields().len(), 1);
        assert_eq!(store.fields()[0].label, "Order.total");
    }

    #[test]
    fn toggle_method_at_adds_then_removes_by_location() {
        let mut store = SpecialStore::new();
        let path = Path::new("/p/a.rs");
        assert!(store.toggle_method_at(path, 4, "a.parse"));
        assert_eq!(store.methods().len(), 1);
        assert_eq!(store.methods()[0].path.as_deref(), Some(path));
        assert_eq!(store.methods()[0].line, Some(4));
        assert!(!store.toggle_method_at(path, 4, "a.parse"));
        assert!(store.methods().is_empty());
    }

    #[test]
    fn toggle_field_at_uses_write_access() {
        let mut store = SpecialStore::new();
        let path = Path::new("/p/a.rs");
        assert!(store.toggle_field_at(path, 2, "pkg.A#f", "A.f"));
        assert_eq!(store.fields()[0].access_type.as_deref(), Some("write"));
        assert!(!store.toggle_field_at(path, 2, "pkg.A#f", "A.f"));
        assert!(store.fields().is_empty());
    }

    #[test]
    fn toggle_enabled_and_remove_span_both_lists() {
        let mut store = SpecialStore::new();
        let m = store.add_method("main", None).id;
        let path = Path::new("/p/a.rs");
        store.toggle_field_at(path, 1, "pkg.A#f", "A.f");
        let f = store.fields()[0].id;
        assert_eq!(store.toggle_enabled(m), Some(false));
        assert_eq!(store.toggle_enabled(f), Some(false));
        assert_eq!(store.toggle_enabled(999), None);
        assert!(store.remove(m));
        assert!(!store.remove(m));
        assert!(store.remove(f));
        assert!(store.methods().is_empty() && store.fields().is_empty());
    }

    #[test]
    fn remove_all_keeps_class_statuses_out_of_the_way() {
        let mut store = SpecialStore::new();
        store.add_method("main", None);
        let path = Path::new("/p/a.rs");
        store.toggle_field_at(path, 1, "pkg.A#f", "A.f");
        let c = store.add_class("java.lang.Error");
        store.status.insert(c.id, BreakpointStatus { verified: true, message: None, line: 0 });
        store.remove_all();
        assert!(store.methods().is_empty() && store.fields().is_empty());
        // Class entries are untouched by remove_all.
        assert_eq!(store.classes().len(), 1);
        assert!(store.status_of(c.id).is_some());
    }

    #[test]
    fn at_lists_the_lines_with_special_breakpoints() {
        let mut store = SpecialStore::new();
        let a = Path::new("/p/a.rs");
        let b = Path::new("/p/b.rs");
        store.toggle_method_at(a, 4, "a.parse");
        store.toggle_field_at(a, 9, "pkg.A#f", "A.f");
        let mut lines = store.at(a);
        lines.sort_unstable();
        assert_eq!(lines, vec![4, 9]);
        assert!(store.at(b).is_empty());
    }

    #[test]
    fn set_any_exception_flips_both_choices() {
        let mut store = SpecialStore::new();
        assert!(store.set_any_exception(true));
        assert_eq!(store.exception_choices().get("java-debug:caught"), Some(&true));
        assert_eq!(store.exception_choices().get("java-debug:uncaught"), Some(&true));
        assert!(!store.set_any_exception(true), "same choices are a no-op");
        assert!(store.set_any_exception(false));
        assert_eq!(store.exception_choices().get("java-debug:caught"), Some(&false));
        assert_eq!(store.exception_choices().get("java-debug:uncaught"), Some(&false));
        assert_eq!(store.exception_choices().len(), 2);
    }

    #[test]
    fn remove_all_special_empties_all_three_lists() {
        let mut store = SpecialStore::new();
        store.add_method("main", None);
        store.toggle_field_at(Path::new("/p/a.rs"), 1, "pkg.A#f", "A.f");
        store.add_class("java.lang.Error");
        store.remove_all_special();
        assert!(store.methods().is_empty() && store.fields().is_empty() && store.classes().is_empty());
        // Exception choices survive the clear.
        store.set_any_exception(true);
        store.remove_all_special();
        assert_eq!(store.exception_choices().len(), 2);
    }

    #[test]
    fn sync_payloads_apply_mute_and_match_the_lists() {
        let mut store = SpecialStore::new();
        let m = store.add_method("main.run", None);
        store.toggle_field_at(Path::new("/p/a.rs"), 1, "pkg.A#f", "A.f");
        let c = store.add_class("java.lang.IllegalStateException");
        store.add_class("  ");
        let methods = store.sync_methods(false);
        assert_eq!(methods.len(), 1);
        assert_eq!(methods[0].name, m.name);
        assert!(methods[0].enabled);
        assert!(store.sync_fields(false)[0].enabled);
        let classes = store.sync_classes(false);
        assert_eq!(classes.len(), 1, "blank class names stay out of the payload");
        assert_eq!(classes[0].class_name, c.class_name);
        assert!(classes[0].enabled);
        // Muted: enabled && !muted turns everything off.
        assert!(store.sync_methods(true).iter().all(|b| !b.enabled));
        assert!(store.sync_fields(true).iter().all(|b| !b.enabled));
        assert!(store.sync_classes(true).iter().all(|b| !b.enabled));
    }

    #[test]
    fn sync_exception_choices_returns_the_live_map() {
        let mut store = SpecialStore::new();
        store.set_exception_filter("codelldb", "rust_panic", false);
        let choices = store.sync_exception_choices();
        assert_eq!(choices, store.exception_choices().clone());
        store.set_exception_filter("codelldb", "rust_panic", true);
        assert_eq!(choices.len(), 1, "the payload is a snapshot");
        assert!(store.sync_exception_choices()["codelldb:rust_panic"]);
        // The earlier payload is a snapshot, not a live view.
        assert!(!choices["codelldb:rust_panic"], "the first payload keeps the old choice");
    }

    #[test]
    fn update_method_and_update_field_apply_patches() {
        let mut store = SpecialStore::new();
        let m = store.add_method(" main.run ", None).id;
        store
            .update_method(
                m,
                MethodPatch { name: Some(" main.parse ".into()), condition: Some(" x ".into()), ..Default::default() },
            )
            .unwrap();
        store
            .update_method(m, MethodPatch { condition: Some("   ".into()), enabled: Some(false), ..Default::default() })
            .unwrap();
        let method = &store.methods()[0];
        assert_eq!(method.name, "main.parse", "the name patch trims");
        assert_eq!(method.condition, None, "a blank patch clears");
        assert!(!method.enabled);
        store.toggle_field_at(Path::new("/p/a.rs"), 1, "pkg.A#f", "A.f");
        let f = store.fields()[0].id;
        store.update_field(f, FieldPatch { hit_condition: Some(" >= 2 ".into()), ..Default::default() }).unwrap();
        assert_eq!(store.fields()[0].hit_condition.as_deref(), Some(">= 2"));
        assert!(store.fields()[0].enabled, "unset patch fields keep their values");
        assert!(store.update_method(999, MethodPatch::default()).is_none());
        assert!(store.update_field(999, FieldPatch::default()).is_none());
    }

    #[test]
    fn blank_adds_return_selectable_ids() {
        let mut store = SpecialStore::new();
        let m = store.add_method_blank();
        let c = store.add_class_blank();
        assert!(m != c, "one id counter serves both");
        assert_eq!(store.methods()[0].name, "");
        assert_eq!(store.classes()[0].class_name, "");
    }

    #[test]
    fn merge_statuses_folds_verification_states_by_id() {
        let mut store = SpecialStore::new();
        let m = store.add_method("main", None).id;
        let mut states = BTreeMap::new();
        states.insert(m, BreakpointStatus { verified: false, message: Some("not found".into()), line: 0 });
        store.merge_statuses(states);
        assert_eq!(store.status_of(m).and_then(|s| s.message.clone()), Some("not found".into()));
        assert_eq!(store.statuses().len(), 1);
    }

    // --- data breakpoint info ------------------------------------------------

    #[test]
    fn data_breakpoint_request_passes_the_menu_fields_through() {
        let (request, name) = data_breakpoint_request(DebugSessionId(7), 42, "total", Some(3));
        assert_eq!(request, DataBreakpointRequest { session: DebugSessionId(7), container: 42, frame_id: Some(3) });
        assert_eq!(name, "total");
    }

    #[test]
    fn watchpoint_from_info_requires_a_data_id() {
        let unwatchable = DataBreakpointInfo { data_id: None, description: "a literal".into(), access_types: vec![] };
        assert!(watchpoint_from_info(&unwatchable, None, None).is_none());
    }

    #[test]
    fn watchpoint_from_info_validates_the_access_type() {
        let info = DataBreakpointInfo {
            data_id: Some("com.acme.Order#total".into()),
            description: "Order.total".into(),
            access_types: vec!["read".into(), "write".into()],
        };
        let (id, label, access) = watchpoint_from_info(&info, None, Some("write")).unwrap();
        assert_eq!(id, "com.acme.Order#total");
        assert_eq!(label, "Order.total");
        assert_eq!(access.as_deref(), Some("write"));
        // An unsupported access type falls back to the adapter's default.
        let (_, _, access) = watchpoint_from_info(&info, None, Some("readWrite")).unwrap();
        assert_eq!(access.as_deref(), Some("read"));
        // No access types offered: the adapter default is unset.
        let none = DataBreakpointInfo { data_id: Some("x".into()), description: "x".into(), access_types: vec![] };
        let (_, label, access) = watchpoint_from_info(&none, Some("Order.total"), None).unwrap();
        assert_eq!(label, "Order.total");
        assert_eq!(access, None);
    }
}
