//! Text input: the shared editing engine and the three states built on it.
//!
//! Nothing here should be `pub` unless it is reachable from outside the crate.
//! A `pub` on an item behind a private module says something the module path
//! contradicts, and it hides the real API surface from anyone reading it.
#![warn(unreachable_pub)]

use gpui::{App, Bounds, Hsla, Pixels, ShapedLine, Window};
use std::rc::Rc;

/// Character used by masked editor modes.
pub(crate) const MASK_CHAR: char = '•';

#[path = "editor/auto_close.rs"]
mod auto_close;
mod base;
#[path = "base/blink_cursor.rs"]
pub(crate) mod blink_cursor;
#[path = "base/change.rs"]
mod change;
#[path = "base/cursor.rs"]
mod cursor;
#[path = "editor/decorations.rs"]
mod decorations;
#[path = "editor/diagnostics.rs"]
mod diagnostics;
#[path = "editor/display_map/mod.rs"]
mod display_map;
mod editor;
#[path = "base/element.rs"]
mod element;
#[path = "editor/highlighting.rs"]
mod highlighting;
#[path = "editor/indent.rs"]
mod indent;
#[path = "base/inline_tokens.rs"]
mod inline_tokens;
mod input;
#[path = "base/token_presentation.rs"]
mod token_presentation;
pub use inline_tokens::{InlineToken, InlineTokenError, InlineTokenSpan, InputContent};
pub(crate) use token_presentation::InlineTokenPresentation;
pub use token_presentation::{
    InlineTokenClickEvent, InlineTokenClickListener, InlineTokenContext, InlineTokenHoverEvent,
    InlineTokenHoverListener, InlineTokenRenderer,
};
#[path = "base/a11y_text.rs"]
pub(crate) mod a11y_text;
#[path = "base/kind.rs"]
mod kind;
#[path = "editor/language.rs"]
mod language;
#[path = "editor/language_config.rs"]
pub mod language_config;
#[path = "base/layout.rs"]
mod layout;
#[path = "editor/line_decorations.rs"]
mod line_decorations;
#[path = "editor/lsp/mod.rs"]
mod lsp;
#[path = "base/mask_pattern.rs"]
mod mask_pattern;
#[path = "base/mode.rs"]
mod mode;
#[path = "base/movement.rs"]
mod movement;
#[path = "base/native.rs"]
mod native;
#[path = "base/rope_ext.rs"]
mod rope_ext;
mod scrollbar_presentation;
#[path = "editor/search.rs"]
mod search;
#[path = "base/selection.rs"]
mod selection;
#[path = "editor/spacers.rs"]
mod spacers;
#[path = "base/spelling.rs"]
mod spelling;
#[path = "base/state.rs"]
mod state;
#[path = "base/tab_stops.rs"]
mod tab_stops;
mod textarea;
pub use scrollbar_presentation::{EditorScrollbarContext, EditorScrollbarRenderer};

/// The layout facts a shell overlay layer needs, copied out of the editor's
/// last layout each frame: the code area (inside the gutter, above any
/// horizontal scrollbar), the height of one line, and the first visible
/// buffer line.
#[derive(Clone, Copy, Debug)]
pub struct EditorOverlayLayout {
    /// The code area, relative to the input bounds.
    pub code_bounds: Bounds<Pixels>,
    /// The height of one laid-out line.
    pub line_height: Pixels,
    /// The first visible buffer line (0-based).
    pub first_visible_line: usize,
    /// The scroll offset (x, y) of the content, for scroll-left sync.
    pub scroll_offset: gpui::Point<Pixels>,
    /// The x of the text column, relative to the input bounds.
    pub text_origin_x: Pixels,
}

/// One pinned row a shell overlay paints over the code area: a background
/// band plus an optional shaped line (sticky scroll's header rows).
pub struct EditorOverlayRow {
    /// The row's bounds, window-space.
    pub bounds: Bounds<Pixels>,
    /// The row's background.
    pub background: Hsla,
    /// The row's text, already shaped, painted at `bounds.origin`.
    pub line: Option<ShapedLine>,
}

/// Supplies a shell-owned overlay painted over the editor's code area:
/// sticky scroll's pinned header rows. Called during the element's prepaint
/// with that frame's layout; the returned rows paint at the end of the
/// element's paint, over the code and the gutter icons, under the mouse
/// listeners.
pub type EditorOverlayRenderer =
    Rc<dyn Fn(EditorOverlayLayout, &mut Window, &mut App) -> Vec<EditorOverlayRow>>;
#[path = "base/touch.rs"]
mod touch;
#[path = "base/undo_manager.rs"]
mod undo_manager;

pub(crate) fn init(cx: &mut App) {
    state::init(cx);
}

pub use crate::number_input::{NumberInputEvent, NumberStep};
pub use base::{InputBase, InputContextMenuCapabilities, InputStyles};
pub use blink_cursor::CursorBlink;
pub use cursor::Selection;
pub use decorations::{
    GutterAnnotation, GutterAnnotations, GutterDecoration, GutterDecorationCollection,
    OverviewRulerDecoration, OverviewRulerDecorationCollection, OverviewRulerLane,
    RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, TextDecoration,
    TextDecorationCollection,
};
pub use diagnostics::{
    Diagnostic, DiagnosticEntry, DiagnosticRelatedInformation, DiagnosticSet, DiagnosticSeverity,
    DiagnosticSummary, DiagnosticTag, RelatedInformation,
};
pub use display_map::{BufferPoint, DisplayMap, DisplayPoint, FoldRange, WrappingIndent};
pub use editor::{Editor, EditorLineNumberRenderer, EditorState};
pub use highlighting::{
    DiagnosticColors, FoldIconRenderer, FoldPlaceholderRenderer, HighlightStyleResolver,
    InputEditorStyle, InputHighlighter, InputHighlighterFactory, SharedHighlightStyleResolver,
    SyntaxContext, SyntaxContextProvider,
};
pub use indent::TabSize;
pub use input::{Input, InputState};
pub use kind::{
    EditorExtras, EditorMode, InlayHintRow, InputExtras, InputMode, InputModeKind, MultiLineMode,
    TextareaExtras, TextareaMode,
};
pub(crate) use language::EditorLanguage;
pub use language::{LanguageProvider, set_language_config, set_language_provider};
pub(crate) use language_config::LanguageConfig;
pub use language_config::{AutoClosingPair, BracketPair, IndentationRules};
pub use layout::{GutterColumn, InputHit, InputHitArea};
pub use line_decorations::{LineDecoration, LineDecorationCollection, LineDecorationProvider};
pub use lsp::{
    CodeActionItem, CodeActionMenuState, CodeActionProvider, CompletionHighlighter,
    CompletionMenuOptions, CompletionMenuState, CompletionProvider, DefinitionProvider,
    DocumentColorProvider, DocumentRangeSemanticTokensProvider, HoverPopoverState, HoverProvider,
    InputOverlayKind, Lsp, ShowDocumentHandler, highlight_characters, highlight_contains,
    highlight_prefix,
};
pub use lsp_types::Position;
pub use mask_pattern::MaskPattern;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub use native::set_text_content_type;
pub use native::{NativeMenu, NativeMenuItem};
pub use rope_ext::{InputEdit, Point, RopeExt, RopeLines};
pub use ropey::Rope;
pub use search::{SearchMatcher, SearchMode, SearchSession};
pub use spacers::{Spacer, SpacerProvider};
pub use spelling::{CorrectSpelling, LearnSpelling, Misspelling, SpellChecker};
pub use state::*;
pub use textarea::{Textarea, TextareaState};
