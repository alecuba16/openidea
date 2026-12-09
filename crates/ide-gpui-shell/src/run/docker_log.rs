//! A Docker container's log as an editor tab (`dockerLog`,
//! logEditor.tsx): the container's `docker logs` stream folded into the
//! run console's line model, tail 1000, ANSI stripped (the model's stream
//! parser already is), live while the container runs. The stream rides
//! `docker_logs` (ops/docker.rs:238) through an `ipc::Stream`; closing the
//! tab cancels the request, the stream subscription's RAII shape.

use super::console::{ConsoleModel, OutputQueue};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, ScrollHandle, Styled, Task, Window,
    div, px,
};
use ide_core::RequestId;
use ide_gpui::platform::ipc;
use ide_run::OutputChunk;
use std::sync::Arc;

/// logEditor.tsx:407: the tail count `docker_logs` starts from.
const TAIL: u32 = 1000;
/// The console's line cap (boundedLog's 5000, logEditor.tsx:62).
const MAX_LINES: usize = 5000;
/// How often the queue drains (the run pane's DRAIN_INTERVAL).
const DRAIN_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// What the pane tells the shell about the stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DockerLogPaneEvent {
    /// The log stream ended (container stopped or cancelled).
    Ended,
}

impl EventEmitter<DockerLogPaneEvent> for DockerLogPane {}

pub struct DockerLogPane {
    theme: IslandsTheme,
    console: ConsoleModel,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    /// Drains the queue into the console while shown.
    _drain: Option<Task<()>>,
    /// Holds the stream registration; dropped when the pane drops, which
    /// stops delivery. The request id is the cancel path.
    _subscription: Option<ipc::StreamSubscription>,
    /// The host the cancel path goes through.
    host: Arc<ide_host::Host>,
    /// The request the log stream runs under; cancelled on drop.
    request: RequestId,
}

impl DockerLogPane {
    /// Starts the container's log stream: the channel wires before the
    /// call (ipc.ts's Channel), the host call runs on the host runtime,
    /// and the drain loop folds lines into the console on the UI loop.
    pub fn new(
        host: Arc<ide_host::Host>,
        endpoint: ide_docker::DockerEndpoint,
        container_id: String,
        running: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let _ = window;
        let request = ipc::next_request_id();
        let stream = ipc::Stream::new(cx, request);
        let queue = Arc::new(OutputQueue::default());
        let push_queue = queue.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(lines) = serde_json::from_value::<Vec<ide_docker::DockerLogLine>>(value.clone()) else { return };
            // ANSI escape sequences stripped (logEditor.tsx:59's replace).
            let text: Vec<String> = lines
                .into_iter()
                .map(|l| {
                    let mut out = String::with_capacity(l.text.len());
                    let mut chars = l.text.chars().peekable();
                    while let Some(ch) = chars.next() {
                        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
                            chars.next();
                            while let Some(&next) = chars.peek() {
                                chars.next();
                                if next.is_ascii_alphabetic() {
                                    break;
                                }
                            }
                        } else {
                            out.push(ch);
                        }
                    }
                    out
                })
                .collect();
            let chunk = if text.is_empty() { String::new() } else { text.join("\n") + "\n" };
            push_queue.push(OutputChunk::Stdout { text: chunk });
        }));
        let channel = stream.ops_channel::<Vec<ide_docker::DockerLogLine>>();
        let runtime = host.runtime.clone();
        let stream_host = host.clone();
        let stream_endpoint = endpoint.clone();
        let stream_id = container_id.clone();
        let stream_request = request;
        runtime.spawn(async move {
            let _ = ide_host::ops::docker::docker_logs(
                &stream_host,
                stream_request,
                stream_endpoint,
                stream_id,
                TAIL,
                running,
                false,
                channel,
            )
            .await;
        });
        let console = ConsoleModel::new(MAX_LINES);
        let drain_queue = queue.clone();
        let drain = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAIN_INTERVAL).await;
                let chunks = drain_queue.take();
                if chunks.is_empty() {
                    continue;
                }
                let _ = this.update(cx, |pane, cx| {
                    for chunk in chunks {
                        pane.console.feed(chunk);
                    }
                    pane.console.flush_open();
                    cx.notify();
                });
            }
        });
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            console,
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            _drain: Some(drain),
            _subscription: Some(subscription),
            host,
            request,
        }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.focus_handle.clone();
        window.focus(&handle, cx);
        cx.notify();
    }

    /// logEditor.tsx `clearLogs`: the model's own clear.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.console.clear();
        cx.notify();
    }
}

impl Drop for DockerLogPane {
    fn drop(&mut self) {
        // The cancelled request stops the host producer (ipc.ts cancel).
        ide_host::ops::project::cancel_request(&self.host, self.request);
    }
}

impl Render for DockerLogPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let tail: Vec<_> = self.console.tail(MAX_LINES).to_vec();
        let mut list = div()
            .id("docker-log-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(theme.island())
            .px(px(IslandsTheme::SPACING.one));
        for line in &tail {
            for span in &line.spans {
                list = list.child(
                    div()
                        .id(("docker-log-line", span.text.len()))
                        .child(
                            Label::new(span.text.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_code))
                                .text_color(theme.ink()),
                        )
                        .into_any_element(),
                );
            }
        }
        div()
            .id("docker-log-pane")
            .track_focus(&self.focus_handle)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.palette.bg_island)
            .child(list)
    }
}

/// The stream's live flag read the reference way: `running` while the
/// snapshot's container reports it (logEditor.tsx:131 `running` over
/// `isRunning`).
pub fn running_of(
    snapshots: &std::collections::BTreeMap<String, ide_docker::DockerSnapshot>,
    conn: &str,
    id: &str,
) -> bool {
    snapshots
        .get(conn)
        .and_then(|s| s.containers.iter().find(|c| c.id == id))
        .map(super::docker::is_running)
        .unwrap_or(true)
}
