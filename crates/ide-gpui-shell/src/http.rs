//! The HTTP Client tool window (features/http-client, IDEA's `.http` files;
//! store.ts:16 SERVICE_VIEW "httpClient", HttpClientView.tsx): the response
//! history (left) and the selected exchange (right): status line, body
//! (pretty JSON / XML / HTML or raw), response headers, the request as
//! sent. Parsing, variable resolution and sending live in `ide-http` via
//! `ide-host::ops::http`; the editor gutter run action (http.runRequest)
//! opens this window with the run's result.

use crate::notifications;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::App;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Task, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::Host;
use std::sync::Arc;

/// Row height of the history list, HttpClient.module.css .entry.
const ROW_HEIGHT: f32 = 26.0;

/// format.ts:6 bodyKind: what a response body is, from its content type or
/// shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    Json,
    Xml,
    Html,
    Text,
}

/// format.ts:6 bodyKind.
pub fn body_kind(content_type: Option<&str>, body: &str) -> BodyKind {
    let ct = content_type.unwrap_or_default().to_ascii_lowercase();
    if ct.contains("json") {
        return BodyKind::Json;
    }
    if ct.contains("html") {
        return BodyKind::Html;
    }
    if ct.contains("xml") {
        return BodyKind::Xml;
    }
    let t = body.trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        return if serde_json::from_str::<serde_json::Value>(body).is_ok() { BodyKind::Json } else { BodyKind::Text };
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("<!doctype html") || t.starts_with("<html") {
        return BodyKind::Html;
    }
    if t.starts_with("<?xml") {
        return BodyKind::Xml;
    }
    if let Some(rest) = t.strip_prefix('<') {
        // format.ts:21 /^<[A-Za-z][\w:.-]*[\s>/]/
        let name_len = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '-'))
            .map(char::len_utf8)
            .sum::<usize>();
        let next = rest[name_len..].chars().next();
        if rest.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && next.is_some_and(|c| c.is_whitespace() || c == '>' || c == '/')
        {
            return BodyKind::Xml;
        }
    }
    BodyKind::Text
}

/// format.ts:26 prettyJson: pretty-printed, other bodies as received.
pub fn pretty_json(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| body.to_string())
}

/// format.ts:34 the HTML elements without closing tags.
const VOID_HTML: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// One markup token of format.ts:55's tokenizer: a tag, comment, CDATA or
/// text run; `<script>`/`<style>`/`<pre>` in HTML stay one token.
enum MarkupToken {
    Tag(String),
    Text(String),
}

fn markup_tokens(body: &str, html: bool) -> Vec<MarkupToken> {
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        let Some(open) = rest.find('<') else {
            out.push(MarkupToken::Text(rest.to_string()));
            break;
        };
        if open > 0 {
            out.push(MarkupToken::Text(rest[..open].to_string()));
        }
        let tail = &rest[open..];
        // Comments and CDATA pass whole.
        let whole: Option<(usize, &str)> = if let Some(after) = tail.strip_prefix("<!--") {
            after.find("-->").map(|i| (4 + i + 3, &tail[..4 + i + 3]))
        } else if let Some(after) = tail.strip_prefix("<![CDATA[") {
            after.find("]]>").map(|i| (9 + i + 3, &tail[..9 + i + 3]))
        } else {
            None
        };
        if let Some((len, tok)) = whole {
            out.push(MarkupToken::Tag(tok.to_string()));
            rest = &rest[open + len..];
            continue;
        }
        // A quoted attribute value may hold `>`; an unclosed quote falls back
        // to the first `>`.
        let end = tag_end(tail);
        let tok = &tail[..end];
        let name = tag_name(tok).to_ascii_lowercase();
        if html && matches!(name.as_str(), "script" | "style" | "pre") && !tok.ends_with("/>") {
            let close = body.to_ascii_lowercase()[open..].find(&format!("</{name}")).map(|i| open + i);
            let end = match close {
                Some(c) => rest[c..].find('>').map(|i| c + i + 1).unwrap_or(body.len()),
                None => body.len(),
            };
            out.push(MarkupToken::Tag(body[open..end].to_string()));
            rest = &body[end..];
            continue;
        }
        out.push(MarkupToken::Tag(tok.to_string()));
        rest = &rest[open + end..];
    }
    out
}

fn tag_end(tail: &str) -> usize {
    let bytes = tail.as_bytes();
    let mut quote: Option<u8> = None;
    for (i, &c) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == b'"' || c == b'\'' {
            quote = Some(c);
        } else if c == b'>' {
            return i + 1;
        }
    }
    tail.len()
}

fn tag_name(tok: &str) -> String {
    let inner = tok.trim_start_matches('<');
    inner.chars().take_while(|c| c.is_alphanumeric() || matches!(c, ':' | '.' | '-')).collect()
}

/// format.ts:55 prettyMarkup: re-indents XML / HTML by tag nesting,
/// text-only elements on one line.
pub fn pretty_markup(body: &str, html: bool) -> String {
    let tokens = markup_tokens(body, html);
    if tokens.is_empty() {
        return body.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    let mut depth: i32 = 0;
    let mut i = 0;
    while i < tokens.len() {
        let tok_text = match &tokens[i] {
            MarkupToken::Tag(s) => s.clone(),
            MarkupToken::Text(s) => {
                let text = s.trim();
                if !text.is_empty() {
                    out.push(format!("{}{text}", "  ".repeat(depth.max(0) as usize)));
                }
                i += 1;
                continue;
            }
        };
        let pad = "  ".repeat(depth.max(0) as usize);
        if tok_text.starts_with("<!") || tok_text.starts_with("<?") {
            out.push(format!("{pad}{tok_text}"));
            i += 1;
            continue;
        }
        if tok_text.starts_with("</") {
            depth -= 1;
            out.push(format!("{}{tok_text}", "  ".repeat(depth.max(0) as usize)));
            i += 1;
            continue;
        }
        let name = tag_name(&tok_text).to_ascii_lowercase();
        let raw = html && matches!(name.as_str(), "script" | "style" | "pre");
        if raw || tok_text.ends_with("/>") || (html && VOID_HTML.contains(&name.as_str())) {
            out.push(format!("{pad}{tok_text}"));
            i += 1;
            continue;
        }
        // `<a>text</a>` and `<a></a>` on one line.
        let next = tokens.get(i + 1);
        let after = tokens.get(i + 2);
        if let (Some(MarkupToken::Text(t)), Some(MarkupToken::Tag(close))) = (next, after)
            && close.starts_with("</")
        {
            out.push(format!("{pad}{tok_text}{}{close}", t.trim()));
            i += 3;
            continue;
        }
        if let Some(MarkupToken::Tag(close)) = next
            && close.starts_with("</")
        {
            out.push(format!("{pad}{tok_text}{close}"));
            i += 2;
            continue;
        }
        out.push(format!("{pad}{tok_text}"));
        depth += 1;
        i += 1;
    }
    out.join("\n")
}

/// format.ts:118 prettyBody.
pub fn pretty_body(kind: BodyKind, body: &str) -> String {
    match kind {
        BodyKind::Json => pretty_json(body),
        BodyKind::Xml => pretty_markup(body, false),
        BodyKind::Html => pretty_markup(body, true),
        BodyKind::Text => body.to_string(),
    }
}

/// format.ts:131 formatSize.
pub fn format_size(value: Option<f64>) -> String {
    let bytes = value.unwrap_or(0.0);
    if bytes < 1024.0 {
        format!("{} B", bytes.round() as u64)
    } else if bytes < 1024.0 * 1024.0 {
        format!("{:.1} KB", bytes / 1024.0)
    } else {
        format!("{:.1} MB", bytes / 1024.0 / 1024.0)
    }
}

/// format.ts:138 formatMs.
pub fn format_ms(value: Option<f64>) -> String {
    let ms = value.unwrap_or(0.0);
    if ms < 1000.0 { format!("{} ms", ms.round() as u64) } else { format!("{:.2} s", ms / 1000.0) }
}

/// HttpClientView.tsx:36 time: the history row's clock time.
pub fn format_time(ms: Option<f64>) -> String {
    let secs = ms.unwrap_or(0.0) / 1000.0;
    let secs = secs.floor() as u64;
    let (h, m, s) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}")
}

/// The pane's selection tabs (HttpClientView.tsx:56 Tab).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExchangeTab {
    Body,
    Headers,
    Request,
}

/// What the pane tells the shell about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpClientPaneEvent {
    /// A history row named a file that should open (future file
    /// navigation; reserved now for symmetry with the other panes).
    OpenFile(String),
}

impl EventEmitter<HttpClientPaneEvent> for HttpClientPane {}

/// The HTTP Client tool window pane: history list + selected exchange.
pub struct HttpClientPane {
    theme: IslandsTheme,
    host: Arc<Host>,
    /// History entries, newest first (store.ts:106 refreshHistory).
    history: Vec<ide_http::HistoryEntry>,
    /// Loaded exchanges, most recently viewed first (store.ts:19 EXCHANGE_LIMIT).
    exchanges: Vec<ide_http::HttpExchange>,
    selected: Option<String>,
    /// The in-flight pane-run request (store.ts:31 Running), None when the
    /// gutter runs requests (those write history the pane re-reads).
    running: Option<Running>,
    tab: ExchangeTab,
    raw: bool,
    focus_handle: FocusHandle,
    pending: Option<Task<()>>,
}

/// store.ts:31 Running.
#[derive(Clone, Debug)]
pub struct Running {
    pub index: u32,
    pub request: ide_core::RequestId,
    pub method: Option<String>,
    pub url: Option<String>,
}

/// store.ts:19 EXCHANGE_LIMIT: only recent responses stay loaded.
const EXCHANGE_LIMIT: usize = 4;

impl HttpClientPane {
    pub fn new(host: Arc<Host>, cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            host,
            history: Vec::new(),
            exchanges: Vec::new(),
            selected: None,
            running: None,
            tab: ExchangeTab::Body,
            raw: false,
            focus_handle: cx.focus_handle(),
            pending: None,
        };
        pane.refresh_history(cx);
        pane
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx)
    }

    /// store.ts:102 rememberExchange: newest first, one entry per id.
    fn remember_exchange(&mut self, exchange: ide_http::HttpExchange) {
        self.exchanges.retain(|e| e.entry.id != exchange.entry.id);
        self.exchanges.insert(0, exchange);
        self.exchanges.truncate(EXCHANGE_LIMIT);
    }

    /// store.ts:106 refreshHistory.
    pub fn refresh_history(&mut self, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        self.pending = Some(cx.spawn(async move |this, cx| {
            let history =
                runtime.spawn(async move { ide_host::ops::http::http_history(&host, WindowRegistry::MAIN) }).await;
            let _ = this.update(cx, |pane, cx| {
                pane.pending = None;
                if let Ok(Ok(history)) = history {
                    pane.history = history;
                }
                cx.notify();
            });
        }));
    }

    /// store.ts:115 selectEntry: the cached exchange, else history_get.
    pub fn select_entry(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(cached) = self.exchanges.iter().find(|e| e.entry.id == id) {
            let cached = cached.clone();
            self.exchanges.retain(|e| e.entry.id != id);
            self.exchanges.insert(0, cached);
            self.selected = Some(id.to_string());
            self.tab = ExchangeTab::Body;
            cx.notify();
            return;
        }
        self.selected = Some(id.to_string());
        self.tab = ExchangeTab::Body;
        cx.notify();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let exchange = runtime
                .spawn(async move { ide_host::ops::http::http_history_get(&host, WindowRegistry::MAIN, id) })
                .await;
            let _ = this.update(cx, |pane, cx| {
                if let Ok(Ok(ex)) = exchange {
                    // Only the still-selected id lands (store.ts:125).
                    if pane.selected.as_deref() == Some(&ex.entry.id) {
                        pane.remember_exchange(ex);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// store.ts:136 clearHistory.
    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        cx.spawn(async move |this, cx| {
            let _ = runtime
                .spawn(async move { ide_host::ops::http::http_history_clear(&host, WindowRegistry::MAIN) })
                .await;
            let _ = this.update(cx, |pane, cx| {
                pane.history.clear();
                pane.exchanges.clear();
                pane.selected = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// store.ts:149 runRequest, the pane-driven slice: sends request
    /// `index` of `text` (the buffer of `path`) with `env`, remembers the
    /// exchange and selects it. The editor gutter action uses the same host
    /// op; this is the Endpoints window's "send generated block" path.
    pub fn run_request(
        &mut self,
        path: Option<String>,
        text: &str,
        index: u32,
        env: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(running) = &self.running {
            let request = running.request;
            let host = self.host.clone();
            let runtime = host.runtime.clone();
            cx.spawn(async move |_, _| {
                let _ = runtime.spawn(async move { host.cancel_request(request) }).await;
            })
            .detach();
        }
        let request = ipc::next_request_id();
        self.running = Some(Running { index, request, method: None, url: None });
        cx.notify();
        let host = self.host.clone();
        let runtime = host.runtime.clone();
        let path = path.map(ide_core::IpcPath::from);
        let text = text.to_string();
        let index2 = index;
        cx.spawn(async move |this, cx| {
            let exchange = runtime
                .spawn(async move {
                    ide_host::ops::http::http_execute(&host, WindowRegistry::MAIN, request, path, text, index2, env)
                        .await
                })
                .await;
            let _ = this.update(cx, |pane, cx| {
                if pane.running.as_ref().map(|r| r.request) != Some(request) {
                    return;
                }
                pane.running = None;
                match exchange {
                    Ok(Ok(ex)) => {
                        let id = ex.entry.id.clone();
                        pane.history.retain(|h| h.id != id);
                        pane.history.insert(0, ex.entry.clone());
                        pane.history.truncate(100);
                        pane.remember_exchange(ex);
                        pane.selected = Some(id);
                    }
                    Ok(Err(e)) => {
                        let tx = i18n::text_catalogs(cx);
                        notifications::notify(
                            notifications::NotificationLevel::Error,
                            &tx.tx("Cannot send the request", &[]),
                            Some(e.message.clone()),
                        );
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// store.ts:244 cancelRunning.
    pub fn cancel_running(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = self.running.take() {
            let host = self.host.clone();
            let runtime = host.runtime.clone();
            cx.spawn(async move |_, _| {
                let _ = runtime.spawn(async move { host.cancel_request(running.request) }).await;
            })
            .detach();
            cx.notify();
        }
    }

    pub fn select_tab(&mut self, tab: ExchangeTab, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    pub fn toggle_raw(&mut self, cx: &mut Context<Self>) {
        self.raw = !self.raw;
        cx.notify();
    }

    /// The selected exchange, if loaded (HttpClientView's `exchange`).
    fn selected_exchange(&self) -> Option<ide_http::HttpExchange> {
        let id = self.selected.as_deref()?;
        self.exchanges.iter().find(|e| e.entry.id == id).cloned()
    }
}

const STOP_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="14" height="14" x="5" y="5" rx="2"/></svg>"#;
const REFRESH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 0 0-9-9 9 9 0 0 0-6.7 3.1L3 8"/><path d="M3 3v5h5"/><path d="M3 12a9 9 0 0 0 9 9 9 9 0 0 0 6.7-3.1L21 16"/><path d="M16 16h5v5"/></svg>"#;
const TRASH_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>"#;

impl Render for HttpClientPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let tx = i18n::text_catalogs(cx);
        let weak = cx.weak_entity();

        // HttpClientHeaderActions: Stop / Reload / Clear.
        let running = self.running.is_some();
        let toolbar = div()
            .id("http-toolbar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline())
            .child(header_button(
                "http-stop",
                STOP_SVG,
                &tx.tx("Stop Request", &[]),
                running,
                &self.focus_handle,
                &theme,
                {
                    let weak = weak.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.cancel_running(cx));
                    }
                },
            ))
            .child(header_button(
                "http-reload",
                REFRESH_SVG,
                &tx.tx("Reload History", &[]),
                true,
                &self.focus_handle,
                &theme,
                {
                    let weak = weak.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.refresh_history(cx));
                    }
                },
            ))
            .child(header_button(
                "http-clear",
                TRASH_SVG,
                &tx.tx("Clear History", &[]),
                true,
                &self.focus_handle,
                &theme,
                {
                    let weak = weak.clone();
                    move |cx| {
                        let _ = weak.update(cx, |pane, cx| pane.clear_history(cx));
                    }
                },
            ));

        // The history list (HttpClientView's left panel): running row,
        // entries, or the empty state.
        let weak_rows = weak.clone();
        let selected = self.selected.clone();
        let list: gpui_kit::gpui::AnyElement = {
            let mut rows: Vec<gpui_kit::gpui::AnyElement> = Vec::new();
            if let Some(running) = &self.running {
                rows.push(
                    div()
                        .id("http-running")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .h(px(ROW_HEIGHT))
                        .child(
                            Label::new(
                                tx.tx("Sending request #{index}…", &[("index", &(running.index + 1).to_string())])
                                    .to_string(),
                            )
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_muted()),
                        )
                        .into_any_element(),
                );
            }
            if self.history.is_empty() && self.running.is_none() {
                rows.push(
                    div()
                        .id("http-empty")
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .child(
                            Label::new(tx.tx("No requests yet", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Label::new(tx.tx("Run a request from an .http file with the gutter ▶ or ⌘↩.", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .into_any_element(),
                );
            }
            for entry in &self.history {
                let weak2 = weak_rows.clone();
                let id = entry.id.clone();
                let is_selected = selected.as_deref() == Some(&entry.id);
                let status = entry.status.map(|s| s.to_string()).unwrap_or_else(|| tx.tx("ERR", &[]).to_string());
                let status_color = match entry.status {
                    Some(s) if s >= 400 => theme.palette.fg_strong,
                    _ => theme.ink(),
                };
                let url = entry.name.clone().unwrap_or_else(|| entry.url.clone());
                rows.push(
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("http-entry-{}", entry.id)))
                        .role(gpui_kit::gpui::Role::Button)
                        .tab_index(0)
                        .track_focus(&self.focus_handle)
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .h(px(ROW_HEIGHT))
                        .when(is_selected, |s| s.bg(theme.palette.bg_tree_selected))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(move |_: &ClickEvent, _window, cx| {
                            let _ = weak2.update(cx, |pane, cx| pane.select_entry(&id, cx));
                        })
                        .child(
                            Label::new(status).flex_none().text_size(px(typography.fs_small)).text_color(status_color),
                        )
                        .child(
                            Label::new(entry.method.clone())
                                .flex_none()
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(url)
                                .flex_1()
                                .overflow_hidden()
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Label::new(format_time(Some(entry.time_ms)))
                                .flex_none()
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        )
                        .into_any_element(),
                );
            }
            div()
                .id("http-list")
                .role(gpui_kit::gpui::Role::List)
                .aria_label(tx.tx("Response history", &[]))
                .flex_1()
                .flex_col()
                .overflow_y_scroll()
                .children(rows)
                .into_any_element()
        };

        // The exchange pane (HttpClientView's right panel).
        let exchange = self.selected_exchange();
        let detail: gpui_kit::gpui::AnyElement = if let Some(running) = &self.running {
            // The pending view (HttpClientView.tsx:328): status, the request
            // being sent, and Stop.
            let weak2 = weak.clone();
            div()
                .id("http-pending")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(spacing.one))
                .role(gpui_kit::gpui::Role::Status)
                .child(
                    Label::new(tx.tx("Sending request #{index}…", &[("index", &(running.index + 1).to_string())]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .when(running.method.is_some(), |s| {
                    s.child(
                        div()
                            .id("http-pending-request")
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .child(
                                Label::new(running.method.clone().unwrap_or_default())
                                    .flex_none()
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .child(
                                Label::new(running.url.clone().unwrap_or_default())
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                })
                .child(
                    div()
                        .id("http-pending-stop")
                        .role(gpui_kit::gpui::Role::Button)
                        .tab_index(0)
                        .track_focus(&self.focus_handle)
                        .aria_label(tx.tx("Stop Request", &[]).to_string())
                        .flex()
                        .items_center()
                        .px(px(spacing.two))
                        .h(px(ROW_HEIGHT))
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .border_1()
                        .border_color(theme.hairline())
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .on_click(move |_: &ClickEvent, _window, cx| {
                            let _ = weak2.update(cx, |pane, cx| pane.cancel_running(cx));
                        })
                        .child(
                            Label::new(tx.tx("Stop Request", &[]).to_string())
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        ),
                )
                .into_any_element()
        } else if let Some(ex) = exchange {
            self.render_exchange(&ex, &theme, &typography, tx, &weak)
        } else if self.selected.is_some() {
            div()
                .id("http-loading")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(Label::new("…").text_color(theme.ink_faint()))
                .into_any_element()
        } else {
            div()
                .id("http-none-selected")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Label::new(tx.tx("No response selected", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .into_any_element()
        };

        let focus = self.focus_handle.clone();
        div().id("http-client-view").track_focus(&focus).flex_1().flex_col().min_h_0().child(toolbar).child(
            div()
                .flex_1()
                .flex_row()
                .min_h_0()
                .child(list)
                .child(div().flex_1().flex_col().min_h_0().border_l_1().border_color(theme.hairline()).child(detail)),
        )
    }
}

impl HttpClientPane {
    /// ExchangeView (HttpClientView.tsx:58): status line, tabs, body.
    fn render_exchange(
        &mut self,
        ex: &ide_http::HttpExchange,
        theme: &IslandsTheme,
        typography: &crate::theme::Typography,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
        weak: &gpui_kit::WeakEntity<Self>,
    ) -> gpui_kit::gpui::AnyElement {
        let spacing = IslandsTheme::SPACING;
        let r = ex.response.as_ref();
        let kind = r.and_then(|r| r.body.as_deref()).map(|b| body_kind(r.and_then(|r| r.content_type.as_deref()), b));

        // The status line (HttpClientView.tsx:130).
        let status_line = div()
            .id("http-status-line")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .child(match r {
                Some(r) => Label::new(format!("{} {}", r.status, r.status_text))
                    .flex_none()
                    .text_size(px(typography.fs_small))
                    // statusTone (HttpClientView.tsx:27): >= 300 redirect, >= 400 error.
                    .text_color(match r.status {
                        s if s >= 400 => theme.palette.fg_strong,
                        s if s >= 300 => theme.ink_muted(),
                        _ => theme.ink(),
                    }),
                None => Label::new(ex.entry.error.clone().unwrap_or_else(|| tx.tx("No response", &[]).to_string()))
                    .flex_none()
                    .text_size(px(typography.fs_small))
                    .text_color(theme.palette.fg_strong),
            })
            .children(r.map(|r| {
                Label::new(format!("{} {} {}", r.version, format_ms(Some(r.total_ms)), format_size(Some(r.size))))
                    .flex_none()
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
            }))
            .child(
                Label::new(format!("{} {}", ex.request.method, ex.request.url))
                    .flex_1()
                    .overflow_hidden()
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_muted()),
            );

        // The followed redirects, first hop first (HttpClientView.tsx:149).
        let redirects = r
            .map(|r| {
                r.redirects
                    .iter()
                    .map(|hop| {
                        div()
                            .id(gpui_kit::gpui::SharedString::from(format!(
                                "http-redirect-{}-{}",
                                hop.status, hop.location
                            )))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two))
                            .h(px(ROW_HEIGHT))
                            .child(
                                Label::new(format!("{} {} → {}", hop.status, hop.status_text, hop.location))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_muted()),
                            )
                            .into_any_element()
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let redirect_block = if redirects.is_empty() {
            None
        } else {
            Some(
                div()
                    .id("http-redirects")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .max_h(px(4.0 * ROW_HEIGHT))
                    .overflow_y_scroll()
                    .children(redirects),
            )
        };

        // The tabs (HttpClientView.tsx:164): Response / Headers / Request.
        let headers_label = match r {
            Some(r) => format!("{} ({})", tx.tx("Headers", &[]), r.headers.len()),
            None => tx.tx("Headers", &[]).to_string(),
        };
        let mut tabs = vec![
            (ExchangeTab::Body, tx.tx("Response", &[]).to_string()),
            (ExchangeTab::Headers, headers_label),
            (ExchangeTab::Request, tx.tx("Request", &[]).to_string()),
        ];
        let tab_bar = div()
            .id("http-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(ROW_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline())
            .children(tabs.drain(..).map(|(tab, label)| {
                let active = self.tab == tab;
                let weak2 = weak.clone();
                div()
                    .id(gpui_kit::gpui::SharedString::from(format!("http-tab-{:?}", tab)))
                    .flex()
                    .items_center()
                    .h(px(ROW_HEIGHT))
                    .px(px(spacing.one))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .when(active, |s| s.bg(theme.palette.bg_tree_hover))
                    .text_color(if active { theme.ink() } else { theme.ink_muted() })
                    .on_click(move |_: &ClickEvent, _window, cx| {
                        let _ = weak2.update(cx, |pane, cx| pane.select_tab(tab, cx));
                    })
                    .child(Label::new(label).text_size(px(typography.fs_small)))
            }))
            .when(
                self.tab == ExchangeTab::Body && matches!(kind, Some(BodyKind::Json | BodyKind::Html | BodyKind::Xml)),
                |s| {
                    let raw = self.raw;
                    let weak2 = weak.clone();
                    let title = if raw { tx.tx("Show Formatted", &[]) } else { tx.tx("Show Raw", &[]) };
                    s.child(
                        div()
                            .id("http-raw-toggle")
                            .role(gpui_kit::gpui::Role::Button)
                            .tab_index(0)
                            .track_focus(&self.focus_handle)
                            .aria_label(title.to_string())
                            .flex()
                            .items_center()
                            .h(px(ROW_HEIGHT))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .when(raw, |s| s.bg(theme.palette.bg_tree_hover))
                            .text_color(theme.ink_muted())
                            .on_click(move |_: &ClickEvent, _window, cx| {
                                let _ = weak2.update(cx, |pane, cx| pane.toggle_raw(cx));
                            })
                            .child(Label::new(title.to_string()).text_size(px(typography.fs_small))),
                    )
                },
            );

        // The tab body (HttpClientView.tsx:222).
        let body: gpui_kit::gpui::AnyElement = match self.tab {
            ExchangeTab::Body => {
                let text: Option<String> = match (r, kind) {
                    (Some(r), Some(kind)) => {
                        let body = match r.body.as_deref() {
                            Some(b) => b,
                            None => return Self::binary_placeholder(Some(r), theme, typography, tx),
                        };
                        let formatted = if self.raw { body.to_string() } else { pretty_body(kind, body) };
                        let truncated = if r.truncated {
                            format!("\n… {} ({})", tx.tx("truncated", &[]), format_size(Some(r.size)))
                        } else {
                            String::new()
                        };
                        Some(format!("{formatted}{truncated}"))
                    }
                    (Some(r), None) => return Self::binary_placeholder(Some(r), theme, typography, tx),
                    (None, _) => Some(ex.entry.error.clone().unwrap_or_default()),
                };
                div()
                    .id("http-body")
                    .flex_1()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .role(gpui_kit::gpui::Role::GenericContainer)
                    .aria_label(tx.tx("Response body", &[]))
                    .px(px(spacing.two))
                    .children(text.unwrap_or_default().lines().map(|line| {
                        div().flex().flex_none().child(
                            Label::new(line.to_string())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.palette.fg_strong),
                        )
                    }))
                    .into_any_element()
            }
            ExchangeTab::Headers => div()
                .id("http-headers")
                .flex_1()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .children(r.map(|r| r.headers.iter()).unwrap_or_default().map(|(k, v)| {
                    div()
                        .id(gpui_kit::gpui::SharedString::from(format!("http-header-{k}")))
                        .flex()
                        .items_start()
                        .gap(px(spacing.one))
                        .px(px(spacing.two))
                        .h(px(ROW_HEIGHT))
                        .child(
                            Label::new(k.clone())
                                .flex_none()
                                .w(px(180.0))
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_muted()),
                        )
                        .child(
                            Label::new(v.clone()).flex_1().text_size(px(typography.fs_small)).text_color(theme.ink()),
                        )
                }))
                .into_any_element(),
            ExchangeTab::Request => {
                let mut text = format!("{} {}\n", ex.request.method, ex.request.url);
                for (k, v) in &ex.request.headers {
                    text.push_str(&format!("{k}: {v}\n"));
                }
                if let Some(body) = &ex.request.body
                    && let Ok(text_body) = String::from_utf8(body.to_bytes())
                {
                    text.push('\n');
                    text.push_str(&text_body);
                }

                div()
                    .id("http-request")
                    .flex_1()
                    .flex_col()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(spacing.two))
                    .children(text.lines().map(|line| {
                        div().flex().flex_none().child(
                            Label::new(line.to_string())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.palette.fg_strong),
                        )
                    }))
                    .into_any_element()
            }
        };

        div()
            .id("http-exchange")
            .flex_1()
            .flex_col()
            .min_h_0()
            .child(status_line)
            .children(redirect_block)
            .child(tab_bar)
            .child(body)
            .into_any_element()
    }
}

impl HttpClientPane {
    /// EmptyState "Binary response" (HttpClientView.tsx:227): a body with
    /// no text form.
    fn binary_placeholder(
        r: Option<&ide_http::HttpResponse>,
        theme: &IslandsTheme,
        typography: &crate::theme::Typography,
        tx: &ide_gpui::platform::i18n::TextCatalogs,
    ) -> gpui_kit::gpui::AnyElement {
        div()
            .id("http-binary")
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(IslandsTheme::SPACING.one))
            .child(
                Label::new(tx.tx("Binary response", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            )
            .child(
                Label::new(format!(
                    "{}, {}",
                    r.and_then(|r| r.content_type.clone()).unwrap_or_else(|| tx.tx("unknown type", &[]).to_string()),
                    format_size(r.map(|r| r.size))
                ))
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
            )
            .into_any_element()
    }
}

/// One toolbar IconButton (HttpClientHeaderActions), the ports pane's
/// action_button shape.
#[allow(clippy::too_many_arguments)]
fn header_button(
    id: &'static str,
    glyph: &'static [u8],
    aria: &str,
    enabled: bool,
    focus: &FocusHandle,
    theme: &IslandsTheme,
    handler: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let focus = focus.clone();
    let theme = theme.clone();
    let aria = aria.to_string();
    let key_handler = std::rc::Rc::new(handler);
    div()
        .id(id)
        .role(gpui_kit::gpui::Role::Button)
        .tab_index(0)
        .track_focus(&focus)
        .aria_label(aria)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(IslandsTheme::RADIUS.small))
        .when(!enabled, |s| s.opacity(0.5))
        .when(enabled, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        .on_click({
            let key_handler = key_handler.clone();
            move |_: &ClickEvent, _window, cx| {
                if enabled {
                    key_handler(cx);
                }
            }
        })
        .on_key_down({
            let key_handler = key_handler.clone();
            move |event: &gpui_kit::KeyDownEvent, _window, cx| {
                if enabled && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    key_handler(cx);
                }
            }
        })
        .child(gpui_kit::component::Icon::default().data(glyph).size(px(16.0)).text_color(theme.ink_muted()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_kind_from_content_type_and_shape() {
        assert_eq!(body_kind(Some("application/json"), "{}"), BodyKind::Json);
        assert_eq!(body_kind(Some("text/html"), "<p>"), BodyKind::Html);
        assert_eq!(body_kind(Some("application/xml"), "<a/>"), BodyKind::Xml);
        assert_eq!(body_kind(None, "{\"a\":1}"), BodyKind::Json);
        assert_eq!(body_kind(None, "{not json"), BodyKind::Text);
        assert_eq!(body_kind(None, "<!doctype html><html>"), BodyKind::Html);
        assert_eq!(body_kind(None, "<?xml version=\"1.0\"?>"), BodyKind::Xml);
        assert_eq!(body_kind(None, "<a b=\"1\"/>"), BodyKind::Xml);
        assert_eq!(body_kind(None, "plain text"), BodyKind::Text);
        assert_eq!(body_kind(None, "1 < 2"), BodyKind::Text);
    }

    #[test]
    fn pretty_json_keeps_shape() {
        assert_eq!(pretty_json("{\"a\":1}"), "{\n  \"a\": 1\n}");
        assert_eq!(pretty_json("not json"), "not json");
    }

    #[test]
    fn pretty_markup_indents_and_keeps_short_elements() {
        let xml = "<a><b>text</b></a>";
        assert_eq!(pretty_markup(xml, false), "<a>\n  <b>text</b>\n</a>");
        let html = "<html><body><p>hi</p></body></html>";
        assert_eq!(pretty_markup(html, true), "<html>\n  <body>\n    <p>hi</p>\n  </body>\n</html>");
        // Void element stays inline.
        assert_eq!(pretty_markup("<div><br></div>", true), "<div>\n  <br>\n</div>");
    }

    #[test]
    fn sizes_and_times_format() {
        assert_eq!(format_size(Some(286.0)), "286 B");
        assert_eq!(format_size(Some(1740.0)), "1.7 KB");
        assert_eq!(format_size(Some(3.0 * 1024.0 * 1024.0)), "3.0 MB");
        assert_eq!(format_size(None), "0 B");
        assert_eq!(format_ms(Some(286.0)), "286 ms");
        assert_eq!(format_ms(Some(2500.0)), "2.50 s");
    }

    #[test]
    fn time_formats_like_a_clock() {
        assert_eq!(format_time(Some(3661000.0)), "01:01:01");
    }
}
