//! IDEA's Create / Enable / Disable exception breakpoint intention
//! (ControlExceptionBreakpointIntentionAction, exceptionBreakpointIntention.ts):
//! a row in the ⌥↵ intentions menu on a Java exception class reference,
//! declaration or throw. The language server names the class
//! (`lsp_exception_class_at`); the breakpoint is one of the Java Exception
//! Breakpoints, never removed here - the row only creates one or flips its
//! `enabled`.
//!
//! Division of labor with the kit, the same seams code_actions.rs uses:
//! `code_actions` is the asyncIntentionProviders arm, `perform_code_action`
//! runs the accepted row. The provider holds the shell's debugger store Arc
//! (the pane's copy) so the store write lands where the dialog's class rows
//! put it, and the accepted row emits EditorPaneEvent::ExceptionClassChanged
//! off the pane; main.rs's arm answers with `sync_debug_classes` and the
//! breakpoints dialog refresh.
//!
//! Declared gaps vs exceptionBreakpointIntention.ts:
//! - `whenSynced` (:35) has no port equivalent; the host op only waits for
//!   edits already on their way, so the position read off the kit rope is
//!   the synced text's position in practice.
//! - the abort race (:46-58) has no abortable kit task; a re-ask cancels the
//!   previous request id (`cancel_stale`), the same stop the TS signal gives.
//! - `icon: "breakpoint-exception"` (:32) cannot ride: the kit menu paints
//!   only `action.title` (code_action_menu.rs:94).

use std::ops::Range as StdRange;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use gpui_kit::component::input::{CodeActionProvider, EditorState, Rope, RopeExt};
use gpui_kit::gpui::{App, Entity, SharedString, Task, Window};
use ide_core::{DocId, Pos};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::lsp_exception_class_at;
use lsp_types::{CodeAction, CodeActionKind};

use crate::debugger::DebuggerState;
use crate::debugger::special::ExceptionClassEntry;
use crate::editor::EditorPaneEvent;

/// The provider id reported to the kit. One provider per open document, the
/// same scheme as code_actions.rs's host provider.
fn provider_id(doc: DocId) -> SharedString {
    SharedString::from(format!("host-exception-breakpoint-{}", doc.0))
}

/// TS's firstNamed (exceptionBreakpointIntention.ts:17): the entry whose
/// class name, trimmed, equals the qualified name.
fn first_named<'a>(store: &'a DebuggerState, qualified_name: &str) -> Option<&'a ExceptionClassEntry> {
    store.special.classes().iter().find(|c| c.class_name.trim() == qualified_name)
}

/// The row's title: Create / Disable / Enable on the display name
/// (intentionFor, exceptionBreakpointIntention.ts:26-30).
pub fn intention_title(
    existing: Option<&ExceptionClassEntry>,
    name: &str,
    tx: impl Fn(&str, &[(&str, &str)]) -> String,
) -> String {
    let key = match existing {
        None => "Create exception breakpoint on {name}",
        Some(entry) if entry.enabled => "Disable exception breakpoint on {name}",
        Some(_) => "Enable exception breakpoint on {name}",
    };
    tx(key, &[("name", name)])
}

/// The row's effect (controlExceptionClass,
/// exceptionBreakpointIntention.ts:20-23): an existing entry flips `enabled`,
/// a missing one is created when asked to enable, never removed. Returns
/// `true` when the store changed.
pub fn control_exception_class(store: &mut DebuggerState, qualified_name: &str, enable: bool) -> bool {
    let Some(entry) = first_named(store, qualified_name) else {
        if enable {
            store.special.add_class(qualified_name);
        }
        return enable;
    };
    let (id, enabled) = (entry.id, entry.enabled);
    if enabled == enable {
        return false;
    }
    store.special.update_class(
        id,
        crate::debugger::special::ExceptionClassPatch { enabled: Some(enable), ..Default::default() },
    );
    true
}

/// One provider per open Java document, holding the host/runtime pair the
/// other providers hold plus the debugger store Arc and the pane, so the
/// accepted row can announce itself through the pane's event channel.
pub struct HostExceptionBreakpointProvider {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    store: Arc<Mutex<DebuggerState>>,
    pane: Entity<crate::editor::EditorPane>,
    /// The in-flight class lookup, cancelled when the menu re-asks (the TS
    /// abort arm's cancelRequest, exceptionBreakpointIntention.ts:51).
    request: Mutex<Option<ide_core::RequestId>>,
}

impl HostExceptionBreakpointProvider {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        store: Arc<Mutex<DebuggerState>>,
        pane: Entity<crate::editor::EditorPane>,
    ) -> Rc<Self> {
        Rc::new(Self { host, runtime, doc, store, pane, request: Mutex::new(None) })
    }

    /// Kit byte offset → ide `Pos` (0-based line, UTF-16 col), the
    /// coordinates `lsp_exception_class_at` expects (ops/lsp.rs:1730).
    /// TS asks at the selection head (exceptionBreakpointIntention.ts:39).
    fn pos(text: &Rope, offset: usize) -> Pos {
        let position = text.offset_to_position(offset);
        Pos::new(position.line, position.character)
    }

    /// Cancels a stale lookup before a new one starts.
    fn cancel_stale(&self) {
        if let Some(previous) = self.request.lock().ok().and_then(|mut r| r.take()) {
            self.host.cancel_request(previous);
        }
    }
}

impl Drop for HostExceptionBreakpointProvider {
    fn drop(&mut self) {
        self.cancel_stale();
    }
}

impl CodeActionProvider for HostExceptionBreakpointProvider {
    fn id(&self) -> SharedString {
        provider_id(self.doc)
    }

    fn code_actions(
        &self,
        state: Entity<EditorState>,
        range: StdRange<usize>,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<CodeAction>>> {
        self.cancel_stale();
        let host = self.host.clone();
        let doc = self.doc;
        let runtime = self.runtime.clone();
        let store = self.store.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let _ = self.request.lock().map(|mut r| *r = Some(request));
        // The position comes off the kit rope before leaving the app
        // context (code_actions.rs's read-before-spawn discipline).
        let text = state.read(cx).value().to_string();
        let pos = Self::pos(&Rope::from(text.as_str()), range.end);
        cx.spawn(async move |cx| {
            // No Java server, an untrusted project, a cancelled request: no
            // row (the catch-null arm, exceptionBreakpointIntention.ts:63).
            let found = runtime
                .spawn(async move { lsp_exception_class_at(&host, WindowRegistry::MAIN, request, doc, pos).await })
                .await
                .map_err(anyhow::Error::new)??;
            let Some(found) = found else { return Ok(Vec::new()) };
            let existing = store.lock().ok().and_then(|store| first_named(&store, &found.qualified_name).cloned());
            // The title text: TS's tx tags with the display name (:26-30),
            // read off the global catalog on the async context.
            let title = cx.read_global::<ide_gpui::platform::i18n::TextCatalogs, _>(|catalogs, _| {
                intention_title(existing.as_ref(), &found.display_name, |key, params| catalogs.tx(key, params))
            });
            let enable = existing.as_ref().map(|e| !e.enabled).unwrap_or(true);
            // The class and the decided enable flag ride in `data` (the TS
            // closure over `found`/`enable`, intentionFor's run); the kit
            // menu reads only the title (code_action_menu.rs:94).
            let data = serde_json::json!({
                "qualifiedName": found.qualified_name,
                "enable": enable,
            });
            Ok(vec![CodeAction {
                title,
                kind: Some(CodeActionKind::EMPTY),
                diagnostics: None,
                edit: None,
                command: None,
                is_preferred: None,
                disabled: None,
                data: Some(data),
            }])
        })
    }

    fn perform_code_action(
        &self,
        _state: Entity<EditorState>,
        action: CodeAction,
        _push_to_history: bool,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        let Ok(row) = serde_json::from_value::<ExceptionRow>(action.data.clone().unwrap_or_default()) else {
            return Task::ready(Ok(()));
        };
        let changed = self
            .store
            .lock()
            .map(|mut store| control_exception_class(&mut store, &row.qualified_name, row.enable))
            .unwrap_or(false);
        let pane = self.pane.clone();
        cx.spawn(async move |cx| {
            if changed {
                // The store write landed; the host sync and the dialog
                // refresh are the shell's, the same seam the dialog's class
                // rows flow through (main.rs's event arm).
                pane.update(cx, |_, cx| cx.emit(EditorPaneEvent::ExceptionClassChanged));
            }
            Ok(())
        })
    }
}

/// The row's round-trip payload: the class the server named plus the enable
/// decision made when the row was offered.
#[derive(serde::Deserialize)]
struct ExceptionRow {
    #[serde(rename = "qualifiedName")]
    qualified_name: String,
    enable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `{name}` substitution without a catalog: the same fill format_message
    /// (i18n.rs:242) does, inlined because that helper is private.
    fn plain_tx(text: &str, params: &[(&str, &str)]) -> String {
        let mut out = text.to_string();
        for (key, value) in params {
            out = out.replace(&format!("{{{key}}}"), value);
        }
        out
    }

    fn title_for(store: &DebuggerState, qualified: &str) -> String {
        intention_title(first_named(store, qualified), "Failure", plain_tx)
    }

    #[test]
    fn title_picks_create_disable_or_enable() {
        let mut store = DebuggerState::new();
        assert_eq!(title_for(&store, "app.Failure"), "Create exception breakpoint on Failure");
        store.special.add_class("app.Failure");
        assert_eq!(title_for(&store, "app.Failure"), "Disable exception breakpoint on Failure");
        let id = store.special.classes()[0].id;
        store.special.update_class(
            id,
            crate::debugger::special::ExceptionClassPatch { enabled: Some(false), ..Default::default() },
        );
        assert_eq!(title_for(&store, "app.Failure"), "Enable exception breakpoint on Failure");
    }

    #[test]
    fn control_creates_enables_and_never_removes() {
        let mut store = DebuggerState::new();
        assert!(control_exception_class(&mut store, "app.Failure", true));
        assert_eq!(store.special.classes().len(), 1);
        // A disable ask without an entry does nothing (:22-23's else-if).
        assert!(!control_exception_class(&mut store, "app.Other", false));
        assert!(control_exception_class(&mut store, "app.Failure", false));
        assert_eq!(store.special.classes().len(), 1);
        assert!(!store.special.classes()[0].enabled);
        assert!(control_exception_class(&mut store, "app.Failure", true));
        assert!(store.special.classes()[0].enabled);
    }

    #[test]
    fn first_named_trims_the_class_name() {
        let mut store = DebuggerState::new();
        store.special.add_class(" app.Failure ");
        assert!(first_named(&store, "app.Failure").is_some());
    }
}
