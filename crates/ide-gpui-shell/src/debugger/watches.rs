//! Debug watches (S3): the watch list of the Debug tool window — the
//! expressions the user pins, each re-evaluated at every stop. React
//! reference: src/features/debugger/state.ts (`addWatch`:1556,
//! `removeWatch`:1561, `removeAllWatches`:1565, `evaluate`:1643) and
//! ui/DebugToolWindow.tsx (`EvalRow`:696, the watches effect:745-767, the
//! `watch:` roots:781-787, the Add to Watches input:884).
//!
//! Model-first like attach.rs: the pure half (list membership, row
//! building, keyboard walk) is unit-tested here without a window; the
//! re-evaluation runs on the host runtime through
//! [`crate::debugger::variables::VariablesFetcher::evaluate`] ("watch"
//! context) and folds back on the main thread. The pane renders the list
//! and drains [`WatchesEvent`] (pane/mod wiring is the coordinator's).
//!
//! Per-stop generation: TS re-evaluates watches on every stop / frame
//! change (`generation = stopSeq * 100000 + frame`, DebugToolWindow.tsx:714).
//! The shell equivalent is `u64`: each refresh call starts a new
//! generation; results from an older one never land (the cancelled flag
//! rule of the TS effect, DebugToolWindow.tsx:760).

use super::variables::{ValueKind, shown_value};
use ide_dap::Variable;
use std::sync::Arc;

/// One watch entry after an evaluation (`EvalRow`,
/// DebugToolWindow.tsx:696-700): the expression pinned, its value or the
/// error the evaluation hit.
#[derive(Clone, Debug)]
pub struct WatchRow {
    pub expression: String,
    pub result: Option<Variable>,
    pub error: Option<String>,
}

impl WatchRow {
    /// The row text the tree shows for the value, shownValue's rules
    /// (values.ts:81): the `{Type}` label folded in, JVM map entries
    /// read `key -> value` alone.
    pub fn value_text(&self) -> String {
        let Some(v) = &self.result else { return String::new() };
        let shown = shown_value(&v.value, v.type_name.as_deref());
        match shown.label {
            Some(label) if !shown.entry => format!("{label} {}", shown.text),
            _ => shown.text,
        }
    }

    /// The colour class of the value (classifyValue, values.ts:16); None
    /// while the row carries an error or no result yet.
    pub fn kind(&self) -> Option<ValueKind> {
        let v = self.result.as_ref()?;
        Some(super::variables::classify_value(&v.value, v.type_name.as_deref()))
    }
}

/// The watch list's pure model (state.ts `watches`:148 + addWatch /
/// removeWatch / removeAllWatches:1556-1567): trim on add, no duplicates,
/// remove by exact expression.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchList {
    expressions: Vec<String>,
}

impl WatchList {
    pub fn new() -> Self {
        Self::default()
    }

    /// state.ts `addWatch`:1556 — trimmed, blank adds nothing, a duplicate
    /// stays once (insertion order kept).
    pub fn add(&mut self, expression: &str) -> bool {
        let e = expression.trim();
        if e.is_empty() || self.expressions.iter().any(|w| w == e) {
            return false;
        }
        self.expressions.push(e.to_string());
        true
    }

    /// state.ts `removeWatch`:1561 — filters the exact expression out.
    pub fn remove(&mut self, expression: &str) -> bool {
        let before = self.expressions.len();
        self.expressions.retain(|w| w != expression);
        before != self.expressions.len()
    }

    /// state.ts `removeAllWatches`:1565.
    pub fn clear(&mut self) {
        self.expressions.clear();
    }

    pub fn expressions(&self) -> &[String] {
        &self.expressions
    }

    pub fn len(&self) -> usize {
        self.expressions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.expressions.is_empty()
    }
}

/// The rows the pane renders for a fetched generation
/// (DebugToolWindow.tsx:781-787): every pinned expression keeps its slot;
/// `None` rows mean "not fetched in this generation". A `None` fetch
/// (the session resumed) shows the error the TS root carries.
///
/// `frame` is `Some` while suspended; TS shows the error "Not suspended"
/// for unfetched rows then (DebugToolWindow.tsx:788).
pub fn watch_rows(
    list: &WatchList,
    fetched: Option<(&[WatchRow], u64)>,
    generation: u64,
    suspended: bool,
) -> Vec<RenderWatchRow> {
    list.expressions()
        .iter()
        .map(|w| {
            let row = fetched
                .filter(|(_, g)| *g == generation)
                .and_then(|(rows, _)| rows.iter().find(|r| &r.expression == w));
            match row {
                Some(r) => RenderWatchRow::from_watch(r.clone()),
                None => RenderWatchRow {
                    expression: w.clone(),
                    value: String::new(),
                    kind: None,
                    error: if suspended { None } else { Some("Not suspended".to_string()) },
                },
            }
        })
        .collect()
}

/// A row as painted: expression, the value text (shownValue rules) and
/// its colour class, or the error the evaluation hit.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderWatchRow {
    pub expression: String,
    pub value: String,
    pub kind: Option<ValueKind>,
    pub error: Option<String>,
}

impl RenderWatchRow {
    fn from_watch(r: WatchRow) -> Self {
        let value = r.value_text();
        let kind = r.kind();
        Self { expression: r.expression, value, kind, error: r.error }
    }
}

/// The pane-drained decisions of the watches surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchesEvent {
    Add(String),
    Remove(usize),
    RemoveAll,
}

/// Evaluates every pinned expression against the paused frame
/// (DebugToolWindow.tsx's effect:745-767): `evaluate(w, "watch", session)`
/// per expression, errors per-row not fatal. Runs on the host runtime;
/// `generation` is the caller's per-stop counter, results from a stale
/// call never land (the caller drops them).
pub async fn evaluate_watches(
    fetcher: Arc<super::variables::VariablesFetcher>,
    expressions: Vec<String>,
    frame_id: Option<i64>,
    generation: u64,
) -> (u64, Vec<WatchRow>) {
    let mut rows = Vec::with_capacity(expressions.len());
    for w in &expressions {
        let row = match fetcher.evaluate(frame_id, w, "watch").await {
            Ok(result) => WatchRow { expression: w.clone(), result: Some(result), error: None },
            Err(e) => WatchRow { expression: w.clone(), result: None, error: Some(e.to_string()) },
        };
        rows.push(row);
    }
    (generation, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(value: &str, type_name: Option<&str>) -> Variable {
        Variable {
            name: value.into(),
            value: value.into(),
            type_name: type_name.map(str::to_string),
            variables_reference: 0,
            evaluate_name: None,
            lazy: false,
            memory_reference: None,
        }
    }

    #[test]
    fn add_trims_and_deduplicates() {
        let mut list = WatchList::new();
        assert!(list.add("  a + b  "));
        assert_eq!(list.expressions(), &["a + b".to_string()]);
        assert!(!list.add("a + b"), "state.ts:1557 keeps the first");
        assert!(list.add("c"));
        assert_eq!(list.len(), 2);
        assert!(!list.add("   "), "blank adds nothing (state.ts:1558)");
    }

    #[test]
    fn remove_targets_the_exact_expression() {
        let mut list = WatchList::new();
        list.add("x");
        list.add("y");
        assert!(list.remove("x"));
        assert!(!list.remove("x"));
        assert_eq!(list.expressions(), &["y".to_string()]);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn watch_rows_keep_slots_per_expression() {
        let mut list = WatchList::new();
        list.add("x");
        list.add("y");
        let fetched = vec![
            WatchRow { expression: "x".into(), result: Some(variable("42", None)), error: None },
            WatchRow { expression: "y".into(), result: None, error: Some("unknown variable".into()) },
        ];
        let rows = watch_rows(&list, Some((&fetched, 7)), 7, true);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].value, "42");
        assert_eq!(rows[0].kind, Some(ValueKind::Number));
        assert_eq!(rows[1].value, "");
        assert_eq!(rows[1].error.as_deref(), Some("unknown variable"));

        // A stale generation never shows: every row falls back.
        let stale = watch_rows(&list, Some((&fetched, 6)), 7, true);
        assert!(stale.iter().all(|r| r.error.is_none() && r.value.is_empty()));
    }

    #[test]
    fn unfetched_rows_while_running_read_not_suspended() {
        let mut list = WatchList::new();
        list.add("x");
        let rows = watch_rows(&list, None, 3, false);
        assert_eq!(rows[0].error.as_deref(), Some("Not suspended"), "DebugToolWindow.tsx:788");
        let suspended = watch_rows(&list, None, 3, true);
        assert_eq!(suspended[0].error, None, "still fetching, no error yet");
    }

    #[test]
    fn value_text_folds_the_type_label_in() {
        let row = WatchRow {
            expression: "m".into(),
            result: Some(variable("HashMap@10 size=1", Some("java.util.HashMap"))),
            error: None,
        };
        assert!(row.value_text().contains("java.util.HashMap"));
        assert!(row.value_text().contains("HashMap@10 size=1"));

        let s = WatchRow { expression: "s".into(), result: Some(variable("\"abc\"", Some("String"))), error: None };
        assert_eq!(s.value_text(), "\"abc\"", "String shows bare (shownValue)");
    }
}
