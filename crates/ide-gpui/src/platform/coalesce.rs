//! The diagnostics coalescing sink, ported from the Tauri app's event layer:
//! `src-tauri/src/events.rs:81-140` (`coalescing_sink`), which the Tauri app
//! wraps around every backend → UI sink (`src-tauri/src/state.rs:94,105-106`).
//! The GPUI `ipc::init` sink factory adopts this the same way; wiring it is
//! `ipc.rs`'s to do.
//!
//! Semantics (events.rs:78-140):
//! - only `Diagnostics` coalesce, keyed by `(path, source)`
//!   (`DiagnosticKey`, events.rs:48-66); the latest event per key wins
//! - a frame-sized 16ms window (`COALESCE_WINDOW`, events.rs:45) flushes all
//!   pending keys in first-seen order (`take_pending`, events.rs:68-76)
//! - any non-diagnostics event flushes pending diagnostics first, so
//!   lifecycle and ordered events cannot overtake them (events.rs:85-93)
//! - at most 4096 pending keys (`MAX_PENDING_DIAGNOSTICS`, events.rs:46); a
//!   key that would exceed the cap flushes everything immediately and
//!   re-buffers, without dropping (events.rs:95-120)
//! - a `dispatch` mutex serializes flushes against in-flight emits
//!   (events.rs:83,86-87,113-115)
//!
//! Debug output coalescing (50ms / 64KB, `ide-host/src/ops/debug/output.rs`)
//! is backend-side and stays there; this sink does not touch it.

use ide_core::{IdeEvent, SharedSink};
use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

const COALESCE_WINDOW: Duration = Duration::from_millis(16);
const MAX_PENDING_DIAGNOSTICS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DiagnosticKey {
    path: ide_core::IpcPath,
    source: String,
}

#[derive(Default)]
struct PendingDiagnostics {
    order: VecDeque<DiagnosticKey>,
    events: HashMap<DiagnosticKey, IdeEvent>,
    scheduled: bool,
}

fn diagnostic_key(event: &IdeEvent) -> Option<DiagnosticKey> {
    let IdeEvent::Diagnostics { path, source, .. } = event else {
        return None;
    };
    Some(DiagnosticKey { path: path.clone(), source: source.clone() })
}

fn take_pending(state: &mut PendingDiagnostics) -> Vec<IdeEvent> {
    let mut events = Vec::with_capacity(state.events.len());
    for key in state.order.drain(..) {
        if let Some(event) = state.events.remove(&key) {
            events.push(event);
        }
    }
    events
}

/// Wraps `sink` so repeated full-replacement `Diagnostics` for one
/// `(path, source)` collapse into the latest event per flush window. When
/// this sink is dropped, an already-scheduled flush task still delivers its
/// pending events: it holds its own clones of the state and target sink, so
/// nothing is lost at teardown.
pub fn coalescing_sink(sink: SharedSink, runtime: tokio::runtime::Handle) -> SharedSink {
    let pending = Arc::new(Mutex::new(PendingDiagnostics::default()));
    let dispatch = Arc::new(Mutex::new(()));
    Arc::new(move |event| {
        let Some(key) = diagnostic_key(&event) else {
            let _dispatch = dispatch.lock();
            for pending_event in take_pending(&mut pending.lock()) {
                sink.emit(pending_event);
            }
            sink.emit(event);
            return;
        };

        loop {
            let schedule = {
                let mut state = pending.lock();
                if !state.events.contains_key(&key) && state.events.len() >= MAX_PENDING_DIAGNOSTICS {
                    None
                } else {
                    if !state.events.contains_key(&key) {
                        state.order.push_back(key.clone());
                    }
                    state.events.insert(key.clone(), event.clone());
                    if state.scheduled {
                        return;
                    }
                    state.scheduled = true;
                    Some(())
                }
            };

            if schedule.is_none() {
                let _dispatch = dispatch.lock();
                for pending_event in take_pending(&mut pending.lock()) {
                    sink.emit(pending_event);
                }
                continue;
            }

            // Shadow the captures so the `async move` moves per-call clones;
            // moving a capture itself would make the sink `FnOnce`.
            let pending = pending.clone();
            let dispatch = dispatch.clone();
            let sink = sink.clone();
            runtime.spawn(async move {
                tokio::time::sleep(COALESCE_WINDOW).await;
                let _dispatch = dispatch.lock();
                let events = {
                    let mut state = pending.lock();
                    state.scheduled = false;
                    take_pending(&mut state)
                };
                for event in events {
                    sink.emit(event);
                }
            });
            return;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Diagnostic, IpcPath, Pos, Range, Severity, TaskId};
    use parking_lot::Mutex;

    fn setup() -> (SharedSink, Arc<Mutex<Vec<IdeEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let saved = events.clone();
        (coalescing_sink(Arc::new(move |event| saved.lock().push(event)), tokio::runtime::Handle::current()), events)
    }

    fn diagnostics(path: &str, source: &str, message: &str) -> IdeEvent {
        IdeEvent::Diagnostics {
            path: IpcPath::from(path),
            source: source.into(),
            items: vec![Diagnostic {
                range: Range::point(Pos::new(0, 0)),
                severity: Severity::Error,
                message: message.into(),
                source: None,
                code: None,
                unnecessary: false,
                deprecated: false,
                server: None,
            }],
        }
    }

    fn task(message: &str) -> IdeEvent {
        IdeEvent::Task {
            id: TaskId(1),
            title: "Indexing".into(),
            message: Some(message.into()),
            fraction: Some(1.0),
            done: true,
            cancellable: false,
        }
    }

    /// Drives the runtime until the flush task has run (paused time, no real sleep).
    async fn flush_window() {
        tokio::task::yield_now().await;
        tokio::time::advance(COALESCE_WINDOW).await;
        tokio::task::yield_now().await;
    }

    #[tokio::test(start_paused = true)]
    async fn burst_of_20_same_key_delivers_once_with_latest() {
        let (sink, events) = setup();
        for index in 0..20 {
            sink.emit(diagnostics("/p/a.rs", "rust-analyzer", &format!("old {index}")));
        }
        assert!(events.lock().is_empty(), "nothing flushes inside the window");
        flush_window().await;
        let events = events.lock();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], IdeEvent::Diagnostics { items, .. } if items[0].message == "old 19"));
    }

    #[tokio::test(start_paused = true)]
    async fn different_keys_do_not_merge_and_keep_first_seen_order() {
        let (sink, events) = setup();
        sink.emit(diagnostics("/p/b.rs", "rust-analyzer", "second file first"));
        sink.emit(diagnostics("/p/a.rs", "rust-analyzer", "first file"));
        sink.emit(diagnostics("/p/b.rs", "rust-analyzer", "second file latest"));
        flush_window().await;
        let events = events.lock();
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], IdeEvent::Diagnostics { path, items, .. }
            if path == &IpcPath::from("/p/b.rs") && items[0].message == "second file latest"));
        assert!(matches!(&events[1], IdeEvent::Diagnostics { path, .. }
            if path == &IpcPath::from("/p/a.rs")));
    }

    #[tokio::test(start_paused = true)]
    async fn window_flushes_on_timeout_and_stays_settled() {
        let (sink, events) = setup();
        sink.emit(diagnostics("/p/a.rs", "rust-analyzer", "once"));
        flush_window().await;
        assert_eq!(events.lock().len(), 1);
        // No further flush: one event per key per window.
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(events.lock().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn pending_cap_flushes_immediately_without_dropping() {
        let (sink, events) = setup();
        for index in 0..=MAX_PENDING_DIAGNOSTICS {
            sink.emit(diagnostics(&format!("/p/{index}.rs"), "rust-analyzer", "diagnostic"));
        }
        assert_eq!(events.lock().len(), MAX_PENDING_DIAGNOSTICS);
        flush_window().await;
        assert_eq!(events.lock().len(), MAX_PENDING_DIAGNOSTICS + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn same_key_over_cap_does_not_flush() {
        let (sink, events) = setup();
        for _ in 0..(MAX_PENDING_DIAGNOSTICS + 10) {
            sink.emit(diagnostics("/p/a.rs", "rust-analyzer", "repeat"));
        }
        assert!(events.lock().is_empty(), "an existing key never trips the cap");
        flush_window().await;
        assert_eq!(events.lock().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn non_diagnostics_flush_pending_first() {
        let (sink, events) = setup();
        sink.emit(diagnostics("/p/a.rs", "rust-analyzer", "before"));
        sink.emit(diagnostics("/p/b.rs", "eslint", "other"));
        sink.emit(IdeEvent::SettingsChanged { key: "editor.fontSize".into() });
        let events = events.lock();
        assert_eq!(events.len(), 3);
        assert!(matches!(events[0], IdeEvent::Diagnostics { .. }));
        assert!(matches!(events[1], IdeEvent::Diagnostics { .. }));
        assert!(matches!(&events[2], IdeEvent::SettingsChanged { key } if key == "editor.fontSize"));
    }

    #[tokio::test(start_paused = true)]
    async fn lifecycle_events_stay_immediate() {
        let (sink, events) = setup();
        sink.emit(task("complete"));
        let events = events.lock();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], IdeEvent::Task { message, .. } if message.as_deref() == Some("complete")));
    }
}
