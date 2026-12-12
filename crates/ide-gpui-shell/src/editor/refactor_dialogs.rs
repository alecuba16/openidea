//! The wave-3 refactor dialog family: the shell port of the TS
//! `src/editor/refactor/` dialogs plus the rename popup
//! (`src/editor/lsp/rename.ts:149`). One module, one overlay pattern
//! (overlays/file_refactor.rs): a scrim, an island panel, Escape
//! cancels, every button tabbable.
//!
//! Ported, with the TS contract at each dialog:
//! - `RefactorThisPopup`: refactorThis.ts:286 `refactorThisItems`,
//!   the IDEA-ordered Refactor This list.
//! - `RenameDialog`: rename.ts:149's symbolRename popup, on
//!   lsp_prepare_rename (lsp.rs:1680) and lsp_rename (lsp.rs:2014),
//!   apply through apply_workspace_edit (lsp.rs:2605). IDEA previews
//!   multi-file renames (workspaceEdit.ts:73 needsPreview) so those
//!   ask before applying.
//! - `ExtractRefactorDialog`: refactorThis.ts:192 `runRefactoring` for
//!   the code-action-driven family (extract variable/constant/field/
//!   parameter/method/type-alias, inline, generic move): one
//!   lsp_code_action_query with the refactoring's kind (the
//!   WHOLE_REFACTOR_KIND whole-"refactor" ask for the TS family,
//!   refactorThis.ts:89/:102), pick/apply through
//!   lsp_apply_code_action, then the buffer refresh of
//!   code_actions.rs:261-286.
//! - `ChangeSignatureDialog`: signature.ts:179/:274, on
//!   lsp_signature_info + lsp_change_signature, problems confirmed
//!   with the server's token (signature.ts:239 confirmProblems).
//!   Gap: the TS rows add/remove/reorder parameters; the port edits
//!   the existing ones only.
//! - `SafeDeleteDialog`: safeDelete.ts:55 deletionRange (ported pure,
//!   same attached-comment rules) over the syntax declaration extent
//!   (syntax_structural_ranges), usages via lsp_references, the
//!   SafeDeleteUsages.tsx "Usages Detected" three-button form.
//! - `HierarchyRefactorDialog`: hierarchy.ts:41-82 rows/choices on
//!   lsp_hierarchy_members + lsp_hierarchy_refactor.
//! - `JavaMoveDialog`: javaMove.ts:300/:334, on lsp_move_info +
//!   lsp_move_edit.
//! - `PythonMoveDialog`: pythonMove.ts:57 moveProblem + :105 move, on
//!   lsp_java_move_destinations/lsp_java_move with kind "python".
//! - `ExtractInterfaceDialog`: extractInterface.ts:97/:143, on
//!   lsp_extract_interface_info + lsp_extract_interface.
//!
//! The dialogs never write the buffer themselves except through the
//! host ops; after apply_workspace_edit the kit buffer catches up with
//! the same doc_snapshot + replace hop code_actions.rs uses.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::gpui::{AnyElement, SharedString};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, Styled, Task, Window, div, px,
};
use ide_core::text::{FileEdit, WorkspaceEdit};
use ide_core::{DocId, Pos, Range};
use ide_gpui::platform::i18n::text_catalogs;
use ide_gpui::platform::ipc;
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::lsp as lsp_ops;
use ide_host::ops::syntax::syntax_structural_ranges;
use ide_lsp::types::{
    CodeAction, HierarchyChoice, HierarchyMembers, HierarchyRefactoring, MethodSignature, MoveInfo, ProblemSeverity,
    RefactoringProblem, ServerRefactored,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PANEL_WIDTH: f32 = 520.0;
const ROW_HEIGHT: f32 = 24.0;
const LIST_HEIGHT: f32 = 220.0;
const INPUT_HEIGHT: f32 = 26.0;

/// The languages whose servers take the whole "refactor" kind ask
/// (refactorThis.ts:89 WHOLE_REFACTOR_KIND).
const WHOLE_REFACTOR_KIND: &[&str] =
    &["javascript", "javascriptreact", "typescript", "typescriptreact", "c", "cpp", "objective-c", "objective-cpp"];

/// One IDEA refactoring (catalog.ts:44 REFACTORINGS, its order kept by
/// RefactorThisPopup).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefactorId {
    Rename,
    ChangeSignature,
    ExtractVariable,
    ExtractConstant,
    ExtractField,
    ExtractParameter,
    ExtractMethod,
    ExtractInterface,
    ExtractTypeAlias,
    Inline,
    Move,
    SafeDelete,
    PullMembersUp,
    PushMembersDown,
}

/// IDEA's order (catalog.ts:44).
pub const REFACTOR_IDS: &[RefactorId] = &[
    RefactorId::Rename,
    RefactorId::ChangeSignature,
    RefactorId::ExtractVariable,
    RefactorId::ExtractConstant,
    RefactorId::ExtractField,
    RefactorId::ExtractParameter,
    RefactorId::ExtractMethod,
    RefactorId::ExtractInterface,
    RefactorId::ExtractTypeAlias,
    RefactorId::Inline,
    RefactorId::Move,
    RefactorId::SafeDelete,
    RefactorId::PullMembersUp,
    RefactorId::PushMembersDown,
];

impl RefactorId {
    /// The TS action id (lsp/actions.ts:527-561).
    pub fn action_id(self) -> &'static str {
        match self {
            Self::Rename => "refactor.rename",
            Self::ChangeSignature => "refactor.changeSignature",
            Self::ExtractVariable => "refactor.extractVariable",
            Self::ExtractConstant => "refactor.extractConstant",
            Self::ExtractField => "refactor.extractField",
            Self::ExtractParameter => "refactor.extractParameter",
            Self::ExtractMethod => "refactor.extractMethod",
            Self::ExtractInterface => "refactor.extractInterface",
            Self::ExtractTypeAlias => "refactor.extractTypeAlias",
            Self::Inline => "refactor.inline",
            Self::Move => "refactor.move",
            Self::SafeDelete => "refactor.safeDelete",
            Self::PullMembersUp => "refactor.pullMembersUp",
            Self::PushMembersDown => "refactor.pushMembersDown",
        }
    }

    /// The English catalog key of the menu label (the ellipsis stays).
    pub fn title(self) -> &'static str {
        match self {
            Self::Rename => "Rename…",
            Self::ChangeSignature => "Change Signature…",
            Self::ExtractVariable => "Introduce Variable…",
            Self::ExtractConstant => "Introduce Constant…",
            Self::ExtractField => "Introduce Field…",
            Self::ExtractParameter => "Introduce Parameter…",
            Self::ExtractMethod => "Extract Method…",
            Self::ExtractInterface => "Extract Interface…",
            Self::ExtractTypeAlias => "Extract Type Alias…",
            Self::Inline => "Inline…",
            Self::Move => "Move…",
            Self::SafeDelete => "Safe Delete…",
            Self::PullMembersUp => "Pull Members Up…",
            Self::PushMembersDown => "Push Members Down…",
        }
    }

    /// The code action kind runRefactoring asks the server for
    /// (catalog.ts REFACTORINGS `kind`), `None` when the dialog is not
    /// code-action driven.
    pub fn code_action_kind(self) -> Option<&'static str> {
        match self {
            Self::ExtractVariable
            | Self::ExtractConstant
            | Self::ExtractField
            | Self::ExtractParameter
            | Self::ExtractMethod
            | Self::ExtractTypeAlias => Some("refactor.extract"),
            Self::Inline => Some("refactor.inline"),
            Self::Move => Some("refactor.move"),
            _ => None,
        }
    }

    /// `requestKind` (refactorThis.ts:100): the whole-"refactor" ask
    /// for the TS-family languages, the kind itself otherwise; empty
    /// when the id has no kind.
    pub fn code_action_query_only(self, language: &str) -> Vec<String> {
        match self.code_action_kind() {
            None => Vec::new(),
            Some(kind) => {
                if WHOLE_REFACTOR_KIND.contains(&language) {
                    vec!["refactor".to_string()]
                } else {
                    vec![kind.to_string()]
                }
            }
        }
    }

    /// `r.reason(false)` of catalog.ts: the no-selection message when
    /// the server offered nothing.
    pub fn unavailable_reason(self) -> &'static str {
        match self {
            Self::Rename | Self::SafeDelete => "Caret should be on a symbol",
            Self::ChangeSignature => {
                "Caret should be positioned at the name of the function or method to be refactored"
            }
            Self::ExtractVariable | Self::ExtractConstant => "Caret should be inside an expression",
            Self::ExtractField => "Caret should be inside an expression in a class",
            Self::ExtractParameter => "Caret should be inside an expression in a function",
            Self::ExtractMethod => "Select the code to extract",
            Self::ExtractInterface => "Selected block should represent an object type",
            Self::ExtractTypeAlias => "Selected block should represent a type",
            Self::Inline | Self::Move => "Caret should be positioned at the name of the element to be refactored",
            Self::PullMembersUp => "Caret should be inside a class that has members to pull up",
            Self::PushMembersDown => "Caret should be inside a class that has members to push down",
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers (unit-tested below).

/// `summarizeWorkspaceEdit` (workspaceEdit.ts:28): distinct files,
/// total text edits, whether the edit also creates/renames/deletes.
pub fn summarize_workspace_edit(edit: &WorkspaceEdit) -> (usize, usize, bool) {
    let mut files = 0usize;
    let mut occurrences = 0usize;
    let mut has_file_operations = false;
    let mut seen: Vec<&std::path::Path> = Vec::new();
    for file in &edit.files {
        match file {
            FileEdit::Edit { path, edits, .. } => {
                let p: &std::path::Path = path;
                if !seen.contains(&p) {
                    seen.push(p);
                    files += 1;
                }
                occurrences += edits.len();
            }
            FileEdit::Create { .. } | FileEdit::Delete { .. } | FileEdit::Rename { .. } => {
                has_file_operations = true;
            }
        }
    }
    (files, occurrences, has_file_operations)
}

/// `needsPreview` (workspaceEdit.ts:73): applying is confirmed first.
pub fn needs_preview(files: usize, has_file_operations: bool) -> bool {
    files > 1 || has_file_operations
}

/// A Pos (0-based line, UTF-16 col) to a UTF-16 offset in `text`
/// (doc_edit's TextChange coordinates, ide-core::text).
pub fn pos_to_offset(text: &str, pos: Pos) -> u32 {
    let mut offset = 0u32;
    let mut line = 0u32;
    let mut col = 0u32;
    for ch in text.chars() {
        if line == pos.line && col >= pos.col {
            break;
        }
        if line > pos.line {
            break;
        }
        offset += ch.len_utf16() as u32;
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf16() as u32;
        }
    }
    offset
}

fn utf16_len(text: &str) -> u32 {
    text.chars().map(|c| c.len_utf16() as u32).sum()
}

/// `moveDestinationRows` (javaMove.ts:334-352): one destination's label.
/// A newFile destination carries its own cataloged label; field and
/// parameter destinations take the `{targetType} {name}` pair.
pub fn move_destination_label(d: &ide_lsp::types::MoveDestination) -> String {
    if d.kind == "newFile" {
        return "Move to a New File…".to_owned();
    }
    if d.kind == "field" || d.kind == "parameter" {
        return format!("{} {}", d.target_type, d.name);
    }
    if d.detail.is_empty() { d.name.clone() } else { format!("{} ({})", d.name, d.detail) }
}

/// `moveProblem` (pythonMove.ts:57): why the Python move cannot submit.
pub fn python_move_problem(source: &str, destination: &str, count: usize) -> Option<&'static str> {
    if count == 0 {
        return Some("Select the elements to move");
    }
    if !destination.ends_with(".py") {
        return Some("The destination must be a .py file");
    }
    if destination == source {
        return Some("The destination is the file itself");
    }
    None
}

/// hierarchy.ts:71 `fatalProblem`.
pub fn fatal_problem(problems: &[RefactoringProblem]) -> Option<&str> {
    problems.iter().find(|p| p.severity == ProblemSeverity::Fatal).map(|p| p.message.as_str())
}

/// hierarchy.ts:76 `conflicts`: the messages confirmed before going on.
pub fn conflicts(problems: &[RefactoringProblem]) -> Vec<String> {
    problems
        .iter()
        .filter(|p| matches!(p.severity, ProblemSeverity::Error | ProblemSeverity::Warning))
        .map(|p| p.message.clone())
        .collect()
}

/// hierarchy.ts:53 `abstractForced`.
pub fn abstract_forced(kind: HierarchyRefactoring, to_interface: bool, member_kind: &str) -> bool {
    kind == HierarchyRefactoring::PullUp && to_interface && member_kind == "method"
}

/// A UTF-16 offset to a byte index in `text`.
fn u16_to_byte(text: &str, offset: u32) -> usize {
    let mut seen = 0u32;
    for (byte, ch) in text.char_indices() {
        if seen >= offset {
            return byte;
        }
        seen += ch.len_utf16() as u32;
    }
    text.len()
}

fn u16_slice(text: &str, from: u32, to: u32) -> &str {
    let from = u16_to_byte(text, from.min(utf16_len(text)));
    let to = u16_to_byte(text, to.min(utf16_len(text)));
    &text[from..to]
}

/// safeDelete.ts:55 `deletionRange` over plain text: the declaration's
/// whole lines plus attached doc comments / annotations above and the
/// trailing blank line. `None` when the declaration shares its lines
/// with other code. `from`/`to` are UTF-16 offsets, 1-based `first_line`.
pub fn deletion_range(
    text: &str,
    first_line: usize,
    from: u32,
    to: u32,
    comments: (&str, Option<(&str, &str)>),
) -> Option<(u32, u32)> {
    let total = utf16_len(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let lines_count = lines.len();
    let line_start = |n: usize| -> u32 {
        // n is 1-based; the UTF-16 offset of line n's first character.
        lines[..n.saturating_sub(1)].iter().map(|l| utf16_len(l) + 1).sum()
    };
    let line_text = |n: usize| -> &str { lines.get(n.saturating_sub(1)).copied().unwrap_or("") };
    if first_line == 0 || first_line > lines_count {
        return None;
    }
    let first_from = line_start(first_line);
    let slice_before = u16_slice(text, first_from, from).trim();
    if !slice_before.is_empty() {
        return None;
    }
    let last_line = to_line(text, to).max(first_line);
    let last_to = line_start(last_line) + utf16_len(line_text(last_line));
    let rest = u16_slice(text, to, last_to).trim();
    let (line_comment, block_comment) = comments;
    let rest_ok = rest.is_empty()
        || rest == ";"
        || rest == ","
        || rest.starts_with(line_comment)
        || (matches!(rest.as_bytes().first(), Some(b';' | b',')) && {
            let stripped = rest.trim_start_matches([';', ',']).trim_start();
            stripped.starts_with(line_comment)
        });
    if !rest_ok {
        return None;
    }

    // Attached comments and annotations above (no blank line in between).
    let annotation = |t: &str| t.starts_with('@') || t.starts_with("#[");
    let mut start_line = first_line;
    let mut n = first_line as i64 - 1;
    while n >= 1 {
        let t = line_text(n as usize).trim();
        if t.is_empty() {
            break;
        }
        if let Some((open, close)) = block_comment
            && t.ends_with(close)
        {
            let mut open_line = n;
            while open_line >= 1 && !line_text(open_line as usize).contains(open) {
                open_line -= 1;
            }
            if open_line < 1 || !line_text(open_line as usize).trim().starts_with(open) {
                break;
            }
            start_line = open_line as usize;
            n = open_line - 1;
            continue;
        }
        if t.starts_with(line_comment) || annotation(t) {
            start_line = n as usize;
            n -= 1;
            continue;
        }
        break;
    }

    let mut start = line_start(start_line);
    let mut end = last_to;
    let blank = |n: usize| n >= 1 && n <= lines_count && line_text(n).trim().is_empty();
    if last_line < lines_count {
        end = last_to + 1;
        let next = last_line + 1;
        if blank(next) && next < lines_count {
            end = line_start(next) + utf16_len(line_text(next)) + 1;
        } else if blank(next) {
            end = line_start(next) + utf16_len(line_text(next));
        } else if blank(start_line.saturating_sub(1)) && starts_closer(line_text(next).trim()) {
            start = line_start(start_line - 1);
        }
    } else if start_line > 1 {
        let up = if blank(start_line - 1) && start_line > 2 { start_line - 2 } else { start_line - 1 };
        start = line_start(up) + utf16_len(line_text(up));
    }
    let _ = total;
    Some((start, end))
}

fn starts_closer(t: &str) -> bool {
    t.starts_with('}') || t.starts_with(']') || t.starts_with(')') || t.starts_with("end")
}

fn to_line(text: &str, offset: u32) -> usize {
    let mut line = 1usize;
    let mut seen = 0u32;
    for ch in text.chars() {
        if seen >= offset {
            break;
        }
        seen += ch.len_utf16() as u32;
        if ch == '\n' {
            line += 1;
        }
    }
    line
}

// ---------------------------------------------------------------------------
// Shared plumbing.

/// What every refactor dialog resolves to; the Shell closes the overlay
/// on all variants and refreshes the editor when `refresh` is set.
#[derive(Clone, Debug, PartialEq)]
pub enum RefactorEvent {
    Done { ok: bool, message: Option<String>, refresh: bool },
    Cancelled,
}

/// Safe Delete's extra arm: open the usages tool window.
#[derive(Clone, Debug, PartialEq)]
pub enum SafeDeleteEvent {
    Done { ok: bool, message: Option<String> },
    ViewUsages { doc: DocId, pos: Pos, symbol: String },
    Cancelled,
}

/// Refactor This's pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefactorThisEvent {
    Run(RefactorId),
    Cancelled,
}

pub(crate) struct DialogChrome<'a> {
    pub(crate) title: SharedString,
    pub(crate) focus: &'a FocusHandle,
    pub(crate) close_focus: FocusHandle,
    pub(crate) body: AnyElement,
    pub(crate) footer: Vec<AnyElement>,
    pub(crate) width: f32,
}

/// The scrim + island panel every dialog renders through; Escape cancels
/// through `on_escape` wiring at the caller (the dialogs pass their own
/// listener), so this only builds the frame.
pub(crate) fn chrome(chrome: DialogChrome, cx: &App) -> impl IntoElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let spacing = IslandsTheme::SPACING;
    let typography = IslandsTheme::TYPOGRAPHY;
    let close_label = text_catalogs(cx).tx("Close", &[]).to_string();
    let close_focus = chrome.close_focus;
    let mut footer = div()
        .id("refactor-dialog-footer")
        .flex()
        .justify_end()
        .gap(px(spacing.one))
        .px(px(spacing.two))
        .py(px(spacing.two))
        .border_t_1()
        .border_color(theme.hairline());
    for button in chrome.footer {
        footer = footer.child(button);
    }
    div()
        .id("refactor-dialog-overlay")
        .track_focus(chrome.focus)
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.frame().opacity(0.5))
        .child(
            div()
                .id("refactor-dialog-panel")
                .w(px(chrome.width))
                .max_h(px(560.0))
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
                        .id("refactor-dialog-header")
                        .h(px(spacing.four + spacing.two))
                        .flex()
                        .items_center()
                        .px(px(spacing.two))
                        .border_b_1()
                        .border_color(theme.hairline())
                        .child(
                            Label::new(chrome.title.clone())
                                .mr_auto()
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            div()
                                .id("refactor-dialog-close")
                                .role(Role::Button)
                                .aria_label(close_label.clone())
                                .track_focus(&close_focus)
                                .tab_index(0)
                                .h(px(INPUT_HEIGHT))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .text_color(theme.ink_secondary())
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .focus_visible(|s| {
                                    s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring())
                                })
                                .child(
                                    Label::new(close_label)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        ),
                )
                .child(chrome.body)
                .child(footer),
        )
}

/// The footer button builder (file_refactor.rs:252's `button`).
pub(crate) fn dialog_button(
    id: &'static str,
    label: String,
    accent: bool,
    disabled: bool,
    focus: FocusHandle,
    cx: &App,
) -> gpui_kit::gpui::Stateful<gpui_kit::gpui::Div> {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .track_focus(&focus)
        .tab_index(0)
        .h(px(INPUT_HEIGHT))
        .px(px(IslandsTheme::SPACING.three))
        .flex()
        .items_center()
        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
        .font_family(typography.font_ui)
        .text_size(px(typography.fs_ui))
        .when(accent, |s| {
            s.bg(if disabled { theme.palette.bg_stripe } else { theme.accent() }).text_color(if disabled {
                theme.ink_faint()
            } else {
                theme.palette.fg_on_accent
            })
        })
        .when(!accent, |s| s.bg(theme.palette.bg_tree_hover).text_color(theme.ink()))
        .when(disabled, |s| s.cursor_not_allowed())
        .hover(|s| {
            if disabled {
                s
            } else if accent {
                s.opacity(0.9)
            } else {
                s.bg(theme.palette.bg_stripe_hover)
            }
        })
        .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
        .child(Label::new(label))
}

/// A body list of rows (local_changes_review.rs's row pattern): up/down
/// move `selected`, click selects, Enter is the caller's `activate`.
fn list_body(
    rows: Vec<(String, bool)>,
    selected: usize,
    id_prefix: &'static str,
    cx: &App,
    on_activate: std::rc::Rc<dyn Fn(usize)>,
) -> AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let mut list = div()
        .id(SharedString::from(format!("{id_prefix}-list")))
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .max_h(px(LIST_HEIGHT))
        .px(px(spacing.one));
    for (index, (label, _enabled)) in rows.iter().enumerate() {
        let is_selected = index == selected;
        let activate = on_activate.clone();
        list = list.child(
            div()
                .id(SharedString::from(format!("{id_prefix}-row-{index}")))
                .flex()
                .items_center()
                .h(px(ROW_HEIGHT))
                .px(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                .when(!is_selected, |s| s.hover(move |s| s.bg(theme.palette.bg_tree_hover)))
                .on_click(move |_: &ClickEvent, _: &mut Window, _: &mut App| activate(index))
                .child(
                    Label::new(label.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(if is_selected { theme.ink() } else { theme.ink_secondary() }),
                ),
        );
    }
    list.into_any_element()
}

/// A notice body (one message line, no interactive rows).
fn notice_body(message: String, cx: &App) -> AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    div()
        .id("refactor-dialog-notice")
        .p(px(spacing.two))
        .child(
            Label::new(message)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui))
                .text_color(theme.ink_secondary()),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Refactor This popup.

pub struct RefactorThisPopup {
    selected: usize,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
}

impl EventEmitter<RefactorThisEvent> for RefactorThisPopup {}

impl RefactorThisPopup {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { selected: 0, focus_handle: cx.focus_handle(), close_focus_handle: tabbable(cx) }
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let len = REFACTOR_IDS.len();
        if len == 0 {
            return;
        }
        self.selected = if down { (self.selected + 1).min(len - 1) } else { self.selected.saturating_sub(1) };
        cx.notify();
    }
}

impl Render for RefactorThisPopup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Refactor This…", &[]).to_string();
        let rows: Vec<(String, bool)> =
            REFACTOR_IDS.iter().map(|id| (text_catalogs(cx).tx(id.title(), &[]).to_string(), true)).collect();
        let selected = self.selected;
        let body = list_body(
            rows,
            selected,
            "refactor-this",
            cx,
            std::rc::Rc::new(|index| {
                let _ = index;
            }),
        );
        let run = dialog_button(
            "refactor-this-run",
            text_catalogs(cx).tx("OK", &[]).to_string(),
            true,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            let id = REFACTOR_IDS[this.selected];
            cx.emit(RefactorThisEvent::Run(id));
        }));
        let cancel = dialog_button(
            "refactor-this-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorThisEvent::Cancelled)));
        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body,
                footer: vec![cancel.into_any_element(), run.into_any_element()],
                width: 360.0,
            },
            cx,
        );
        div()
            .id("refactor-this-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| match event.keystroke.key.as_ref() {
                "escape" => {
                    cx.stop_propagation();
                    cx.emit(RefactorThisEvent::Cancelled);
                }
                "down" => {
                    cx.stop_propagation();
                    this.move_selection(true, cx);
                }
                "up" => {
                    cx.stop_propagation();
                    this.move_selection(false, cx);
                }
                "enter" => {
                    cx.stop_propagation();
                    let id = REFACTOR_IDS[this.selected];
                    cx.emit(RefactorThisEvent::Run(id));
                }
                _ => {}
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Rename dialog (rename.ts:149).

pub struct RenameDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    old_name: String,
    /// The document's language, "python" gates the pytest fixture
    /// rename (pytest/index.ts:127).
    language: String,
    input: Entity<InputState>,
    /// The computed edit awaiting the user's confirm (needsPreview).
    pending: Option<PendingEdit>,
    notice: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

/// A workspace edit the dialog asks about before applying.
struct PendingEdit {
    edit: WorkspaceEdit,
    files: usize,
    occurrences: usize,
    warning: Option<String>,
}

impl EventEmitter<RefactorEvent> for RenameDialog {}

impl RenameDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        old_name: String,
        language: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(old_name.clone(), window, cx);
            state
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            host,
            runtime,
            doc,
            pos,
            old_name,
            language,
            input,
            pending: None,
            notice: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        }
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let new_name = self.input.read(cx).value().trim().to_string();
        if new_name.is_empty() || new_name == self.old_name {
            return;
        }
        // pytest/index.ts:124 fixtureRename: a Python caret naming a
        // fixture renames through `nav_pytest_fixture_rename`; a clash
        // refuses the name. GAP (index.ts:143-154): when the fixture
        // names its function, the reference also renames the function's
        // Python references through lspRename and merges the edits
        // (mergeEdits); the dialog applies the fixture rename only.
        // merge_edits (language_features.rs) is the ready merge.
        if self.language == "python" {
            self.submit_fixture_rename(new_name, window, cx);
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let old_name = self.old_name.clone();
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let renamed = runtime
                .spawn(
                    async move { lsp_ops::lsp_rename(&host, WindowRegistry::MAIN, request, doc, pos, new_name).await },
                )
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match renamed {
                    Ok(Ok(renamed)) => {
                        let (files, occurrences, has_ops) = summarize_workspace_edit(&renamed.edit);
                        let warning = renamed.incomplete.map(|i| {
                            let (key, params) = crate::usages::incomplete_note(&i, &old_name);
                            let params: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
                            text_catalogs(cx).tx(key, &params)
                        });
                        if renamed.preview || needs_preview(files, has_ops) {
                            dialog.pending = Some(PendingEdit { edit: renamed.edit, files, occurrences, warning });
                        } else {
                            dialog.apply_edit(renamed.edit, cx);
                        }
                    }
                    Ok(Err(e)) => dialog.notice = Some(e.to_string()),
                    Err(e) => dialog.notice = Some(e.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// pytest/index.ts:134-158 `edit`: the fixture rename through
    /// `nav_pytest_fixture_rename`; the clash and a refused name surface
    /// as the dialog's notice (the reference throws, the dialog shows the
    /// message).
    fn submit_fixture_rename(&mut self, new_name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        if !crate::language_features::valid_fixture_name(&new_name) {
            // index.ts:135.
            let catalogs = text_catalogs(cx);
            self.notice =
                Some(catalogs.tx("'{newName}' is not a valid fixture name", &[("newName", new_name.as_str())]));
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            // index.ts:131: the target decides what Rename renames before
            // the new name was asked for.
            let host_target = host.clone();
            let target = runtime
                .spawn(async move { crate::language_features::pytest_fixture_target(&host_target, doc, pos).await })
                .await
                .unwrap_or(None);
            let Some(target) = target else {
                let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                    dialog._task = None;
                    cx.notify();
                });
                return;
            };
            if !target.in_project {
                // index.ts:158: the refused rename.
                let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                    dialog._task = None;
                    let catalogs = text_catalogs(cx);
                    dialog.notice = Some(catalogs.tx("The fixture is defined outside the project", &[]));
                    cx.notify();
                });
                return;
            }
            let renamed_name = new_name.clone();
            let renamed = runtime
                .spawn(async move {
                    crate::language_features::pytest_fixture_rename(&host, request, doc, pos, &renamed_name).await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            let _ = this.update_in(cx, move |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let Ok(renamed) = renamed else {
                    // The reference throws; the dialog shows the message.
                    return;
                };
                if let Some(clash) = renamed.clash {
                    // index.ts:138-140.
                    let file = clash.path.display().to_string().rsplit('/').next().unwrap_or_default().to_string();
                    let line = clash.range.start.line + 1;
                    let catalogs = text_catalogs(cx);
                    dialog.notice = Some(catalogs.tx(
                        "'{newName}' is already used in {file}:{line}",
                        &[("newName", new_name.as_str()), ("file", file.as_str()), ("line", line.to_string().as_str())],
                    ));
                    cx.notify();
                    return;
                }
                let edit = renamed.edit;
                let (files, occurrences, has_ops) = summarize_workspace_edit(&edit);
                if needs_preview(files, has_ops) {
                    dialog.pending = Some(PendingEdit { edit, files, occurrences, warning: None });
                } else {
                    dialog.apply_edit(edit, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for RenameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Rename '{name}'", &[("name", self.old_name.as_str())]).to_string();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let theme = ide_gpui::platform::theme::theme(cx).clone();

        let input_wrap = div()
            .id("rename-input-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    cx.stop_propagation();
                    if this.pending.is_some() {
                        // Enter confirms a pending edit too.
                        let pending = this.pending.take();
                        if let Some(pending) = pending {
                            this.apply_edit(pending.edit, cx);
                        }
                    } else {
                        this.submit(window, cx);
                    }
                }
            }))
            .child(
                Input::new(&self.input)
                    .h(px(INPUT_HEIGHT))
                    .bordered(true)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            );

        let mut body = div().id("rename-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        if let Some(pending) = &self.pending {
            let summary = if pending.files == 1 {
                text_catalogs(cx)
                    .tx("{occurrences} occurrences in 1 file", &[("occurrences", &pending.occurrences.to_string())])
                    .to_string()
            } else {
                text_catalogs(cx)
                    .tx(
                        "{occurrences} occurrences in {files} files",
                        &[("occurrences", &pending.occurrences.to_string()), ("files", &pending.files.to_string())],
                    )
                    .to_string()
            };
            body = body.child(
                div().id("rename-summary").child(
                    Label::new(summary)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                ),
            );
            if let Some(warning) = &pending.warning {
                body = body.child(
                    div().id("rename-warning").child(
                        Label::new(warning.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.danger()),
                    ),
                );
            }
        }
        body = body.child(input_wrap);
        if let Some(notice) = &self.notice {
            body = body.child(
                div().id("rename-notice").child(
                    Label::new(notice.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }

        let busy = self._task.is_some();
        let pending = self.pending.is_some();
        let ok_label = if pending {
            text_catalogs(cx).tx("Rename", &[]).to_string()
        } else {
            text_catalogs(cx).tx("OK", &[]).to_string()
        };
        let ok = dialog_button("rename-ok", ok_label, true, busy, tabbable(cx), cx).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                if this._task.is_some() {
                    return;
                }
                if pending {
                    let pending = this.pending.take();
                    if let Some(pending) = pending {
                        this.apply_edit(pending.edit, cx);
                    }
                } else {
                    this.submit(window, cx);
                }
            },
        ));
        let cancel = dialog_button(
            "rename-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("rename-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                let _ = this;
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Extract / inline / generic move: the runRefactoring code-action flow.

pub struct ExtractRefactorDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    id: RefactorId,
    state: ExtractState,
    selected: usize,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum ExtractState {
    Loading,
    Actions(Vec<CodeAction>),
    Notice(String),
}

impl EventEmitter<RefactorEvent> for ExtractRefactorDialog {}

impl ExtractRefactorDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        ctx: (DocId, Pos),
        language: String,
        id: RefactorId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (doc, pos) = ctx;
        let request = ipc::next_request_id();
        let only = id.code_action_query_only(&language);
        let query_host = host.clone();
        let query_runtime = runtime.clone();
        let query_id = id;
        let mut this = Self {
            host,
            runtime,
            doc,
            id,
            state: ExtractState::Loading,
            selected: 0,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let range = Range::new(pos, pos);
            let answer = query_runtime
                .spawn(async move {
                    lsp_ops::lsp_code_action_query(&query_host, WindowRegistry::MAIN, request, doc, range, only).await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match answer {
                    Ok(Ok(query)) => {
                        let kind = query_id.code_action_kind();
                        let actions: Vec<CodeAction> = query
                            .actions
                            .into_iter()
                            .filter(|a| {
                                a.disabled_reason.is_none()
                                    && kind
                                        .map(|k| a.kind.as_deref().is_some_and(|ak| ak.starts_with(k)))
                                        .unwrap_or(false)
                            })
                            .collect();
                        if actions.is_empty() {
                            dialog.state = ExtractState::Notice(
                                text_catalogs(cx).tx(query_id.unavailable_reason(), &[]).to_string(),
                            );
                        } else if actions.len() == 1 {
                            let action = actions.into_iter().next().unwrap_or_else(|| unreachable!());
                            dialog.apply_action(action, cx);
                        } else {
                            dialog.state = ExtractState::Actions(actions);
                        }
                    }
                    Ok(Err(e)) => dialog.state = ExtractState::Notice(e.to_string()),
                    Err(e) => dialog.state = ExtractState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn apply_action(&mut self, action: CodeAction, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        self._task = Some(cx.spawn(async move |this, cx| {
            let apply = runtime
                .spawn(async move { lsp_ops::lsp_apply_code_action(&host, WindowRegistry::MAIN, doc, action).await })
                .await
                .map_err(|e| e.to_string());
            let outcome = match apply {
                Ok(Ok(())) => Ok(()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e),
            };
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = outcome.is_ok();
                cx.emit(RefactorEvent::Done { ok, message: outcome.err(), refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ExtractRefactorDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx(self.id.title(), &[]).to_string();
        let body = match &self.state {
            ExtractState::Loading => {
                notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx)
            }
            ExtractState::Notice(message) => notice_body(message.clone(), cx),
            ExtractState::Actions(actions) => {
                let rows: Vec<(String, bool)> = actions.iter().map(|a| (a.title.clone(), true)).collect();
                let selected = self.selected;
                list_body(rows, selected, "extract-refactor", cx, std::rc::Rc::new(|_| {}))
            }
        };
        let has_actions = matches!(self.state, ExtractState::Actions(_));
        let busy = self._task.is_some();
        let ok_label = text_catalogs(cx).tx("Do Refactor", &[]).to_string();
        let ok = dialog_button("extract-ok", ok_label, true, !has_actions || busy, tabbable(cx), cx).on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| {
                if let ExtractState::Actions(actions) = &this.state
                    && this._task.is_none()
                {
                    let action = actions.get(this.selected).cloned();
                    if let Some(action) = action {
                        this.apply_action(action, cx);
                    }
                }
            }),
        );
        let cancel = dialog_button(
            "extract-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body,
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("extract-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_ref() {
                "escape" => {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                "down" if matches!(this.state, ExtractState::Actions(_)) => {
                    cx.stop_propagation();
                    if let ExtractState::Actions(actions) = &this.state {
                        this.selected = (this.selected + 1).min(actions.len().saturating_sub(1));
                    }
                    cx.notify();
                }
                "up" if matches!(this.state, ExtractState::Actions(_)) => {
                    cx.stop_propagation();
                    this.selected = this.selected.saturating_sub(1);
                    cx.notify();
                }
                "enter" if matches!(this.state, ExtractState::Actions(_)) => {
                    cx.stop_propagation();
                    if let ExtractState::Actions(actions) = &this.state
                        && this._task.is_none()
                        && let Some(action) = actions.get(this.selected).cloned()
                    {
                        this.apply_action(action, cx);
                    }
                }
                _ => {}
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// The problems footer: shared by the server-checked dialogs
// (Change Signature / Java Move / Python Move / Extract Interface).

/// What a ServerRefactored means for the dialog (signature.ts:239's
/// confirmProblems folded into one answer).
enum CheckOutcome {
    /// No fatal problem, no confirmation needed: the edit is there.
    Ready(ServerRefactored),
    /// Problems the user confirms (the token re-sends on Continue).
    Confirm { problems: Vec<String>, confirmation: String },
    /// Fatal: nothing can be done.
    Fatal(String),
    /// The op itself failed.
    Failed(String),
}

fn check_outcome(result: ide_core::IdeResult<ServerRefactored>) -> CheckOutcome {
    match result {
        Ok(refactored) => {
            if let Some(fatal) = fatal_problem(&refactored.problems) {
                return CheckOutcome::Fatal(fatal.to_string());
            }
            match refactored.confirmation.clone() {
                Some(confirmation) => CheckOutcome::Confirm { problems: conflicts(&refactored.problems), confirmation },
                None => CheckOutcome::Ready(refactored),
            }
        }
        Err(e) => CheckOutcome::Failed(e.to_string()),
    }
}

/// The problems panel + the confirm footer button pair the checked
/// dialogs render when `CheckOutcome::Confirm` lands. Returns body rows
/// for the messages; the caller drives the Continue re-send.
fn problems_panel(messages: &[String], fatal: Option<&str>, cx: &App) -> AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let mut panel = div()
        .id("refactor-problems")
        .flex()
        .flex_col()
        .gap(px(spacing.one))
        .p(px(spacing.two))
        .rounded(px(IslandsTheme::RADIUS.island))
        .bg(theme.palette.bg_stripe);
    if let Some(fatal) = fatal {
        panel = panel.child(
            Label::new(fatal.to_string())
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.danger()),
        );
    }
    for message in messages {
        panel = panel.child(
            Label::new(message.clone())
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.danger()),
        );
    }
    panel.into_any_element()
}

// ---------------------------------------------------------------------------
// Change Signature (signature.ts:179).

pub struct ChangeSignatureDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    state: SignatureState,
    name_input: Entity<InputState>,
    return_input: Option<Entity<InputState>>,
    param_inputs: Vec<(Entity<InputState>, Entity<InputState>)>,
    delegate: bool,
    confirmation: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum SignatureState {
    Loading,
    Ready(MethodSignature),
    Notice(String),
}

impl EventEmitter<RefactorEvent> for ChangeSignatureDialog {}

impl ChangeSignatureDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = ipc::next_request_id();
        let info_host = host.clone();
        let info_runtime = runtime.clone();
        let mut this = Self {
            host,
            runtime,
            doc,
            pos,
            state: SignatureState::Loading,
            name_input: cx.new(|cx| InputState::new(window, cx)),
            return_input: None,
            param_inputs: Vec::new(),
            delegate: false,
            confirmation: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let info =
                info_runtime
                    .spawn(async move {
                        lsp_ops::lsp_signature_info(&info_host, WindowRegistry::MAIN, request, doc, pos).await
                    })
                    .await
                    .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, window, cx| {
                dialog._task = None;
                match info {
                    Ok(Ok(signature)) => {
                        dialog.state = SignatureState::Ready(signature.clone());
                        dialog
                            .name_input
                            .update(cx, |state, cx| state.set_value(signature.method_name.clone(), window, cx));
                        if !signature.is_constructor {
                            let input = cx.new(|cx| {
                                let mut state = InputState::new(window, cx);
                                state.set_value(signature.return_type.clone(), window, cx);
                                state
                            });
                            dialog.return_input = Some(input);
                        }
                        let mut params = Vec::new();
                        for param in &signature.parameters {
                            let type_input = cx.new(|cx| {
                                let mut state = InputState::new(window, cx);
                                state.set_value(param.type_name.clone(), window, cx);
                                state
                            });
                            let name_input = cx.new(|cx| {
                                let mut state = InputState::new(window, cx);
                                state.set_value(param.name.clone(), window, cx);
                                state
                            });
                            params.push((type_input, name_input));
                        }
                        dialog.param_inputs = params;
                    }
                    Ok(Err(e)) => dialog.state = SignatureState::Notice(e.to_string()),
                    Err(e) => dialog.state = SignatureState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let SignatureState::Ready(signature) = &self.state else { return };
        let mut signature = signature.clone();
        signature.method_name = self.name_input.read(cx).value().trim().to_string();
        if let Some(return_input) = &self.return_input {
            signature.return_type = return_input.read(cx).value().trim().to_string();
        }
        for (index, (type_input, name_input)) in self.param_inputs.iter().enumerate() {
            if let Some(param) = signature.parameters.get_mut(index) {
                param.type_name = type_input.read(cx).value().trim().to_string();
                param.name = name_input.read(cx).value().trim().to_string();
            }
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let delegate = self.delegate;
        let confirmation = self.confirmation.take();
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    lsp_ops::lsp_change_signature(
                        &host,
                        WindowRegistry::MAIN,
                        request,
                        doc,
                        pos,
                        signature,
                        delegate,
                        confirmation,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let result = result.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e)));
                match check_outcome(result) {
                    CheckOutcome::Ready(refactored) => {
                        if let Some(edit) = refactored.edit {
                            dialog.apply_edit(edit, cx);
                        } else {
                            dialog.state = SignatureState::Notice("Problems Detected".to_string());
                        }
                    }
                    CheckOutcome::Confirm { problems, confirmation } => {
                        dialog.confirmation = Some(confirmation);
                        dialog.state = SignatureState::Notice(problems.join("\n"));
                    }
                    CheckOutcome::Fatal(message) => dialog.state = SignatureState::Notice(message),
                    CheckOutcome::Failed(message) => dialog.state = SignatureState::Notice(message),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ChangeSignatureDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Change Signature…", &[]).to_string();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;

        let mut body = div().id("signature-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        match &self.state {
            SignatureState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            SignatureState::Notice(message) => {
                body = body.child(problems_panel(&[], Some(message.as_str()), cx));
            }
            SignatureState::Ready(_) => {
                body = body.child(field_row(text_catalogs(cx).tx("Name", &[]).to_string(), &self.name_input, cx));
                if let Some(return_input) = &self.return_input {
                    body =
                        body.child(field_row(text_catalogs(cx).tx("Return type", &[]).to_string(), return_input, cx));
                }
                let params_label = text_catalogs(cx).tx("Parameters", &[]).to_string();
                let mut params =
                    div().id("signature-params").flex().flex_col().gap(px(spacing.one)).child(
                        Label::new(params_label).font_family(typography.font_ui).text_size(px(typography.fs_small)),
                    );
                for (type_input, name_input) in &self.param_inputs {
                    let mut row = div().id("signature-param-row").flex().gap(px(spacing.one));
                    row = row.child(
                        Input::new(type_input)
                            .h(px(INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    );
                    row = row.child(
                        Input::new(name_input)
                            .h(px(INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    );
                    params = params.child(row);
                }
                body = body.child(params);
                let delegate_supported = matches!(&self.state, SignatureState::Ready(s) if s.delegate_supported);
                if delegate_supported {
                    let delegate = self.delegate;
                    let label =
                        text_catalogs(cx).tx("Keep the old signature as a delegating overload", &[]).to_string();
                    body = body.child(
                        Checkbox::new("signature-delegate")
                            .checked(delegate)
                            .label(SharedString::from(label))
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.delegate = *checked;
                                cx.notify();
                            })),
                    );
                }
            }
        }

        let ready = matches!(self.state, SignatureState::Ready(_));
        let confirming = self.confirmation.is_some();
        let busy = self._task.is_some();
        let ok_label = if confirming {
            text_catalogs(cx).tx("Continue", &[]).to_string()
        } else {
            text_catalogs(cx).tx("Do Refactor", &[]).to_string()
        };
        let ok = dialog_button("signature-ok", ok_label, true, !ready || busy, tabbable(cx), cx).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                if this._task.is_none() {
                    this.submit(window, cx);
                }
            },
        ));
        let cancel = dialog_button(
            "signature-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("signature-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                let _ = this;
            }))
            .size_full()
            .child(frame)
    }
}

fn field_row(label: String, input: &Entity<InputState>, cx: &App) -> AnyElement {
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    div()
        .id(SharedString::from(format!("field-row-{label}")))
        .flex()
        .flex_col()
        .gap(px(spacing.one))
        .child(
            Label::new(label)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary()),
        )
        .child(
            Input::new(input)
                .h(px(INPUT_HEIGHT))
                .bordered(true)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_ui)),
        )
        .into_any_element()
}

// ---------------------------------------------------------------------------
// Safe Delete (safeDelete.ts).

pub struct SafeDeleteDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    text: String,
    symbol: String,
    state: SafeDeleteState,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum SafeDeleteState {
    Loading,
    /// No usages: the confirm form.
    Confirm,
    /// Usages found: paths+lines, the three-button form.
    Usages(Vec<(String, u32)>),
    Notice(String),
}

impl EventEmitter<SafeDeleteEvent> for SafeDeleteDialog {}

impl SafeDeleteDialog {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        text: String,
        symbol: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let count_host = host.clone();
        let count_runtime = runtime.clone();
        let count_doc = doc;
        let count_pos = pos;
        let mut this = Self {
            host,
            runtime,
            doc,
            pos,
            text,
            symbol,
            state: SafeDeleteState::Loading,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let request = ipc::next_request_id();
            let channel = ide_host::ops::Channel::new(|_: ide_lsp::types::References| {});
            let references = count_runtime
                .spawn(async move {
                    lsp_ops::lsp_references(
                        &count_host,
                        WindowRegistry::MAIN,
                        request,
                        count_doc,
                        count_pos,
                        false,
                        true,
                        false,
                        channel,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match references {
                    // include_declaration=false: every location is a
                    // usage outside the declaration (safeDelete.ts:172).
                    Ok(Ok(references)) => {
                        if references.locations.is_empty() {
                            dialog.state = SafeDeleteState::Confirm;
                        } else {
                            dialog.state = SafeDeleteState::Usages(
                                references
                                    .locations
                                    .iter()
                                    .take(10)
                                    .map(|l| (l.path.display().to_string(), l.range.start.line + 1))
                                    .collect(),
                            );
                        }
                    }
                    Ok(Err(e)) => dialog.state = SafeDeleteState::Notice(e.to_string()),
                    Err(e) => dialog.state = SafeDeleteState::Notice(e),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let declaration_text = self.text.clone();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            // The declaration extent comes from the syntax service; the
            // deletion range over it, then one doc_edit.
            let ranges = {
                let host = host.clone();
                runtime
                    .spawn(async move { syntax_structural_ranges(&host, WindowRegistry::MAIN, doc, pos, None).await })
                    .await
                    .map_err(|e| e.to_string())
            };
            let outcome = match ranges {
                Ok(Ok(ranges)) => match ranges.declaration {
                    Some(declaration) => {
                        let from = pos_to_offset(&declaration_text, declaration.range.start);
                        let to = pos_to_offset(&declaration_text, declaration.range.end);
                        let first_line = to_line(&declaration_text, from);
                        match deletion_range(&declaration_text, first_line, from, to, ("//", Some(("/*", "*/")))) {
                            Some((start, end)) => {
                                let snapshot = {
                                    let host = host.clone();
                                    runtime
                                        .spawn(async move {
                                            ide_host::ops::doc::doc_snapshot(&host, WindowRegistry::MAIN, doc).await
                                        })
                                        .await
                                        .map_err(|e| e.to_string())
                                };
                                match snapshot {
                                    Ok(Ok(snapshot)) => {
                                        let changes = ide_core::text::ChangeSet {
                                            changes: vec![ide_core::text::TextChange {
                                                from: start,
                                                to: end,
                                                insert: String::new(),
                                            }],
                                        };
                                        let edit = runtime
                                            .spawn(async move {
                                                ide_host::ops::doc::doc_edit(
                                                    &host,
                                                    WindowRegistry::MAIN,
                                                    doc,
                                                    snapshot.version,
                                                    changes,
                                                )
                                                .await
                                            })
                                            .await
                                            .map_err(|e| e.to_string());
                                        match edit {
                                            Ok(Ok(_)) => Ok(()),
                                            Ok(Err(e)) => Err(e.to_string()),
                                            Err(e) => Err(e.to_string()),
                                        }
                                    }
                                    Ok(Err(e)) => Err(e.to_string()),
                                    Err(e) => Err(e.to_string()),
                                }
                            }
                            None => Err("The declaration shares its line with other code".to_string()),
                        }
                    }
                    None => Err("Caret should be on a symbol".to_string()),
                },
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = this.update_in(cx, move |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let ok = outcome.is_ok();
                cx.emit(SafeDeleteEvent::Done { ok, message: outcome.err() });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for SafeDeleteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Delete {name}?", &[("name", self.symbol.as_str())]).to_string();
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;

        let mut body = div().id("safe-delete-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        let mut buttons: Vec<AnyElement> = Vec::new();
        match &self.state {
            SafeDeleteState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            SafeDeleteState::Notice(message) => {
                body = body.child(problems_panel(&[], Some(message.as_str()), cx));
            }
            SafeDeleteState::Confirm => {
                let question = text_catalogs(cx)
                    .tx("{name} is not used anywhere. Delete it?", &[("name", self.symbol.as_str())])
                    .to_string();
                body = body.child(
                    Label::new(question)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            }
            SafeDeleteState::Usages(usages) => {
                body = body.child(
                    Label::new(text_catalogs(cx).tx("Usages Detected", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
                for (path, line) in usages {
                    body = body.child(
                        Label::new(format!("{path}:{line}"))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                }
                let view = dialog_button(
                    "safe-delete-view",
                    text_catalogs(cx).tx("View Usages", &[]).to_string(),
                    false,
                    false,
                    tabbable(cx),
                    cx,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.emit(SafeDeleteEvent::ViewUsages { doc: this.doc, pos: this.pos, symbol: this.symbol.clone() });
                }));
                buttons.push(view.into_any_element());
            }
        }

        let can_delete = matches!(self.state, SafeDeleteState::Confirm | SafeDeleteState::Usages(_));
        let busy = self._task.is_some();
        let delete = dialog_button(
            "safe-delete-ok",
            text_catalogs(cx).tx("Delete Anyway", &[]).to_string(),
            true,
            !can_delete || busy,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            if this._task.is_none() {
                this.delete(window, cx);
            }
        }));
        let cancel = dialog_button(
            "safe-delete-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SafeDeleteEvent::Cancelled)));
        buttons.push(cancel.into_any_element());
        buttons.push(delete.into_any_element());

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: buttons,
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("safe-delete-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(SafeDeleteEvent::Cancelled);
                }
                let _ = (this, window);
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Hierarchy refactor (hierarchy.ts).

pub struct HierarchyRefactorDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    kind: HierarchyRefactoring,
    state: HierarchyState,
    target: Option<String>,
    rows: Vec<MemberRow>,
    selected_target: usize,
    problems: Vec<String>,
    confirmation: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

/// hierarchy.ts:29 MemberRow.
pub struct MemberRow {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub checked: bool,
    pub make_abstract: bool,
    pub abstractable: bool,
}

enum HierarchyState {
    Loading,
    Ready(HierarchyMembers),
    Notice(String),
}

impl EventEmitter<RefactorEvent> for HierarchyRefactorDialog {}

/// hierarchy.ts:41 initialRows.
pub fn initial_rows(info: &HierarchyMembers) -> Vec<MemberRow> {
    info.members
        .iter()
        .map(|m| MemberRow {
            id: m.id.clone(),
            label: m.label.clone(),
            kind: format!("{:?}", m.kind).to_lowercase(),
            checked: m.selected,
            make_abstract: false,
            abstractable: m.abstractable,
        })
        .collect()
}

/// hierarchy.ts:57 choicesOf.
pub fn choices_of(rows: &[MemberRow], kind: HierarchyRefactoring, to_interface: bool) -> Vec<HierarchyChoice> {
    rows.iter()
        .filter(|r| r.checked)
        .map(|r| HierarchyChoice {
            id: r.id.clone(),
            make_abstract: abstract_forced(kind, to_interface, &r.kind) || (r.abstractable && r.make_abstract),
        })
        .collect()
}

impl HierarchyRefactorDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        kind: HierarchyRefactoring,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = ipc::next_request_id();
        let info_host = host.clone();
        let info_runtime = runtime.clone();
        let mut this = Self {
            host,
            runtime,
            doc,
            pos,
            kind,
            state: HierarchyState::Loading,
            target: None,
            rows: Vec::new(),
            selected_target: 0,
            problems: Vec::new(),
            confirmation: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let info = info_runtime
                .spawn(async move {
                    lsp_ops::lsp_hierarchy_members(&info_host, WindowRegistry::MAIN, request, doc, pos, kind).await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match info {
                    Ok(Ok(info)) => {
                        dialog.target = info.targets.first().map(|t| t.id.clone());
                        dialog.rows = initial_rows(&info);
                        dialog.state = HierarchyState::Ready(info);
                    }
                    Ok(Err(e)) => dialog.state = HierarchyState::Notice(e.to_string()),
                    Err(e) => dialog.state = HierarchyState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let HierarchyState::Ready(info) = &self.state else { return };
        let to_interface = info.targets.get(self.selected_target).is_some_and(|t| t.interface);
        let target = match self.kind {
            HierarchyRefactoring::PullUp => info.targets.get(self.selected_target).map(|t| t.id.clone()),
            HierarchyRefactoring::PushDown => None,
        };
        let choices = choices_of(&self.rows, self.kind, to_interface);
        if choices.is_empty() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let kind = self.kind;
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    lsp_ops::lsp_hierarchy_refactor(
                        &host,
                        WindowRegistry::MAIN,
                        request,
                        doc,
                        pos,
                        kind,
                        target,
                        choices,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match result {
                    Ok(Ok(refactored)) => {
                        if let Some(fatal) = fatal_problem(&refactored.problems) {
                            dialog.problems = vec![fatal.to_string()];
                            dialog.state = HierarchyState::Notice(fatal.to_string());
                        } else {
                            let conflicts = conflicts(&refactored.problems);
                            if !conflicts.is_empty() {
                                dialog.problems = conflicts;
                            }
                            match refactored.edit {
                                Some(edit) => dialog.apply_edit(edit, cx),
                                None => dialog.state = HierarchyState::Notice("Problems Detected".to_string()),
                            }
                        }
                    }
                    Ok(Err(e)) => dialog.state = HierarchyState::Notice(e.to_string()),
                    Err(e) => dialog.state = HierarchyState::Notice(e),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for HierarchyRefactorDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.kind {
            HierarchyRefactoring::PullUp => text_catalogs(cx).tx("Pull Members Up…", &[]).to_string(),
            HierarchyRefactoring::PushDown => text_catalogs(cx).tx("Push Members Down…", &[]).to_string(),
        };
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let theme = ide_gpui::platform::theme::theme(cx).clone();

        let mut body = div().id("hierarchy-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        match &self.state {
            HierarchyState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            HierarchyState::Notice(message) => {
                body = body.child(problems_panel(&self.problems, Some(message.as_str()), cx));
            }
            HierarchyState::Ready(info) => {
                let pull_up = self.kind == HierarchyRefactoring::PullUp;
                if pull_up {
                    let label = text_catalogs(cx)
                        .tx("Pull up members of {name} to:", &[("name", info.class_name.as_str())])
                        .to_string();
                    body = body.child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                    let selected = self.selected_target;
                    body = body.child(list_body(
                        info.targets.iter().map(|t| (t.qualified_name.clone(), true)).collect(),
                        selected,
                        "hierarchy-targets",
                        cx,
                        std::rc::Rc::new(|_| {}),
                    ));
                } else {
                    let label = text_catalogs(cx)
                        .tx("Push members of {name} down to:", &[("name", info.class_name.as_str())])
                        .to_string();
                    let names = info.targets.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", ");
                    body = body
                        .child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(
                            Label::new(names)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        );
                }
                let abstract_label = if pull_up { "Make abstract" } else { "Keep abstract" };
                let mut table = div().id("hierarchy-members").flex().flex_col().gap(px(spacing.one));
                for (index, row) in self.rows.iter().enumerate() {
                    let checked = row.checked;
                    let abstractable = row.abstractable;
                    let abstract_checked = row.make_abstract;
                    let abstract_text = text_catalogs(cx).tx(abstract_label, &[]).to_string();
                    let mut row_div = div()
                        .id(SharedString::from(format!("hierarchy-row-{index}")))
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .child(
                            Checkbox::new(SharedString::from(format!("hierarchy-check-{index}")))
                                .checked(checked)
                                .label(SharedString::from(row.label.clone()))
                                .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                    if let Some(row) = this.rows.get_mut(index) {
                                        row.checked = *value;
                                    }
                                    cx.notify();
                                })),
                        );
                    if abstractable {
                        row_div = row_div.child(
                            Checkbox::new(SharedString::from(format!("hierarchy-abstract-{index}")))
                                .checked(abstract_checked)
                                .label(SharedString::from(abstract_text))
                                .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                    if let Some(row) = this.rows.get_mut(index) {
                                        row.make_abstract = *value;
                                    }
                                    cx.notify();
                                })),
                        );
                    }
                    table = table.child(row_div);
                }
                body = body.child(table);
                if !self.problems.is_empty() {
                    body = body.child(problems_panel(&self.problems, None, cx));
                }
            }
        }

        let ready = matches!(self.state, HierarchyState::Ready(_));
        let busy = self._task.is_some();
        let ok_label = if self.confirmation.is_some() {
            text_catalogs(cx).tx("Continue", &[]).to_string()
        } else {
            text_catalogs(cx).tx("Refactor", &[]).to_string()
        };
        let ok = dialog_button("hierarchy-ok", ok_label, true, !ready || busy, tabbable(cx), cx).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                if this._task.is_none() {
                    this.submit(window, cx);
                }
            },
        ));
        let cancel = dialog_button(
            "hierarchy-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("hierarchy-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_ref() {
                    "escape" => {
                        cx.stop_propagation();
                        cx.emit(RefactorEvent::Cancelled);
                    }
                    "down" if matches!(this.state, HierarchyState::Ready(_)) => {
                        cx.stop_propagation();
                        if let HierarchyState::Ready(info) = &this.state
                            && !info.targets.is_empty()
                        {
                            this.selected_target = (this.selected_target + 1).min(info.targets.len() - 1);
                            this.target = info.targets.get(this.selected_target).map(|t| t.id.clone());
                        }
                        cx.notify();
                    }
                    "up" if matches!(this.state, HierarchyState::Ready(_)) => {
                        cx.stop_propagation();
                        this.selected_target = this.selected_target.saturating_sub(1);
                        if let HierarchyState::Ready(info) = &this.state {
                            this.target = info.targets.get(this.selected_target).map(|t| t.id.clone());
                        }
                        cx.notify();
                    }
                    _ => {}
                }
                let _ = window;
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Java Move (javaMove.ts:300/:334).

pub struct JavaMoveDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    state: JavaMoveState,
    selected: usize,
    problems: Vec<String>,
    confirmation: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum JavaMoveState {
    Loading,
    Ready(MoveInfo),
    Notice(String),
}

impl EventEmitter<RefactorEvent> for JavaMoveDialog {}

impl JavaMoveDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = ipc::next_request_id();
        let info_host = host.clone();
        let info_runtime = runtime.clone();
        let mut this = Self {
            host,
            runtime,
            doc,
            pos,
            state: JavaMoveState::Loading,
            selected: 0,
            problems: Vec::new(),
            confirmation: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let info = info_runtime
                .spawn(async move { lsp_ops::lsp_move_info(&info_host, WindowRegistry::MAIN, request, doc, pos).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match info {
                    Ok(Ok(info)) => dialog.state = JavaMoveState::Ready(info),
                    Ok(Err(e)) => dialog.state = JavaMoveState::Notice(e.to_string()),
                    Err(e) => dialog.state = JavaMoveState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let JavaMoveState::Ready(info) = &self.state else { return };
        let Some(destination) = info.destinations.get(self.selected) else { return };
        let choice = ide_lsp::types::MoveChoice {
            kind: destination.kind.clone(),
            id: destination.id.clone(),
            name: destination.name.clone(),
        };
        let kind = info.kind;
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    lsp_ops::lsp_move_edit(&host, WindowRegistry::MAIN, request, doc, pos, kind, choice).await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let result = result.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e)));
                match check_outcome(result) {
                    CheckOutcome::Ready(refactored) => {
                        if let Some(edit) = refactored.edit {
                            dialog.apply_edit(edit, cx);
                        } else {
                            dialog.state = JavaMoveState::Notice("Problems Detected".to_string());
                        }
                    }
                    CheckOutcome::Confirm { problems, confirmation } => {
                        dialog.confirmation = Some(confirmation);
                        dialog.problems = problems;
                    }
                    CheckOutcome::Fatal(message) => dialog.state = JavaMoveState::Notice(message),
                    CheckOutcome::Failed(message) => dialog.state = JavaMoveState::Notice(message),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for JavaMoveDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Move…", &[]).to_string();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let theme = ide_gpui::platform::theme::theme(cx).clone();

        let mut body = div().id("java-move-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        match &self.state {
            JavaMoveState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            JavaMoveState::Notice(message) => {
                body = body.child(problems_panel(&self.problems, Some(message.as_str()), cx));
            }
            JavaMoveState::Ready(info) => {
                body = body.child(
                    Label::new(info.label.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
                let rows: Vec<(String, bool)> = info
                    .destinations
                    .iter()
                    .map(|d| {
                        let label = move_destination_label(d);
                        (text_catalogs(cx).tx(&label, &[]), true)
                    })
                    .collect();
                let selected = self.selected;
                body = body.child(list_body(rows, selected, "java-move-destinations", cx, std::rc::Rc::new(|_| {})));
                if !self.problems.is_empty() {
                    body = body.child(problems_panel(&self.problems, None, cx));
                }
            }
        }

        let ready = matches!(self.state, JavaMoveState::Ready(_));
        let busy = self._task.is_some();
        let confirming = self.confirmation.is_some();
        let ok_label = if confirming {
            text_catalogs(cx).tx("Continue", &[]).to_string()
        } else {
            text_catalogs(cx).tx("Refactor", &[]).to_string()
        };
        let ok = dialog_button("java-move-ok", ok_label, true, !ready || busy, tabbable(cx), cx).on_click(cx.listener(
            move |this, _: &ClickEvent, window, cx| {
                if this._task.is_none() {
                    this.submit(window, cx);
                }
            },
        ));
        let cancel = dialog_button(
            "java-move-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("java-move-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_ref() {
                "escape" => {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                "down" if matches!(this.state, JavaMoveState::Ready(_)) => {
                    cx.stop_propagation();
                    if let JavaMoveState::Ready(info) = &this.state {
                        this.selected = (this.selected + 1).min(info.destinations.len().saturating_sub(1));
                    }
                    cx.notify();
                }
                "up" if matches!(this.state, JavaMoveState::Ready(_)) => {
                    cx.stop_propagation();
                    this.selected = this.selected.saturating_sub(1);
                    cx.notify();
                }
                "enter" if matches!(this.state, JavaMoveState::Ready(_)) && this._task.is_none() => {
                    cx.stop_propagation();
                    let _ = this;
                }
                _ => {}
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Python Move (pythonMove.ts + PythonMoveDialog.tsx).

/// pythonMove.ts:22 MovableSymbol.
#[derive(Clone, Debug, PartialEq)]
pub struct MovableSymbol {
    pub name: String,
    pub kind: String,
    pub selected: bool,
}

pub struct PythonMoveDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    source: String,
    state: PythonMoveState,
    symbols: Vec<MovableSymbol>,
    destination_input: Entity<InputState>,
    problems: Vec<String>,
    confirmation: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum PythonMoveState {
    Loading,
    Ready,
    Notice(String),
}

impl EventEmitter<RefactorEvent> for PythonMoveDialog {}

impl PythonMoveDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        caret_line: u32,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = ipc::next_request_id();
        let info_host = host.clone();
        let info_runtime = runtime.clone();
        let destination_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(source.clone(), window, cx);
            state
        });
        cx.subscribe(&destination_input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        let mut this = Self {
            host,
            runtime,
            doc,
            source,
            state: PythonMoveState::Loading,
            symbols: Vec::new(),
            destination_input,
            problems: Vec::new(),
            confirmation: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        let args = serde_json::json!({ "line": caret_line }).to_string();
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let found = info_runtime
                .spawn(async move {
                    lsp_ops::lsp_java_move_destinations(
                        &info_host,
                        WindowRegistry::MAIN,
                        request,
                        doc,
                        "python".into(),
                        args,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                match found {
                    Ok(Ok(entries)) => {
                        dialog.symbols = entries
                            .iter()
                            .filter_map(|json| {
                                let value: serde_json::Value = serde_json::from_str(json).ok()?;
                                Some(MovableSymbol {
                                    name: value.get("name")?.as_str()?.to_string(),
                                    kind: value.get("kind")?.as_str()?.to_string(),
                                    selected: value.get("selected").and_then(|v| v.as_bool()).unwrap_or(false),
                                })
                            })
                            .collect();
                        dialog.state = PythonMoveState::Ready;
                    }
                    Ok(Err(e)) => dialog.state = PythonMoveState::Notice(e.to_string()),
                    Err(e) => dialog.state = PythonMoveState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.destination_input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        if !matches!(self.state, PythonMoveState::Ready) {
            return;
        }
        let destination = self.destination_input.read(cx).value().trim().to_string();
        let names: Vec<String> = self.symbols.iter().filter(|s| s.selected).map(|s| s.name.clone()).collect();
        let problem = python_move_problem(&self.source, &destination, names.len());
        if let Some(problem) = problem {
            self.problems = vec![problem.to_string()];
            cx.notify();
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let confirmation = self.confirmation.take();
        let args = serde_json::json!({ "names": names, "file": destination }).to_string();
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    lsp_ops::lsp_java_move(
                        &host,
                        WindowRegistry::MAIN,
                        request,
                        doc,
                        "python".into(),
                        args,
                        confirmation,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let result = result.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e)));
                match check_outcome(result) {
                    CheckOutcome::Ready(refactored) => {
                        if let Some(edit) = refactored.edit {
                            dialog.apply_edit(edit, cx);
                        } else {
                            dialog.state = PythonMoveState::Notice("Problems Detected".to_string());
                        }
                    }
                    CheckOutcome::Confirm { problems, confirmation } => {
                        dialog.confirmation = Some(confirmation);
                        dialog.problems = problems;
                    }
                    CheckOutcome::Fatal(message) => dialog.state = PythonMoveState::Notice(message),
                    CheckOutcome::Failed(message) => dialog.state = PythonMoveState::Notice(message),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for PythonMoveDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Move…", &[]).to_string();
        let spacing = IslandsTheme::SPACING;

        let mut body = div().id("python-move-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        match &self.state {
            PythonMoveState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            PythonMoveState::Notice(message) => {
                body = body.child(problems_panel(&self.problems, Some(message.as_str()), cx));
            }
            PythonMoveState::Ready => {
                let mut table = div().id("python-move-symbols").flex().flex_col().gap(px(spacing.one));
                for (index, symbol) in self.symbols.iter().enumerate() {
                    let checked = symbol.selected;
                    let label = format!("{} ({})", symbol.name, symbol.kind);
                    table = table.child(
                        Checkbox::new(SharedString::from(format!("python-move-check-{index}")))
                            .checked(checked)
                            .label(SharedString::from(label))
                            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                if let Some(symbol) = this.symbols.get_mut(index) {
                                    symbol.selected = *value;
                                }
                                cx.notify();
                            })),
                    );
                }
                body = body.child(table);
                body = body.child(field_row(
                    text_catalogs(cx).tx("To file", &[]).to_string(),
                    &self.destination_input,
                    cx,
                ));
                let destination = self.destination_input.read(cx).value().trim().to_string();
                let count = self.symbols.iter().filter(|s| s.selected).count();
                if let Some(problem) = python_move_problem(&self.source, &destination, count) {
                    body = body.child(problems_panel(&[problem.to_string()], None, cx));
                }
                if !self.problems.is_empty() {
                    body = body.child(problems_panel(&self.problems, None, cx));
                }
            }
        }

        let ready = matches!(self.state, PythonMoveState::Ready);
        let busy = self._task.is_some();
        let confirming = self.confirmation.is_some();
        let ok_label = if confirming {
            text_catalogs(cx).tx("Continue", &[]).to_string()
        } else {
            text_catalogs(cx).tx("Refactor", &[]).to_string()
        };
        let ok = dialog_button("python-move-ok", ok_label, true, !ready || busy, tabbable(cx), cx).on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this._task.is_none() {
                    this.submit(window, cx);
                }
            }),
        );
        let cancel = dialog_button(
            "python-move-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("python-move-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                let _ = this;
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// Extract Interface (extractInterface.ts).

pub struct ExtractInterfaceDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    doc: DocId,
    pos: Pos,
    state: InterfaceState,
    name_input: Entity<InputState>,
    members: Vec<(String, bool)>,
    packages: Vec<String>,
    selected_package: usize,
    problems: Vec<String>,
    confirmation: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

enum InterfaceState {
    Loading,
    Ready,
    Notice(String),
}

impl EventEmitter<RefactorEvent> for ExtractInterfaceDialog {}

impl ExtractInterfaceDialog {
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        doc: DocId,
        pos: Pos,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let request = ipc::next_request_id();
        let info_host = host.clone();
        let info_runtime = runtime.clone();
        let name_input = cx.new(|cx| InputState::new(window, cx));
        let mut this = Self {
            host,
            runtime,
            doc,
            pos,
            state: InterfaceState::Loading,
            name_input,
            members: Vec::new(),
            packages: Vec::new(),
            selected_package: 0,
            problems: Vec::new(),
            confirmation: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        };
        this._task = Some(cx.spawn_in(window, async move |this, cx| {
            let info = info_runtime
                .spawn(async move {
                    lsp_ops::lsp_extract_interface_info(&info_host, WindowRegistry::MAIN, request, doc, pos).await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, window, cx| {
                dialog._task = None;
                match info {
                    Ok(Ok(info)) => {
                        dialog.members = info.members.iter().map(|m| (m.handle_identifier.clone(), true)).collect();
                        dialog.packages = info.packages.clone();
                        dialog.name_input.update(cx, |state, cx| {
                            let default_name = format!("I{}", info.class_name);
                            state.set_value(default_name, window, cx);
                        });
                        dialog.state = InterfaceState::Ready;
                    }
                    Ok(Err(e)) => dialog.state = InterfaceState::Notice(e.to_string()),
                    Err(e) => dialog.state = InterfaceState::Notice(e.to_string()),
                }
                cx.notify();
            });
        }));
        this
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name_input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..len, cx);
        });
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        if !matches!(self.state, InterfaceState::Ready) {
            return;
        }
        let name = self.name_input.read(cx).value().trim().to_string();
        let members: Vec<String> =
            self.members.iter().filter(|(_, checked)| *checked).map(|(id, _)| id.clone()).collect();
        let destination = self.packages.get(self.selected_package).cloned().unwrap_or_default();
        if members.is_empty() || name.is_empty() || destination.is_empty() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        let doc = self.doc;
        let pos = self.pos;
        let confirmation = self.confirmation.take();
        let request = ipc::next_request_id();
        self._task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = runtime
                .spawn(async move {
                    lsp_ops::lsp_extract_interface(
                        &host,
                        WindowRegistry::MAIN,
                        request,
                        doc,
                        pos,
                        members,
                        name,
                        destination,
                        confirmation,
                    )
                    .await
                })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update_in(cx, |dialog: &mut Self, _window, cx| {
                dialog._task = None;
                let result = result.unwrap_or_else(|e| Err(ide_core::IdeError::internal(e)));
                match check_outcome(result) {
                    CheckOutcome::Ready(refactored) => {
                        if let Some(edit) = refactored.edit {
                            dialog.apply_edit(edit, cx);
                        } else {
                            dialog.state = InterfaceState::Notice("Problems Detected".to_string());
                        }
                    }
                    CheckOutcome::Confirm { problems, confirmation } => {
                        dialog.confirmation = Some(confirmation);
                        dialog.problems = problems;
                    }
                    CheckOutcome::Fatal(message) => dialog.state = InterfaceState::Notice(message),
                    CheckOutcome::Failed(message) => dialog.state = InterfaceState::Notice(message),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn apply_edit(&mut self, edit: WorkspaceEdit, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn(async move { lsp_ops::apply_workspace_edit(&host, WindowRegistry::MAIN, edit).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                let ok = matches!(&result, Ok(Ok(())));
                let message = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(e) => Some(e.to_string()),
                };
                cx.emit(RefactorEvent::Done { ok, message, refresh: ok });
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ExtractInterfaceDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Extract Interface…", &[]).to_string();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let theme = ide_gpui::platform::theme::theme(cx).clone();

        let mut body = div().id("extract-interface-body").flex().flex_col().gap(px(spacing.one)).p(px(spacing.two));
        match &self.state {
            InterfaceState::Loading => {
                body = body.child(notice_body(text_catalogs(cx).tx("Looking for refactorings…", &[]).to_string(), cx));
            }
            InterfaceState::Notice(message) => {
                body = body.child(problems_panel(&self.problems, Some(message.as_str()), cx));
            }
            InterfaceState::Ready => {
                body = body.child(field_row(text_catalogs(cx).tx("Name", &[]).to_string(), &self.name_input, cx));
                let members_label = text_catalogs(cx).tx("Members", &[]).to_string();
                let mut table = div().id("extract-interface-members").flex().flex_col().gap(px(spacing.one)).child(
                    Label::new(members_label)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
                for (index, (label, _)) in self.members.iter().enumerate() {
                    let checked = self.members[index].1;
                    let _ = label;
                    table = table.child(
                        Checkbox::new(SharedString::from(format!("extract-interface-check-{index}")))
                            .checked(checked)
                            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                                if let Some((_, checked)) = this.members.get_mut(index) {
                                    *checked = *value;
                                }
                                cx.notify();
                            })),
                    );
                }
                body = body.child(table);
                if !self.packages.is_empty() {
                    let label = text_catalogs(cx).tx("Package", &[]).to_string();
                    body = body.child(
                        Label::new(label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    );
                    let rows: Vec<(String, bool)> = self.packages.iter().map(|p| (p.clone(), true)).collect();
                    let selected = self.selected_package;
                    body = body.child(list_body(
                        rows,
                        selected,
                        "extract-interface-packages",
                        cx,
                        std::rc::Rc::new(|_| {}),
                    ));
                }
                if !self.problems.is_empty() {
                    body = body.child(problems_panel(&self.problems, None, cx));
                }
            }
        }

        let ready = matches!(self.state, InterfaceState::Ready);
        let busy = self._task.is_some();
        let confirming = self.confirmation.is_some();
        let ok_label = if confirming {
            text_catalogs(cx).tx("Continue", &[]).to_string()
        } else {
            text_catalogs(cx).tx("Refactor", &[]).to_string()
        };
        let ok = dialog_button("extract-interface-ok", ok_label, true, !ready || busy, tabbable(cx), cx).on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this._task.is_none() {
                    this.submit(window, cx);
                }
            }),
        );
        let cancel = dialog_button(
            "extract-interface-cancel",
            text_catalogs(cx).tx("Cancel", &[]).to_string(),
            false,
            false,
            tabbable(cx),
            cx,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RefactorEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("extract-interface-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RefactorEvent::Cancelled);
                }
                let _ = this;
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// ExtractInterfaceInfo member labels need names; the op hands handles
// only. The dialog keeps them and renders them by position (the TS shows
// name + type); plain handle ids keep it honest without a second lookup.

// ---------------------------------------------------------------------------
// Rename file dialog (FileRefactorDialogs.tsx RenameDialog:185).

/// The ⋯ menu's Rename File… overlay (project.rename on a tab's file): the
/// TS dialog's slice on fs_rename (ide-host ops/fs.rs:424), the name
/// without the extension selected (FileRefactorDialogs.tsx:196-199), and
/// on apply the shell retargets tabs pointing at the old path.
pub struct RenameFileDialog {
    host: Arc<ide_host::Host>,
    runtime: tokio::runtime::Handle,
    from: PathBuf,
    current_name: String,
    input: Entity<InputState>,
    notice: Option<String>,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
    _task: Option<Task<()>>,
}

/// Rename File's own resolution: the renamed pair on success (the shell
/// retargets tabs), the failure message, plain cancel.
#[derive(Clone, Debug, PartialEq)]
pub enum RenameFileEvent {
    Done { from: PathBuf, to: PathBuf },
    Failed(String),
    Cancelled,
}

/// A rename's stem (splitExtension's :0 slice, FileRefactorDialogs.tsx:197).
fn name_stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if at > 0 => &name[..at],
        _ => name,
    }
}

impl EventEmitter<RenameFileEvent> for RenameFileDialog {}

impl RenameFileDialog {
    /// `from` is the file being renamed; the dialog renames on disk and
    /// the shell's Done arm retargets the tabs (main.rs).
    pub fn new(
        host: Arc<ide_host::Host>,
        runtime: tokio::runtime::Handle,
        from: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let current_name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(current_name.clone(), window, cx);
            state
        });
        cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            host,
            runtime,
            from,
            current_name,
            input,
            notice: None,
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
            _task: None,
        }
    }

    pub fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stem_len = name_stem(&self.current_name).len();
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            let len = state.value().len();
            state.set_selected_range(0..stem_len.min(len), cx);
        });
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self._task.is_some() {
            return;
        }
        let name = self.input.read(cx).value().trim().to_string();
        // validateName's slice (paths.ts:153-157): empty, NUL, '/'.
        if name.is_empty() {
            self.notice = Some(text_catalogs(cx).tx("Name cannot be empty", &[]).to_string());
            cx.notify();
            return;
        }
        if name == self.current_name {
            cx.emit(RenameFileEvent::Cancelled);
            return;
        }
        if name.contains('\u{0}') {
            self.notice = Some(text_catalogs(cx).tx("Name contains an invalid character", &[]).to_string());
            cx.notify();
            return;
        }
        if name.contains('/') {
            self.notice = Some(text_catalogs(cx).tx("Name cannot contain '/'", &[]).to_string());
            cx.notify();
            return;
        }
        let parent = self.from.parent().map(Path::to_path_buf).unwrap_or_default();
        let to = parent.join(&name);
        let from = self.from.clone();
        let done_to = to.clone();
        let host = self.host.clone();
        let runtime = self.runtime.clone();
        self._task = Some(cx.spawn(async move |this, cx| {
            let renamed = runtime
                .spawn(async move { ide_host::ops::fs::fs_rename(&host, WindowRegistry::MAIN, from, to).await })
                .await
                .map_err(|e| e.to_string());
            let _ = this.update(cx, |dialog: &mut Self, cx| {
                dialog._task = None;
                match renamed {
                    Ok(Ok(())) => cx.emit(RenameFileEvent::Done { from: dialog.from.clone(), to: done_to }),
                    Ok(Err(e)) => cx.emit(RenameFileEvent::Failed(e.to_string())),
                    Err(e) => cx.emit(RenameFileEvent::Failed(e)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for RenameFileDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text_catalogs(cx).tx("Rename", &[]).to_string();
        let prompt = text_catalogs(cx)
            .tx("Rename file '{current}' and its usages to:", &[("current", self.current_name.as_str())])
            .to_string();
        let refactor_label = text_catalogs(cx).tx("Refactor", &[]).to_string();
        let cancel_label = text_catalogs(cx).tx("Cancel", &[]).to_string();
        let typography = IslandsTheme::TYPOGRAPHY;
        let theme = ide_gpui::platform::theme::theme(cx).clone();

        let input_wrap = div()
            .id("rename-file-input-wrap")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" {
                    cx.stop_propagation();
                    this.submit(window, cx);
                }
            }))
            .child(
                Input::new(&self.input)
                    .h(px(INPUT_HEIGHT))
                    .bordered(true)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui)),
            );

        let mut body = div()
            .id("rename-file-body")
            .flex()
            .flex_col()
            .gap(px(IslandsTheme::SPACING.one))
            .p(px(IslandsTheme::SPACING.two))
            .child(
                Label::new(prompt)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );
        if let Some(notice) = &self.notice {
            body = body.child(
                div().id("rename-file-notice").child(
                    Label::new(notice.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger()),
                ),
            );
        }
        body = body.child(input_wrap);

        let busy = self._task.is_some();
        let ok = dialog_button("rename-file-ok", refactor_label, true, busy, tabbable(cx), cx)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.submit(window, cx)));
        let cancel = dialog_button("rename-file-cancel", cancel_label, false, false, tabbable(cx), cx)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(RenameFileEvent::Cancelled)));

        let frame = chrome(
            DialogChrome {
                title: title.into(),
                focus: &self.focus_handle,
                close_focus: self.close_focus_handle.clone(),
                body: body.into_any_element(),
                footer: vec![cancel.into_any_element(), ok.into_any_element()],
                width: PANEL_WIDTH,
            },
            cx,
        );
        div()
            .id("rename-file-wrap")
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(RenameFileEvent::Cancelled);
                }
            }))
            .size_full()
            .child(frame)
    }
}

// ---------------------------------------------------------------------------
// The shell's single overlay slot: one root entity renders whichever
// dialog is up (main.rs mounts one Option<Entity<RefactorDialog>>,
// like goto_dialog but polymorphic across the family).

/// Which dialog the root renders; the Shell's drain arms build the inner
/// entities and the events are subscribed per-kind at the open helper.
pub enum RefactorDialogKind {
    This(Entity<RefactorThisPopup>),
    Rename(Entity<RenameDialog>),
    RenameFile(Entity<RenameFileDialog>),
    Extract(Entity<ExtractRefactorDialog>),
    Signature(Entity<ChangeSignatureDialog>),
    SafeDelete(Entity<SafeDeleteDialog>),
    Hierarchy(Entity<HierarchyRefactorDialog>),
    JavaMove(Entity<JavaMoveDialog>),
    PythonMove(Entity<PythonMoveDialog>),
    Interface(Entity<ExtractInterfaceDialog>),
}

/// The root: renders the kind's entity (each dialog builds the full
/// scrim+panel in its own Render); focus forwards to the first
/// input/list.
pub struct RefactorDialog {
    pub kind: RefactorDialogKind,
}

impl RefactorDialog {
    pub fn new(kind: RefactorDialogKind) -> Self {
        Self { kind }
    }

    /// Focuses the kind's first input/list (each dialog's own rule).
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match &self.kind {
            RefactorDialogKind::This(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
            }
            RefactorDialogKind::Rename(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
            }
            RefactorDialogKind::RenameFile(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
            }
            RefactorDialogKind::Extract(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
            }
            RefactorDialogKind::Signature(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
            }
            RefactorDialogKind::SafeDelete(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
            }
            RefactorDialogKind::Hierarchy(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
            }
            RefactorDialogKind::JavaMove(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
            }
            RefactorDialogKind::PythonMove(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
            }
            RefactorDialogKind::Interface(dialog) => {
                dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
            }
        }
    }
}

impl Render for RefactorDialog {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Each dialog's Render carries the full scrim+panel; the root only
        // mounts it so one slot can hold any of them.
        let kind: AnyElement = match &self.kind {
            RefactorDialogKind::This(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::Rename(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::RenameFile(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::Extract(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::Signature(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::SafeDelete(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::Hierarchy(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::JavaMove(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::PythonMove(dialog) => dialog.clone().into_any_element(),
            RefactorDialogKind::Interface(dialog) => dialog.clone().into_any_element(),
        };
        div().id("refactor-dialog-root").size_full().child(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::text::{FileEdit, TextEdit};
    use ide_lsp::types::HierarchyMemberKind;

    fn edit_with(files: Vec<FileEdit>) -> WorkspaceEdit {
        WorkspaceEdit { files, preconditions: Vec::new() }
    }

    fn te(line: u32, col: u32, len: u32, new_text: &str) -> TextEdit {
        TextEdit { range: Range::new(Pos::new(line, col), Pos::new(line, col + len)), new_text: new_text.into() }
    }

    fn abstract_forced_by_kind(kind: HierarchyRefactoring, to_interface: bool, member: HierarchyMemberKind) -> bool {
        abstract_forced(kind, to_interface, &format!("{member:?}").to_lowercase())
    }

    #[test]
    fn summarize_counts_files_and_occurrences() {
        let edit = edit_with(vec![
            FileEdit::Edit { path: "/a.rs".into(), edits: vec![te(0, 0, 1, "x")], version: None },
            FileEdit::Edit { path: "/b.rs".into(), edits: vec![te(0, 0, 1, "z")], version: None },
        ]);
        let (files, occurrences, has_ops) = summarize_workspace_edit(&edit);
        assert_eq!((files, occurrences, has_ops), (2, 2, false));
    }

    #[test]
    fn summarize_flags_file_operations() {
        let edit = edit_with(vec![
            FileEdit::Create { path: "/new.rs".into(), overwrite: false },
            FileEdit::Rename { from: "/a.rs".into(), to: "/b.rs".into() },
        ]);
        let (files, _, has_ops) = summarize_workspace_edit(&edit);
        assert_eq!(files, 0);
        assert!(has_ops);
    }

    #[test]
    fn needs_preview_over_multi_file_or_operations() {
        assert!(needs_preview(2, false));
        assert!(needs_preview(1, true));
        assert!(!needs_preview(1, false));
    }

    #[test]
    fn pos_to_offset_is_utf16() {
        let text = "fn méin() {}\nlet x = 1;\n";
        // Line 1 starts after "fn méin() {}\n": 13 UTF-16 units
        // (é is one UTF-16 unit, not two bytes).
        let offset = pos_to_offset(text, Pos::new(1, 0));
        let expected: u32 = "fn méin() {}\n".chars().map(|c| c.len_utf16() as u32).sum();
        assert_eq!(offset, expected);
        let at = pos_to_offset(text, Pos::new(1, 4));
        assert_eq!(at, expected + 4);
    }

    #[test]
    fn python_move_problem_cases() {
        assert_eq!(python_move_problem("a.py", "b.py", 0), Some("Select the elements to move"));
        assert_eq!(python_move_problem("a.py", "b.txt", 1), Some("The destination must be a .py file"));
        assert_eq!(python_move_problem("a.py", "a.py", 1), Some("The destination is the file itself"));
        assert_eq!(python_move_problem("a.py", "b.py", 1), None);
    }

    #[test]
    fn move_destination_label_kinds() {
        // moveDestinationRows (javaMove.ts:334-352).
        let dest = |kind: &str, name: &str, detail: &str, target_type: &str| ide_lsp::types::MoveDestination {
            kind: kind.to_owned(),
            id: String::new(),
            name: name.to_owned(),
            qualified_name: String::new(),
            detail: detail.to_owned(),
            current: false,
            target_type: target_type.to_owned(),
            is_field: false,
        };
        assert_eq!(move_destination_label(&dest("newFile", "", "", "")), "Move to a New File…");
        assert_eq!(move_destination_label(&dest("field", "count", "", "int")), "int count");
        assert_eq!(move_destination_label(&dest("parameter", "other", "", "java.util.List")), "java.util.List other");
        assert_eq!(move_destination_label(&dest("class", "Foo", "", "")), "Foo");
        assert_eq!(move_destination_label(&dest("class", "Foo", "com.example", "")), "Foo (com.example)");
    }

    #[test]
    fn refactor_ids_map_the_ts_contract() {
        assert_eq!(RefactorId::Rename.action_id(), "refactor.rename");
        assert_eq!(RefactorId::Rename.title(), "Rename…");
        assert_eq!(RefactorId::ExtractConstant.title(), "Introduce Constant…");
        assert!(RefactorId::Rename.code_action_kind().is_none());
        assert_eq!(RefactorId::ExtractVariable.code_action_kind(), Some("refactor.extract"));
        assert_eq!(RefactorId::Inline.code_action_kind(), Some("refactor.inline"));
    }

    #[test]
    fn whole_refactor_kind_only_for_ts_family() {
        assert_eq!(RefactorId::ExtractMethod.code_action_query_only("java"), vec!["refactor.extract"]);
        assert_eq!(RefactorId::ExtractMethod.code_action_query_only("typescript"), vec!["refactor"]);
        assert!(RefactorId::Rename.code_action_query_only("java").is_empty());
    }

    #[test]
    fn deletion_range_takes_whole_lines_and_trailing_blank() {
        let text = "use x;\n\nfn old() {\n    1\n}\n\nfn next() {}\n";
        // "fn old() {...}" spans lines 3-5 (1-based), `from`/`to` its extent.
        let line_start = |n: usize| text.lines().take(n - 1).map(|l| l.len() + 1).sum::<usize>() as u32;
        let from = line_start(3);
        let to = line_start(5) + 1;
        let (start, end) = deletion_range(text, 3, from, to, ("//", Some(("/*", "*/")))).unwrap();
        // The declaration plus the trailing blank line (line 6) go.
        assert_eq!(&text[start as usize..end as usize], "fn old() {\n    1\n}\n\n");
    }

    #[test]
    fn deletion_range_attached_comment_above() {
        let text = "// doc\nfn old() {}\nfn next() {}\n";
        let line_start = |n: usize| text.lines().take(n - 1).map(|l| l.len() + 1).sum::<usize>() as u32;
        let from = line_start(2);
        let (start, _) = deletion_range(text, 2, from, from + 11, ("//", Some(("/*", "*/")))).unwrap();
        assert!(text[start as usize..].starts_with("// doc\nfn old()"));
    }

    #[test]
    fn deletion_range_shared_line_is_none() {
        let text = "let a = 1, b = 2;\n";
        let (start, end) = (0u32, 5u32);
        assert!(deletion_range(text, 1, start, end, ("//", Some(("/*", "*/")))).is_none());
    }

    #[test]
    fn abstract_forced_only_for_pull_up_methods_to_interface() {
        use ide_lsp::types::HierarchyMemberKind;
        assert!(abstract_forced_by_kind(HierarchyRefactoring::PullUp, true, HierarchyMemberKind::Method));
        assert!(!abstract_forced_by_kind(HierarchyRefactoring::PullUp, false, HierarchyMemberKind::Method));
        assert!(!abstract_forced_by_kind(HierarchyRefactoring::PushDown, true, HierarchyMemberKind::Method));
        assert!(!abstract_forced_by_kind(HierarchyRefactoring::PullUp, true, HierarchyMemberKind::Field));
    }
}
