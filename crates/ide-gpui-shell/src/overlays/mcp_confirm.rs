//! The MCP tool-confirmation dialog, the shell port of the reference's
//! `McpConfirmHost` (src/features/mcp/ConfirmDialog.tsx:7): the oldest
//! pending confirm request of the backend's `mcpRequest` queue as a
//! modal. The queue is the shell's (requests.ts's `useMcpConfirms`):
//! `IdeEvent::McpRequest` (tag "mcpRequest") enqueues, `McpRequestClosed`
//! (tag "mcpRequestClosed") drops, answers go back through
//! `mcp_respond` (ide-host mcp/service.rs:321).
//!
//! Only the Confirm variant renders here, like the TS host (the other
//! McpUiRequest kinds route to the run/debug/editor surfaces; requests.ts
//! :42-140). A background project's request names its project and leaves
//! focus where it is (ConfirmDialog.tsx:18-22).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, px,
};
use ide_core::event::McpUiRequest;
use ide_gpui::platform::i18n;

/// One pending confirm request (`Confirm`, requests.ts:8).
#[derive(Clone, Debug, PartialEq)]
pub struct McpConfirm {
    pub id: u32,
    pub client: String,
    pub tool: String,
    pub subject: String,
    pub project: String,
    pub detail: Option<String>,
    pub background: bool,
}

/// The confirm queue the shell owns (requests.ts's `useMcpConfirms`):
/// requests wait in order, the head is what the dialog shows.
#[derive(Default)]
pub struct McpConfirmQueue {
    requests: Vec<McpConfirm>,
}

impl McpConfirmQueue {
    pub fn enqueue(&mut self, request: McpConfirm) {
        if !self.requests.iter().any(|r| r.id == request.id) {
            self.requests.push(request);
        }
    }

    pub fn drop_request(&mut self, id: u32) {
        self.requests.retain(|r| r.id != id);
    }

    pub fn head(&self) -> Option<&McpConfirm> {
        self.requests.first()
    }

    pub fn len(&self) -> usize {
        self.requests.len()
    }

    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }

    /// The window's own requests only (`denyAll`, requests.ts:36): a
    /// background project's requests are dropped unanswered so the host
    /// shows them in another window once this one stops being ready.
    pub fn own_ids(&self) -> Vec<u32> {
        self.requests.iter().filter(|r| !r.background).map(|r| r.id).collect()
    }
}

/// How the dialog tells the shell an answer was given; the shell routes
/// it through `mcp_respond` and drops the request from the queue.
#[derive(Clone, Debug, PartialEq)]
pub enum McpConfirmEvent {
    Answered { id: u32, allow: bool },
}

impl McpConfirm {
    /// The Confirm variant of a McpUiRequest, with the event's id.
    pub fn from_request(id: u32, request: &McpUiRequest) -> Option<Self> {
        let McpUiRequest::Confirm { client, tool, subject, project, detail, background } = request else {
            return None;
        };
        Some(Self {
            id,
            client: client.clone(),
            tool: tool.clone(),
            subject: subject.clone(),
            project: project.clone(),
            detail: detail.clone(),
            background: *background,
        })
    }

    /// The dialog title (ConfirmDialog.tsx:23), shown through the
    /// "{0} wants to run {1}" catalog key.
    pub fn title_key(&self) -> &str {
        "{0} wants to run {1}"
    }
}

const PANEL_WIDTH: f32 = 480.0;
const BUTTON_HEIGHT: f32 = 26.0;

/// The rendered dialog over one request. The shell re-creates it when the
/// queue head changes (the TS `key` remount per background request).
pub struct McpConfirmDialog {
    request: McpConfirm,
    waiting: usize,
    focus_handle: FocusHandle,
    deny_focus_handle: FocusHandle,
}

impl EventEmitter<McpConfirmEvent> for McpConfirmDialog {}

impl McpConfirmDialog {
    pub fn new(request: McpConfirm, waiting: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { request, waiting, focus_handle: cx.focus_handle(), deny_focus_handle: tabbable(cx) }
    }

    /// The Deny button starts focused (ConfirmDialog.tsx:31 autoFocus);
    /// a background project's request leaves focus where it is
    /// (`takesFocus={!background}`).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.request.background {
            return;
        }
        let deny = self.deny_focus_handle.clone();
        window.focus(&deny, cx);
    }

    fn answer(&mut self, allow: bool, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(McpConfirmEvent::Answered { id: self.request.id, allow });
    }

    fn button(
        &self,
        id: &'static str,
        label: &str,
        accent: bool,
        focus: &FocusHandle,
        allow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let focus = focus.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(IslandsTheme::SPACING.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .when(accent, |s| s.bg(theme.accent()).text_color(theme.palette.fg_on_accent))
            .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
            .hover(|s| if accent { s.opacity(0.9) } else { s.bg(theme.palette.bg_stripe_hover) })
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| this.answer(allow, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _window, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    this.answer(allow, cx);
                }
            }))
            .child(Label::new(label))
            .into_any_element()
    }
}

impl Render for McpConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let title = tx
            .tx("{0} wants to run {1}", &[("0", self.request.client.as_str()), ("1", self.request.subject.as_str())])
            .to_string();
        let text = |s: &str| {
            Label::new(s).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(theme.ink())
        };

        let mut body = div().id("mcp-confirm-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two));
        if self.request.background {
            let name = std::path::Path::new(&self.request.project)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| self.request.project.clone());
            body = body
                .child(
                    div().id("mcp-confirm-bg-name").child(
                        text(&tx.tx("Background project {0}", &[("0", name.as_str())]).to_string())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(div().id("mcp-confirm-bg-path").child(text(&self.request.project)));
        } else {
            body = body.child(
                div()
                    .id("mcp-confirm-project")
                    .child(text(&tx.tx("Project: {0}", &[("0", self.request.project.as_str())]).to_string())),
            );
        }
        body = body.child(
            div()
                .id("mcp-confirm-tool")
                .child(text(&tx.tx("Tool: {0}", &[("0", self.request.tool.as_str())]).to_string())),
        );
        if let Some(detail) = self.request.detail.clone() {
            body = body.child(
                div()
                    .id("mcp-confirm-detail")
                    .max_h(px(200.0))
                    .overflow_y_scroll()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.palette.bg_tree_hover)
                    .p(px(spacing.two))
                    .child(text(&detail)),
            );
        }

        let allow_label = tx.tx("Allow", &[]).to_string();
        let deny_label = tx.tx("Deny", &[]).to_string();
        let deny_focus = self.deny_focus_handle.clone();
        let mut footer = div()
            .id("mcp-confirm-footer")
            .flex()
            .items_center()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline());
        if self.waiting > 0 {
            footer = footer.child(
                div()
                    .id("mcp-confirm-waiting")
                    .mr_auto()
                    .child(text(&tx.tx("{0} more waiting", &[("0", &self.waiting.to_string())]).to_string())),
            );
        }
        footer = footer
            .child(self.button("mcp-confirm-deny", &deny_label, false, &deny_focus, false, cx))
            .child(self.button("mcp-confirm-allow", &allow_label, true, &tabbable(cx), true, cx));

        let panel = div()
            .id("mcp-confirm-panel")
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .bg(theme.island())
            .border_1()
            .border_color(theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden()
            .shadow_lg()
            .child(
                div()
                    .id("mcp-confirm-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(text(&title)),
            )
            .child(body)
            .child(footer);

        div()
            .id("mcp-confirm-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    // Escape denies (the TS onClose is deny).
                    this.answer(false, cx);
                }
            }))
            .when(self.request.background, |s| s.bg(theme.frame().opacity(0.35)))
            .when(!self.request.background, |s| s.bg(theme.frame().opacity(0.5)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_dedupes_and_drops() {
        let mut queue = McpConfirmQueue::default();
        let request = McpConfirm {
            id: 1,
            client: "claude".into(),
            tool: "bash".into(),
            subject: "rm -rf build".into(),
            project: "/tmp/proj".into(),
            detail: None,
            background: false,
        };
        queue.enqueue(request.clone());
        queue.enqueue(request.clone());
        assert_eq!(queue.len(), 1);
        let bg = McpConfirm { id: 2, background: true, ..request };
        queue.enqueue(bg);
        assert_eq!(queue.own_ids(), vec![1]);
        queue.drop_request(1);
        assert_eq!(queue.own_ids(), Vec::<u32>::new());
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn confirm_variant_maps_only_confirms() {
        let confirm = McpUiRequest::Confirm {
            client: "claude".into(),
            tool: "bash".into(),
            subject: "run tests".into(),
            project: "/p".into(),
            detail: Some("cargo test".into()),
            background: false,
        };
        let mapped = McpConfirm::from_request(7, &confirm).unwrap();
        assert_eq!(mapped.id, 7);
        assert_eq!(mapped.title_key(), "{0} wants to run {1}");
        let open = McpUiRequest::OpenFile { path: "/p/x.rs".into(), line: None, column: None };
        assert!(McpConfirm::from_request(8, &open).is_none());
    }
}
