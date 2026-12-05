//! The remote half of the IPC bridge: `CommandClient::Remote` against
//! `openidea-server` over the ide-host rpc.rs JSON-RPC protocol. This is the
//! GPUI counterpart of the desktop's remote client (`remote_invoke` +
//! `ClientHandler` in src-tauri remote_dev.rs): same wire messages, same
//! semantics.
//!
//! * `invoke` sends the `invoke` request `{ window, cmd, args }`; a streaming
//!   argument already carries its `{ "$channel": id }` marker (`Stream::arg`
//!   of ipc.rs, the same marker the desktop's `encodeArgs` writes);
//! * server `event` notifications reach the EventBus the same way the
//!   in-process sinks deliver: through a `SharedSink`, which is `init`'s
//!   factory queue when the app installed one, so remote events take the
//!   identical window-scoped dispatch path. `EventMessage.window` is the
//!   server's window; one GPUI process has one backend, so this client maps
//!   every server window to the window whose sink it was built with
//!   (remote_dev.rs `ClientHandler` remaps the same way);
//! * server `channel` notifications go through [`Remote::register_stream`]'s
//!   producer, the remote form of the dispatcher's `ChannelSink` in-process:
//!   values reach the handlers registered for that channel id;
//! * `cancel` runs `cancel_request` on the server (the `#[command(trust =
//!   always)]` op every backend serves; ipc.ts `cancel_request`).
//!
//! A `Peer` needs a Tokio runtime; the workbench has one (the host's), and
//! `Peer::connect` takes any byte streams, so the transport (SSH exec, a
//! socket) stays the caller's choice.

use crate::platform::ipc::{self, CommandClient, CommandResult};
use gpui_kit::App;
use ide_core::{IdeError, RequestId, SharedSink};
use ide_host::ops;
use ide_host::rpc::{ChannelMessage, EventMessage, Invoke, error_from_reply};
use ide_jsonrpc::Handler;
use parking_lot::Mutex;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

/// Where fire-and-forget cancels run: the GPUI background executor when the
/// workbench built the client, else the Tokio runtime that owns the peer
/// (a test client).
#[derive(Clone)]
enum CancelPool {
    Executor(gpui_kit::BackgroundExecutor),
    Tokio,
}

/// The `CommandClient` that talks to a remote `openidea-server`. `InProcess`
/// and this answer with the same names, arguments and events, so ported code
/// never sees the difference (ipc.rs).
#[derive(Clone)]
pub struct Remote {
    peer: ide_jsonrpc::Peer,
    cancel_pool: CancelPool,
    streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>>,
}

/// The client end of the connection: routes server notifications into the
/// workbench's event delivery and rejects server→client requests (the desktop
/// client answers none either; `plugin_secret` belongs to the desktop's
/// remote_dev plugin feature, not this bridge).
struct ClientHandler {
    sink: SharedSink,
    streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>>,
}

impl Handler for ClientHandler {
    fn trace_payloads(&self) -> bool {
        // Invocations and channels carry credentials and terminal output.
        false
    }

    fn on_notification(&self, method: &str, params: Value) {
        match method {
            "event" => match serde_json::from_value::<EventMessage>(params) {
                Ok(message) => self.sink.emit(message.event),
                Err(e) => tracing::warn!("remote event: {e}"),
            },
            "channel" => match serde_json::from_value::<ChannelMessage>(params) {
                Ok(message) => {
                    let channel = self.streams.lock().get(&message.id).cloned();
                    if let Some(channel) = channel {
                        let _ = channel.send(message.data);
                    }
                }
                Err(e) => tracing::warn!("remote channel: {e}"),
            },
            _ => {}
        }
    }

    fn on_request(&self, method: &str, _params: Value) -> Result<Value, (i64, String)> {
        Err((ide_jsonrpc::codes::METHOD_NOT_FOUND, format!("unknown method {method}")))
    }
}

/// The `initialize` handshake (rpc.rs): a protocol mismatch is fatal; a
/// matching protocol on an older server is fine (commands added since read
/// as `not available remotely`, the desktop's `older_server_error` rule).
pub async fn initialize(peer: &ide_jsonrpc::Peer) -> ide_core::IdeResult<ide_host::rpc::ServerInfo> {
    let info: ide_host::rpc::ServerInfo = peer
        .request("initialize", serde_json::json!({ "version": ide_host::rpc::PROTOCOL_VERSION }), None)
        .await
        .map_err(error_from_reply)?;
    if info.protocol != ide_host::rpc::PROTOCOL_VERSION {
        return Err(IdeError::unavailable(format!(
            "openidea-server {} speaks protocol {}, this app {}",
            info.version,
            info.protocol,
            ide_host::rpc::PROTOCOL_VERSION
        )));
    }
    Ok(info)
}

impl Remote {
    /// Connects to a server over byte streams, delivering its events to
    /// `sink` (the workbench passes the sink of the window that owns the
    /// connection: `EventBus::sink`/`window_sink`, ipc.rs; a server's window
    /// names all map to it). Must run inside a Tokio runtime.
    pub fn connect<R, W>(reader: R, writer: W, sink: SharedSink) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>> = Arc::default();
        let handler = Arc::new(ClientHandler { sink, streams: streams.clone() });
        Self { peer: ide_jsonrpc::Peer::connect(reader, writer, handler), cancel_pool: CancelPool::Tokio, streams }
    }

    /// [`Self::connect`] with the GPUI background executor for fire-and-forget
    /// cancels and the sink of `window` straight from the installed bus; the
    /// workbench constructor.
    pub fn connect_with_app<R, W>(reader: R, writer: W, window: &str, cx: &App) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let sink = ipc::window_sink(cx, window);
        let streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>> = Arc::default();
        let handler = Arc::new(ClientHandler { sink, streams: streams.clone() });
        Self {
            peer: ide_jsonrpc::Peer::connect(reader, writer, handler),
            cancel_pool: CancelPool::Executor(cx.background_executor().clone()),
            streams,
        }
    }

    /// Spawns a server command and speaks JSON-RPC over its stdio, mirroring
    /// the desktop's launcher path (`Peer::spawn`; stderr lines reach
    /// `on_stderr`). Must run inside a Tokio runtime.
    pub fn spawn(
        command: &str,
        args: &[String],
        cwd: &std::path::Path,
        env: &[(String, String)],
        sink: SharedSink,
        on_stderr: Box<dyn Fn(String) + Send + Sync>,
    ) -> std::io::Result<Self> {
        let streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>> = Arc::default();
        let handler = Arc::new(ClientHandler { sink, streams: streams.clone() });
        let peer = ide_jsonrpc::Peer::spawn(command, args, cwd, env, handler, on_stderr)?;
        Ok(Self { peer, cancel_pool: CancelPool::Tokio, streams })
    }

    /// The peer, for `initialize`, `closed` and teardown.
    pub fn peer(&self) -> &ide_jsonrpc::Peer {
        &self.peer
    }

    /// Registers the receiver of the stream `id` (the id the invoke's
    /// streaming argument carries as `{ "$channel": id }`, ipc.rs
    /// `Stream::arg`). Register before invoking, like the TS side builds its
    /// `Channel` first; dropping the returned handle ends delivery, the
    /// remote analogue of a cancelled request's callback never firing again.
    pub fn register_stream(&self, id: RequestId, receive: impl Fn(Value) + Send + Sync + 'static) -> RemoteStream {
        self.streams.lock().insert(id.0 as u64, ops::Channel::new(receive));
        RemoteStream { id: id.0 as u64, streams: self.streams.clone() }
    }

    /// Cancels the server's request: fire-and-forget, like the InProcess
    /// path whose op returns nothing either.
    fn cancel_remote(&self, id: RequestId) {
        let peer = self.peer.clone();
        let call = async move {
            // `cancel_request` is `#[command(trust = always)]` (ops/project.rs),
            // so any window name authorizes it.
            let call = Invoke {
                window: "main".into(),
                cmd: "cancel_request".into(),
                args: serde_json::to_value(id).unwrap_or(Value::Null),
            };
            let _ = peer.request::<_, Value>("invoke", call, None).await;
        };
        match &self.cancel_pool {
            CancelPool::Executor(executor) => {
                executor.spawn(call).detach();
            }
            // A test client: the runtime that owns the peer runs the cancel;
            // none at all means the cancel never leaves this process.
            CancelPool::Tokio => {
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(call);
                }
            }
        }
    }
}

/// The handle a stream registration keeps alive; dropping it ends delivery.
pub struct RemoteStream {
    id: u64,
    streams: Arc<Mutex<HashMap<u64, ops::Channel<Value>>>>,
}

impl Drop for RemoteStream {
    fn drop(&mut self) {
        self.streams.lock().remove(&self.id);
    }
}

impl CommandClient for Remote {
    fn host(&self) -> Option<Arc<ide_host::Host>> {
        None
    }

    async fn invoke(&self, window: &str, name: &str, args: Value) -> CommandResult {
        let call = Invoke { window: window.to_string(), cmd: name.to_string(), args };
        self.peer.request::<_, Value>("invoke", call, None).await.map_err(error_from_reply)
    }

    fn cancel(&self, id: RequestId) {
        self.cancel_remote(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ipc::event_tag;
    use ide_core::DebugSessionId;
    use ide_core::IdeEvent;
    use ide_core::event::DebugEvent;
    use ide_jsonrpc::{NoopHandler, Peer};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The shape of ide-host's rpc tests: a client peer and a server peer
    /// over the two halves of one in-memory duplex pipe, so tests never need
    /// a real openidea-server.
    async fn pipe(server: Arc<dyn Handler>) -> (Remote, Peer) {
        let (client_io, server_io) = tokio::io::duplex(1 << 16);
        let (cr, cw) = tokio::io::split(client_io);
        let (sr, sw) = tokio::io::split(server_io);
        let client = Remote::connect(cr, cw, Arc::new(|_event: IdeEvent| {}));
        let server = Peer::connect(sr, sw, server);
        (client, server)
    }

    /// A server handler that records requests and replies on demand, so
    /// client behaviors stay testable without a full host.
    struct RecordingServer {
        requests: Mutex<Vec<(String, Value)>>,
        // `on_request` runs on ide-jsonrpc's spawn_blocking, so a blocking
        // `recv` fits; the Mutex is what makes the non-Sync receiver share
        // across threads (the Handler bound).
        reply: Mutex<std::sync::mpsc::Receiver<Value>>,
    }

    impl Handler for RecordingServer {
        fn on_notification(&self, _method: &str, _params: Value) {}

        fn on_request(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
            self.requests.lock().push((method.to_string(), params));
            Ok(self.reply.lock().recv().expect("test reply queued"))
        }
    }

    /// The server peer must outlive the test body: dropping it closes the
    /// pipe before the client's reply arrives, so it is returned alongside
    /// the recorder (the direct `pipe` callers keep their `_server` for the
    /// same reason).
    async fn recording() -> (Remote, Arc<RecordingServer>, std::sync::mpsc::Sender<Value>, Peer) {
        let (tx, rx) = std::sync::mpsc::channel();
        let server = Arc::new(RecordingServer { requests: Mutex::new(Vec::new()), reply: Mutex::new(rx) });
        let (client, server_peer) = pipe(server.clone()).await;
        (client, server, tx, server_peer)
    }

    #[tokio::test]
    async fn invoke_encodes_window_cmd_and_args() {
        let (client, server, replies, _server_peer) = recording().await;
        replies.send(Value::Null).unwrap();
        let args = json!({ "path": "a.rs", "onValues": { "$channel": 7 } });
        client.invoke("main", "doc_open", args).await.unwrap();

        let (method, params) = server.requests.lock().first().cloned().unwrap();
        assert_eq!(method, "invoke");
        // The TS encodeArgs shape: camelCase names, a channel as its marker.
        assert_eq!(
            params,
            json!({ "window": "main", "cmd": "doc_open", "args": { "path": "a.rs", "onValues": { "$channel": 7 } } })
        );
    }

    #[tokio::test]
    async fn a_server_error_reply_comes_back_as_the_ide_error_it_wraps() {
        // error_reply serializes the IdeError into the JSON-RPC message;
        // error_from_reply must read it back out (rpc.rs).
        let error = IdeError::unavailable("command nope is not available remotely");
        let wire = serde_json::to_string(&error).unwrap();
        struct Failing(String);
        impl Handler for Failing {
            fn on_notification(&self, _method: &str, _params: Value) {}

            fn on_request(&self, _: &str, _: Value) -> Result<Value, (i64, String)> {
                Err((ide_jsonrpc::codes::INTERNAL_ERROR, self.0.clone()))
            }
        }
        let (client, _server) = pipe(Arc::new(Failing(wire))).await;
        let err = client.invoke("main", "nope", json!({})).await.unwrap_err();
        assert_eq!(err.kind, ide_core::error::ErrorKind::Unavailable);
        assert!(err.message.contains("not available remotely"));
    }

    #[tokio::test]
    async fn server_events_reach_the_sink_with_their_tag_intact() {
        // The sink the workbench would get from EventBus::sink(window); the
        // dispatch to tag handlers is the bus's own tested behavior, so what
        // is asserted here is the pass-through plus the tag ipc.rs matches.
        let hits = Arc::new(AtomicUsize::new(0));
        let tags: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let (hit_sink, tag_sink) = (hits.clone(), tags.clone());
        let sink: SharedSink = Arc::new(move |event: IdeEvent| {
            hit_sink.fetch_add(1, Ordering::Relaxed);
            if let Some(tag) = event_tag(&event) {
                tag_sink.lock().push(tag);
            }
        });
        let event = IdeEvent::Debug { session: DebugSessionId(7), event: DebugEvent::Capabilities };

        let (client_io, server_io) = tokio::io::duplex(1 << 16);
        let (cr, cw) = tokio::io::split(client_io);
        let (sr, sw) = tokio::io::split(server_io);
        let client = Remote::connect(cr, cw, sink);
        let server = Peer::connect(sr, sw, Arc::new(NoopHandler));
        server.notify("event", EventMessage { window: Some("srv".into()), event }).unwrap();
        for _ in 0..200 {
            if hits.load(Ordering::Relaxed) > 0 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(hits.load(Ordering::Relaxed), 1, "a server event must reach the window's sink");
        assert_eq!(*tags.lock(), vec!["debug".to_string()]);
        drop(client);
    }

    #[tokio::test]
    async fn server_channel_values_reach_the_registered_stream_receiver() {
        let values: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = values.clone();
        let (client, server) = pipe(Arc::new(NoopHandler)).await;
        let _stream = client.register_stream(RequestId(11), move |value| {
            sink.lock().push(value);
        });

        server.notify("channel", ChannelMessage { id: 11, data: json!({ "done": 1 }) }).unwrap();
        for _ in 0..200 {
            if !values.lock().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(*values.lock(), vec![json!({ "done": 1 })]);

        // Dropping the registration ends delivery: a late value finds no
        // receiver, the cancelled-callback rule of ipc.ts.
        drop(_stream);
        server.notify("channel", ChannelMessage { id: 11, data: json!({ "done": 2 }) }).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(*values.lock(), vec![json!({ "done": 1 })]);
    }

    #[tokio::test]
    async fn cancel_sends_cancel_request_with_the_id() {
        let (client, server, replies, _server_peer) = recording().await;
        replies.send(Value::Null).unwrap();
        client.cancel(RequestId(42));
        for _ in 0..200 {
            if !server.requests.lock().is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let (method, params) = server.requests.lock().first().cloned().unwrap();
        assert_eq!(method, "invoke");
        assert_eq!(params, json!({ "window": "main", "cmd": "cancel_request", "args": 42 }));
    }
}
