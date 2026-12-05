//! Hover docs, the port of `src/editor/lsp/hover.ts` in the React reference.
//! The host op does the real lookup (`ide_host::ops::lsp::lsp_hover`); this
//! slice only feeds the kit editor: `present_hover` shows the kit popover
//! (gpui-base input/editor/lsp/overlay.rs:98), an empty answer clears it so
//! no fake content appears, hover.ts never invents docs either.
//!
//! Mouse hover rides the same provider: the kit editor pipes every mousemove
//! into `handle_mouse_move` (gpui-base input/base/state.rs:3039, kind.rs
//! `on_mouse_move`) which asks this provider after a built-in 150ms rest
//! (lsp/hover.rs:55, each move replaces the pending task), keeps the popover
//! while the pointer stays in the symbol, clears it on mouse leave, alt and
//! editing — the same trigger/delay/dismiss semantics hover.ts builds from
//! `hoverTooltip(hoverSource, { hoverTime, hideOnChange: true })` (hover.ts:275).
//! Reference deltas, unreachable without forking the kit (no public knob):
//! hoverTime is `max(100, quickDocDelay = 500)` ms in the reference
//! (editorSettings.ts:246) vs the kit's fixed 150, and the reference's
//! `quickDocOnHover` preference has no kit-side gate.

use anyhow::Result;
use gpui_kit::component::input::{HoverProvider, Rope, RopeExt};
use gpui_kit::{App, AsyncApp, Task, Window};
use ide_core::{DocId, IdeResult, Pos, RequestId};
use ide_gpui::platform::window::WindowRegistry;
use ide_lsp::types::Hover;
use lsp_types::Position as LspPosition;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use tokio::runtime::Handle;

/// Plain fields only: the Arc host handle and ids ride along into the
/// provider, nothing borrowed escapes the pane.
struct HoverContext {
    host: Arc<ide_host::Host>,
    runtime: Handle,
    doc: DocId,
}

// Rc<dyn HoverProvider> is what the kit's Lsp config stores; the Arc host
// handle rides inside, shared across panes is fine.
impl Clone for HoverContext {
    fn clone(&self) -> Self {
        Self { host: self.host.clone(), runtime: self.runtime.clone(), doc: self.doc }
    }
}

/// The pure half of the answer: the host's ide-lsp Hover reduced to what the
/// kit popover needs. None means no content and no popover, hover.ts's
/// `if (!hover) return null`.
pub fn kit_hover(hover: &Hover) -> Option<lsp_types::Hover> {
    if hover.contents.value.trim().is_empty() {
        return None;
    }
    let contents = match hover.contents.kind.as_str() {
        // Same string marks plaintext; the kit popover only styles markdown.
        "plaintext" => lsp_types::HoverContents::Scalar(lsp_types::MarkedString::String(hover.contents.value.clone())),
        _ => lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: hover.contents.value.clone(),
        }),
    };
    let range = hover.range.map(|r| lsp_types::Range { start: to_lsp_pos(r.start), end: to_lsp_pos(r.end) });
    Some(lsp_types::Hover { contents, range })
}

fn to_lsp_pos(p: Pos) -> LspPosition {
    LspPosition::new(p.line, p.col)
}

/// Byte range of the word at `offset` (0-based byte offset, the kit's Rope
/// semantics); the kit's show_hover anchors its own popover and only consults
/// this range when the server sent none (hover.range wins).
pub fn word_range(text: &Rope, offset: usize) -> Range<usize> {
    text.word_range(offset).unwrap_or(offset..offset)
}

/// The pure command behind the provider: one lsp_hover call, no runtime hop
/// of its own so it unit-tests against the test host. Callers without the
/// host runtime's context (the GPUI executor threads) hop through the
/// provider's `Handle` instead, same reason request_save does.
pub async fn hover_at(host: &ide_host::Host, doc: DocId, request: RequestId, pos: Pos) -> IdeResult<Option<Hover>> {
    ide_host::ops::lsp::lsp_hover(host, WindowRegistry::MAIN, request, doc, pos).await
}

/// The provider wired into the kit editor's `Lsp` config (`lsp_mut`), the
/// counterpart of hover.ts's requestHover over the Tauri IPC. One per pane,
/// cloned into the editor at load; reads only Rc handles and Copy ids.
pub struct HostHoverProvider {
    ctx: HoverContext,
}

impl HostHoverProvider {
    pub fn new(host: Arc<ide_host::Host>, runtime: Handle, doc: DocId) -> Rc<Self> {
        Rc::new(Self { ctx: HoverContext { host, runtime, doc } })
    }
}

impl HoverProvider for HostHoverProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<lsp_types::Hover>>> {
        let pos = text.offset_to_position(offset);
        let host = self.ctx.host.clone();
        let runtime = self.ctx.runtime.clone();
        let doc = self.ctx.doc;
        cx.spawn(async move |_cx: &mut AsyncApp| {
            // Ask the host like hover.ts requestHover. The op's blocking work
            // needs the host runtime's context (GPUI executor threads have
            // none), so the call hops through the handle first; the request id
            // is process-unique so the host can cancel the previous hover.
            let request = RequestId::next();
            let pos = Pos::new(pos.line, pos.character);
            let answer = runtime
                .spawn(async move { hover_at(&host, doc, request, pos).await })
                .await
                .map_err(|e| anyhow::anyhow!(e.to_string()))?
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            // Empty markup means no popover, never invented content. The kit
            // clears its popover for a None answer on its own.
            Ok(answer.as_ref().and_then(kit_hover))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::Range as IRange;
    use ide_lsp::types::Markup;

    fn markup(kind: &str, value: &str) -> Markup {
        Markup { kind: kind.to_string(), value: value.to_string() }
    }

    #[test]
    fn empty_markup_is_no_popover() {
        // hover.ts: no hover, no tooltip. Whitespace-only counts as empty.
        let blank = Hover { contents: markup("markdown", "  \n"), range: None };
        assert!(kit_hover(&blank).is_none());
    }

    #[test]
    fn markdown_hover_keeps_value_and_range() {
        let hover = Hover {
            contents: markup("markdown", "fn foo(x: u32)"),
            range: Some(IRange::new(Pos::new(1, 2), Pos::new(1, 5))),
        };
        let kit = kit_hover(&hover).unwrap();
        match &kit.contents {
            lsp_types::HoverContents::Markup(m) => {
                assert_eq!(m.kind, lsp_types::MarkupKind::Markdown);
                assert_eq!(m.value, "fn foo(x: u32)");
            }
            other => panic!("markdown hover mapped to {other:?}"),
        }
        let range = kit.range.unwrap();
        assert_eq!(range.start, LspPosition::new(1, 2));
        assert_eq!(range.end, LspPosition::new(1, 5));
    }

    #[test]
    fn plaintext_hover_maps_to_the_scalar_form() {
        let hover = Hover { contents: markup("plaintext", "just text"), range: None };
        let kit = kit_hover(&hover).unwrap();
        match kit.contents {
            lsp_types::HoverContents::Scalar(lsp_types::MarkedString::String(s)) => {
                assert_eq!(s, "just text");
            }
            other => panic!("plaintext hover mapped to {other:?}"),
        }
        assert!(kit.range.is_none());
    }

    #[test]
    fn word_range_at_a_middle_offset_covers_the_word() {
        let rope = Rope::from_str("let value = 1;\n");
        // 'value' spans bytes 4..9; the caret inside it picks the whole word.
        assert_eq!(word_range(&rope, 6), 4..9);
    }

    #[test]
    fn word_range_outside_any_word_is_a_point() {
        let rope = Rope::from_str("    \n");
        // Whitespace: no word; the range collapses to the offset, the kit's
        // own show_hover does the same for its anchor.
        assert_eq!(word_range(&rope, 2), 2..2);
    }
}
