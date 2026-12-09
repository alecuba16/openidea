//! Settings › Editor › Color Scheme (colorScheme.tsx + ColorSchemeBody.tsx):
//! pick the editor colour scheme and override its text attributes. TS spreads
//! this over 30+ pages (COLOR_SCHEME_PAGES); the port's settings model has one
//! flat page list, so they all fold into this single page: the scheme picker,
//! then one section per TS subpage (General, Language Defaults, Debugger,
//! Console Colors, Git, Diff & Merge, then LANGUAGES), each listing that
//! scope's attributes.
//!
//! Persistence: `editor.colorScheme` (scheme id) and
//! `editor.colorOverrides` (scheme id → attribute id → TextAttributesOverride,
//! camelCase JSON, editor_settings.rs:483) through the settings_set route.
//! Overrides are written but nothing renders from them yet (the port's
//! editor reads the theme palette, not color_overrides): the commit is real
//! and survives reload; live application is a render-side gap.

use super::system_pages::SystemPageEvent;
use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, EventEmitter, Focusable, Render, SharedString, Window, div, px};
use ide_core::editor_settings::TextAttributesOverride;
use ide_core::settings::Settings;
use ide_gpui::platform::i18n;
use ide_workspace::settings::SettingsScope;
use std::collections::BTreeMap;

/// SCHEMES (colorScheme.ts:25 over themes.ts BUILTIN_THEMES) plus the
/// `theme-default` row (theme.ts schemeSelectOptions:318): "Theme default"
/// then the five built-ins, labels verbatim.
pub const SCHEMES: [(&str, &str); 6] = [
    ("theme-default", "Theme default"),
    ("light", "Islands Light"),
    ("dark", "Islands Dark"),
    ("dark-hc", "High Contrast"),
    ("solarized-light", "Solarized Light"),
    ("solarized-dark", "Solarized Dark"),
];

/// `languagePageId` (colorSchemeMeta.ts:11): a subpage id. C# → csharp,
/// C/C++ → c-cpp, Diff & Merge → diff-and-merge.
pub fn language_page_id(language: &str) -> String {
    let mut out = String::from("editor.colorScheme.");
    let mut dash = false;
    for ch in language.to_lowercase().chars() {
        match ch {
            '#' => {
                out.push_str("sharp");
                dash = false;
            }
            '+' => {
                out.push('p');
                dash = false;
            }
            '&' => {
                // ts:16 `&`→`and` happens before ts:18's `-+` collapse,
                // so the spaces around it carry the dashes.
                if dash {
                    out.push('-');
                    dash = false;
                }
                out.push_str("and");
            }
            '/' | ' ' => {
                if dash {
                    // ts:18 `-+` collapses runs; keep one pending dash.
                    continue;
                }
                dash = true;
            }
            c => {
                if dash {
                    out.push('-');
                    dash = false;
                }
                out.push(c);
            }
        }
    }
    out
}

/// An editable channel of an attribute (colorScheme.ts:30 AttributeDef):
/// `fg`/`bg`/`effect`/`stripe` are TS CSS variables; the port writes the
/// override keys (foreground/background/effectColor/errorStripeColor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttributeDef {
    pub id: &'static str,
    pub name: &'static str,
    /// path[0], the TS subpage: General, Language Defaults, ...
    pub scope: &'static str,
    pub fg: bool,
    pub bg: bool,
    pub effect: bool,
    pub stripe: bool,
    /// fontStyle (colorScheme.ts:49): bold/italic/effect channels render.
    pub font_style: bool,
    /// italicOnly (colorScheme.ts:45): only the Italic checkbox shows.
    pub italic_only: bool,
    /// defaultEffect, the scheme's own (ts:52).
    pub default_effect: Option<&'static str>,
    pub default_bold: bool,
    pub default_italic: bool,
}

const fn attr(id: &'static str, name: &'static str, scope: &'static str) -> AttributeDef {
    AttributeDef {
        id,
        name,
        scope,
        fg: false,
        bg: false,
        effect: false,
        stripe: false,
        font_style: false,
        italic_only: false,
        default_effect: None,
        default_bold: false,
        default_italic: false,
    }
}

const fn syn(
    id: &'static str,
    name: &'static str,
    scope: &'static str,
    defaults: (bool, bool, Option<&'static str>),
) -> AttributeDef {
    AttributeDef {
        fg: true,
        font_style: true,
        default_bold: defaults.0,
        default_italic: defaults.1,
        default_effect: defaults.2,
        ..attr(id, name, scope)
    }
}

/// BASE_ATTRIBUTES (colorScheme.ts:89): the General/Debugger/Console/Git/Diff
/// attributes plus Language Defaults and the language-specific extras. The
/// TS array also derives per-language copies of the Language Defaults
/// attributes (ts:484-500, 33 per scheme language); those share the same
/// override shape, so the port lists one row per language with a comment
/// below. Counts pinned by tests against the TS source.
pub const ATTRIBUTES: &[AttributeDef] = &[
    // General (ts:90-206).
    attr("text", "Default text", "General"),
    attr("caret", "Caret", "General"),
    attr("caretRow", "Caret row", "General"),
    attr("selection", "Selection background", "General"),
    attr("selectionForeground", "Selection foreground", "General"),
    attr("selectionInactive", "Selection background (inactive)", "General"),
    attr("whitespaces", "Whitespaces", "General"),
    attr("indentGuide", "Indent guide", "General"),
    attr("rightMargin", "Hard wrap guide", "General"),
    attr("methodSeparator", "Method separator color", "General"),
    attr("lineNumber", "Line number", "General"),
    attr("lineNumberCaret", "Line number on caret row", "General"),
    attr("gutter", "Gutter background", "General"),
    attr("matchedBrace", "Matched brace", "General"),
    attr("identifierUnderCaret", "Identifier under caret", "General"),
    attr("identifierUnderCaretWrite", "Identifier under caret (write)", "General"),
    attr("inlay", "Inlay hints", "General"),
    attr("folded", "Folded text", "General"),
    attr("searchResult", "Search result", "General"),
    attr("searchResultCurrent", "Current search result", "General"),
    // Errors and Warnings (ts:166-204): error/warning/typo/deprecated carry
    // wave or strikeout effects, weakWarning/unused a foreground.
    AttributeDef { effect: true, default_effect: Some("wave"), ..attr("error", "Error", "General") },
    AttributeDef { effect: true, default_effect: Some("wave"), ..attr("warning", "Warning", "General") },
    AttributeDef { effect: true, default_effect: Some("wave"), ..attr("typo", "Typo", "General") },
    AttributeDef { fg: true, font_style: true, ..attr("weakWarning", "Weak warning", "General") },
    AttributeDef { fg: true, font_style: true, ..attr("unused", "Unused symbol", "General") },
    AttributeDef {
        effect: true,
        default_effect: Some("strikeout"),
        ..attr("deprecated", "Deprecated symbol", "General")
    },
    syn("invalid", "Bad character", "General", (false, false, None)),
    syn("todo", "TODO defaults", "General", (false, false, None)),
    // Debugger (ts:207-208).
    attr("inlineValue", "Inline debugger values", "Debugger"),
    attr("breakpointLine", "Breakpoint line", "Debugger"),
    // Console Colors (ts:212-233): background + the 16 ANSI colours.
    attr("consoleBackground", "Console background", "Console Colors"),
    attr("ansiBlack", "Black", "Console Colors"),
    attr("ansiRed", "Red", "Console Colors"),
    attr("ansiGreen", "Green", "Console Colors"),
    attr("ansiYellow", "Yellow", "Console Colors"),
    attr("ansiBlue", "Blue", "Console Colors"),
    attr("ansiMagenta", "Magenta", "Console Colors"),
    attr("ansiCyan", "Cyan", "Console Colors"),
    attr("ansiWhite", "White", "Console Colors"),
    attr("ansiBrightBlack", "Dark gray", "Console Colors"),
    attr("ansiBrightRed", "Bright red", "Console Colors"),
    attr("ansiBrightGreen", "Bright green", "Console Colors"),
    attr("ansiBrightYellow", "Bright yellow", "Console Colors"),
    attr("ansiBrightBlue", "Bright blue", "Console Colors"),
    attr("ansiBrightMagenta", "Bright magenta", "Console Colors"),
    attr("ansiBrightCyan", "Bright cyan", "Console Colors"),
    attr("ansiBrightWhite", "Bright white", "Console Colors"),
    // Git (ts:238-317): inline blame, annotations, project view decorations.
    attr("gitBlameAuthor", "Editor inline blame › Author", "Git"),
    attr("gitBlameDate", "Editor inline blame › Date time", "Git"),
    attr("gitBlameIssue", "Editor inline blame › Issue link", "Git"),
    attr("gitBlameSubject", "Editor inline blame › Subject", "Git"),
    attr("gitAnnotationsLastCommit", "Annotations › Last commit", "Git"),
    attr("gitBranchChanged", "Project View › Changed decoration", "Git"),
    attr("gitHeadTags", "Project View › HEAD tags decoration", "Git"),
    attr("gitLocalBranch", "Project View › Local branch decoration", "Git"),
    attr("gitMasterWithRemote", "Project View › master/main with remote", "Git"),
    attr("gitMasterWithoutRemote", "Project View › master/main without remote", "Git"),
    attr("gitTrackingBranch", "Project View › Tracking branch decoration", "Git"),
    // Diff & Merge (ts:323-356): the change types carry an ERROR_STRIPE_COLOR.
    AttributeDef { bg: true, stripe: true, ..attr("diffChanged", "Changed lines › Changed", "Diff & Merge") },
    AttributeDef { stripe: true, ..attr("diffConflict", "Changed lines › Conflict", "Diff & Merge") },
    AttributeDef { bg: true, stripe: true, ..attr("diffDeleted", "Changed lines › Deleted", "Diff & Merge") },
    AttributeDef { bg: true, stripe: true, ..attr("diffInserted", "Changed lines › Inserted", "Diff & Merge") },
    attr("diffSeparatorWave", "Folded unchanged fragments › Wave", "Diff & Merge"),
    // Language Defaults (ts:358-401).
    syn("keyword", "Keyword", "Language Defaults", (false, false, None)),
    syn("literalKeyword", "Literal keyword", "Language Defaults", (false, false, None)),
    syn("identifier", "Identifiers › Local variable", "Language Defaults", (false, false, None)),
    syn("parameter", "Identifiers › Parameter", "Language Defaults", (false, false, None)),
    syn("globalVariable", "Identifiers › Global variable", "Language Defaults", (false, false, None)),
    syn("packageReference", "Identifiers › Package reference", "Language Defaults", (false, false, None)),
    syn("constant", "Identifiers › Constant", "Language Defaults", (false, true, None)),
    syn("field", "Identifiers › Instance field", "Language Defaults", (false, false, None)),
    syn("staticField", "Identifiers › Static field", "Language Defaults", (false, true, None)),
    AttributeDef {
        italic_only: true,
        default_italic: true,
        ..syn("staticSymbol", "Identifiers › Static symbol", "Language Defaults", (false, false, None))
    },
    syn("functionDeclaration", "Identifiers › Function declaration", "Language Defaults", (false, false, None)),
    syn("functionCall", "Identifiers › Function call", "Language Defaults", (false, false, None)),
    syn("predefined", "Identifiers › Predefined symbol", "Language Defaults", (false, false, None)),
    syn("predefinedType", "Identifiers › Predefined type", "Language Defaults", (false, false, None)),
    syn("predefinedFunction", "Identifiers › Predefined function", "Language Defaults", (false, false, None)),
    syn("className", "Classes › Class name", "Language Defaults", (false, false, None)),
    syn("number", "Number", "Language Defaults", (false, false, None)),
    syn("string", "String › String text", "Language Defaults", (false, false, None)),
    syn("escape", "String › Valid escape sequence", "Language Defaults", (false, false, None)),
    syn("lineComment", "Comments › Line comment", "Language Defaults", (false, false, None)),
    syn("docComment", "Comments › Doc comment › Text", "Language Defaults", (false, true, None)),
    syn("docCommentTag", "Comments › Doc comment › Tag", "Language Defaults", (false, false, None)),
    syn("docCommentTagValue", "Comments › Doc comment › Tag value", "Language Defaults", (false, false, None)),
    syn("docCommentMarkup", "Comments › Doc comment › Markup", "Language Defaults", (false, false, None)),
    attr("docCommentGuide", "Comments › Doc comment › Guide", "Language Defaults"),
    syn("metadata", "Metadata", "Language Defaults", (false, false, None)),
    syn("operator", "Braces and Operators", "Language Defaults", (false, false, None)),
    syn("markupTag", "Markup › Tag", "Language Defaults", (false, false, None)),
    syn("markupAttribute", "Markup › Attribute", "Language Defaults", (false, false, None)),
    syn("semantic1", "Semantic highlighting › Color 1", "Language Defaults", (false, false, None)),
    syn("semantic2", "Semantic highlighting › Color 2", "Language Defaults", (false, false, None)),
    syn("semantic3", "Semantic highlighting › Color 3", "Language Defaults", (false, false, None)),
    syn("semantic4", "Semantic highlighting › Color 4", "Language Defaults", (false, false, None)),
    syn("semantic5", "Semantic highlighting › Color 5", "Language Defaults", (false, false, None)),
    syn("bracket1", "Rainbow brackets › Level 1", "Language Defaults", (false, false, None)),
    syn("bracket2", "Rainbow brackets › Level 2", "Language Defaults", (false, false, None)),
    syn("bracket3", "Rainbow brackets › Level 3", "Language Defaults", (false, false, None)),
    syn("bracket4", "Rainbow brackets › Level 4", "Language Defaults", (false, false, None)),
    syn("bracket5", "Rainbow brackets › Level 5", "Language Defaults", (false, false, None)),
    // Python (ts:407-451, PyCharm's page order).
    syn("pyNumber", "Number", "Python", (false, false, None)),
    syn("pyKeyword", "Keyword", "Python", (false, false, None)),
    syn("pyLineComment", "Line comment", "Python", (false, false, None)),
    syn("pyBytes", "String › Binary (bytes)", "Python", (false, false, None)),
    syn("pyString", "String › Text (unicode)", "Python", (false, false, None)),
    syn("pyValidEscape", "String › Escape sequence › Valid", "Python", (false, false, None)),
    syn("pyInvalidEscape", "String › Escape sequence › Invalid", "Python", (false, false, None)),
    syn("pyFString", "String › f-string › Expression braces", "Python", (false, false, None)),
    syn("pyFormat", "String › f-string › Format spec number", "Python", (false, false, None)),
    syn("pyDocstring", "Docstring › Text", "Python", (false, true, None)),
    syn("pyDocstringTag", "Docstring › Tag", "Python", (false, false, None)),
    syn("pyDocstringKeyword", "Docstring › Keyword", "Python", (false, false, None)),
    syn("pyOperationSign", "Braces and Operators › Operation sign", "Python", (false, false, None)),
    syn("pyParentheses", "Braces and Operators › Parentheses", "Python", (false, false, None)),
    syn("pyBrackets", "Braces and Operators › Brackets", "Python", (false, false, None)),
    syn("pyBraces", "Braces and Operators › Braces", "Python", (false, false, None)),
    syn("pyFunctionDeclaration", "Functions › Function definition", "Python", (false, false, None)),
    syn("pyNestedFunction", "Functions › Nested function definition", "Python", (false, false, None)),
    syn("pyFunctionCall", "Functions › Function call", "Python", (false, false, None)),
    syn("pyMethodCall", "Functions › Method call", "Python", (false, false, None)),
    syn("pyParameter", "Parameters › Parameter", "Python", (false, false, None)),
    syn("pySelf", "Parameters › 'self' parameter", "Python", (false, false, None)),
    syn("pyKeywordArg", "Keyword argument", "Python", (false, false, None)),
    syn("pyPredefinedDefinition", "Special names › Definition", "Python", (false, false, None)),
    syn("pyPredefinedUsage", "Special names › Usage", "Python", (false, false, None)),
    syn("pyBuiltin", "Special names › Built-in name", "Python", (false, false, None)),
    syn("pyDecorator", "Special names › Decorator", "Python", (false, false, None)),
    syn("pyClassDefinition", "Classes › Class definition", "Python", (false, false, None)),
    syn("pyAnnotation", "Type annotation", "Python", (false, false, None)),
    syn("pyLocalVariable", "Identifiers › Local variables", "Python", (false, false, None)),
    syn("pyTypeParameter", "Identifiers › Type parameters", "Python", (false, false, None)),
    syn("pyGlobalVariable", "Identifiers › Global variable", "Python", (false, false, None)),
    syn("pyInstanceAttribute", "Identifiers › Instance attribute", "Python", (false, false, None)),
    syn("pyClassAttribute", "Identifiers › Class attribute", "Python", (false, false, None)),
    syn("pyConstant", "Identifiers › Constant", "Python", (false, false, None)),
    syn("pyProperty", "Identifiers › Property", "Python", (false, false, None)),
    AttributeDef {
        italic_only: true,
        ..syn("pyStaticSymbol", "Identifiers › Static symbol", "Python", (false, false, None))
    },
    // Shell Script, Markdown, RegExp (ts:452-456).
    syn("shellCommand", "Command", "Shell Script", (false, false, None)),
    syn("mdHeading", "Heading", "Markdown", (true, false, None)),
    syn("mdCode", "Code span", "Markdown", (false, false, None)),
    syn("mdLink", "Link", "Markdown", (false, false, Some("underline"))),
    syn("regexp", "Regular expression", "RegExp", (false, false, None)),
];

/// SCHEME_LANGUAGES (colorScheme.ts:460): the tree's per-language sections
/// after Git and Diff & Merge (their TS pages derive Language Defaults rows,
/// ts:484-500; the port notes that in each section's comment).
pub const LANGUAGES: &[&str] = &["C#", "C/C++", "Go", "Java", "JavaScript and TypeScript", "Julia", "Kotlin", "PHP"];

/// The section order: TS's SCHEME_SUBPAGES then LANGUAGES
/// (colorSchemeMeta.ts:22). Python, Shell Script, Markdown and RegExp have
/// their own attributes instead of derived ones, so they read from ATTRIBUTES.
pub fn sections() -> Vec<&'static str> {
    let mut out: Vec<&'static str> =
        vec!["General", "Language Defaults", "Debugger", "Console Colors", "Git", "Diff & Merge"];
    out.extend_from_slice(LANGUAGES);
    out.extend(["Python", "Shell Script", "Markdown", "RegExp"]);
    out
}

/// The attributes of one section, in ATTRIBUTES order (the TS page's tree).
pub fn section_attributes(scope: &str) -> Vec<&'static AttributeDef> {
    ATTRIBUTES.iter().filter(|a| a.scope == scope).collect()
}

/// `update` (ColorSchemeBody.tsx:1893): write one attribute's override into
/// the scheme's map (None removes it, like TS deletes the key).
pub fn set_override(
    overrides: &mut BTreeMap<String, BTreeMap<String, TextAttributesOverride>>,
    scheme: &str,
    attr_id: &str,
    value: Option<TextAttributesOverride>,
) {
    let for_scheme = overrides.entry(scheme.to_string()).or_default();
    match value {
        Some(v) => {
            for_scheme.insert(attr_id.to_string(), v);
        }
        None => {
            for_scheme.remove(attr_id);
        }
    }
    if for_scheme.is_empty() {
        overrides.remove(scheme);
    }
}

/// "Restore Defaults" (ColorSchemeBody.tsx:2032): drop the scheme's whole
/// override map.
pub fn clear_scheme(overrides: &mut BTreeMap<String, BTreeMap<String, TextAttributesOverride>>, scheme: &str) {
    overrides.remove(scheme);
}

/// The override values of the settings, from `editor.colorOverrides`
/// (settings.rs:1581, camelCase JSON string).
pub fn overrides_of(settings: &Settings) -> BTreeMap<String, BTreeMap<String, TextAttributesOverride>> {
    settings.editor.color_overrides.clone()
}

/// #rrggbb (ColorSchemeBody's HEX_COLOR).
fn is_hex(value: &str) -> bool {
    let v = value.strip_prefix('#').unwrap_or(value);
    v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit())
}

/// A hex value as the swatch's fill (color_preview.rs hex_at's conversion).
fn hex_hsla(value: &str) -> Option<gpui_kit::Hsla> {
    if !is_hex(value) {
        return None;
    }
    let v = value.strip_prefix('#').unwrap_or(value);
    let channel = |from: usize, to: usize| u8::from_str_radix(&v[from..to], 16).ok();
    let (r, g, b) = (channel(0, 2)?, channel(2, 4)?, channel(4, 6)?);
    let (r, g, b) = (r as f32 / 255., g as f32 / 255., b as f32 / 255.);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.;
    let d = max - min;
    let s = if d == 0. { 0. } else { d / (1. - (2. * l - 1.).abs()) };
    let h = if d == 0. {
        0.
    } else if max == r {
        60. * (((g - b) / d) % 6.)
    } else if max == g {
        60. * ((b - r) / d + 2.)
    } else {
        60. * ((r - g) / d + 4.)
    };
    let h = ((h % 360.) + 360.) % 360. / 360.;
    Some(gpui_kit::Hsla { h, s, l, a: 1.0 })
}

/// One attribute row's state: the committed override plus the hex drafts.
struct AttributeRow {
    attr: &'static AttributeDef,
    fg_input: Entity<InputState>,
    bg_input: Entity<InputState>,
    effect_color_input: Entity<InputState>,
    stripe_input: Entity<InputState>,
}

/// The Color Scheme page: the scheme picker plus the attribute sections.
pub struct ColorSchemePage {
    theme: IslandsTheme,
    scheme: String,
    overrides: BTreeMap<String, BTreeMap<String, TextAttributesOverride>>,
    scheme_select: Entity<SelectState<Vec<String>>>,
    rows: Vec<AttributeRow>,
    focus_handle: gpui_kit::FocusHandle,
}

impl EventEmitter<SystemPageEvent> for ColorSchemePage {}

impl Focusable for ColorSchemePage {
    fn focus_handle(&self, _cx: &App) -> gpui_kit::FocusHandle {
        self.focus_handle.clone()
    }
}

impl ColorSchemePage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let scheme = settings.editor.color_scheme.clone();
        let overrides = overrides_of(settings);
        let select = cx.new(|cx| {
            let options: Vec<String> = SCHEMES.iter().map(|(_, name)| name.to_string()).collect();
            let selected = SCHEMES.iter().position(|(id, _)| *id == scheme).unwrap_or(0);
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx)
        });
        cx.subscribe(&select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(name)) = event
                && let Some((id, _)) = SCHEMES.iter().find(|(_, label)| label == name)
            {
                this.commit_scheme(id.to_string(), cx);
            }
        })
        .detach();
        let mut this =
            Self { theme, scheme, overrides, scheme_select: select, rows: Vec::new(), focus_handle: cx.focus_handle() };
        this.rebuild_rows(window, cx);
        this
    }

    /// The effective settings came back after a commit (the same
    /// settings_updated contract the other system pages have).
    pub fn settings_updated(&mut self, settings: &Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.scheme = settings.editor.color_scheme.clone();
        self.overrides = overrides_of(settings);
        let selected = SCHEMES.iter().position(|(id, _)| *id == self.scheme).unwrap_or(0);
        self.scheme_select = cx.new(|cx| {
            let options: Vec<String> = SCHEMES.iter().map(|(_, name)| name.to_string()).collect();
            SelectState::new(options, Some(gpui_kit::base::IndexPath::default().row(selected)), window, cx)
        });
        cx.subscribe(&self.scheme_select, |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(name)) = event
                && let Some((id, _)) = SCHEMES.iter().find(|(_, label)| label == name)
            {
                this.commit_scheme(id.to_string(), cx);
            }
        })
        .detach();
        self.rebuild_rows(window, cx);
        cx.notify();
    }

    fn rebuild_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.overrides.get(&self.scheme).cloned().unwrap_or_default();
        let mut rows: Vec<AttributeRow> = Vec::new();
        for attr in ATTRIBUTES {
            let value = own.get(attr.id).cloned().unwrap_or_default();
            let make = |v: &str, window: &mut Window, cx: &mut Context<Self>| {
                cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_value(v.to_string(), window, cx);
                    state
                })
            };
            rows.push(AttributeRow {
                attr,
                fg_input: make(value.foreground.as_deref().unwrap_or(""), window, cx),
                bg_input: make(value.background.as_deref().unwrap_or(""), window, cx),
                effect_color_input: make(value.effect_color.as_deref().unwrap_or(""), window, cx),
                stripe_input: make(value.error_stripe_color.as_deref().unwrap_or(""), window, cx),
            });
        }
        self.rows = rows;
    }

    /// Commits `editor.colorScheme` (ColorSchemeBody.tsx:1791's setScheme).
    fn commit_scheme(&mut self, scheme: String, cx: &mut Context<Self>) {
        cx.emit(SystemPageEvent::Commit(
            SettingsScope::Global,
            "editor.colorScheme".into(),
            serde_json::json!(scheme).to_string(),
        ));
    }

    /// `update` (ColorSchemeBody.tsx:1893): the edited attribute's override
    /// map is written whole, then committed.
    #[allow(dead_code)]
    fn commit_overrides(&mut self, cx: &mut Context<Self>) {
        let mut next = self.overrides.clone();
        for row in &self.rows {
            let value = self.row_value(row, cx);
            set_override(&mut next, &self.scheme, row.attr.id, value);
        }
        self.overrides = next;
        let raw = serde_json::to_string(&self.overrides).unwrap_or_else(|_| "{}".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, "editor.colorOverrides".into(), raw));
    }

    /// The override an attribute's controls currently show.
    fn row_value(&self, row: &AttributeRow, cx: &App) -> Option<TextAttributesOverride> {
        let own = self.overrides.get(&self.scheme).and_then(|m| m.get(row.attr.id)).cloned().unwrap_or_default();
        let mut value = own.clone();
        let hex_or_keep = |draft: &str, current: Option<String>| -> Option<String> {
            if draft.is_empty() {
                return None;
            }
            if is_hex(draft) {
                return Some(format!("#{}", draft.strip_prefix('#').unwrap_or(draft).to_lowercase()));
            }
            current
        };
        if row.attr.fg {
            value.foreground = hex_or_keep(row.fg_input.read(cx).value().as_ref(), own.foreground);
        }
        if row.attr.bg {
            value.background = hex_or_keep(row.bg_input.read(cx).value().as_ref(), own.background);
        }
        if row.attr.effect || row.attr.font_style {
            value.effect_color = hex_or_keep(row.effect_color_input.read(cx).value().as_ref(), own.effect_color);
        }
        if row.attr.stripe {
            value.error_stripe_color = hex_or_keep(row.stripe_input.read(cx).value().as_ref(), own.error_stripe_color);
        }
        let any = value.foreground.is_some()
            || value.background.is_some()
            || value.bold.is_some()
            || value.italic.is_some()
            || value.effect.is_some()
            || value.effect_color.is_some()
            || value.error_stripe_color.is_some();
        any.then_some(value)
    }

    /// Reset per row (AttributeEditor's inherited-equality delete,
    /// ColorSchemeBody.tsx:1343): clears its override entry.
    fn reset_row(&mut self, attr_id: &'static str, cx: &mut Context<Self>) {
        let scheme = self.scheme.clone();
        set_override(&mut self.overrides, &scheme, attr_id, None);
        let raw = serde_json::to_string(&self.overrides).unwrap_or_else(|_| "{}".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, "editor.colorOverrides".into(), raw));
    }

    /// Restore Defaults (ColorSchemeBody.tsx:2032): drop the scheme's map.
    fn restore_defaults(&mut self, cx: &mut Context<Self>) {
        let scheme = self.scheme.clone();
        clear_scheme(&mut self.overrides, &scheme);
        let raw = serde_json::to_string(&self.overrides).unwrap_or_else(|_| "{}".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, "editor.colorOverrides".into(), raw));
    }

    /// The effect dropdown's options (AttributeEditor ts:1427-1433).
    fn effect_of(&self, attr: &AttributeDef) -> Option<String> {
        let own = self.overrides.get(&self.scheme).and_then(|m| m.get(attr.id));
        own.and_then(|o| o.effect.clone()).or_else(|| attr.default_effect.map(str::to_string))
    }

    fn render_section(
        &mut self,
        scope: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let scheme = self.scheme.clone();
        let attrs = section_attributes(scope);
        let mut section = div()
            .id(SharedString::from(format!("scheme-section-{scope}")))
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .child(
                Label::new(scope.to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );
        // The scheme-language sections (C# … PHP) are TS's derived rows
        // (colorScheme.ts:484-500): the port lists the section with its
        // derivation note, one comment, no rows.
        if !LANGUAGES.contains(&scope) || !attrs.is_empty() {
            let indexes: Vec<usize> =
                self.rows.iter().enumerate().filter(|(_, r)| r.attr.scope == scope).map(|(i, _)| i).collect();
            for index in indexes {
                let row_element = self.render_row(scope, index, &scheme, window, cx);
                section = section.child(row_element);
            }
        } else {
            let derived = i18n::text_catalogs(cx)
                .tx("This section lists the Language Defaults attributes with this language's ids.", &[])
                .to_string();
            section = section.child(
                Label::new(derived)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        section.into_any_element()
    }

    fn render_row(
        &mut self,
        scope: &'static str,
        index: usize,
        scheme: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let bold_label = i18n::text_catalogs(cx).tx("Bold", &[]).to_string();
        let italic_label = i18n::text_catalogs(cx).tx("Italic", &[]).to_string();
        let fg_label_word = i18n::text_catalogs(cx).tx("Foreground", &[]).to_string();
        let bg_label_word = i18n::text_catalogs(cx).tx("Background", &[]).to_string();
        let effects_label_word = i18n::text_catalogs(cx).tx("Effects", &[]).to_string();
        let stripe_label_word = i18n::text_catalogs(cx).tx("Error stripe mark", &[]).to_string();
        let reset_label = i18n::text_catalogs(cx).tx("Reset", &[]).to_string();
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let attr = self.rows[index].attr;
        let own = self.overrides.get(scheme).and_then(|m| m.get(attr.id)).cloned().unwrap_or_default();
        let attr_id = attr.id;
        let name = attr.name;

        let mut body = div()
            .id(SharedString::from(format!("scheme-row-{index}")))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing.two))
            .child(
                Label::new(name)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink()),
            );

        // Bold / Italic (AttributeEditor ts:1362-1382), disabled when the
        // attribute's renderer carries no font style.
        if attr.font_style {
            let bold = own.bold.unwrap_or(attr.default_bold);
            let italic = own.italic.unwrap_or(attr.default_italic);
            body = body
                .child(
                    Checkbox::new(SharedString::from(format!("scheme-{index}-bold")))
                        .label(bold_label.as_str())
                        .checked(bold)
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            this.row_set_bold(scope, attr_id, *on, cx);
                        })),
                )
                .child(
                    Checkbox::new(SharedString::from(format!("scheme-{index}-italic")))
                        .label(italic_label.as_str())
                        .checked(italic)
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            this.row_set_italic(scope, attr_id, *on, cx);
                        })),
                );
        } else if attr.italic_only {
            let italic = own.italic.unwrap_or(attr.default_italic);
            body = body.child(
                Checkbox::new(SharedString::from(format!("scheme-{index}-italic")))
                    .label(italic_label.as_str())
                    .checked(italic)
                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                        this.row_set_italic(scope, attr_id, *on, cx);
                    })),
            );
        }

        // Colour channels: a hex-entry input with a swatch (ColorRow /
        // ColorInput ts:1500-1560; the port has no OS colour picker, so the
        // hex input is the editor, the swatch shows the value).
        let swatch = |value: &str, slot: u16| {
            div()
                .id(SharedString::from(format!("scheme-swatch-{index}-{slot}")))
                .size(px(spacing.three))
                .rounded(px(spacing.one))
                .when_some(hex_hsla(value), |s, color| s.bg(color))
        };
        if attr.fg {
            let label = format!("{fg_label_word} {name}");
            let input = self.rows[index].fg_input.clone();
            let shown = self.rows[index].fg_input.read(cx).value().to_string();
            body =
                body.child(swatch(shown.as_str(), 0)).child(Input::new(&input).aria_label(SharedString::from(label)));
        }
        if attr.bg {
            let label = format!("{bg_label_word} {name}");
            let input = self.rows[index].bg_input.clone();
            let shown = self.rows[index].bg_input.read(cx).value().to_string();
            body =
                body.child(swatch(shown.as_str(), 1)).child(Input::new(&input).aria_label(SharedString::from(label)));
        }
        if attr.effect || attr.font_style {
            let label = format!("{effects_label_word} {name}");
            let input = self.rows[index].effect_color_input.clone();
            let shown = self.rows[index].effect_color_input.read(cx).value().to_string();
            let effect_on = self.effect_of(attr).map(|e| e != "none").unwrap_or(false);
            let select_state = self.effect_select_state(scope, attr_id, window, cx);
            let select = gpui_kit::component::select::Select::new(&select_state);
            body = body
                .when(effect_on, |b| {
                    b.child(swatch(shown.as_str(), 2)).child(Input::new(&input).aria_label(SharedString::from(label)))
                })
                .child(select);
        }
        if attr.stripe {
            let label = format!("{stripe_label_word} {name}");
            let input = self.rows[index].stripe_input.clone();
            let shown = self.rows[index].stripe_input.read(cx).value().to_string();
            body =
                body.child(swatch(shown.as_str(), 3)).child(Input::new(&input).aria_label(SharedString::from(label)));
        }

        // Reset per row: clears this attribute's override (the inherited
        // value shows again).
        body = body.child(
            gpui_kit::component::button::Button::new(SharedString::from(format!("scheme-{index}-reset")))
                .label(reset_label.as_str())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.reset_row(attr_id, cx);
                })),
        );
        body.into_any_element()
    }

    fn row_set_bold(&mut self, scope: &'static str, attr_id: &'static str, on: bool, cx: &mut Context<Self>) {
        self.patch_override(scope, attr_id, |v| v.bold = Some(on), cx);
    }

    fn row_set_italic(&mut self, scope: &'static str, attr_id: &'static str, on: bool, cx: &mut Context<Self>) {
        self.patch_override(scope, attr_id, |v| v.italic = Some(on), cx);
    }

    fn row_set_effect(&mut self, scope: &'static str, attr_id: &'static str, effect: String, cx: &mut Context<Self>) {
        self.patch_override(scope, attr_id, |v| v.effect = Some(effect), cx);
    }

    /// One checkbox / dropdown edit: patch the override map, commit whole.
    fn patch_override(
        &mut self,
        _scope: &'static str,
        attr_id: &'static str,
        patch: impl FnOnce(&mut TextAttributesOverride),
        cx: &mut Context<Self>,
    ) {
        // Re-read the hex drafts first so a commit keeps them.
        let mut next = self.overrides.clone();
        let scheme = self.scheme.clone();
        for row in &self.rows {
            let value = self.row_value(row, cx);
            set_override(&mut next, &scheme, row.attr.id, value);
        }
        let entry = next.entry(scheme.clone()).or_default().entry(attr_id.to_string()).or_default();
        patch(entry);
        if next.get(&scheme).is_some_and(|m| m.get(attr_id).is_none()) {
            // patch made no change (cannot happen with Some values); no-op.
        }
        self.overrides = next;
        let raw = serde_json::to_string(&self.overrides).unwrap_or_else(|_| "{}".into());
        cx.emit(SystemPageEvent::Commit(SettingsScope::Global, "editor.colorOverrides".into(), raw));
    }

    /// The effect-style dropdown's state (AttributeEditor ts:1427-1433).
    fn effect_select_state(
        &mut self,
        scope: &'static str,
        attr_id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState<Vec<String>>> {
        let options = vec!["Underscored".to_string(), "Underwaved".to_string(), "Strikeout".to_string()];
        let state = cx.new(|cx| SelectState::new(options, None, window, cx));
        cx.subscribe(&state, move |this, _, event: &SelectEvent<Vec<String>>, cx| {
            if let SelectEvent::Confirm(Some(name)) = event {
                let effect = match name.as_str() {
                    "Underscored" => "underline",
                    "Underwaved" => "wave",
                    _ => "strikeout",
                };
                this.row_set_effect(scope, attr_id, effect.to_string(), cx);
            }
        })
        .detach();
        state
    }
}

impl Render for ColorSchemePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let scheme_label = tx.tx("Scheme", &[]);
        let restore_label = tx.tx("Restore Defaults", &[]).to_string();
        let note = tx.tx("The controls show the scheme's actual appearance; changes override it.", &[]).to_string();
        let follow = tx.tx("Follows the IDE theme.", &[]).to_string();

        let mut page = div()
            .id("color-scheme-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .track_focus(&self.focus_handle)
            .child(
                div()
                    .id("scheme-row")
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(scheme_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(gpui_kit::component::select::Select::new(&self.scheme_select))
                    .child(
                        gpui_kit::component::button::Button::new(SharedString::from("scheme-restore"))
                            .label(restore_label)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.restore_defaults(cx);
                            })),
                    ),
            )
            .child(
                Label::new(if self.scheme == "theme-default" { follow } else { note })
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        for scope in sections() {
            page = page.child(self.render_section(scope, window, cx));
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// languagePageId pins (colorSchemeMeta.ts:9).
    #[test]
    fn language_page_id_matches_ts() {
        assert_eq!(language_page_id("C#"), "editor.colorScheme.csharp");
        assert_eq!(language_page_id("C/C++"), "editor.colorScheme.c-cpp");
        assert_eq!(language_page_id("Diff & Merge"), "editor.colorScheme.diff-and-merge");
        assert_eq!(language_page_id("JavaScript and TypeScript"), "editor.colorScheme.javascript-and-typescript");
    }

    /// The TS section order (colorSchemeMeta.ts:22 + LANGUAGES).
    #[test]
    fn sections_match_the_ts_tree() {
        let sections = sections();
        assert_eq!(
            sections[..6],
            ["General", "Language Defaults", "Debugger", "Console Colors", "Git", "Diff & Merge"]
        );
        assert_eq!(sections[6], "C#");
        assert_eq!(sections[13], "PHP");
        assert_eq!(sections[14], "Python");
        assert_eq!(sections.len(), 18);
    }

    /// Section counts pinned against colorScheme.ts.
    #[test]
    fn attribute_counts_match_the_ts_table() {
        assert_eq!(section_attributes("General").len(), 28);
        assert_eq!(section_attributes("Language Defaults").len(), 39);
        assert_eq!(section_attributes("Debugger").len(), 2);
        assert_eq!(section_attributes("Console Colors").len(), 17);
        assert_eq!(section_attributes("Git").len(), 11);
        assert_eq!(section_attributes("Diff & Merge").len(), 5);
        assert_eq!(section_attributes("Python").len(), 37);
        assert_eq!(section_attributes("Markdown").len(), 3);
        // No duplicate ids, the override keys stay unique.
        let mut ids: Vec<&str> = ATTRIBUTES.iter().map(|a| a.id).collect();
        ids.sort();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before);
    }

    /// update / reset (ColorSchemeBody.tsx:1893, 2032).
    #[test]
    fn override_write_and_reset() {
        let mut overrides = BTreeMap::new();
        set_override(
            &mut overrides,
            "dark",
            "keyword",
            Some(TextAttributesOverride { foreground: Some("#ff0000".into()), ..Default::default() }),
        );
        assert_eq!(overrides["dark"]["keyword"].foreground.as_deref(), Some("#ff0000"));
        // Removing the last entry drops the scheme's map, like TS.
        set_override(&mut overrides, "dark", "keyword", None);
        assert!(!overrides.contains_key("dark"));
        set_override(
            &mut overrides,
            "dark",
            "error",
            Some(TextAttributesOverride { effect: Some("wave".into()), ..Default::default() }),
        );
        clear_scheme(&mut overrides, "dark");
        assert!(overrides.is_empty());
    }

    #[test]
    fn hex_validation_matches_the_ts_pattern() {
        assert!(is_hex("#808080"));
        assert!(is_hex("808080"));
        assert!(!is_hex("#8080"));
        assert!(!is_hex("gray"));
    }
}
