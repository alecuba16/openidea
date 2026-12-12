//! LSP code actions in the editor pane: the ⌥↵ intentions popup. Reference
//! UI behavior: lsp/intentions.ts (alt+enter asks the server for actions at
//! the caret's range, quick fixes first, preferred in bold, esc closes;
//! applying resolves, applies the edit, then runs the follow-up command).
//!
//! Division of labor with the kit (gpui-base 0.12,
//! `input/editor/lsp/code_actions.rs:8-37`):
//! - the kit's `ToggleCodeActions` action fires `handle_code_action_trigger`
//!   (code_actions.rs:41-106): it calls every provider's `code_actions`,
//!   wraps each answer in a `CodeActionItem { provider_id, action }`, and
//!   paints the `CodeActionMenu` overlay itself (state in
//!   `CodeActionMenuState.open/items`, overlay.rs:25-33); an empty answer
//!   means no popup (code_actions.rs:90-97), which is also the no-server
//!   case — the host op answers Ok(empty) then;
//! - accepting a menu row routes back through
//!   `EditorState::perform_code_action` to OUR `perform_code_action`, by
//!   `provider_id` (code_actions.rs:115-139);
//! - the kit never applies edits itself for provider-driven items: its
//!   `perform_code_action` only calls the provider (code_actions.rs:129),
//!   so the lsp-side action carries `edit: None` and the host stays the
//!   single writer — `lsp_apply_code_action` resolves and applies through
//!   the documents store (ops/lsp.rs:1429), and we refresh the kit buffer
//!   from the returned snapshot;
//! - host-only fields (`server`, `disabled_reason`, the server's resolve
//!   `data`) ride through the round-trip inside the lsp action's `data`:
//!   the kit never reads that field (code_actions.rs, code_action_menu.rs),
//!   and `perform_code_action` hands the whole action back to us.
//!
//! The kit binds cmd-./ctrl-. to `ToggleCodeActions` itself (base state.rs:335);
//! the port's alt+enter routes through the ActionSpec registry
//! (`code.showIntentions`) and dispatches the same kit action — the
//! registration and key hookpoint specs live in the chunk report.

use std::ops::Range as StdRange;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use gpui_kit::component::input::{CodeActionProvider, EditorState, Rope, RopeExt};
use gpui_kit::gpui::{App, Entity, SharedString, Task, Window};
use ide_core::{DocId, Pos, Range};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::{lsp_apply_code_action, lsp_code_actions};
use ide_lsp::types::{CodeAction as HostAction, Command as HostCommand};
use lsp_types::{
    CodeAction, CodeActionDisabled, CodeActionKind, Command as LspCommand, Diagnostic as LspDiagnostic,
    DiagnosticSeverity, DiagnosticTag, NumberOrString, Position, Range as LspRange,
};
use serde_json::json;

/// The provider id reported to the kit. One provider per open document, so
/// the doc alone identifies it; the string only has to round-trip through
/// `CodeActionItem.provider_id`.
fn provider_id(doc: DocId) -> SharedString {
    SharedString::from(format!("host-code-actions-{}", doc.0))
}

/// The kind the host carries as a free string ("quickfix",
/// "refactor.extract", "source.organizeImports"): passed through to the
/// lsp-types newtype verbatim. An empty string means None (the host's
/// optional-kind case).
fn to_lsp_kind(kind: &str) -> Option<CodeActionKind> {
    if kind.is_empty() { None } else { Some(CodeActionKind::from(kind.to_string())) }
}

/// ide `Range` (0-based, UTF-16) → `lsp_types::Range`. Same coordinates
/// (`ide-core::text`).
pub fn to_lsp_range(range: &Range) -> LspRange {
    LspRange::new(to_lsp_position(&range.start), to_lsp_position(&range.end))
}

/// generate.ts isGenerateAction: kind `source.addTest`, or the title's
/// GENERATE_TITLE patterns (generate|implement|override|declare missing
/// methods|declare implicit copy/move|add test for/methods to ..
/// implement/missing/derive/impl/getter/setter/constructor|create
/// constructor/getter/setter), case-insensitive. A hand-rolled prefix
/// scan, no regex dependency for six anchored alternatives.
pub fn is_generate_action(action: &ide_lsp::types::CodeAction) -> bool {
    if action.kind.as_deref() == Some("source.addTest") {
        return true;
    }
    let title = action.title.to_ascii_lowercase();
    let starts = title.trim_start();
    if ["generate", "implement", "override"].iter().any(|p| starts.starts_with(p)) {
        return true;
    }
    starts.starts_with("declare missing methods")
        || starts.starts_with("declare implicit copy")
        || starts.starts_with("declare implicit move")
        || starts.starts_with("add test for")
        || starts.starts_with("add methods to ")
        || starts.starts_with("add missing")
        || starts.starts_with("add derive")
        || starts.starts_with("add impl")
        || starts.starts_with("add getter")
        || starts.starts_with("add setter")
        || starts.starts_with("add constructor")
        || starts.starts_with("create constructor")
        || starts.starts_with("create getter")
        || starts.starts_with("create setter")
        || title.contains("methods to ") && title.contains(" implement")
}

fn to_lsp_position(pos: &Pos) -> Position {
    Position::new(pos.line, pos.col)
}

/// Host action → the kit's `lsp_types::CodeAction`. Pure, unit-tested below.
///
/// `data` is the round-trip channel: the wrapper object carries the host
/// `server` id and `disabled_reason` (the kit has no fields for either) and
/// nests the server's own resolve `data` under `serverData`, so the apply
/// path can restore all three. The kit's menu paints only `title`
/// (code_action_menu.rs:94) and reads nothing else of the action, so the
/// wrapper costs nothing on the display side.
pub fn to_lsp_action(action: &HostAction) -> CodeAction {
    let data = json!({
        "server": action.server.0,
        "disabledReason": action.disabled_reason,
        "serverData": action.data,
    });
    CodeAction {
        title: action.title.clone(),
        kind: action.kind.as_deref().and_then(to_lsp_kind),
        diagnostics: Some(action.diagnostics.iter().map(to_lsp_diagnostic).collect()),
        // The host applies its own edit (lsp_apply_code_action -> documents
        // store); the kit's menu never applies edits for provider items.
        edit: None,
        command: action.command.as_ref().map(|c| LspCommand {
            title: c.title.clone(),
            command: c.command.clone(),
            arguments: Some(c.arguments.clone()),
        }),
        is_preferred: action.is_preferred.then_some(true),
        disabled: action.disabled_reason.as_ref().map(|reason| CodeActionDisabled { reason: reason.clone() }),
        data: Some(data),
    }
}

/// Host `Diagnostic` → `lsp_types::Diagnostic`, the subset the lsp type can
/// express: range, severity, message, source, code, unnecessary/deprecated
/// tags. The host's `server` field (which server reported it) has no lsp
/// counterpart and drops here.
fn to_lsp_diagnostic(d: &ide_core::Diagnostic) -> LspDiagnostic {
    let severity = match d.severity {
        ide_core::Severity::Error => DiagnosticSeverity::ERROR,
        ide_core::Severity::Warning => DiagnosticSeverity::WARNING,
        ide_core::Severity::Info => DiagnosticSeverity::INFORMATION,
        ide_core::Severity::Hint => DiagnosticSeverity::HINT,
    };
    let mut tags = Vec::new();
    if d.unnecessary {
        tags.push(DiagnosticTag::UNNECESSARY);
    }
    if d.deprecated {
        tags.push(DiagnosticTag::DEPRECATED);
    }
    LspDiagnostic {
        range: to_lsp_range(&d.range),
        severity: Some(severity),
        code: d.code.clone().map(NumberOrString::String),
        code_description: None,
        source: d.source.clone(),
        message: d.message.clone(),
        related_information: None,
        tags: (!tags.is_empty()).then_some(tags),
        data: None,
    }
}

/// The kit's action back to the host shape the apply ops take. Pure,
/// unit-tested below. The inverse of [`to_lsp_action`]'s channel: the
/// `server` id and `disabled_reason` come out of the `data` wrapper, and
/// the nested `serverData` becomes the host `data` that
/// `lsp_apply_code_action`/`resolve_action` use for codeAction/resolve.
pub fn to_host_action(action: &CodeAction) -> HostAction {
    let mut server = 0u32;
    let mut disabled_reason = None;
    let mut data = None;
    if let Some(value) = &action.data {
        server = value.get("server").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        disabled_reason = value
            .get("disabledReason")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        data = value.get("serverData").cloned().filter(|v| !v.is_null());
    }
    let disabled_reason = disabled_reason.or_else(|| action.disabled.as_ref().map(|d| d.reason.clone()));
    HostAction {
        title: action.title.clone(),
        diagnostics: Vec::new(),
        original_diagnostics: None,
        kind: action.kind.as_ref().map(|k| k.as_str().to_string()),
        is_preferred: action.is_preferred.unwrap_or(false),
        disabled_reason,
        // The host op resolves the edit itself when needed (ops/lsp.rs:1434);
        // the kit item never carried one.
        edit: None,
        command: action.command.as_ref().map(|c| HostCommand {
            title: c.title.clone(),
            command: c.command.clone(),
            arguments: c.arguments.clone().unwrap_or_default(),
        }),
        data,
        server: ide_core::ServerId(server),
    }
}

/// One host-driven provider per open document. Holds its own Arc<Host> and
/// runtime handle so the ops run with the host runtime's context, the same
/// pattern as HostCompletionProvider (completion.rs:54) and request_save.
pub struct HostCodeActionProvider {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
}

impl HostCodeActionProvider {
    pub fn new(host: Arc<ide_host::Host>, runtime: tokio::runtime::Handle, doc: DocId) -> Rc<Self> {
        Rc::new(Self { host, runtime, doc })
    }

    /// Kit byte offsets → ide `Range` (0-based, UTF-16), the coordinates
    /// `lsp_code_actions` expects (ops/lsp.rs:1156). A collapsed range is
    /// the caret case: the kit passes `selected_range()`
    /// (code_actions.rs:45), and intentions.ts does the same
    /// (offsetsToRange on the selection, fetchActions).
    fn range(text: &Rope, range: StdRange<usize>) -> Range {
        let start = text.offset_to_position(range.start);
        let end = text.offset_to_position(range.end);
        Range::new(Pos::new(start.line, start.character), Pos::new(end.line, end.character))
    }
}

impl CodeActionProvider for HostCodeActionProvider {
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
        let host = self.host.clone();
        let doc = self.doc;
        let runtime = self.runtime.clone();
        // Read the rope before leaving the app context: the conversion needs
        // it, and the host spawn below owns only Send data. `value()` gives
        // the whole text as a SharedString; `Rope::from` re-roots it for
        // the offset conversion (the same conversion completion.rs:68-71
        // runs per request).
        let text = state.read(cx).value().to_string();
        let range = Self::range(&Rope::from(text.as_str()), range);
        cx.spawn(async move |_| {
            // The op must run on the host runtime: host.blocking needs the
            // host runtime's context, GPUI executor threads have none
            // (completion.rs:95). The GPUI-side Task only awaits the join.
            let actions = runtime
                .spawn(async move { lsp_code_actions(&host, WindowRegistry::MAIN, doc, range, Vec::new()).await })
                .await
                .map_err(anyhow::Error::new)?
                .map_err(anyhow::Error::new)?;
            Ok(actions.iter().map(to_lsp_action).collect())
        })
    }

    fn perform_code_action(
        &self,
        state: Entity<EditorState>,
        action: CodeAction,
        push_to_history: bool,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<()>> {
        let host = self.host.clone();
        let host_2 = self.host.clone();
        let doc = self.doc;
        let runtime = self.runtime.clone();
        let action = to_host_action(&action);
        // The kit passes push_to_history=true from the menu accept
        // (code_actions.rs:135). The kit applies no edit for our items (the
        // host is the single writer), so its undo manager never sees this
        // action; the buffer refresh below carries the applied action into
        // the kit's undo stack through `replace`'s Atomic edit intent
        // (state.rs:1436-1444), which is the same user-visible outcome:
        // one ⌘Z undoes the applied action.
        let _ = push_to_history;
        let window_handle = _window.window_handle();
        cx.spawn(async move |cx| {
            // lsp_apply_code_action resolves (codeAction/resolve), applies
            // the workspace edit through the documents store, then runs the
            // command (ops/lsp.rs:1429-1458). A disabled action answers
            // Err(reason) and the menu stays open — the user picked a row the
            // server marked unavailable.
            runtime
                .spawn(async move { lsp_apply_code_action(&host, WindowRegistry::MAIN, doc, action).await })
                .await
                .map_err(anyhow::Error::new)??;
            // The edit landed host-side; the kit buffer must catch up or the
            // next keystroke converts against a stale base. The pane's own
            // edits flow the other way through InputEditsEvent, so only an
            // out-of-band apply needs this refresh.
            let snapshot = runtime
                .spawn(async move { ide_host::ops::doc::doc_snapshot(&host_2, WindowRegistry::MAIN, doc).await })
                .await
                .map_err(anyhow::Error::new)??;
            // AsyncApp cannot reach the editor's window (update_in needs a
            // VisualContext); the captured window handle routes the refresh
            // back through its window, where `replace` runs with the real
            // Window the Atomic edit intent needs.
            window_handle
                .update(cx, |_, window, cx| state.update(cx, |editor, cx| editor.replace(snapshot.text, window, cx)))
                .map_err(anyhow::Error::msg)?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::{Diagnostic, Range as CoreRange, Severity};
    use ide_lsp::types::Command;
    use lsp_types::CodeActionKind;

    fn pos(line: u32, character: u32) -> Pos {
        Pos::new(line, character)
    }

    fn host_action_fixture() -> HostAction {
        HostAction {
            title: "Remove unused import".to_string(),
            diagnostics: vec![Diagnostic {
                range: CoreRange::new(pos(0, 4), pos(0, 10)),
                severity: Severity::Warning,
                message: "unused import".to_string(),
                source: Some("rust-analyzer".to_string()),
                code: Some("unused_imports".to_string()),
                unnecessary: true,
                deprecated: false,
                server: None,
            }],
            original_diagnostics: None,
            kind: Some("quickfix".to_string()),
            is_preferred: true,
            disabled_reason: None,
            edit: None,
            command: None,
            data: Some(json!({"x": 1})),
            server: ide_core::ServerId(7),
        }
    }

    #[test]
    fn to_lsp_action_keeps_menu_fields() {
        let action = to_lsp_action(&host_action_fixture());
        assert_eq!(action.title, "Remove unused import");
        assert_eq!(action.kind, Some(CodeActionKind::QUICKFIX));
        assert_eq!(action.is_preferred, Some(true));
        assert!(action.disabled.is_none());
        assert!(action.edit.is_none());
        let diagnostic = &action.diagnostics.as_ref().unwrap()[0];
        assert_eq!(diagnostic.message, "unused import");
        assert_eq!(diagnostic.severity, Some(DiagnosticSeverity::WARNING));
        assert_eq!(diagnostic.tags, Some(vec![DiagnosticTag::UNNECESSARY]));
        assert_eq!(diagnostic.range.start, Position::new(0, 4));
        assert_eq!(diagnostic.range.end, Position::new(0, 10));
    }

    #[test]
    fn data_carries_the_round_trip_channel() {
        let back = to_host_action(&to_lsp_action(&host_action_fixture()));
        assert_eq!(back.server, ide_core::ServerId(7));
        assert_eq!(back.data, Some(json!({"x": 1})));
        assert!(back.disabled_reason.is_none());
        assert_eq!(back.title, "Remove unused import");
        assert_eq!(back.kind.as_deref(), Some("quickfix"));
        assert!(back.is_preferred);
    }

    #[test]
    fn disabled_reason_round_trips() {
        let mut action = host_action_fixture();
        action.disabled_reason = Some("file not writable".to_string());
        let lsp = to_lsp_action(&action);
        // The lsp-side field the menu can gray the row out with.
        assert_eq!(lsp.disabled.as_ref().map(|d| d.reason.clone()), Some("file not writable".to_string()));
        let back = to_host_action(&lsp);
        assert_eq!(back.disabled_reason.as_deref(), Some("file not writable"));
    }

    #[test]
    fn missing_and_empty_kinds_stay_none() {
        let mut action = host_action_fixture();
        action.kind = None;
        assert!(to_lsp_action(&action).kind.is_none());
        action.kind = Some(String::new());
        assert!(to_lsp_action(&action).kind.is_none());
        // Dotted kinds survive verbatim (refactor.extract is not a preset
        // constant in lsp-types).
        action.kind = Some("refactor.extract.function".to_string());
        let lsp = to_lsp_action(&action);
        assert_eq!(lsp.kind.as_ref().map(|k| k.as_str()), Some("refactor.extract.function"));
        assert_eq!(to_host_action(&lsp).kind.as_deref(), Some("refactor.extract.function"));
    }

    #[test]
    fn command_translates_both_ways() {
        let mut action = host_action_fixture();
        action.command = Some(Command {
            title: "Run".to_string(),
            command: "cargo.run".to_string(),
            arguments: vec![json!("check")],
        });
        let lsp = to_lsp_action(&action);
        let command = lsp.command.clone().unwrap();
        assert_eq!(command.command, "cargo.run");
        assert_eq!(command.arguments, Some(vec![json!("check")]));
        let back = to_host_action(&lsp);
        assert_eq!(back.command.as_ref().map(|c| c.command.clone()), Some("cargo.run".to_string()));
    }

    #[test]
    fn null_server_data_round_trips_to_none() {
        let mut action = host_action_fixture();
        action.data = None;
        let back = to_host_action(&to_lsp_action(&action));
        assert!(back.data.is_none());
    }

    #[test]
    fn not_preferred_stays_false() {
        let mut action = host_action_fixture();
        action.is_preferred = false;
        let lsp = to_lsp_action(&action);
        assert_eq!(lsp.is_preferred, None);
        assert!(!to_host_action(&lsp).is_preferred);
    }

    #[test]
    fn provider_id_is_stable_per_doc() {
        assert_eq!(provider_id(DocId(3)), provider_id(DocId(3)));
        assert_ne!(provider_id(DocId(3)), provider_id(DocId(4)));
    }

    #[test]
    fn kit_range_matches_utf16_coordinates() {
        // The kit's Rope conversion is exercised by the kit's own tests; here
        // the identity that matters: same offsets in, same Pos out.
        let text = Rope::from("fn main() {}\n");
        let range = HostCodeActionProvider::range(&text, 0..4);
        assert_eq!(range.start, pos(0, 0));
        assert_eq!(range.end, pos(0, 4));
    }
}
