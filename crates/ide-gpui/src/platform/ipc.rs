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
//!
//! Streaming command arguments (`new Channel<T>(cb)` at the TS call sites,
//! ids allocated with ipc.ts `nextRequestId`) become [`Stream`]: a handler
//! registered under a channel id, delivered the same way on the main thread.

use ide_core::{IdeEvent, IdeResult, RequestId, SharedSink};
use ide_host::Host;
use ide_host::SinkFactory;
use ide_host::ops;
use ide_host::plugins::PluginEvent;
use ide_host::rpc::{ChannelMessage, ChannelSignal, ChannelSink, Dispatcher};
use parking_lot::Mutex;
use serde::Serialize;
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

/// The plugin host's owning reference (Tauri's `AppState.plugins`); the host
/// itself only holds a [`Weak`](std::sync::Weak) — without this global the
/// loader thread exits and installed plugins never load.
pub struct PluginHostGlobal(pub Arc<ide_host::plugins::PluginHost>);

impl Global for PluginHostGlobal {}

/// Installs `host` as the global backend for this app, on the main thread
/// only (the drain of [`init`] does this for hosts built on workers).
pub fn set_host(cx: &mut App, host: Arc<Host>) {
    cx.set_global(IdeHost(host));
}

pub fn host(cx: &App) -> Arc<Host> {
    cx.global::<IdeHost>().0.clone()
}

/// The owning plugin host, when the shell booted it (B0).
pub fn plugin_host(cx: &App) -> Option<Arc<ide_host::plugins::PluginHost>> {
    cx.try_global::<PluginHostGlobal>().map(|g| g.0.clone())
}

/// Some when the backend host has landed on the main loop; the boot polls
/// this before the first [`host`] read (the global lands via the DELIVERY
/// drain, so absence is normal in the boot window).
pub fn try_host(cx: &App) -> Option<Arc<Host>> {
    cx.try_global::<IdeHost>().map(|h| h.0.clone())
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
        let sink: ChannelSink = stream_channel_sink();
        self.dispatcher.invoke(self.host.clone(), window.to_string(), name, args, sink).await
    }

    fn cancel(&self, id: RequestId) {
        cancel_streams(id);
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

/// Handlers of one channel id, as registration ids so two subscriptions of the
/// same closure unsubscribe independently (the same id discipline as
/// [`Subscription`]).
type StreamHandlers = Arc<Mutex<HashMap<u64, Vec<(u64, Arc<dyn Fn(&Value) + Send + Sync>)>>>>;

/// The registry every [`Stream`] lives in: registered from the GPUI window
/// (before the invoke, like the TS side builds its `Channel` first), read by
/// the [`InProcess`] sink on host threads, dropped by the drain task on the
/// main thread. Set once by [`init`] (`OnceLock::set` ignored on a re-install
/// so tests can run after a real install) and read by `cancel_streams`, which
/// only ever needs the live install's registry; a fallback never lands there.
static STREAMS: OnceLock<StreamHandlers> = OnceLock::new();

/// The streaming surface: the [`Stream`]s of the app live in one registry,
/// reachable from any window's `App` handle. Subscribing is the Rust form of
/// the TS `new Channel<T>((message) => { ... })` construction (bindings.ts),
/// bound to the request id the command's streaming argument carries.
pub struct StreamRegistry(StreamHandlers);

impl Global for StreamRegistry {}

impl StreamRegistry {
    /// The registry to build [`Stream`]s from, or a shared process-wide one
    /// before [`init`] installed it (tests, a second install). Registered
    /// handlers stay separate per install because the registry instance is
    /// captured per stream, not keyed by the static.
    fn registry(cx: &App) -> StreamHandlers {
        cx.try_global::<StreamRegistry>().map(|registry| registry.0.clone()).unwrap_or_else(|| stream_or_fallback())
    }
}

/// The live registry, or a fresh one when [`init`] has not run (its
/// `STREAMS.set` is `.ok()`, so a re-install never panics).
fn stream_or_fallback() -> StreamHandlers {
    STREAMS.get().cloned().unwrap_or_else(|| Arc::new(Mutex::new(HashMap::new())))
}

/// The GPUI replacement of the TS `Channel<T>` (bindings.ts): the id its
/// streaming command argument carries, and the main-thread handler its
/// values reach. `new` reuses the command's request id (ipc.ts call sites pass
/// `nextRequestId()` and the channel together), so the same `cancel_request`
/// that stops the producer stops delivery here too.
#[derive(Clone)]
pub struct Stream {
    id: u64,
    registry: StreamHandlers,
}

impl Stream {
    /// One stream: `cx` for the registry (the window subscribes there),
    /// `id` the command's `request` argument carries (allocated by
    /// [`next_request_id`], the ipc.ts `nextRequestId` reuse). Cancelling that
    /// id through the client stops delivery ([`cancel_streams`]).
    pub fn new(cx: &App, id: RequestId) -> Stream {
        Stream { id: id.0 as u64, registry: StreamRegistry::registry(cx) }
    }

    /// Registers `handler`, delivered on the main thread; dropping the token
    /// unsubscribes, the TS side's analogue being the local handler going out
    /// of scope. Registered up front so no value that races the registration
    /// is missed.
    pub fn subscribe(&self, handler: Arc<dyn Fn(&Value) + Send + Sync>) -> StreamSubscription {
        let id = next_registration_id();
        self.registry.lock().entry(self.id).or_default().push((id, handler));
        StreamSubscription { channel: self.id, id, registry: self.registry.clone() }
    }

    /// The argument a streaming parameter takes: rpc.rs's
    /// `{ "$channel": id }`, what `Call::channel` reads back out.
    pub fn arg(&self) -> Value {
        serde_json::json!({ "$channel": self.id })
    }

    /// The typed producer side for call sites that invoke ops directly (find's
    /// `search_start`, run's `run_start`, terminal's `term_spawn`), the TS
    /// `new Channel<T>(cb)` they would have passed there. Values serialize and
    /// reach the registered handlers the same way the dispatcher sink's do;
    /// a send on a stream whose handlers are gone (cancelled, dropped) drops
    /// the value, matching ipc.ts, where a cancelled request's callback is
    /// simply never invoked again.
    pub fn ops_channel<T: Serialize + 'static>(&self) -> ops::Channel<T> {
        let channel = self.id;
        ops::Channel::new(move |value: T| {
            let Ok(data) = serde_json::to_value(&value) else { return };
            let Some(queue) = DELIVERY.get() else { return };
            let _ = queue.send(Delivery::Stream(ChannelMessage { id: channel, data }));
        })
    }
}

/// A live stream registration; dropping it unsubscribes ([`Stream::subscribe`]).
pub struct StreamSubscription {
    channel: u64,
    id: u64,
    registry: StreamHandlers,
}

impl Drop for StreamSubscription {
    fn drop(&mut self) {
        let mut registry = self.registry.lock();
        if let Some(handlers) = registry.get_mut(&self.channel) {
            handlers.retain(|(id, _)| *id != self.id);
            if handlers.is_empty() {
                registry.remove(&self.channel);
            }
        }
    }
}

/// The `ChannelSink` the in-process dispatcher sends a command's streaming
/// values through: every producer send reaches the main-loop drain, which
/// runs the handlers of that channel id (TS delivers each `channel.onmessage`
/// to the JS callback; ipc.ts has no drop or buffering of its own). Queued, so
/// a send never blocks a host worker.
fn stream_channel_sink() -> ChannelSink {
    Arc::new(move |signal: ChannelSignal| {
        if let ChannelSignal::Data(message) = signal
            && let Some(tx) = DELIVERY.get()
        {
            let _ = tx.send(Delivery::Stream(message));
        }
    })
}

/// Runs the handlers registered for `message`'s channel id on the main
/// thread. No lock is held through a handler: one that registers or drops a
/// [`StreamSubscription`] re-enters the registry instead of deadlocking (the
/// same discipline as [`EventBus::dispatch`]).
fn deliver_stream(registry: &StreamHandlers, message: &ChannelMessage) {
    let handlers = registry.lock().get(&message.id).cloned().unwrap_or_default();
    for (_, handler) in handlers {
        handler(&message.data);
    }
}

/// Stops delivering a cancelled request's stream values: both the direct
/// `cancel_request` path and any client `cancel` go through here, before the
/// host is asked (which is what tells the producer). The subscription then
/// becomes a no-op until dropped; producers whose signature has no request id
/// keep emitting, but nothing reaches the UI.
fn cancel_streams(id: RequestId) {
    if let Some(registry) = STREAMS.get() {
        remove_stream(registry, id);
    }
}

fn remove_stream(registry: &StreamHandlers, id: RequestId) {
    registry.lock().remove(&(id.0 as u64));
}

/// The `onIdeEvent` registry: handlers per window, per event type tag, with
/// `"*"` subscribing to everything of that window (ipc.ts `dispatch`).
pub struct EventBus {
    handlers: Handlers,
    streams: StreamHandlers,
    /// Backend threads push deliveries here; the main-loop task drains them.
    queue: mpsc::UnboundedSender<Delivery>,
}

/// What crosses from backend threads to the main loop: one window's event,
/// or the built [`Host`] installing itself as the global backend.
enum Delivery {
    Event(Box<QueuedEvent>),
    Stream(ChannelMessage),
    Host(Arc<Host>),
    Plugin(Arc<ide_host::plugins::PluginHost>),
}

/// The channel every backend thread reaches the main loop through.
static DELIVERY: OnceLock<mpsc::UnboundedSender<Delivery>> = OnceLock::new();

/// Window-scoped plugin events queued from backend threads until a plugin
/// surface renders them (the Tauri adapter keeps a per-window subscriber map;
/// the shell's consumers land in B5 — plumbing first).
static PLUGIN_EVENTS: OnceLock<mpsc::UnboundedSender<PluginEvent>> = OnceLock::new();

/// Queues a [`PluginEvent`] from any thread. Dropped until a surface owns
/// the [`plugin_event_stream`] receiver (B5 installs it at boot); with no
/// plugin surface there are only a handful of boot events, so nothing is
/// lost that a consumer could have shown.
pub fn queue_plugin_event(event: PluginEvent) {
    if let Some(tx) = PLUGIN_EVENTS.get() {
        let _ = tx.send(event);
    }
}

/// Delivers `event` to the main window's handlers from any thread
/// (mobile.rs's device-change notification, the counterpart of the Tauri
/// app's `AppState.sink.emit`: the shell's bus queues it for `WindowRegistry::MAIN`).
pub fn emit_to_main(event: IdeEvent) {
    if let Some(tx) = DELIVERY.get() {
        let _ = tx.send(Delivery::Event(Box::new(QueuedEvent {
            window: crate::platform::window::WindowRegistry::MAIN.to_string(),
            event,
        })));
    }
}

/// The receiver half of [`queue_plugin_event`], installed once at boot; the
/// draining surface owns it and polls it on its frame tick (B5).
pub fn plugin_event_stream() -> Option<mpsc::UnboundedReceiver<PluginEvent>> {
    let (tx, rx) = mpsc::unbounded_channel();
    PLUGIN_EVENTS.set(tx).is_ok().then_some(rx)
}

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
    let streams: StreamHandlers = Arc::new(Mutex::new(HashMap::new()));
    // Not `get_or_init`: a second install (a test app after a real one) keeps
    // its own registry; `OnceLock::set` is `.ok()` so this never panics.
    STREAMS.set(streams.clone()).ok();
    cx.set_global(EventBus {
        handlers: Arc::new(Mutex::new(HashMap::new())),
        streams: streams.clone(),
        queue: tx.clone(),
    });
    cx.set_global(StreamRegistry(streams));
    // The bridge between backend threads and the main loop: deliveries queue
    // while the UI is busy and run in order on the next tick. The host built
    // on a worker thread arrives here too and becomes the global backend.
    cx.spawn(async move |cx| {
        while let Some(delivery) = rx.recv().await {
            match delivery {
                Delivery::Event(queued) => cx.update(|cx| {
                    cx.global::<EventBus>().dispatch(&queued.window, queued.event);
                }),
                Delivery::Stream(message) => cx.update(|cx| {
                    deliver_stream(&cx.global::<EventBus>().streams, &message);
                }),
                Delivery::Host(host) => cx.update(|cx| {
                    cx.set_global(IdeHost(host));
                }),
                Delivery::Plugin(plugins) => cx.update(|cx| {
                    cx.set_global(PluginHostGlobal(plugins));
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

/// Hands the built plugin host to the main loop; it installs as the owning
/// [`PluginHostGlobal`] there (B0: the shell's `AppState.plugins`).
pub fn set_plugin_host_on_main(plugins: Arc<ide_host::plugins::PluginHost>) {
    if let Some(tx) = DELIVERY.get() {
        let _ = tx.send(Delivery::Plugin(plugins));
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
        EventBus {
            handlers: Arc::new(Mutex::new(HashMap::new())),
            streams: Arc::new(Mutex::new(HashMap::new())),
            queue: tx,
        }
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

    // Stream tests target the registry + dispatch pieces directly (no GPUI
    // app here; `init` needs one). `Stream`'s `App` lookup and the sink are
    // thin over the same pieces.
    fn stream_registry() -> StreamHandlers {
        Arc::new(Mutex::new(HashMap::new()))
    }

    fn stream_in(registry: &StreamHandlers, id: RequestId) -> Stream {
        Stream { id: id.0 as u64, registry: registry.clone() }
    }

    fn counting_stream_handler(seen: &Arc<AtomicUsize>) -> Arc<dyn Fn(&Value) + Send + Sync> {
        let seen = seen.clone();
        Arc::new(move |_| {
            seen.fetch_add(1, Ordering::Relaxed);
        })
    }

    fn stream_message(id: RequestId, data: Value) -> ChannelMessage {
        ChannelMessage { id: id.0 as u64, data }
    }

    #[test]
    fn stream_delivers_its_messages_in_order() {
        let registry = stream_registry();
        let id = RequestId(11);
        let stream = stream_in(&registry, id);
        let seen = Arc::new(AtomicUsize::new(0));
        let _sub = stream.subscribe(counting_stream_handler(&seen));

        for i in 0..5 {
            deliver_stream(&registry, &stream_message(id, Value::from(i)));
        }
        assert_eq!(seen.load(Ordering::Relaxed), 5);
    }

    #[test]
    fn stream_arg_is_the_channel_marker_rpc_reads() {
        let registry = stream_registry();
        let stream = stream_in(&registry, RequestId(42));
        assert_eq!(stream.arg(), serde_json::json!({ "$channel": 42 }));
    }

    #[test]
    fn cancelling_a_request_stops_its_stream_delivery() {
        let registry = stream_registry();
        let id = RequestId(21);
        let stream = stream_in(&registry, id);
        let seen = Arc::new(AtomicUsize::new(0));
        let _sub = stream.subscribe(counting_stream_handler(&seen));

        deliver_stream(&registry, &stream_message(id, Value::Null));
        assert_eq!(seen.load(Ordering::Relaxed), 1);

        remove_stream(&registry, id);
        deliver_stream(&registry, &stream_message(id, Value::Null));
        assert_eq!(seen.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn dropping_a_stream_subscription_stops_delivery() {
        let registry = stream_registry();
        let id = RequestId(31);
        let stream = stream_in(&registry, id);
        let seen = Arc::new(AtomicUsize::new(0));
        let sub = stream.subscribe(counting_stream_handler(&seen));
        deliver_stream(&registry, &stream_message(id, Value::Null));
        assert_eq!(seen.load(Ordering::Relaxed), 1);

        drop(sub);
        deliver_stream(&registry, &stream_message(id, Value::Null));
        assert_eq!(seen.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn concurrent_streams_deliver_independently() {
        let registry = stream_registry();
        let a_id = RequestId(41);
        let b_id = RequestId(43);
        let a = stream_in(&registry, a_id);
        let b = stream_in(&registry, b_id);
        let a_seen = Arc::new(AtomicUsize::new(0));
        let b_seen = Arc::new(AtomicUsize::new(0));
        let _a_sub = a.subscribe(counting_stream_handler(&a_seen));
        let _b_sub = b.subscribe(counting_stream_handler(&b_seen));

        deliver_stream(&registry, &stream_message(a_id, Value::Null));
        deliver_stream(&registry, &stream_message(a_id, Value::Null));
        deliver_stream(&registry, &stream_message(b_id, Value::Null));
        assert_eq!(a_seen.load(Ordering::Relaxed), 2);
        assert_eq!(b_seen.load(Ordering::Relaxed), 1);

        remove_stream(&registry, a_id);
        deliver_stream(&registry, &stream_message(a_id, Value::Null));
        deliver_stream(&registry, &stream_message(b_id, Value::Null));
        assert_eq!(a_seen.load(Ordering::Relaxed), 2);
        assert_eq!(b_seen.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_handler_subscribing_during_stream_dispatch_does_not_deadlock() {
        let registry = stream_registry();
        let id = RequestId(51);
        let stream = stream_in(&registry, id);
        let subscribed = Arc::new(AtomicUsize::new(0));
        let registry_in_handler = registry.clone();
        let subscribed_in_handler = subscribed.clone();
        let reentrant: Arc<dyn Fn(&Value) + Send + Sync> = Arc::new(move |_: &Value| {
            subscribed_in_handler.fetch_add(1, Ordering::Relaxed);
            let hits = subscribed_in_handler.clone();
            let _ = stream_in(&registry_in_handler, RequestId(53)).subscribe(counting_stream_handler(&hits));
        });
        let _sub = stream.subscribe(reentrant);
        // Holding the registry lock through delivery would hang here forever.
        deliver_stream(&registry, &stream_message(id, Value::Null));
        assert_eq!(subscribed.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn typed_ops_channel_delivers_then_cancellation_drops_sends() {
        let registry = stream_registry();
        let id = RequestId(61);
        let stream = stream_in(&registry, id);
        let seen = Arc::new(Mutex::new(Vec::<i32>::new()));
        let seen_in = seen.clone();
        let _sub = stream.subscribe(Arc::new(move |value: &Value| {
            seen_in.lock().push(value.as_i64().unwrap() as i32);
        }));

        // One DELIVERY set per process (it is a OnceLock): both typed-path
        // phases run here so the test never depends on execution order.
        let (tx, mut rx) = mpsc::unbounded_channel();
        DELIVERY.set(tx).ok();
        stream.ops_channel::<i32>().send(7).unwrap();
        stream.ops_channel::<i32>().send(9).unwrap();
        for _ in 0..2 {
            let Delivery::Stream(message) = rx.blocking_recv().unwrap() else { panic!("wrong delivery") };
            deliver_stream(&registry, &message);
        }
        assert_eq!(*seen.lock(), [7, 9]);

        // Cancelled: the queued value reaches no handler (TS drops a cancelled
        // request's callback the same way).
        remove_stream(&registry, id);
        stream.ops_channel::<i32>().send(1).unwrap();
        if let Some(Delivery::Stream(message)) = rx.blocking_recv() {
            deliver_stream(&registry, &message);
        }
        assert_eq!(*seen.lock(), [7, 9]);
    }

    #[test]
    fn plugin_events_require_installed_receiver() {
        // Before B5 installs the receiver, queue_plugin_event drops silently
        // (the sink must never panic on a UI-less shell).
        queue_plugin_event(PluginEvent::CommandsChanged);

        // Once a surface owns the stream, events queue in order and the
        // sender half survives drops of the receiver's clones.
        let mut rx = plugin_event_stream().expect("first install");
        queue_plugin_event(PluginEvent::RunTargetsChanged);
        queue_plugin_event(PluginEvent::DocumentIndexesChanged);
        assert!(matches!(rx.blocking_recv(), Some(PluginEvent::RunTargetsChanged)));
        assert!(matches!(rx.blocking_recv(), Some(PluginEvent::DocumentIndexesChanged)));
        assert!(rx.try_recv().is_err());
    }
}
