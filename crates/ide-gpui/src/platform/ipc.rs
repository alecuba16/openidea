//! In-process backend bridge: the GPUI replacement of `src/platform/ipc.ts`.
//!
//! `ipc.ts` sends each command through Tauri to the same `ide_host::ops` fns
//! this crate can call directly. `CommandClient::InProcess` turns a command
//! call into a `Dispatcher::invoke` on the host (the by-name registry the
//! `openidea-server` JSON-RPC already serves, trust enforcement included),
//! so the frozen command contract keeps a single implementation.
//!
//! `onIdeEvent` (ipc.ts) becomes the [`EventBus`] subscription registry. Each
//! TS window is its own JS context with window-scoped handlers; the Rust
//! port keys handlers by (window label, event tag) and delivers on the main
//! thread through the [`EventSink`] wiring [`init`] returns.

use ide_core::{IdeEvent, IdeResult, RequestId, SharedSink};
use ide_host::Host;
use ide_host::SinkFactory;
use ide_host::rpc::{ChannelSignal, ChannelSink, Dispatcher};
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
// Explicit imports: a `gpui_kit::*` glob would shadow the built-in `#[test]`
// attribute macro with gpui's own test macro.
use gpui_kit::{App, Global};

/// The backend host the workbench holds (one process, one host), stored as a
/// GPUI global so every op reaches it. This is the "GPUI app holds them
/// directly" of docs/gpui-migration.md; Tauri kept it in `AppState` (`Arc`
/// deref) instead.
pub struct IdeHost(pub Arc<Host>);

impl Global for IdeHost {}

/// Installs `host` as the global backend for this app, on the main thread
/// only (the drain of [`init`] does this for hosts built on workers).
pub fn set_host(cx: &mut App, host: Arc<Host>) {
    cx.set_global(IdeHost(host));
}

pub fn host(cx: &App) -> Arc<Host> {
    cx.global::<IdeHost>().0.clone()
}

/// A command call's result: the command's return value serialized. Every
/// result in the IPC contract is serializable (specta generates the TS types
/// from the same impls), and the remote protocol passes the same JSON.
pub type CommandResult = IdeResult<Value>;

/// Sends backend commands. `InProcess` calls the ops directly; `Remote`
/// (`ide_jsonrpc::Peer` against `openidea-server`) answers with the same
/// names, arguments and events, so ported code never sees the difference.
pub trait CommandClient: Send + Sync + 'static {
    /// The backing host, if this client talks to one in this process.
    fn host(&self) -> Option<Arc<Host>>;

    /// Runs the command `name` for `window` (the `Invoke { window, cmd, args }`
    /// of the remote protocol; argument names are camelCase because `args`
    /// pass through serde).
    fn invoke(&self, window: &str, name: &str, args: Value) -> impl Future<Output = CommandResult> + Send;

    /// Cancels a streaming request (ipc.ts `cancel_request`).
    fn cancel(&self, id: RequestId);
}

/// Calls the host in this process through the by-name command registry.
#[derive(Clone)]
pub struct InProcess {
    host: Arc<Host>,
    dispatcher: Arc<Dispatcher>,
}

impl InProcess {
    pub fn new(host: Arc<Host>) -> Self {
        Self {
            host,
            // The `#[command]` catalogue; `openidea-server` answers the same
            // names, so in-process and remote stay identical by construction.
            dispatcher: Arc::new(Dispatcher::standard()),
        }
    }
}

impl CommandClient for InProcess {
    fn host(&self) -> Option<Arc<Host>> {
        Some(self.host.clone())
    }

    async fn invoke(&self, window: &str, name: &str, args: Value) -> CommandResult {
        // No stream is attached yet; streaming commands will pass their GPUI
        // channel id through `channel_sink` when they get UI in wave 2+.
        let sink: ChannelSink = Arc::new(|_: ChannelSignal| {});
        self.dispatcher.invoke(self.host.clone(), window.to_string(), name, args, sink).await
    }

    fn cancel(&self, id: RequestId) {
        ide_host::ops::project::cancel_request(&self.host, id);
    }
}

/// Allocates ids for cancellable requests (ipc.ts `nextRequestId`). Shared
/// by every window of the process; each session starts at a random offset so
/// its ids never collide with ids a previous run registered in the host's
/// cancel registry. Whether a cancel is remembered there is the host's
/// behavior (`ide_host::ops::project::cancel_request`), unchanged by this.
pub fn next_request_id() -> RequestId {
    static NEXT: OnceLock<std::sync::atomic::AtomicU32> = OnceLock::new();
    let next = NEXT.get_or_init(|| {
        use std::sync::atomic::AtomicU32;
        AtomicU32::new(1 + (random_u32() % 0x7000_0000))
    });
    RequestId(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// A random u32 from the hasher seeds `RandomState` initializes per
/// process. Called once (the id counter start), so a per-call-random
/// `Math.random()` is not needed; the fresh-hasher output is enough.
fn random_u32() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    (RandomState::new().build_hasher().finish() >> 32) as u32
}

/// Handlers of one window: event tag (`event_tag`) or `"*"` to a list of
/// (registration id, handler) pairs. The id is what [`Subscription::drop`]
/// removes, so two subscriptions of the same closure unsubscribe
/// independently; the `Arc` is shared so the registry survives the global.
type Handlers = Arc<Mutex<HashMap<String, HashMap<String, Vec<(u64, Arc<dyn Fn(&IdeEvent) + Send + Sync>)>>>>>;

/// Allocates registration ids, unique per process.
fn next_registration_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The `onIdeEvent` registry: handlers per window, per event type tag, with
/// `"*"` subscribing to everything of that window (ipc.ts `dispatch`).
pub struct EventBus {
    handlers: Handlers,
    /// Backend threads push deliveries here; the main-loop task drains them.
    queue: mpsc::UnboundedSender<Delivery>,
}

/// What crosses from backend threads to the main loop: one window's event,
/// or the built [`Host`] installing itself as the global backend.
enum Delivery {
    Event(Box<QueuedEvent>),
    Host(Arc<Host>),
}

/// The channel every backend thread reaches the main loop through.
static DELIVERY: OnceLock<mpsc::UnboundedSender<Delivery>> = OnceLock::new();

/// One queued delivery, from the backend thread that emitted it.
struct QueuedEvent {
    window: String,
    event: IdeEvent,
}

impl Global for EventBus {}

/// The tag `dispatch` in ipc.ts matches: serde's `"type"` field, the same
/// string `event.type` carries in the TS bindings. TS reads it off an
/// already-parsed object and has no failure mode; here a serialization
/// failure or a missing `"type"` yields no tag (logged): tag-specific
/// handlers skip the event, the `"*"` handlers still receive it.
pub fn event_tag(event: &IdeEvent) -> Option<String> {
    let value = match serde_json::to_value(event) {
        Ok(value) => value,
        Err(error) => {
            tracing::warn!("IdeEvent does not serialize, dispatching it without a tag: {error}");
            return None;
        }
    };
    match value {
        Value::Object(map) => match map.get("type").and_then(Value::as_str) {
            Some(tag) => Some(tag.to_string()),
            None => {
                tracing::warn!("IdeEvent serializes without a type tag, dispatching it to '*' handlers only");
                None
            }
        },
        _ => {
            tracing::warn!("IdeEvent serializes to a non-object, dispatching it to '*' handlers only");
            None
        }
    }
}

impl EventBus {
    /// Subscribes `handler` to `tag` events of `window` (`event_tag(event)` or
    /// `"*"`); dropping the returned [`Subscription`] unsubscribes, which is
    /// the unsubscribe closure of ipc.ts.
    pub fn subscribe(&self, window: &str, tag: &str, handler: Arc<dyn Fn(&IdeEvent) + Send + Sync>) -> Subscription {
        let id = next_registration_id();
        self.handlers
            .lock()
            .entry(window.to_string())
            .or_default()
            .entry(tag.to_string())
            .or_default()
            .push((id, handler));
        Subscription { window: window.to_string(), tag: tag.to_string(), id, handlers: self.handlers.clone() }
    }

    /// Runs the handlers of `event`'s tag and the `"*"` handlers registered
    /// for `window` (ipc.ts `dispatch`; handlers of other windows never fire,
    /// matching the per-webview-window listeners of the Tauri app). An event
    /// without a tag reaches only the `"*"` handlers. The handler lists are
    /// cloned out of the lock first: a handler that subscribes or lets a
    /// [`Subscription`] drop re-enters the registry instead of deadlocking.
    pub fn dispatch(&self, window: &str, event: IdeEvent) {
        let (tagged, wildcard) = {
            let handlers = self.handlers.lock();
            let Some(window_handlers) = handlers.get(window) else { return };
            let tag = event_tag(&event);
            (tag.as_deref().and_then(|tag| window_handlers.get(tag)).cloned(), window_handlers.get("*").cloned())
        };
        for (_, handler) in tagged.into_iter().flatten() {
            handler(&event);
        }
        for (_, handler) in wildcard.into_iter().flatten() {
            handler(&event);
        }
    }
}

/// A live subscription: dropping it unsubscribes, removing exactly its own
/// registration (the id), even when two subscriptions share one closure.
pub struct Subscription {
    window: String,
    tag: String,
    id: u64,
    handlers: Handlers,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut handlers = self.handlers.lock();
        let Some(window_handlers) = handlers.get_mut(&self.window) else { return };
        if let Some(list) = window_handlers.get_mut(&self.tag) {
            list.retain(|(id, _)| *id != self.id);
        }
        // Empty lists and windows do not accumulate in the registry.
        let tag_is_empty = window_handlers.get(&self.tag).is_none_or(Vec::is_empty);
        if tag_is_empty {
            window_handlers.remove(&self.tag);
        }
        if window_handlers.is_empty() {
            handlers.remove(&self.window);
        }
    }
}

/// Installs the [`EventBus`] global and starts its main-loop drain, then
/// returns the [`SinkFactory`] to build the [`Host`] with: every backend
/// event of every window lands on the bus, in order.
pub fn init(cx: &mut App) -> SinkFactory {
    let (tx, mut rx) = mpsc::unbounded_channel::<Delivery>();
    DELIVERY.set(tx.clone()).expect("the event bus installs once");
    cx.set_global(EventBus { handlers: Arc::new(Mutex::new(HashMap::new())), queue: tx.clone() });
    // The bridge between backend threads and the main loop: deliveries queue
    // while the UI is busy and run in order on the next tick. The host built
    // on a worker thread arrives here too and becomes the global backend.
    cx.spawn(async move |cx| {
        while let Some(delivery) = rx.recv().await {
            match delivery {
                Delivery::Event(queued) => cx.update(|cx| {
                    cx.global::<EventBus>().dispatch(&queued.window, queued.event);
                }),
                Delivery::Host(host) => cx.update(|cx| {
                    cx.set_global(IdeHost(host));
                }),
            }
        }
    })
    .detach();
    Box::new(move |window: &str| {
        let window = window.to_string();
        let tx = tx.clone();
        Arc::new(move |event: IdeEvent| {
            let _ = tx.send(Delivery::Event(Box::new(QueuedEvent { window: window.clone(), event })));
        }) as SharedSink
    })
}

/// Hands the built [`Host`] to the main loop from any thread (the binary
/// builds it on a Tokio worker); it installs as the global backend there.
pub fn set_host_on_main(host: Arc<Host>) {
    if let Some(tx) = DELIVERY.get() {
        let _ = tx.send(Delivery::Host(host));
    }
}

/// The sink of one window, straight from the installed bus (what
/// `Host::window_sink` reaches when no project is open for the window).
pub fn window_sink(cx: &App, window: &str) -> SharedSink {
    cx.global::<EventBus>().sink(window)
}

impl EventBus {
    /// The sink that feeds this bus for `window`; `init`'s factory hands the
    /// same sinks to the host.
    pub fn sink(&self, window: &str) -> SharedSink {
        let queue = self.queue.clone();
        let window = window.to_string();
        Arc::new(move |event: IdeEvent| {
            let _ = queue.send(Delivery::Event(Box::new(QueuedEvent { window: window.clone(), event })));
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::DebugSessionId;
    use ide_core::event::DebugEvent;
    use std::sync::atomic::AtomicUsize;

    // The std #[test] macro: gpui's glob import shadows its own, so tests
    // import what they need explicitly.
    use std::sync::atomic::Ordering;

    fn bus() -> EventBus {
        let (tx, _rx) = mpsc::unbounded_channel();
        EventBus { handlers: Arc::new(Mutex::new(HashMap::new())), queue: tx }
    }

    fn counting_handler(seen: &Arc<AtomicUsize>) -> Arc<dyn Fn(&IdeEvent) + Send + Sync> {
        let seen = seen.clone();
        Arc::new(move |_| {
            seen.fetch_add(1, Ordering::Relaxed);
        })
    }

    fn sample_event() -> IdeEvent {
        IdeEvent::Debug { session: DebugSessionId(7), event: DebugEvent::Capabilities }
    }

    #[test]
    fn dispatch_runs_only_the_matching_tag_of_that_window() {
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        // Subscriptions are RAII: they must outlive the dispatches.
        let _main_debug = bus.subscribe("main", "debug", counting_handler(&hits));
        let _main_plot = bus.subscribe("main", "plotAdded", counting_handler(&hits));
        let _aux_debug = bus.subscribe("aux-1", "debug", counting_handler(&hits));

        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        // A different window's handler must not fire (ipc.ts handlers are
        // window-scoped listeners).
        bus.dispatch("aux-1", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn wildcard_sees_every_event_of_its_window_only() {
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        let _main_star = bus.subscribe("main", "*", counting_handler(&hits));
        let _aux_star = bus.subscribe("aux-1", "*", counting_handler(&hits));

        bus.dispatch("main", sample_event());
        bus.dispatch("main", IdeEvent::PlotAdded { path: "/tmp/p.png".into() });
        assert_eq!(hits.load(Ordering::Relaxed), 2);

        bus.dispatch("aux-1", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn dropping_a_subscription_unsubscribes() {
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        let sub = bus.subscribe("main", "debug", counting_handler(&hits));
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        drop(sub);
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn two_identical_handlers_one_unsubscribe_keeps_the_other() {
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        let _a = bus.subscribe("main", "debug", counting_handler(&hits));
        let b = bus.subscribe("main", "debug", counting_handler(&hits));
        drop(b);
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn event_tag_is_the_serde_camel_case_type() {
        assert_eq!(event_tag(&sample_event()).as_deref(), Some("debug"));
        assert_eq!(event_tag(&IdeEvent::PlotAdded { path: String::new() }).as_deref(), Some("plotAdded"));
        assert_eq!(event_tag(&IdeEvent::WindowGroupsChanged).as_deref(), Some("windowGroupsChanged"));
    }

    #[test]
    fn an_event_without_a_tag_still_reaches_wildcard_handlers() {
        // TS `onIdeEvent` has no tag-failure mode; the port's equivalent is
        // the `"*"` handlers still firing, only tag-specific ones skipping.
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        let _tagged = bus.subscribe("main", "debug", counting_handler(&hits));
        let _wildcard = bus.subscribe("main", "*", counting_handler(&hits));
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn same_arc_subscriptions_unsubscribe_independently() {
        let bus = bus();
        let hits = Arc::new(AtomicUsize::new(0));
        let handler = counting_handler(&hits);
        let _a = bus.subscribe("main", "debug", handler.clone());
        let b = bus.subscribe("main", "debug", handler);

        drop(b);
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        // The second registration is still live; only its own drop removes it.
        bus.dispatch("main", sample_event());
        assert_eq!(hits.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn dropping_the_last_subscription_removes_the_window_from_the_registry() {
        let bus = bus();
        let sub = bus.subscribe("main", "debug", counting_handler(&Arc::new(AtomicUsize::new(0))));
        drop(sub);
        assert!(bus.handlers.lock().get("main").is_none());
    }

    #[test]
    fn a_handler_subscribing_during_dispatch_does_not_deadlock() {
        let bus = Arc::new(bus());
        let subscribed = Arc::new(AtomicUsize::new(0));
        let bus_in_handler = bus.clone();
        let subscribed_in_handler = subscribed.clone();
        let reentrant: Arc<dyn Fn(&IdeEvent) + Send + Sync> = Arc::new(move |_: &IdeEvent| {
            subscribed_in_handler.fetch_add(1, Ordering::Relaxed);
            let hits = subscribed_in_handler.clone();
            let _ = bus_in_handler.subscribe("main", "plotAdded", counting_handler(&hits));
        });
        let _sub = bus.subscribe("main", "debug", reentrant);
        // Holding the registry lock through dispatch would hang here forever.
        bus.dispatch("main", sample_event());
        assert_eq!(subscribed.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn request_ids_increase_and_stay_in_the_ts_range() {
        let a = next_request_id();
        let b = next_request_id();
        assert_ne!(a, b);
        assert!(a.0 < b.0);
        assert!(a.0 >= 1 && a.0 < 0x7000_0001);
    }
}
