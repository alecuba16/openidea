//! The JVM Memory tab (MemoryView.tsx + InstancesPane.tsx + the
//! memoryState/instancesState/instancesTree stores): live instance
//! counts per class of the debugged JVM, heap capture status, and the
//! instances tree with field and referrer drilldowns.
//!
//! The pane owns one [`MemoryEntry`] and one [`InstancesEntry`] per
//! session (the TS zustand maps). The host reads
//! (debug_jvm_memory_classes/instances/fields/referrers, ops/debug.rs)
//! hop through the host runtime and fold back through
//! [`DebugPaneEvent::MemoryFetched`]-shaped events; the pure halves
//! here (outdated/overtaken checks, sorting, formatting, the tree's
//! node list) are testable without a host.

use ide_core::event::JvmBackendState;
use ide_dap::{
    JvmFieldsResult, JvmInspectUnavailable, JvmInstancesResult, JvmMemorySnapshot, JvmMemorySource,
    JvmMemoryUnavailable, JvmObjectRef, JvmReferrersResult, JvmValue,
};
use std::collections::BTreeMap;

/// `INSTANCE_LIMIT` / `REFERRER_LIMIT` (instancesState.ts:14-15).
pub const INSTANCE_LIMIT: u32 = 1000;
pub const REFERRER_LIMIT: u32 = 50;

/// `CaptureState` (heapState.ts:22-28): the running heap capture's
/// progress, and the refusal or error its last attempt left. The
/// request id lives with the pane (the Cancel button's target).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptureState {
    pub progress: Option<ide_host::ops::heap::HeapProgress>,
    pub error: Option<String>,
    /// Why the JVM could not be dumped; stays until the next capture starts.
    pub unavailable: Option<ide_dap::JvmHeapUnavailable>,
}

impl CaptureState {
    /// `isRunning` (HeapCapture.tsx:13): a capture neither refused nor
    /// failed is still running.
    pub fn is_running(&self) -> bool {
        self.error.is_none() && self.unavailable.is_none()
    }
}

/// `progressText` (HeapCapture.tsx:16-30): the catalog key of the
/// capture's current phase, `None` while the dump is written (its
/// length is unknown).
pub fn progress_text(p: Option<&ide_host::ops::heap::HeapProgress>) -> &'static str {
    match p {
        None | Some(ide_host::ops::heap::HeapProgress::Dumping) => "Writing the heap dump…",
        Some(ide_host::ops::heap::HeapProgress::Analyzing { phase, .. }) => match phase {
            ide_heap::HeapPhase::Reading => "Reading the dump…",
            ide_heap::HeapPhase::Linking => "Linking objects…",
            ide_heap::HeapPhase::Dominators => "Computing dominators…",
            ide_heap::HeapPhase::Retained => "Computing retained sizes…",
            ide_heap::HeapPhase::Paths => "Finding paths to GC roots…",
            ide_heap::HeapPhase::Saving => "Saving the index…",
        },
    }
}

/// `progressFraction` (heapState.ts:215-221): the share of the
/// analysis done, or `None` while the dump is written.
pub fn progress_fraction(p: Option<&ide_host::ops::heap::HeapProgress>) -> Option<f64> {
    const PHASES: [ide_heap::HeapPhase; 6] = [
        ide_heap::HeapPhase::Reading,
        ide_heap::HeapPhase::Linking,
        ide_heap::HeapPhase::Dominators,
        ide_heap::HeapPhase::Retained,
        ide_heap::HeapPhase::Paths,
        ide_heap::HeapPhase::Saving,
    ];
    let ide_host::ops::heap::HeapProgress::Analyzing { phase, done, total } = p? else { return None };
    let (done, total) = (*done, *total);
    let within = if total > 0 { (done.min(total) as f64) / (total as f64) } else { 0.0 };
    let index = PHASES.iter().position(|p| p == phase)?;
    Some((index as f64 + within) / PHASES.len() as f64)
}

/// `SortKey` (rows.ts:3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Instances,
    DeltaInstances,
    Bytes,
    Retained,
}

/// `RowQuery` (rows.ts:5-10). `DEFAULT_QUERY` sorts by shallow size,
/// largest first (rows.ts:22).
#[derive(Clone, Debug, PartialEq)]
pub struct RowQuery {
    pub filter: String,
    pub sort: SortKey,
    pub desc: bool,
    pub changed_only: bool,
}

impl Default for RowQuery {
    fn default() -> Self {
        Self { filter: String::new(), sort: SortKey::Bytes, desc: true, changed_only: false }
    }
}

/// One session's class table (memoryState.ts:6-20): the latest answer
/// (which may say why no snapshot could be taken), the snapshot it
/// carried, and the session's stop counter when it was taken.
#[derive(Clone, Debug, Default)]
pub struct MemoryEntry {
    /// `None` until the first answer: whether a table or a refusal.
    pub result: Option<MemoryAnswer>,
    /// The stop counter of the request `result` answers (`asked`).
    pub asked_stop: u32,
    /// Whether the asking session could list instances (`asked.listsInstances`).
    pub asked_lists_instances: bool,
    pub snapshot: Option<JvmMemorySnapshot>,
    pub loading: bool,
    pub error: Option<String>,
    /// The stop counter when `snapshot` was requested; `takenAtStop`.
    pub taken_at_stop: u32,
    pub query: RowQuery,
    /// The class row the user selected (`selected`).
    pub selected: Option<String>,
}

/// `JvmMemoryResult` flattened for the entry (the status tag): the
/// snapshot of a `Ready` answer, or the refusal's reason and its
/// pause hint (`canCountWhenPaused`).
#[derive(Clone, Debug, PartialEq)]
pub enum MemoryAnswer {
    Ready(JvmMemorySnapshot),
    Unavailable { reason: JvmMemoryUnavailable, can_count_when_paused: bool },
}

/// `isOutdated` (memoryState.ts:81-83): the table was taken at a
/// different stop than the session's current one.
pub fn is_outdated(entry: &MemoryEntry, session_stops: u32) -> bool {
    entry.taken_at_stop != session_stops
}

/// `isOvertaken` (memoryState.ts:90-96): asking again could now give a
/// table where the last answer gave none, and nothing is on screen.
pub fn is_overtaken(entry: &MemoryEntry, paused: bool, session_stops: u32, lists_instances: bool) -> bool {
    let Some(MemoryAnswer::Unavailable { can_count_when_paused, .. }) = &entry.result else { return false };
    if entry.snapshot.is_some() || entry.loading {
        return false;
    }
    if *can_count_when_paused {
        paused && session_stops != entry.asked_stop
    } else {
        !entry.asked_lists_instances && lists_instances
    }
}

/// `columnsOf` (rows.ts:16-20): the debugger's count has no sizes, and
/// Retained Size only joins from a heap snapshot of the same stop.
pub fn columns_of(source: JvmMemorySource, retained: bool) -> Vec<SortKey> {
    let mut columns = match source {
        JvmMemorySource::Debugger => vec![SortKey::Name, SortKey::Instances, SortKey::DeltaInstances],
        _ => vec![SortKey::Name, SortKey::Instances, SortKey::DeltaInstances, SortKey::Bytes],
    };
    if retained {
        columns.push(SortKey::Retained);
    }
    columns
}

/// `COLUMNS` (MemoryView.tsx:28-34): each sort column's verbatim label
/// and whether it is numeric (right-aligned).
#[must_use]
pub fn column_label(key: SortKey) -> (&'static str, bool) {
    match key {
        SortKey::Name => ("Class", false),
        SortKey::Instances => ("Count", true),
        SortKey::DeltaInstances => ("Diff", true),
        SortKey::Bytes => ("Shallow Size", true),
        SortKey::Retained => ("Retained Size", true),
    }
}

/// `queryFor` (rows.ts:23-25): a sort the table has no column for
/// falls back to the count.
pub fn query_for(q: &RowQuery, source: JvmMemorySource, retained: bool) -> RowQuery {
    if columns_of(source, retained).contains(&q.sort) {
        q.clone()
    } else {
        let mut q = q.clone();
        q.sort = SortKey::Instances;
        q
    }
}

/// `visibleRows` (rows.ts:31-59): filter, then sort a copy; rows
/// without a delta or a retained size always sort last.
pub fn visible_rows(
    rows: &[ide_dap::JvmClassRow],
    q: &RowQuery,
    retained: Option<&BTreeMap<String, u64>>,
) -> Vec<ide_dap::JvmClassRow> {
    use ide_dap::JvmClassRow;
    let needle = q.filter.trim().to_lowercase();
    let mut kept: Vec<JvmClassRow> = rows
        .iter()
        .filter(|r| {
            (needle.is_empty() || r.name.to_lowercase().contains(&needle))
                && (!q.changed_only || r.delta_instances.is_some_and(|d| d != 0))
        })
        .cloned()
        .collect();
    let flip = |o: std::cmp::Ordering| if q.desc { o.reverse() } else { o };
    kept.sort_by(|a, b| match q.sort {
        SortKey::Name => flip(a.name.cmp(&b.name)),
        SortKey::DeltaInstances => match (a.delta_instances, b.delta_instances) {
            (Some(x), Some(y)) => flip(x.cmp(&y)),
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
        },
        SortKey::Retained => match (retained.and_then(|m| m.get(&a.name)), retained.and_then(|m| m.get(&b.name))) {
            (Some(x), Some(y)) => flip(x.cmp(y)),
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
        },
        SortKey::Instances => flip(a.instances.cmp(&b.instances)),
        SortKey::Bytes => flip(a.bytes.cmp(&b.bytes)),
    });
    kept
}

/// `formatCount` (rows.ts:64): thousands-grouped.
pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `formatBytes` (rows.ts:66-75): the rounded value decides the unit
/// so 1048575 B reads "1.0 MB", not "1024.0 KB".
pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    // Compare the rounded value so 1048575 B becomes "1.0 MB", not "1024.0 KB".
    while unit < UNITS.len() - 1 {
        let rounded = (value * 10.0).round() / 10.0;
        if rounded < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{value} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

/// `formatDelta` (rows.ts:78-82): empty without a baseline, U+2212 for
/// negatives so they align with `+`.
pub fn format_delta(n: Option<i64>) -> String {
    match n {
        None => String::new(),
        Some(n) if n > 0 => format!("+{}", format_count(n as u64)),
        Some(n) if n < 0 => format!("\u{2212}{}", format_count(n.unsigned_abs())),
        Some(_) => "0".to_string(),
    }
}

/// `NodeEntry` (instancesState.ts:17-23): one object's fields and
/// referrers, each with its own loading and the shared error.
#[derive(Clone, Debug, Default)]
pub struct NodeEntry {
    pub fields: Option<JvmFieldsResult>,
    pub referrers: Option<JvmReferrersResult>,
    pub loading_fields: bool,
    pub loading_referrers: bool,
    pub error: Option<String>,
}

/// `InstancesEntry` (instancesState.ts:25-39).
#[derive(Clone, Debug)]
pub struct InstancesEntry {
    pub class_name: String,
    pub result: Option<JvmInstancesResult>,
    pub loading: bool,
    pub error: Option<String>,
    pub taken_at_stop: u32,
    /// Opened objects by `ref_key`.
    pub nodes: BTreeMap<String, NodeEntry>,
    /// Tree keys of the open rows, so actions can open rows too.
    pub expanded: Vec<String>,
}

impl InstancesEntry {
    pub fn new(class_name: String, stop: u32) -> Self {
        Self {
            class_name,
            result: None,
            loading: true,
            error: None,
            taken_at_stop: stop,
            nodes: BTreeMap::new(),
            expanded: Vec::new(),
        }
    }
}

/// `referrersKey` (instancesState.ts:47): the Referrers group's tree
/// key under the row `key`.
pub fn referrers_key(key: &str) -> String {
    format!("{key}/referrers")
}

/// `instancesOutdated` (instancesState.ts:183-185).
pub fn instances_outdated(entry: &InstancesEntry, session_stops: u32) -> bool {
    entry.taken_at_stop != session_stops
}

/// `refKey` (values.ts:35-37): an object's key in `nodes`.
pub fn ref_key(r: &JvmObjectRef) -> String {
    format!("{}:{}", r.generation, r.id)
}

/// `formatJvmValue` (values.ts:8-27): one line of text built from what
/// the debugger already sent, nothing invoked in the debuggee. The
/// string key lives with the caller: `text` comes back raw here.
pub fn format_jvm_value(v: &JvmValue, string_chars: impl FnOnce(u32) -> String) -> String {
    let short_name = |t: &str| t.rsplit('.').next().unwrap_or(t).to_string();
    match v {
        JvmValue::Null => "null".to_string(),
        JvmValue::Primitive { text, .. } | JvmValue::Boxed { text, .. } => text.clone(),
        JvmValue::Str { text, length, .. } => match text {
            Some(text) => format!("\"{text}\""),
            None => string_chars(*length),
        },
        JvmValue::Object { type_name, .. } => format!("{}@{}", short_name(type_name), v.object_id().unwrap_or(0)),
        JvmValue::Array { type_name, length, .. } => {
            let element = type_name.strip_suffix("[]").unwrap_or(type_name);
            format!("{}[{length}]", short_name(element))
        }
    }
}

/// `objectRef` (values.ts:30-32): the reference to open `v` with, or
/// `None` for values that are not objects.
pub fn object_ref(generation: u64, v: &JvmValue) -> Option<JvmObjectRef> {
    v.object_id().map(|id| JvmObjectRef { generation, id })
}

/// The instances tree's row (`PaneNode`, instancesTree.ts:12-25).
#[derive(Clone, Debug, PartialEq)]
pub enum PaneNode {
    Value {
        key: String,
        value: JvmValue,
        /// `None` for values without fields to open.
        ref_: Option<JvmObjectRef>,
        /// Field name, or `None` for an instance or a referrer.
        name: Option<String>,
        /// Fields through which a referrer points at its parent.
        via: Option<Vec<String>>,
    },
    Referrers {
        key: String,
        ref_: JvmObjectRef,
    },
    Message {
        key: String,
        text: String,
        retry: Option<Retry>,
    },
}

/// `Retry` (instancesTree.ts:10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retry {
    pub what: NodeKind,
    pub ref_: JvmObjectRef,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Fields,
    Referrers,
}

/// `instanceNodes` (instancesTree.ts:82-84).
pub fn instance_nodes(generation: u64, instances: &[JvmValue]) -> Vec<PaneNode> {
    instances
        .iter()
        .enumerate()
        .map(|(i, v)| PaneNode::Value {
            key: format!("#{i}"),
            value: v.clone(),
            ref_: object_ref(generation, v),
            name: None,
            via: None,
        })
        .collect()
}

/// The loaded children of `node`, or `None` while there is nothing to
/// show yet (`childrenOf`, instancesTree.ts:100-126). Text rows carry
/// catalog keys; the caller resolves them when rendering.
#[derive(Clone, Debug, PartialEq)]
pub enum ChildText {
    Loaded(PaneNode),
    Loading,
    Error(String, Option<Retry>),
    Unavailable(JvmInspectUnavailable, Option<Retry>),
    NoReferrers,
}

pub fn children_of(node: &PaneNode, nodes: &BTreeMap<String, NodeEntry>) -> Option<Vec<ChildText>> {
    let PaneNode::Value { key, ref_: Some(reference), .. } = node else { return None };
    let n = nodes.get(&ref_key(reference))?;
    let mut out = Vec::new();
    match &n.fields {
        Some(JvmFieldsResult::Ready { fields }) => {
            for (i, f) in fields.iter().enumerate() {
                out.push(ChildText::Loaded(PaneNode::Value {
                    key: format!("{key}/{i}"),
                    value: f.value.clone(),
                    ref_: object_ref(reference.generation, &f.value),
                    name: Some(f.name.clone()),
                    via: None,
                }));
            }
        }
        Some(JvmFieldsResult::Unavailable { reason }) => {
            let retry = timed_out(reason).then_some(Retry { what: NodeKind::Fields, ref_: *reference });
            out.push(ChildText::Unavailable(reason.clone(), retry));
        }
        None if n.loading_fields => {
            if n.referrers.is_none() && !n.loading_referrers {
                return None;
            }
            out.push(ChildText::Loading);
        }
        None if n.error.is_some() => {
            out.push(ChildText::Error(
                n.error.clone().unwrap_or_default(),
                Some(Retry { what: NodeKind::Fields, ref_: *reference }),
            ));
        }
        _ => {}
    }
    if n.referrers.is_some() || n.loading_referrers {
        out.push(ChildText::Loaded(PaneNode::Referrers { key: referrers_key(key), ref_: *reference }));
    }
    (n.fields.is_some() || !out.is_empty()).then_some(out)
}

/// The referrers group's rows (`referrerChildren`, instancesTree.ts:128-138).
pub fn referrer_children(key: &str, reference: &JvmObjectRef, n: &NodeEntry) -> Option<Vec<ChildText>> {
    match &n.referrers {
        None => n
            .error
            .as_ref()
            .map(|e| vec![ChildText::Error(e.clone(), Some(Retry { what: NodeKind::Referrers, ref_: *reference }))]),
        Some(JvmReferrersResult::Unavailable { reason }) => {
            let retry = timed_out(reason).then_some(Retry { what: NodeKind::Referrers, ref_: *reference });
            Some(vec![ChildText::Unavailable(reason.clone(), retry)])
        }
        Some(JvmReferrersResult::Ready { referrers, .. }) => {
            if referrers.is_empty() {
                return Some(vec![ChildText::NoReferrers]);
            }
            Some(
                referrers
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        ChildText::Loaded(PaneNode::Value {
                            key: format!("{key}/{i}"),
                            value: x.value.clone(),
                            ref_: object_ref(reference.generation, &x.value),
                            name: None,
                            via: Some(x.via.clone()),
                        })
                    })
                    .collect(),
            )
        }
    }
}

/// `inspectUnavailableText` (instancesTree.ts:31-54): the catalog key
/// for a refusal. `Unsupported` carries its detail.
#[must_use]
pub fn inspect_unavailable_key(reason: &JvmInspectUnavailable) -> (&'static str, Option<String>) {
    match reason {
        JvmInspectUnavailable::NoBackend => ("This debugger cannot list instances.", None),
        JvmInspectUnavailable::Unsupported { detail } => {
            ("The debugger cannot list instances: {detail}", Some(detail.clone()))
        }
        JvmInspectUnavailable::NotSuspended => ("Pause the program to see instances.", None),
        JvmInspectUnavailable::Stale => {
            ("These values are from before the last stop. Show the instances again to update them.", None)
        }
        JvmInspectUnavailable::Collected => ("The object has been garbage collected.", None),
        JvmInspectUnavailable::ClassNotLoaded => ("The class is not loaded in the JVM.", None),
        JvmInspectUnavailable::VmNotFound => ("Could not tell which JVM this session debugs.", None),
        JvmInspectUnavailable::TimedOut => ("The JVM did not answer in time.", None),
        JvmInspectUnavailable::BackendClosed => ("The connection to the JVM is closed.", None),
    }
}

/// `backendText` (instancesTree.ts:57-70): the banner key for a session
/// whose instance backend stopped, or `None` while it works.
#[must_use]
pub fn backend_text(state: Option<&JvmBackendState>) -> Option<(&'static str, Option<String>)> {
    match state {
        Some(JvmBackendState::Unsupported { detail }) => {
            Some(("The debugger cannot list instances: {detail}", Some(detail.clone())))
        }
        Some(JvmBackendState::Degraded { .. }) => {
            Some(("The debugger link stopped reading the JVM. Debugging continues.", None))
        }
        Some(JvmBackendState::Closed) => Some(("The connection to the JVM is closed.", None)),
        _ => None,
    }
}

/// `unavailableText` (unavailableText.ts:3-31): the class table's
/// refusal keys (a refused heap capture reuses them, HeapCapture.tsx).
#[must_use]
pub fn unavailable_text(reason: &JvmMemoryUnavailable) -> (&'static str, Option<String>) {
    use JvmMemoryUnavailable as M;
    match reason {
        M::AttachedJvmNotFound => (
            "Memory view needs a JVM on this computer started with -XX:+StartAttachListener. Programs the IDE debugs get it automatically.",
            None,
        ),
        M::ListenModeNotSupported => {
            ("Memory view is not available when the IDE listens for the JVM to connect.", None)
        }
        M::UnsupportedPlatform => ("Memory view is not available on this platform yet.", None),
        M::NoJvmProcess => ("Could not find the program's JVM process.", None),
        M::ListenerNotRunning => (
            "The JVM does not accept attach requests. Restart the debug session without -XX:+DisableAttachMechanism.",
            None,
        ),
        M::UnsafeWhileSuspended { java_major } if *java_major > 0 => (
            "JDK {v} cannot report memory while suspended. Resume the program, then refresh.",
            Some(java_major.to_string()),
        ),
        M::UnsafeWhileSuspended { .. } => {
            ("This JDK cannot report memory while suspended. Resume the program, then refresh.", None)
        }
        M::ProgramExited => ("The program has exited.", None),
        M::TimedOut => ("The JVM did not answer within 10 seconds.", None),
    }
}

/// `timedOut` is worth a Retry in the TS tree (`instancesTree.ts:116`,
/// :133): the only transient refusal.
fn timed_out(reason: &JvmInspectUnavailable) -> bool {
    matches!(reason, JvmInspectUnavailable::TimedOut)
}

/// `refusalText` (HeapCapture.tsx:33-57): the heap capture's own
/// refusal wording; a `Memory` refusal reuses the class table's keys,
/// except `unsafeWhileSuspended` (the dump's wording sends to Capture,
/// not Refresh).
#[must_use]
pub fn heap_refusal_text(reason: &ide_dap::JvmHeapUnavailable) -> (&'static str, Vec<(&'static str, String)>) {
    use JvmMemoryUnavailable as M;
    use ide_dap::JvmHeapUnavailable as H;
    match reason {
        H::Memory { reason } => {
            if matches!(reason, M::UnsafeWhileSuspended { .. }) {
                match reason {
                    M::UnsafeWhileSuspended { java_major } if *java_major > 0 => (
                        "JDK {v} cannot write a heap dump while suspended. Resume the program, then capture again.",
                        vec![("v", java_major.to_string())],
                    ),
                    _ => (
                        "This JDK cannot write a heap dump while suspended. Resume the program, then capture again.",
                        Vec::new(),
                    ),
                }
            } else {
                let (key, detail) = unavailable_text(reason);
                (key, detail.map(|d| vec![("detail", d)]).unwrap_or_default())
            }
        }
        H::NotEnoughDiskSpace { needed, available } => (
            "Not enough disk space for the heap dump: {needed} needed, {available} free.",
            vec![("needed", format_bytes(*needed)), ("available", format_bytes(*available))],
        ),
        H::DumpFailed { message } => {
            ("The JVM could not write the heap dump: {message}.", vec![("message", message.clone())])
        }
        H::DumpTimedOut { seconds } => {
            ("The JVM did not finish the heap dump within {n} seconds.", vec![("n", seconds.to_string())])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_dap::JvmClassRow;
    use ide_dap::JvmField;

    fn row(name: &str, instances: u64, bytes: u64, delta: Option<i64>) -> JvmClassRow {
        JvmClassRow {
            name: name.into(),
            module: None,
            instances,
            bytes,
            delta_instances: delta,
            delta_bytes: None,
            ambiguous: false,
        }
    }

    fn snapshot() -> JvmMemorySnapshot {
        JvmMemorySnapshot {
            rows: Vec::new(),
            total_instances: 0,
            total_bytes: 0,
            java_version: String::new(),
            taken_while_suspended: false,
            has_baseline: false,
            elapsed_ms: 0,
            source: JvmMemorySource::Histogram,
        }
    }

    #[test]
    fn format_bytes_promotes_the_rounded_value() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1_048_575), "1.0 MB");
        assert_eq!(format_bytes(1_572_864), "1.5 MB");
        assert_eq!(format_bytes(1_099_511_627_776), "1.0 TB");
    }

    #[test]
    fn format_count_groups_thousands() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1000), "1,000");
        assert_eq!(format_count(12_345_678), "12,345,678");
    }

    #[test]
    fn format_delta_matches_the_ts_signs() {
        assert_eq!(format_delta(None), "");
        assert_eq!(format_delta(Some(0)), "0");
        assert_eq!(format_delta(Some(5)), "+5");
        assert_eq!(format_delta(Some(-5)), "\u{2212}5");
    }

    #[test]
    fn visible_rows_filters_and_sorts() {
        let rows = vec![row("b.Foo", 2, 200, Some(0)), row("a.Bar", 1, 100, Some(3)), row("c.Baz", 3, 300, None)];
        let q = RowQuery { filter: "Foo".into(), sort: SortKey::Bytes, desc: true, changed_only: false };
        let out = visible_rows(&rows, &q, None);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "b.Foo");
        // Changed-only drops the zero-delta row but keeps the baseline-less one.
        let q = RowQuery { filter: String::new(), sort: SortKey::Instances, desc: true, changed_only: true };
        let out = visible_rows(&rows, &q, None);
        assert!(out.iter().all(|r| r.delta_instances != Some(0)));
        // A null delta sorts last whatever the direction.
        let q = RowQuery { filter: String::new(), sort: SortKey::DeltaInstances, desc: true, changed_only: false };
        let out = visible_rows(&rows, &q, None);
        assert_eq!(out.last().unwrap().name, "c.Baz");
    }

    #[test]
    fn retained_sorts_missing_last() {
        let rows = vec![row("a.Foo", 1, 10, None), row("b.Bar", 1, 10, None)];
        let mut retained = BTreeMap::new();
        retained.insert("b.Bar".to_string(), 500u64);
        let q = RowQuery { filter: String::new(), sort: SortKey::Retained, desc: true, changed_only: false };
        let out = visible_rows(&rows, &q, Some(&retained));
        assert_eq!(out[0].name, "b.Bar");
        assert_eq!(out[1].name, "a.Foo");
    }

    #[test]
    fn query_for_falls_back_to_the_count() {
        let q = RowQuery { sort: SortKey::Bytes, desc: true, ..Default::default() };
        assert_eq!(query_for(&q, JvmMemorySource::Debugger, false).sort, SortKey::Instances);
        assert_eq!(query_for(&q, JvmMemorySource::Histogram, false).sort, SortKey::Bytes);
        let columns = columns_of(JvmMemorySource::Debugger, true);
        assert!(columns.contains(&SortKey::Retained));
    }

    #[test]
    fn outdated_and_overtaken_match_the_ts_semantics() {
        let mut e = MemoryEntry::default();
        assert!(!is_outdated(&e, 0));
        e.taken_at_stop = 1;
        assert!(is_outdated(&e, 2));
        // An unavailable answer with the pause hint is overtaken at a new stop while paused.
        e.result =
            Some(MemoryAnswer::Unavailable { reason: JvmMemoryUnavailable::TimedOut, can_count_when_paused: true });
        e.asked_stop = 1;
        assert!(is_overtaken(&e, true, 2, false));
        assert!(!is_overtaken(&e, true, 1, false));
        assert!(!is_overtaken(&e, false, 2, false));
        // A snapshot on screen is never refetched by itself.
        e.snapshot = Some(snapshot());
        assert!(!is_overtaken(&e, true, 2, false));
    }

    #[test]
    fn ref_key_and_referrers_key_match_the_ts_shapes() {
        let r = JvmObjectRef { generation: 3, id: 42 };
        assert_eq!(ref_key(&r), "3:42");
        assert_eq!(referrers_key("#0"), "#0/referrers");
    }

    #[test]
    fn format_jvm_value_reproduces_the_ts_lines() {
        let chars = |n: u32| format!("String ({} chars)", format_count(n as u64));
        assert_eq!(format_jvm_value(&JvmValue::Null, chars), "null");
        assert_eq!(format_jvm_value(&JvmValue::Primitive { type_name: "int".into(), text: "7".into() }, chars), "7");
        assert_eq!(format_jvm_value(&JvmValue::Str { id: 1, text: Some("hi".into()), length: 2 }, chars), "\"hi\"");
        assert_eq!(
            format_jvm_value(&JvmValue::Str { id: 1, text: None, length: 100_000 }, chars),
            "String (100,000 chars)"
        );
        assert_eq!(format_jvm_value(&JvmValue::Object { id: 9, type_name: "com.x.Order".into() }, chars), "Order@9");
        assert_eq!(
            format_jvm_value(&JvmValue::Array { id: 5, type_name: "com.x.Order[]".into(), length: 3 }, chars),
            "Order[3]"
        );
    }

    #[test]
    fn children_of_builds_the_tree_rows() {
        let reference = JvmObjectRef { generation: 1, id: 7 };
        let node = PaneNode::Value {
            key: "#0".into(),
            value: JvmValue::Object { id: 7, type_name: "A".into() },
            ref_: Some(reference),
            name: None,
            via: None,
        };
        assert_eq!(children_of(&node, &BTreeMap::new()), None);
        let mut nodes = BTreeMap::new();
        nodes.insert(ref_key(&reference), NodeEntry::default());
        assert_eq!(children_of(&node, &nodes), None);
        // Loading fields with nothing else loaded is still "nothing yet".
        nodes.insert(ref_key(&reference), NodeEntry { loading_fields: true, ..Default::default() });
        assert_eq!(children_of(&node, &nodes), None);
        nodes.insert(
            ref_key(&reference),
            NodeEntry {
                fields: Some(JvmFieldsResult::Ready {
                    fields: vec![JvmField {
                        name: "x".into(),
                        value: JvmValue::Primitive { type_name: "int".into(), text: "1".into() },
                    }],
                }),
                ..Default::default()
            },
        );
        let children = children_of(&node, &nodes).unwrap();
        match &children[0] {
            ChildText::Loaded(PaneNode::Value { key, name, .. }) => {
                assert_eq!(key, "#0/0");
                assert_eq!(name.as_deref(), Some("x"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unavailable_keys_cover_every_reason() {
        for reason in [
            JvmMemoryUnavailable::AttachedJvmNotFound,
            JvmMemoryUnavailable::ListenModeNotSupported,
            JvmMemoryUnavailable::UnsupportedPlatform,
            JvmMemoryUnavailable::NoJvmProcess,
            JvmMemoryUnavailable::ListenerNotRunning,
            JvmMemoryUnavailable::UnsafeWhileSuspended { java_major: 17 },
            JvmMemoryUnavailable::UnsafeWhileSuspended { java_major: 0 },
            JvmMemoryUnavailable::ProgramExited,
            JvmMemoryUnavailable::TimedOut,
        ] {
            let (key, param) = unavailable_text(&reason);
            assert!(!key.is_empty());
            assert_eq!(param.is_some(), key.contains("{v}"), "{reason:?}");
        }
    }

    /// The header buttons' sort cycle (MemoryView.tsx:151-152): the
    /// same key flips the order; another key sorts ascending except the
    /// name column.
    fn sort_by(q: &mut RowQuery, key: SortKey) {
        if q.sort == key {
            q.desc = !q.desc;
        } else {
            q.sort = key;
            q.desc = key != SortKey::Name;
        }
    }

    #[test]
    fn header_sort_cycles_like_the_reference() {
        let mut q = RowQuery::default();
        assert_eq!(q.sort, SortKey::Bytes);
        sort_by(&mut q, SortKey::Bytes);
        assert_eq!((q.sort, q.desc), (SortKey::Bytes, false));
        sort_by(&mut q, SortKey::Bytes);
        assert_eq!((q.sort, q.desc), (SortKey::Bytes, true));
        sort_by(&mut q, SortKey::Name);
        assert_eq!((q.sort, q.desc), (SortKey::Name, false));
        sort_by(&mut q, SortKey::Instances);
        assert_eq!((q.sort, q.desc), (SortKey::Instances, true));
        // A sort the table has no column for falls back (rows.ts:23-25).
        let q = query_for(&RowQuery::default(), JvmMemorySource::Debugger, false);
        assert_eq!(q.sort, SortKey::Instances);
    }

    #[test]
    fn column_labels_match_the_reference() {
        assert_eq!(column_label(SortKey::Name).0, "Class");
        assert_eq!(column_label(SortKey::Instances).0, "Count");
        assert_eq!(column_label(SortKey::DeltaInstances).0, "Diff");
        assert_eq!(column_label(SortKey::Bytes).0, "Shallow Size");
        assert_eq!(column_label(SortKey::Retained).0, "Retained Size");
    }
}
