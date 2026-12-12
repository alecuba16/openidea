//! LSP completion in the editor pane: typed trigger on an identifier tail,
//! cmd+space at the caret, and the kit's completion popup fed from the host's
//! `lsp_completion` op. Reference UI behavior: completion.ts (typed trigger on
//! identifier break, filter as you type, enter/tab accepts, esc closes).
//!
//! Division of labor with the kit (gpui-base 0.12, `input/editor/lsp/`):
//! - the kit calls our `CompletionProvider::completions` on typing (its
//!   `handle_completion_trigger`, gated by our `is_completion_trigger`) and on
//!   cmd+space (`show_completions`, INVOKED), latching the query so later
//!   keystrokes refine the same list;
//! - the kit paints and filters the popup (gpui-component's overlay layer
//!   syncs `completion_menu_state` into `CompletionMenu`);
//! - accepting a menu row is the kit's `insert_completion`
//!   (`completion_menu.rs:286`), esc/blur close it (`dismiss_completion_overlay`);
//! - we translate host items to `lsp_types::CompletionItem` and run the host
//!   op on the host runtime, never on the GPUI executor thread.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use crate::editor::snippet::expand_snippet;
use anyhow::Result;
use gpui_kit::component::input::{CompletionProvider, EditorState, Rope, RopeExt};
use gpui_kit::gpui::{App, Task, Window};
use ide_core::{DocId, Pos, RequestId};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp::{lsp_completion, lsp_inline_completion};
use ide_host::ops::project::cancel_request;
use ide_lsp::types::{
    CompletionItem as HostItem, CompletionKind, CompletionList, InlineCompletionItem as HostInlineItem, Markup,
};
use lsp_types::{
    Command as LspCommand, CompletionContext, CompletionItem, CompletionItemKind, CompletionItemLabelDetails,
    CompletionResponse, CompletionTextEdit, Documentation, InlineCompletionContext, InlineCompletionResponse,
    TextEdit as LspTextEdit,
};

/// Debounce for typed-trigger requests. completion.ts leans on CodeMirror's
/// idle-time pacing; the kit's knob is `inline_completion_debounce`, so 250 ms
/// goes there.
const DEBOUNCE: Duration = Duration::from_millis(250);

/// Whether just-typed text should ask for completions, the gate behind
/// completion.ts's `ctx.matchBefore(WORD_BEFORE)`: word characters and a
/// member dot trigger, a bare digit start does not (its `/^\d/ guard).
/// Pure, unit-tested below.
pub fn is_identifier_tail_trigger(new_text: &str) -> bool {
    let Some(first) = new_text.chars().next() else { return false };
    if first.is_ascii_digit() {
        return false;
    }
    first.is_alphanumeric() || first == '_' || first == '.'
}

/// One host-driven provider per open document. Holds its own Arc<Host> and
/// runtime handle so the op runs with the host runtime's context, the same
/// pattern as request_save in mod.rs.
pub struct HostCompletionProvider {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
}

impl HostCompletionProvider {
    pub fn new(host: Arc<ide_host::Host>, runtime: tokio::runtime::Handle, doc: DocId) -> Rc<Self> {
        Rc::new(Self { host, runtime, doc })
    }

    /// Kit byte offset -> ide `Pos` (0-based, UTF-16), the coordinate
    /// `lsp_completion` expects (crates/ide-host/src/ops/lsp.rs:65). `Rope` is
    /// the kit's rope re-export; `RopeExt` supplies the conversion.
    fn pos(text: &Rope, offset: usize) -> Pos {
        let p = text.offset_to_position(offset);
        Pos::new(p.line, p.character)
    }
}

/// Host inline items -> lsp_types response the kit paints as ghost text.
/// An empty list stays empty: no server advertising `inlineCompletionProvider`
/// means no ghost (inlineCompletion.ts requestInline's empty dispatch).
fn to_inline_response(items: Vec<HostInlineItem>) -> InlineCompletionResponse {
    InlineCompletionResponse::Array(
        items
            .into_iter()
            .map(|item| lsp_types::InlineCompletionItem {
                insert_text: item.insert_text,
                range: item.range.map(lsp_range),
                command: item.command.map(|cmd| LspCommand {
                    title: cmd.title,
                    command: cmd.command,
                    arguments: Some(cmd.arguments),
                }),
                filter_text: item.filter_text,
                insert_text_format: None,
            })
            .collect(),
    )
}

impl CompletionProvider for HostCompletionProvider {
    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        is_identifier_tail_trigger(new_text)
    }

    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: CompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let host = self.host.clone();
        let doc = self.doc;
        let pos = Self::pos(text, offset);
        let request = RequestId::next();
        let runtime = self.runtime.clone();
        // The op must run on the host runtime: host.blocking (tokio
        // spawn_blocking) needs the host runtime's context, GPUI executor
        // threads have none. Same pattern as request_save in mod.rs. The
        // GPUI-side Task only awaits the join handle.
        cx.spawn(async move |_| {
            let list = runtime
                .spawn(async move { lsp_completion(&host, WindowRegistry::MAIN, request, doc, pos, None).await })
                .await
                .map_err(anyhow::Error::new)?
                .map_err(anyhow::Error::new)?;
            Ok(to_lsp_response(list))
        })
    }

    fn inline_completion_debounce(&self) -> Duration {
        DEBOUNCE
    }

    /// Ghost text (inlineCompletion.ts requestInline :159): the host's
    /// `lsp_inline_completion` with a cancellable RequestId. The kit schedules
    /// this after its debounce (completions.rs:461-532), paints the first item
    /// as ghost text, and clears it on caret/text/blur; Tab (IndentInline)
    /// accepts, Esc dismisses. The automatic flag matches the kit's trigger
    /// (InlineCompletionTriggerKind::Automatic, the typed pause).
    fn inline_completion(
        &self,
        text: &Rope,
        offset: usize,
        trigger: InlineCompletionContext,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<InlineCompletionResponse>> {
        let host = self.host.clone();
        let doc = self.doc;
        let pos = Self::pos(text, offset);
        let request = RequestId::next();
        let runtime = self.runtime.clone();
        let cancel_host = self.host.clone();
        // The kit's schedule restarts its own task on the next edit; the host
        // cancels the previous request server-side through the same id
        // lifecycle as lsp_completion.
        let automatic = matches!(trigger.trigger_kind, lsp_types::InlineCompletionTriggerKind::Automatic);
        cx.spawn(async move |_| {
            let items =
                runtime
                    .spawn(async move {
                        lsp_inline_completion(&host, WindowRegistry::MAIN, request, doc, pos, automatic).await
                    })
                    .await
                    .map_err(anyhow::Error::new)??;
            // The request is done; end it so a late keystroke's cancel of the
            // same id is a no-op (host.end_request, the op's own tail).
            cancel_request(&cancel_host, request);
            Ok(to_inline_response(items))
        })
    }
}

/// Host list -> lsp_types response the kit menu renders. An empty list stays
/// empty: no server for the project means the op answers Ok(empty) and the
/// popup stays closed (`present_completion_items` sets open=false on empty).
fn to_lsp_response(list: CompletionList) -> CompletionResponse {
    CompletionResponse::List(lsp_types::CompletionList {
        is_incomplete: list.is_incomplete,
        items: list.items.into_iter().map(to_lsp_item).collect(),
    })
}

fn to_lsp_item(item: HostItem) -> CompletionItem {
    // SNIPPET items go through the snippet parser before the insert reaches
    // the kit: shell-local expansion (plan §0 ruling), tab stops drop to
    // their defaults so `$0`-style markers never land in the buffer as
    // text. TS evidence: completion.ts:351-358 routes `isSnippet` items
    // through lspSnippetToCm/lspSnippetToPlainWithCaret instead of a raw
    // insert.
    let insert_text = if item.is_snippet { expand_snippet(&item.insert_text) } else { item.insert_text };
    let mut out = CompletionItem {
        label: item.label,
        label_details: None,
        kind: item.kind.map(kind),
        detail: item.detail,
        documentation: item.documentation.map(|m| Documentation::MarkupContent(markup(m))),
        deprecated: item.deprecated.then_some(true),
        preselect: item.preselect.then_some(true),
        sort_text: item.sort_text,
        filter_text: item.filter_text,
        insert_text: Some(insert_text),
        insert_text_format: None,
        insert_text_mode: None,
        text_edit: None,
        additional_text_edits: None,
        command: None,
        commit_characters: None,
        data: item.data,
        tags: None,
    };
    // IDEA-style type column: detail next to the label, description right.
    if let Some(d) = item.label_detail {
        out.label_details = Some(CompletionItemLabelDetails { detail: Some(d), description: item.label_description });
    } else if let Some(d) = item.label_description {
        out.label_details = Some(CompletionItemLabelDetails { detail: None, description: Some(d) });
    }
    // replace_range: what the item replaces on accept (word at cursor when
    // None, the kit's fallback_range path).
    if let Some(range) = item.replace_range {
        out.text_edit = Some(CompletionTextEdit::Edit(LspTextEdit {
            range: lsp_range(range),
            new_text: out.insert_text.clone().unwrap_or_else(|| out.label.clone()),
        }));
    }
    if !item.additional_edits.is_empty() {
        out.additional_text_edits = Some(
            item.additional_edits
                .into_iter()
                .map(|e| LspTextEdit { range: lsp_range(e.range), new_text: e.new_text })
                .collect(),
        );
    }
    if let Some(cmd) = item.command {
        out.command = Some(LspCommand { title: cmd.title, command: cmd.command, arguments: Some(cmd.arguments) });
    }
    out
}

/// The client-side command an accepted item asks the editor to run after the
/// insert (completion.ts:624-647 `runCommand`'s `CLIENT_COMMANDS` half).
/// `editor.action.triggerParameterHints` fires signature help at the caret;
/// everything else (`triggerSuggest`, server commands) is out of scope here
/// and stays the pane's to wire when a hook exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptFollowUp {
    /// Nothing owed after the insert.
    None,
    /// `editor.action.triggerParameterHints`: re-ask signature help where the
    /// insert landed (completion.ts:647's `triggerSignatureHelp`).
    TriggerHints,
}

/// What the accepted item's `command` owes the editor. Pure, unit-tested
/// below; the kit's accept path (`insert_completion`) never reads `command`,
/// so the pane runs the follow-up once it hooks the accept.
pub fn accept_command(command: Option<&str>) -> AcceptFollowUp {
    match command {
        Some("editor.action.triggerParameterHints") => AcceptFollowUp::TriggerHints,
        _ => AcceptFollowUp::None,
    }
}

fn kind(k: CompletionKind) -> CompletionItemKind {
    use CompletionKind as K;
    match k {
        K::Text => CompletionItemKind::TEXT,
        K::Method => CompletionItemKind::METHOD,
        K::Function => CompletionItemKind::FUNCTION,
        K::Constructor => CompletionItemKind::CONSTRUCTOR,
        K::Field => CompletionItemKind::FIELD,
        K::Variable => CompletionItemKind::VARIABLE,
        K::Class => CompletionItemKind::CLASS,
        K::Interface => CompletionItemKind::INTERFACE,
        K::Module => CompletionItemKind::MODULE,
        K::Property => CompletionItemKind::PROPERTY,
        K::Unit => CompletionItemKind::UNIT,
        K::Value => CompletionItemKind::VALUE,
        K::Enum => CompletionItemKind::ENUM,
        K::Keyword => CompletionItemKind::KEYWORD,
        K::Snippet => CompletionItemKind::SNIPPET,
        K::Color => CompletionItemKind::COLOR,
        K::File => CompletionItemKind::FILE,
        K::Reference => CompletionItemKind::REFERENCE,
        K::Folder => CompletionItemKind::FOLDER,
        K::EnumMember => CompletionItemKind::ENUM_MEMBER,
        K::Constant => CompletionItemKind::CONSTANT,
        K::Struct => CompletionItemKind::STRUCT,
        K::Event => CompletionItemKind::EVENT,
        K::Operator => CompletionItemKind::OPERATOR,
        K::TypeParameter => CompletionItemKind::TYPE_PARAMETER,
    }
}

fn lsp_range(r: ide_core::Range) -> lsp_types::Range {
    lsp_types::Range {
        start: lsp_types::Position { line: r.start.line, character: r.start.col },
        end: lsp_types::Position { line: r.end.line, character: r.end.col },
    }
}

fn markup(m: Markup) -> lsp_types::MarkupContent {
    lsp_types::MarkupContent {
        kind: if m.kind == "plaintext" { lsp_types::MarkupKind::PlainText } else { lsp_types::MarkupKind::Markdown },
        value: m.value,
    }
}

/// Installs the provider on a ready editor. Called once from mod.rs `loaded`;
/// the kit owns triggering, filtering, the popup and accept/esc from there.
pub fn install(editor: &mut EditorState, provider: Rc<HostCompletionProvider>) {
    editor.lsp_mut().completion_provider = Some(provider);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_items_translate_to_lsp_ghost_items() {
        // inlineCompletion.ts toSuggestions :134-142: range present replaces,
        // None inserts at the caret; the command rides along for accept.
        let items = vec![HostInlineItem {
            insert_text: "world()".into(),
            range: Some(ide_core::Range::new(Pos::new(0, 4), Pos::new(0, 9))),
            filter_text: Some("wor".into()),
            command: Some(ide_lsp::types::Command {
                title: "organize".into(),
                command: "java.organize".into(),
                arguments: vec!["a".into()],
            }),
            server: ide_core::ServerId(1),
        }];
        let InlineCompletionResponse::Array(list) = to_inline_response(items) else { panic!("array response") };
        assert_eq!(list.len(), 1);
        let item = &list[0];
        assert_eq!(item.insert_text, "world()");
        assert!(item.range.is_some());
        assert_eq!(item.filter_text.as_deref(), Some("wor"));
        assert_eq!(item.command.as_ref().unwrap().command, "java.organize");
    }

    #[test]
    fn empty_inline_list_stays_an_empty_ghost() {
        // No server advertising inlineCompletionProvider: the op answers
        // Ok(empty) and no ghost shows (requestInline's empty dispatch).
        let InlineCompletionResponse::Array(list) = to_inline_response(Vec::new()) else { panic!("array response") };
        assert!(list.is_empty());
    }

    #[test]
    fn caret_only_inline_items_have_no_range() {
        // TS: no range inserts at the caret (from: caret, to: caret).
        let items = vec![HostInlineItem {
            insert_text: "rest".into(),
            range: None,
            filter_text: None,
            command: None,
            server: ide_core::ServerId(1),
        }];
        let InlineCompletionResponse::Array(list) = to_inline_response(items) else { panic!("array response") };
        assert!(list[0].range.is_none());
    }

    #[test]
    fn accept_command_maps_the_hints_command_and_drops_everything_else() {
        // completion.ts:647: the hints command fires signature help after the
        // insert; 624-628: only the two client commands are the editor's, and
        // triggerSuggest is not this module's to fire either.
        assert_eq!(accept_command(Some("editor.action.triggerParameterHints")), AcceptFollowUp::TriggerHints);
        assert_eq!(accept_command(Some("editor.action.triggerSuggest")), AcceptFollowUp::None);
        assert_eq!(accept_command(Some("java.completion.onDidSelect")), AcceptFollowUp::None);
        assert_eq!(accept_command(Some("")), AcceptFollowUp::None);
        assert_eq!(accept_command(None), AcceptFollowUp::None);
    }

    #[test]
    fn host_command_items_carry_the_command_through_the_translation() {
        // to_lsp_item keeps the command (172-174) so the pane's accept hook
        // can read it once the kit exposes one.
        let list = CompletionList {
            is_incomplete: false,
            items: vec![HostItem {
                label: "main".into(),
                label_detail: None,
                label_description: None,
                detail: None,
                kind: Some(CompletionKind::Method),
                documentation: None,
                sort_text: None,
                filter_text: None,
                preselect: false,
                deprecated: false,
                insert_text: "main".into(),
                is_snippet: false,
                replace_range: None,
                replace_range_tab: None,
                additional_edits: Vec::new(),
                commit_characters: Vec::new(),
                command: Some(ide_lsp::types::Command {
                    title: "parameter hints".into(),
                    command: "editor.action.triggerParameterHints".into(),
                    arguments: Vec::new(),
                }),
                data: None,
                server: ide_core::ServerId(1),
                distance: None,
            }],
        };
        let CompletionResponse::List(l) = to_lsp_response(list) else { panic!("list response") };
        let cmd = l.items[0].command.as_ref().unwrap();
        assert_eq!(accept_command(Some(cmd.command.as_str())), AcceptFollowUp::TriggerHints);
    }

    #[test]
    fn identifier_tail_trigger_follows_the_completionts_word_gate() {
        // word chars continue an identifier
        assert!(is_identifier_tail_trigger("x"));
        assert!(is_identifier_tail_trigger("_"));
        assert!(is_identifier_tail_trigger("."));
        // a digit start: completion.ts's /^\d/ guard
        assert!(!is_identifier_tail_trigger("1"));
        assert!(!is_identifier_tail_trigger("42"));
        // punctuation or operators: no
        assert!(!is_identifier_tail_trigger("+"));
        assert!(!is_identifier_tail_trigger("("));
        // empty edit: no
        assert!(!is_identifier_tail_trigger(""));
    }

    #[test]
    fn empty_host_list_stays_an_empty_response() {
        // no server running: lsp_completion returns Ok(empty) and the popup
        // stays closed, no fake items
        let list = CompletionList { is_incomplete: false, items: Vec::new() };
        let items = match to_lsp_response(list) {
            CompletionResponse::List(l) => l.items,
            CompletionResponse::Array(a) => a,
        };
        assert!(items.is_empty());
    }

    #[test]
    fn host_items_translate_to_lsp_types() {
        let list = CompletionList {
            is_incomplete: false,
            items: vec![HostItem {
                label: "find_by_id".into(),
                label_detail: Some("(id: u32)".into()),
                label_description: Some("storage".into()),
                detail: Some("fn(Storage) -> Result<User>".into()),
                kind: Some(CompletionKind::Method),
                documentation: Some(Markup { kind: "markdown".into(), value: "Loads one.".into() }),
                sort_text: Some("0".into()),
                filter_text: Some("fbid".into()),
                preselect: true,
                deprecated: false,
                insert_text: "find_by_id".into(),
                is_snippet: false,
                replace_range: Some(ide_core::Range::new(Pos::new(0, 4), Pos::new(0, 8))),
                replace_range_tab: None,
                additional_edits: vec![ide_core::TextEdit {
                    range: ide_core::Range::point(Pos::new(0, 0)),
                    new_text: "use storage;".into(),
                }],
                commit_characters: Vec::new(),
                command: None,
                data: None,
                server: ide_core::ServerId(1),
                distance: None,
            }],
        };
        let CompletionResponse::List(l) = to_lsp_response(list) else { panic!("list response") };
        assert!(!l.is_incomplete);
        let item = &l.items[0];
        assert_eq!(item.label, "find_by_id");
        assert_eq!(item.kind, Some(CompletionItemKind::METHOD));
        assert!(item.preselect.unwrap_or(false));
        assert!(matches!(item.text_edit, Some(CompletionTextEdit::Edit(_))));
        assert_eq!(item.additional_text_edits.as_ref().unwrap().len(), 1);
        let details = item.label_details.as_ref().unwrap();
        assert_eq!(details.detail.as_deref(), Some("(id: u32)"));
        assert_eq!(details.description.as_deref(), Some("storage"));
    }

    #[test]
    fn snippet_items_are_expanded_to_plain_text() {
        let item = HostItem {
            label: "tmain".into(),
            label_detail: None,
            label_description: None,
            detail: None,
            kind: Some(CompletionKind::Snippet),
            documentation: None,
            sort_text: None,
            filter_text: None,
            preselect: false,
            deprecated: false,
            insert_text: "fn main() {\n\t$0\n}".into(),
            is_snippet: true,
            replace_range: None,
            replace_range_tab: None,
            additional_edits: Vec::new(),
            commit_characters: Vec::new(),
            command: None,
            data: None,
            server: ide_core::ServerId(1),
            distance: None,
        };
        let out = to_lsp_item(item);
        // `$0` expanded away, format flag dropped: the kit inserts verbatim
        assert_eq!(out.insert_text.as_deref(), Some("fn main() {\n\t\n}"));
        assert_eq!(out.insert_text_format, None);
    }

    #[test]
    fn snippet_placeholders_become_default_text() {
        let item = HostItem {
            label: "call".into(),
            insert_text: "call(${1:arg}, ${2|a,b|})$0".into(),
            is_snippet: true,
            kind: None,
            label_detail: None,
            label_description: None,
            detail: None,
            documentation: None,
            sort_text: None,
            filter_text: None,
            preselect: false,
            deprecated: false,
            replace_range: None,
            replace_range_tab: None,
            additional_edits: Vec::new(),
            commit_characters: Vec::new(),
            command: None,
            data: None,
            server: ide_core::ServerId(1),
            distance: None,
        };
        let out = to_lsp_item(item);
        assert_eq!(out.insert_text.as_deref(), Some("call(arg, a)"));
    }
}
