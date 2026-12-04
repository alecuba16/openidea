//! Islands themes ported from `src/styles/tokens.css`. That file stays the
//! source of truth; every value here must trace back to a token. The
//! accessibility attribute groups (`data-compact`, `data-contrast-scrollbars`,
//! `data-red-green`, editor color schemes) are out of scope for this wave and
//! land when the settings surface exists.

// Explicit imports: a `gpui_kit::*` glob would shadow the built-in `#[test]`
// attribute macro with gpui's own test macro.
use gpui_kit::{App, Global, Hsla, Rgba};

/// `rgba` with the alpha byte: every token value is an `Hsla` here, so the
/// palette reads uniformly instead of mixing `Rgba` and `Hsla`.
fn rgba(hex: u32) -> Hsla {
    gpui_kit::rgba(hex).into()
}

/// Editor syntax colors, one group per language-agnostic token class.
#[derive(Clone, Copy)]
pub struct SyntaxPalette {
    /// `--syn-keyword`
    pub keyword: Hsla,
    /// `--syn-string`
    pub string: Hsla,
    /// `--syn-type`
    pub type_: Hsla,
    /// `--syn-function`
    pub function_: Hsla,
    /// `--syn-function-call`
    pub function_call: Hsla,
    /// `--syn-shell-command`
    pub shell_command: Hsla,
    /// `--syn-comment`
    pub comment: Hsla,
    /// `--syn-doc-comment`
    pub doc_comment: Hsla,
    /// `--syn-doc-comment-tag`
    pub doc_comment_tag: Hsla,
    /// `--syn-doc-comment-tag-value`
    pub doc_comment_tag_value: Hsla,
    /// `--syn-doc-markup`
    pub doc_markup: Hsla,
    /// `--syn-docstring`
    pub docstring: Hsla,
    /// `--syn-annotation`
    pub annotation: Hsla,
    /// `--syn-decorator`
    pub decorator: Hsla,
    /// `--syn-number`
    pub number: Hsla,
    /// `--syn-punct`
    pub punct: Hsla,
    /// `--syn-variable`
    pub variable: Hsla,
    /// `--syn-global` (follows `--syn-variable`)
    pub global_: Hsla,
    /// `--syn-namespace` (follows `--fg-editor`)
    pub namespace: Hsla,
    /// `--syn-go-package`
    pub go_package: Hsla,
    /// `--syn-go-type`
    pub go_type: Hsla,
    /// `--syn-go-call`
    pub go_call: Hsla,
    /// `--syn-param`
    pub param: Hsla,
    /// `--syn-property`
    pub property: Hsla,
    /// `--syn-constant`
    pub constant: Hsla,
    /// `--syn-builtin`
    pub builtin: Hsla,
    /// `--syn-self`
    pub self_: Hsla,
    /// `--syn-keyword-arg`
    pub keyword_arg: Hsla,
    /// `--syn-predefined`
    pub predefined: Hsla,
    /// `--syn-escape`
    pub escape: Hsla,
    /// `--syn-regexp`
    pub regexp: Hsla,
    /// `--syn-tag`
    pub tag: Hsla,
    /// `--syn-custom-tag`
    pub custom_tag: Hsla,
    /// `--syn-attribute`
    pub attribute: Hsla,
    /// `--syn-todo`
    pub todo: Hsla,
    /// `--syn-link`
    pub link_: Hsla,
    /// `--syn-markup-heading`
    pub markup_heading: Hsla,
    /// `--syn-markup-code`
    pub markup_code: Hsla,
    /// `--syn-invalid`
    pub invalid: Hsla,
    /// `--syn-inline-value`
    pub inline_value: Hsla,
    /// `--syn-rainbow-1`
    pub rainbow_1: Hsla,
    /// `--syn-rainbow-2`
    pub rainbow_2: Hsla,
    /// `--syn-rainbow-3`
    pub rainbow_3: Hsla,
    /// `--syn-rainbow-4`
    pub rainbow_4: Hsla,
    /// `--syn-rainbow-5`
    pub rainbow_5: Hsla,
    /// `--syn-bracket-1`
    pub bracket_1: Hsla,
    /// `--syn-bracket-2`
    pub bracket_2: Hsla,
    /// `--syn-bracket-3`
    pub bracket_3: Hsla,
    /// `--syn-bracket-4`
    pub bracket_4: Hsla,
    /// `--syn-bracket-5`
    pub bracket_5: Hsla,
}

/// The semantic colour tokens of one Islands appearance.
#[derive(Clone, Copy)]
pub struct Palette {
    /// `--bg-app`: the grey frame behind the content islands.
    pub bg_app: Hsla,
    /// `--bg-elev`: an island's surface.
    pub bg_elev: Hsla,
    /// `--bg-popup`: popovers, menus, palettes.
    pub bg_popup: Hsla,
    /// `--fg`: body text on an island.
    pub fg: Hsla,
    /// `--fg-subtle`: secondary text.
    pub fg_subtle: Hsla,
    /// `--accent`: the single cool accent.
    pub accent: Hsla,
    /// `--bg-floating-toolbar`
    pub bg_floating_toolbar: Hsla,
    /// `--bg-hover`
    pub bg_hover: Hsla,
    /// `--bg-selected`
    pub bg_selected: Hsla,
    /// `--bg-selected-strong`
    pub bg_selected_strong: Hsla,
    /// `--bg-current-line`
    pub bg_current_line: Hsla,
    /// `--bg-debug-line`
    pub bg_debug_line: Hsla,
    /// `--bg-breakpoint-line`
    pub bg_breakpoint_line: Hsla,
    /// `--bg-backdrop`
    pub bg_backdrop: Hsla,
    /// `--bg-input`
    pub bg_input: Hsla,
    /// `--bg-frame`: the Islands grey frame.
    pub bg_frame: Hsla,
    /// `--bg-island`: a content island's surface.
    pub bg_island: Hsla,
    /// `--bg-editor` (follows `--bg-island`)
    pub bg_editor: Hsla,
    /// `--bg-scrim`: modal overlay behind dialogs.
    pub bg_scrim: Hsla,
    /// `--border`
    pub border: Hsla,
    /// `--border-popup`
    pub border_popup: Hsla,
    /// `--border-strong`
    pub border_strong: Hsla,
    /// `--border-window`
    pub border_window: Hsla,
    /// `--control-off`: an off checkbox/radio edge.
    pub control_off: Hsla,
    /// `--border-gutter`
    pub border_gutter: Hsla,
    /// `--border-indent-guide`
    pub border_indent_guide: Hsla,
    /// `--border-indent-guide-active`
    pub border_indent_guide_active: Hsla,
    /// `--border-editor-tabs`
    pub border_editor_tabs: Hsla,
    /// `--fg-strong`
    pub fg_strong: Hsla,
    /// `--fg-emphasis`
    pub fg_emphasis: Hsla,
    /// `--fg-secondary`
    pub fg_secondary: Hsla,
    /// `--fg-muted`
    pub fg_muted: Hsla,
    /// `--fg-faint`
    pub fg_faint: Hsla,
    /// `--fg-gutter`
    pub fg_gutter: Hsla,
    /// `--fg-icon`
    pub fg_icon: Hsla,
    /// `--fg-editor`: scheme text colour.
    pub fg_editor: Hsla,
    /// `--fg-tooltip`
    pub fg_tooltip: Hsla,
    /// `--fg-on-accent`
    pub fg_on_accent: Hsla,
    /// `--caret`
    pub caret: Hsla,
    /// `--fg-line-number`
    pub fg_line_number: Hsla,
    /// `--fg-line-number-current`
    pub fg_line_number_current: Hsla,
    /// `--fg-inlay`
    pub fg_inlay: Hsla,
    /// `--accent-hover` (86% accent, 14% `--fg-strong`)
    pub accent_hover: Hsla,
    /// `--accent-soft` (16% accent over transparent)
    pub accent_soft: Hsla,
    /// `--link`
    pub link: Hsla,
    /// `--link-hover`
    pub link_hover: Hsla,
    /// `--focus-ring` (follows `--accent`)
    pub focus_ring: Hsla,
    /// `--focus-ring-soft`
    pub focus_ring_soft: Hsla,
    /// `--danger`
    pub danger: Hsla,
    /// `--warning`
    pub warning: Hsla,
    /// `--success`
    pub success: Hsla,
    /// `--info`
    pub info: Hsla,
    /// `--db-connected`
    pub db_connected: Hsla,
    /// `--db-connected-ring`
    pub db_connected_ring: Hsla,
    /// `--vcs-modified`
    pub vcs_modified: Hsla,
    /// `--vcs-added`
    pub vcs_added: Hsla,
    /// `--vcs-deleted`
    pub vcs_deleted: Hsla,
    /// `--vcs-untracked`
    pub vcs_untracked: Hsla,
    /// `--vcs-ignored`
    pub vcs_ignored: Hsla,
    /// `--vcs-conflict`
    pub vcs_conflict: Hsla,
    /// `--gutter-modified`
    pub gutter_modified: Hsla,
    /// `--gutter-added`
    pub gutter_added: Hsla,
    /// `--gutter-deleted`
    pub gutter_deleted: Hsla,
    /// `--bg-editor-selection`
    pub bg_editor_selection: Hsla,
    /// `--bg-editor-selection-inactive`
    pub bg_editor_selection_inactive: Hsla,
    /// `--bg-text-search-result`
    pub bg_text_search_result: Hsla,
    /// `--bg-text-search-result-current`
    pub bg_text_search_result_current: Hsla,
    /// `--bg-search-result`
    pub bg_search_result: Hsla,
    /// `--bg-matched-brace`
    pub bg_matched_brace: Hsla,
    /// `--bg-fold-placeholder`
    pub bg_fold_placeholder: Hsla,
    /// `--fg-fold-placeholder`
    pub fg_fold_placeholder: Hsla,
    /// `--wave-error`
    pub wave_error: Hsla,
    /// `--wave-warning`
    pub wave_warning: Hsla,
    /// `--fg-deprecated`
    pub fg_deprecated: Hsla,
    /// `--fg-unused`
    pub fg_unused: Hsla,
    /// `--bg-identifier-under-caret`
    pub bg_identifier_under_caret: Hsla,
    /// `--scrollbar-thumb`
    pub scrollbar_thumb: Hsla,
    /// `--scrollbar-thumb-hover`
    pub scrollbar_thumb_hover: Hsla,
    /// `--bg-search-match`
    pub bg_search_match: Hsla,
    /// `--bg-search-match-current`
    pub bg_search_match_current: Hsla,
    /// `--fg-search-match`
    pub fg_search_match: Hsla,
    /// `--bg-editor-inline`
    pub bg_editor_inline: Hsla,
    /// `--bg-editor-banner`
    pub bg_editor_banner: Hsla,
    /// `--fg-completion-match`
    pub fg_completion_match: Hsla,
    /// `--fg-bulb`
    pub fg_bulb: Hsla,
    /// `--bg-button`
    pub bg_button: Hsla,
    /// `--border-button`
    pub border_button: Hsla,
    /// `--bg-button-primary` (follows `--accent`)
    pub bg_button_primary: Hsla,
    /// `--fg-button-primary`
    pub fg_button_primary: Hsla,
    /// `--bg-control`
    pub bg_control: Hsla,
    /// `--bg-control-hover`
    pub bg_control_hover: Hsla,
    /// `--bg-active`
    pub bg_active: Hsla,
    /// `--bg-toggle-on`
    pub bg_toggle_on: Hsla,
    /// `--fg-toggle-on`
    pub fg_toggle_on: Hsla,
    /// `--bg-toggle-off`
    pub bg_toggle_off: Hsla,
    /// `--fg-toggle-off`
    pub fg_toggle_off: Hsla,
    /// `--border-toggle`
    pub border_toggle: Hsla,
    /// `--bg-toggle-knob`
    pub bg_toggle_knob: Hsla,
    /// `--border-checkbox`
    pub border_checkbox: Hsla,
    /// `--bg-field`
    pub bg_field: Hsla,
    /// `--bg-checkbox`
    pub bg_checkbox: Hsla,
    /// `--bg-counter`
    pub bg_counter: Hsla,
    /// `--fg-counter`
    pub fg_counter: Hsla,
    /// `--bg-progress-track`
    pub bg_progress_track: Hsla,
    /// `--bg-tooltip`
    pub bg_tooltip: Hsla,
    /// `--border-tooltip`
    pub border_tooltip: Hsla,
    /// `--bg-tree-selected`
    pub bg_tree_selected: Hsla,
    /// `--bg-tree-selected-inactive`
    pub bg_tree_selected_inactive: Hsla,
    /// `--bg-tree-hover`
    pub bg_tree_hover: Hsla,
    /// `--bg-tab-selected`
    pub bg_tab_selected: Hsla,
    /// `--border-tab-selected`
    pub border_tab_selected: Hsla,
    /// `--bg-tab-selected-inactive`
    pub bg_tab_selected_inactive: Hsla,
    /// `--border-tab-selected-inactive`
    pub border_tab_selected_inactive: Hsla,
    /// `--bg-tab-hover`
    pub bg_tab_hover: Hsla,
    /// `--bg-stripe-hover`
    pub bg_stripe_hover: Hsla,
    /// `--bg-stripe-selected`
    pub bg_stripe_selected: Hsla,
    /// `--fg-stripe-label`
    pub fg_stripe_label: Hsla,
    /// `--bg-toolbar-hover`
    pub bg_toolbar_hover: Hsla,
    /// `--bg-toolbar-pressed`
    pub bg_toolbar_pressed: Hsla,
    /// `--bg-toolbar-selected`
    pub bg_toolbar_selected: Hsla,
    /// `--bg-toolbar-selected-hover`
    pub bg_toolbar_selected_hover: Hsla,
    /// `--bg-dialog`
    pub bg_dialog: Hsla,
    /// `--bg-popup-inline`
    pub bg_popup_inline: Hsla,
    /// The `--syn-*` group.
    pub syntax: SyntaxPalette,
}

impl Palette {
    /// Islands Dark: the `:root` values in `tokens.css`.
    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x191a1c),
            bg_elev: rgb(0x212326),
            bg_popup: rgb(0x26282c),
            fg: rgb(0xd1d3d9),
            fg_subtle: rgb(0x73767c),
            accent: rgb(0x3871e1),
            bg_floating_toolbar: rgb(0x33353b),
            bg_hover: rgb(0x2e2f30),
            bg_selected: rgb(0x2a4371),
            bg_selected_strong: rgb(0x2e4d89),
            bg_current_line: rgb(0x1f2024),
            bg_debug_line: rgb(0x2a5091),
            bg_breakpoint_line: rgb(0x40252b),
            bg_backdrop: rgb(0x26282c),
            bg_input: rgb(0x191a1c),
            bg_frame: rgb(0x26282c),
            bg_island: rgb(0x191a1c),
            bg_editor: rgb(0x191a1c),
            bg_scrim: rgba(0x00000073),
            border: rgb(0x26282c),
            border_popup: rgb(0x33353b),
            border_strong: rgb(0x40434a),
            border_window: rgb(0x40434a),
            control_off: rgb(0x5f6269),
            border_gutter: rgb(0x26282c),
            border_indent_guide: rgb(0x323438),
            border_indent_guide_active: rgb(0x4e5157),
            border_editor_tabs: rgb(0x26282c),
            fg_strong: rgb(0xdfe1e5),
            fg_emphasis: rgb(0xd1d3d9),
            fg_secondary: rgb(0x9fa2a8),
            fg_muted: rgb(0x8c8f95),
            fg_faint: rgb(0x5f6269),
            fg_gutter: rgb(0x4b5059),
            fg_icon: rgb(0xced0d6),
            fg_editor: rgb(0xbcbec4),
            fg_tooltip: rgb(0xd1d3d9),
            fg_on_accent: rgb(0xffffff),
            caret: rgb(0xced0d6),
            fg_line_number: rgb(0x4b5059),
            fg_line_number_current: rgb(0xa1a3ab),
            fg_inlay: rgb(0x868a91),
            accent_hover: rgb(0x4f81e2),
            accent_soft: rgba(0x3871e129),
            link: rgb(0x71a1fe),
            link_hover: rgb(0x92b7ff),
            focus_ring: rgb(0x3871e1),
            focus_ring_soft: rgb(0x3d6185),
            danger: rgb(0xf57e84),
            warning: rgb(0xd59637),
            success: rgb(0x6db083),
            info: rgb(0x548af7),
            db_connected: rgb(0x2fe02f),
            db_connected_ring: rgb(0x1d6b1d),
            vcs_modified: rgb(0x70aeff),
            vcs_added: rgb(0x73bd79),
            vcs_deleted: rgb(0x6f737a),
            vcs_untracked: rgb(0xe88f89),
            vcs_ignored: rgb(0xd69a6b),
            vcs_conflict: rgb(0xde6a66),
            gutter_modified: rgb(0x375fad),
            gutter_added: rgb(0x549159),
            gutter_deleted: rgb(0x868a91),
            bg_editor_selection: rgb(0x214283),
            bg_editor_selection_inactive: rgb(0x1d3460),
            bg_text_search_result: rgb(0x114957),
            bg_text_search_result_current: rgb(0x165e70),
            bg_search_result: rgb(0x2d543f),
            bg_matched_brace: rgb(0x43454a),
            bg_fold_placeholder: rgb(0x393b40),
            fg_fold_placeholder: rgb(0x868991),
            wave_error: rgb(0xfa6675),
            wave_warning: rgb(0xf2c55c),
            fg_deprecated: rgb(0x8c8f95),
            fg_unused: rgb(0x6f737a),
            bg_identifier_under_caret: rgb(0x373b39),
            scrollbar_thumb: rgba(0xffffff33),
            scrollbar_thumb_hover: rgba(0xffffff59),
            bg_search_match: rgb(0xba9752),
            bg_search_match_current: rgb(0xf2c55c),
            fg_search_match: rgb(0x191a1c),
            bg_editor_inline: rgb(0x212326),
            bg_editor_banner: rgb(0x233558),
            fg_completion_match: rgb(0x538af9),
            fg_bulb: rgb(0xf2c55c),
            bg_button: rgba(0x00000000),
            border_button: rgb(0x40434a),
            bg_button_primary: rgb(0x3871e1),
            fg_button_primary: rgb(0xffffff),
            bg_control: rgb(0x26282c),
            bg_control_hover: rgb(0x33353b),
            bg_active: rgb(0x40434a),
            bg_toggle_on: rgb(0x338555),
            fg_toggle_on: rgb(0xffffff),
            bg_toggle_off: rgb(0x191a1c),
            fg_toggle_off: rgb(0x73767c),
            border_toggle: rgb(0x5f6269),
            bg_toggle_knob: rgb(0x5f6269),
            border_checkbox: rgb(0x5f6269),
            bg_field: rgb(0x191a1c),
            bg_checkbox: rgb(0x191a1c),
            bg_counter: rgb(0x73767c),
            fg_counter: rgb(0x000000),
            bg_progress_track: rgb(0x40434a),
            bg_tooltip: rgb(0x33353b),
            border_tooltip: rgb(0x33353b),
            bg_tree_selected: rgb(0x2a4371),
            bg_tree_selected_inactive: rgb(0x33353b),
            bg_tree_hover: rgba(0xffffff10),
            bg_tab_selected: rgb(0x233558),
            border_tab_selected: rgb(0x2e4d89),
            bg_tab_selected_inactive: rgb(0x26282c),
            border_tab_selected_inactive: rgb(0x40434a),
            bg_tab_hover: rgba(0xffffff17),
            bg_stripe_hover: rgba(0xffffff17),
            bg_stripe_selected: rgba(0xffffff29),
            fg_stripe_label: rgb(0x9fa2a8),
            bg_toolbar_hover: rgba(0xffffff17),
            bg_toolbar_pressed: rgba(0xffffff29),
            bg_toolbar_selected: rgb(0x2e4d89),
            bg_toolbar_selected_hover: rgb(0x2f5eb9),
            bg_dialog: rgb(0x191a1c),
            bg_popup_inline: rgb(0x26282c),
            syntax: SyntaxPalette {
                keyword: rgb(0xcf8e6d),
                string: rgb(0x6aab73),
                type_: rgb(0xbcbec4),
                function_: rgb(0x56a8f5),
                function_call: rgb(0xbcbec4),
                shell_command: rgb(0xc57633),
                comment: rgb(0x7a7e85),
                doc_comment: rgb(0x5f826b),
                doc_comment_tag: rgb(0x67a37c),
                doc_comment_tag_value: rgb(0xabadb3),
                doc_markup: rgb(0x68a67e),
                docstring: rgb(0x5f826b),
                annotation: rgb(0xb3ae60),
                decorator: rgb(0xb3ae60),
                number: rgb(0x2aacb8),
                punct: rgb(0xbcbec4),
                variable: rgb(0xbcbec4),
                global_: rgb(0xbcbec4),
                namespace: rgb(0xbcbec4),
                go_package: rgb(0xa9bb75),
                go_type: rgb(0x6bb7c8),
                go_call: rgb(0xbda77a),
                param: rgb(0xbcbec4),
                property: rgb(0xc77dbb),
                constant: rgb(0xc77dbb),
                builtin: rgb(0x8888c6),
                self_: rgb(0x94558d),
                keyword_arg: rgb(0xaa4926),
                predefined: rgb(0xb200b2),
                escape: rgb(0xcf8e6d),
                regexp: rgb(0x42c3d4),
                tag: rgb(0xd5b778),
                custom_tag: rgb(0x2fbaa3),
                attribute: rgb(0xbcbec4),
                todo: rgb(0x8bb33d),
                link_: rgb(0x548af7),
                markup_heading: rgb(0xcf8e6d),
                markup_code: rgb(0x6aab73),
                invalid: rgb(0xf75464),
                inline_value: rgb(0x868a91),
                rainbow_1: rgb(0x6fafbd),
                rainbow_2: rgb(0xd79b6e),
                rainbow_3: rgb(0x9fbf6b),
                rainbow_4: rgb(0xc98bc6),
                rainbow_5: rgb(0x8e9cf0),
                bracket_1: rgb(0xe8c25b),
                bracket_2: rgb(0xd78bd6),
                bracket_3: rgb(0x4ea7f0),
                bracket_4: rgb(0x6fc28b),
                bracket_5: rgb(0xe5906f),
            },
        }
    }

    /// Islands Light: `:root[data-theme="light"]`, the default.
    pub fn light() -> Self {
        Self {
            bg_app: rgb(0xffffff),
            bg_elev: rgb(0xf7f8f9),
            bg_popup: rgb(0xffffff),
            fg: rgb(0x000000),
            fg_subtle: rgb(0x73767c),
            accent: rgb(0x3871e1),
            bg_floating_toolbar: rgb(0xffffff),
            bg_hover: rgb(0xededed),
            bg_selected: rgb(0xd0dffe),
            bg_selected_strong: rgb(0xbdd3ff),
            bg_current_line: rgb(0xf5f8fe),
            bg_debug_line: rgb(0xd4e2ff),
            bg_breakpoint_line: rgb(0xfaeae6),
            bg_backdrop: rgb(0xe9eaee),
            bg_input: rgb(0xffffff),
            bg_frame: rgb(0xe9eaee),
            bg_island: rgb(0xffffff),
            bg_editor: rgb(0xffffff),
            bg_scrim: rgba(0x00000029),
            border: rgb(0xe9eaee),
            border_popup: rgb(0xd1d3d9),
            border_strong: rgb(0xd1d3d9),
            border_window: rgb(0xd1d3d9),
            control_off: rgb(0xc3c5cb),
            border_gutter: rgb(0xebecf0),
            border_indent_guide: rgb(0xebecf0),
            border_indent_guide_active: rgb(0xaeb3c2),
            border_editor_tabs: rgb(0xe9eaee),
            fg_strong: rgb(0x000000),
            fg_emphasis: rgb(0x000000),
            fg_secondary: rgb(0x5f6269),
            fg_muted: rgb(0x6c707e),
            fg_faint: rgb(0x9fa2a8),
            fg_gutter: rgb(0xaeb3c2),
            fg_icon: rgb(0x6c707e),
            fg_editor: rgb(0x080808),
            fg_tooltip: rgb(0x000000),
            fg_on_accent: rgb(0xffffff),
            caret: rgb(0x000000),
            fg_line_number: rgb(0xaeb3c2),
            fg_line_number_current: rgb(0x767a8a),
            fg_inlay: rgb(0x73767c),
            accent_hover: rgb(0x3061c2),
            accent_soft: rgba(0x3871e129),
            link: rgb(0x2f5eb9),
            link_hover: rgb(0x2e4d89),
            focus_ring: rgb(0x3871e1),
            focus_ring_soft: rgb(0x97c3f3),
            danger: rgb(0xc54e58),
            warning: rgb(0xa56906),
            success: rgb(0x338555),
            info: rgb(0x3871e1),
            db_connected: rgb(0x00ff00),
            db_connected_ring: rgb(0x5b995b),
            vcs_modified: rgb(0x0033b3),
            vcs_added: rgb(0x067d17),
            vcs_deleted: rgb(0x6c707e),
            vcs_untracked: rgb(0xb23247),
            vcs_ignored: rgb(0x8c4f00),
            vcs_conflict: rgb(0xde1b2e),
            gutter_modified: rgb(0x88adf7),
            gutter_added: rgb(0x7fc784),
            gutter_deleted: rgb(0x767a8a),
            bg_editor_selection: rgb(0xa6d2ff),
            bg_editor_selection_inactive: rgb(0xc9e3ff),
            bg_text_search_result: rgb(0xfcd47e),
            bg_text_search_result_current: rgb(0xf2bf57),
            bg_search_result: rgb(0xccccff),
            bg_matched_brace: rgb(0x93d9d9),
            bg_fold_placeholder: rgb(0xe9f5e6),
            fg_fold_placeholder: rgb(0x414d41),
            wave_error: rgb(0xf50000),
            wave_warning: rgb(0xf2bf57),
            fg_deprecated: rgb(0x6c707e),
            fg_unused: rgb(0x8c8c8c),
            bg_identifier_under_caret: rgb(0xedebfc),
            scrollbar_thumb: rgba(0x00000033),
            scrollbar_thumb_hover: rgba(0x00000080),
            bg_search_match: rgb(0xfee6b1),
            bg_search_match_current: rgb(0xfcd47e),
            fg_search_match: rgb(0x000000),
            bg_editor_inline: rgb(0xf7f8f9),
            bg_editor_banner: rgb(0xf7f8ff),
            fg_completion_match: rgb(0x2f5eb9),
            fg_bulb: rgb(0xffaf0f),
            bg_button: rgb(0xffffff),
            border_button: rgb(0xd1d3d9),
            bg_button_primary: rgb(0x3871e1),
            fg_button_primary: rgb(0xffffff),
            bg_control: rgb(0xffffff),
            bg_control_hover: rgb(0xf7f8f9),
            bg_active: rgb(0xdddfe4),
            bg_toggle_on: rgb(0x4e9d6c),
            fg_toggle_on: rgb(0xffffff),
            bg_toggle_off: rgb(0xf7f8f9),
            fg_toggle_off: rgb(0x73767c),
            border_toggle: rgb(0xc3c5cb),
            bg_toggle_knob: rgb(0xc3c5cb),
            border_checkbox: rgb(0xa8adbd),
            bg_field: rgb(0xffffff),
            bg_checkbox: rgb(0xffffff),
            bg_counter: rgb(0x8b8e94),
            fg_counter: rgb(0xffffff),
            bg_progress_track: rgb(0xdddfe4),
            bg_tooltip: rgb(0xffffff),
            border_tooltip: rgb(0xd1d3d9),
            bg_tree_selected: rgb(0xd0dffe),
            bg_tree_selected_inactive: rgb(0xe9eaee),
            bg_tree_hover: rgba(0x00000008),
            bg_tab_selected: rgb(0xe3ebfe),
            border_tab_selected: rgb(0xa7c5ff),
            bg_tab_selected_inactive: rgb(0xe9eaee),
            border_tab_selected_inactive: rgb(0xd1d3d9),
            bg_tab_hover: rgba(0x00000012),
            bg_stripe_hover: rgba(0x00000012),
            bg_stripe_selected: rgba(0x00000020),
            fg_stripe_label: rgb(0x5f6269),
            bg_toolbar_hover: rgba(0x00000012),
            bg_toolbar_pressed: rgba(0x00000020),
            bg_toolbar_selected: rgb(0xd0dffe),
            bg_toolbar_selected_hover: rgb(0xbdd3ff),
            bg_dialog: rgb(0xf7f8f9),
            bg_popup_inline: rgb(0xf7f8f9),
            syntax: SyntaxPalette {
                keyword: rgb(0x0033b3),
                string: rgb(0x067d17),
                type_: rgb(0x000000),
                function_: rgb(0x00627a),
                function_call: rgb(0x080808),
                shell_command: rgb(0x0073bf),
                comment: rgb(0x8c8c8c),
                doc_comment: rgb(0x8c8c8c),
                doc_comment_tag: rgb(0x8c8c8c),
                doc_comment_tag_value: rgb(0x3d3d3d),
                doc_markup: rgb(0x8c8c8c),
                docstring: rgb(0x067d17),
                annotation: rgb(0x9e880d),
                decorator: rgb(0x9e880d),
                number: rgb(0x1750eb),
                punct: rgb(0x080808),
                variable: rgb(0x080808),
                global_: rgb(0x080808),
                namespace: rgb(0x080808),
                go_package: rgb(0x526a25),
                go_type: rgb(0x007083),
                go_call: rgb(0x7d5d26),
                param: rgb(0x080808),
                property: rgb(0x871094),
                constant: rgb(0x871094),
                builtin: rgb(0x000080),
                self_: rgb(0x94558d),
                keyword_arg: rgb(0x660099),
                predefined: rgb(0xb200b2),
                escape: rgb(0x0037a6),
                regexp: rgb(0x264eff),
                tag: rgb(0x0033b3),
                custom_tag: rgb(0xb21dbf),
                attribute: rgb(0x174ad4),
                todo: rgb(0x008dde),
                link_: rgb(0x006dcc),
                markup_heading: rgb(0x871094),
                markup_code: rgb(0x067d17),
                invalid: rgb(0xf50000),
                inline_value: rgb(0x8c8c8c),
                rainbow_1: rgb(0x9b3b6a),
                rainbow_2: rgb(0x114d77),
                rainbow_3: rgb(0x9c6a2c),
                rainbow_4: rgb(0x005910),
                rainbow_5: rgb(0xbc5150),
                bracket_1: rgb(0x0431fa),
                bracket_2: rgb(0x319331),
                bracket_3: rgb(0x7b3814),
                bracket_4: rgb(0xa3157f),
                bracket_5: rgb(0x00737d),
            },
        }
    }

    /// Islands Dark, high contrast: `:root[data-theme="dark-hc"]`.
    pub fn dark_hc() -> Self {
        Self {
            bg_app: rgb(0x000000),
            bg_elev: rgb(0x0e0f11),
            bg_popup: rgb(0x111214),
            fg: rgb(0xe3e4e8),
            fg_subtle: rgb(0x9fa2a9),
            accent: rgb(0x8fb3ff),
            bg_floating_toolbar: rgb(0x1a1b1e),
            bg_hover: rgb(0x1c1e22),
            bg_selected: rgb(0x1f3a73),
            bg_selected_strong: rgb(0x2a4b8f),
            bg_current_line: rgb(0x131418),
            bg_debug_line: rgb(0x1b2c52),
            bg_breakpoint_line: rgb(0x4d1f28),
            bg_backdrop: rgb(0x1a1b1e),
            bg_input: rgb(0x000000),
            bg_frame: rgb(0x1a1b1e),
            bg_island: rgb(0x000000),
            bg_editor: rgb(0x000000),
            bg_scrim: rgba(0x00000099),
            border: rgb(0x45474d),
            border_popup: rgb(0x55585f),
            border_strong: rgb(0x6f737a),
            border_window: rgb(0x6f737a),
            control_off: rgb(0x8b8e94),
            border_gutter: rgb(0x45474d),
            border_indent_guide: rgb(0x45474d),
            border_indent_guide_active: rgb(0x8b8e95),
            border_editor_tabs: rgb(0x45474d),
            fg_strong: rgb(0xffffff),
            fg_emphasis: rgb(0xf1f2f4),
            fg_secondary: rgb(0xccced3),
            fg_muted: rgb(0xb6b8be),
            fg_faint: rgb(0x8b8e95),
            fg_gutter: rgb(0x8b8e95),
            fg_icon: rgb(0xe3e4e8),
            fg_editor: rgb(0xe3e4e8),
            fg_tooltip: rgb(0xffffff),
            fg_on_accent: rgb(0x000000),
            caret: rgb(0xffffff),
            fg_line_number: rgb(0x8b8e95),
            fg_line_number_current: rgb(0xe3e4e8),
            fg_inlay: rgb(0xccced3),
            accent_hover: rgb(0x9fbeff),
            accent_soft: rgba(0x8fb3ff29),
            link: rgb(0xa7c5ff),
            link_hover: rgb(0xd0dffe),
            focus_ring: rgb(0x8fb3ff),
            focus_ring_soft: rgb(0x5a86c2),
            danger: rgb(0xff9b9f),
            warning: rgb(0xf2c55c),
            success: rgb(0x8ec39d),
            info: rgb(0x92b7ff),
            db_connected: rgb(0x5cf05c),
            db_connected_ring: rgb(0x2b7a2b),
            vcs_modified: rgb(0x92c3ff),
            vcs_added: rgb(0x8ed694),
            vcs_deleted: rgb(0xa5a8ae),
            vcs_untracked: rgb(0xffaaa5),
            vcs_ignored: rgb(0xe5b48c),
            vcs_conflict: rgb(0xff8f8a),
            gutter_modified: rgb(0x6e95e8),
            gutter_added: rgb(0x6fb875),
            gutter_deleted: rgb(0xa5a8ae),
            bg_editor_selection: rgb(0x2a5bb8),
            bg_editor_selection_inactive: rgb(0x1f3f7a),
            bg_text_search_result: rgb(0x146a7d),
            bg_text_search_result_current: rgb(0x1d8aa3),
            bg_search_result: rgb(0x006112),
            bg_matched_brace: rgb(0x55585f),
            bg_fold_placeholder: rgb(0x33353b),
            fg_fold_placeholder: rgb(0xccced3),
            wave_error: rgb(0xff6b78),
            wave_warning: rgb(0xffd36b),
            fg_deprecated: rgb(0xb6b8be),
            fg_unused: rgb(0x8b8e95),
            bg_identifier_under_caret: rgb(0x3f4a44),
            scrollbar_thumb: rgba(0xffffff4d),
            scrollbar_thumb_hover: rgba(0xffffff80),
            bg_search_match: rgb(0xe5bf5c),
            bg_search_match_current: rgb(0xffd36b),
            fg_search_match: rgb(0x000000),
            bg_editor_inline: rgb(0x1a1b1e),
            bg_editor_banner: rgb(0x1b2c52),
            fg_completion_match: rgb(0x8fb3ff),
            fg_bulb: rgb(0xffd36b),
            bg_button: rgba(0x00000000),
            border_button: rgb(0x8b8e95),
            bg_button_primary: rgb(0x8fb3ff),
            fg_button_primary: rgb(0x000000),
            bg_control: rgb(0x1c1e22),
            bg_control_hover: rgb(0x26292e),
            bg_active: rgb(0x30343c),
            bg_toggle_on: rgb(0x4e9d6c),
            fg_toggle_on: rgb(0xffffff),
            bg_toggle_off: rgb(0x000000),
            fg_toggle_off: rgb(0xb6b8be),
            border_toggle: rgb(0x8b8e95),
            bg_toggle_knob: rgb(0xb6b8be),
            border_checkbox: rgb(0x8b8e95),
            bg_field: rgb(0x000000),
            bg_checkbox: rgb(0x000000),
            bg_counter: rgb(0xb6b8be),
            fg_counter: rgb(0x000000),
            bg_progress_track: rgb(0x55585f),
            bg_tooltip: rgb(0x24262b),
            border_tooltip: rgb(0x6f737a),
            bg_tree_selected: rgb(0x1f3a73),
            bg_tree_selected_inactive: rgb(0x33353b),
            bg_tree_hover: rgba(0xffffff1a),
            bg_tab_selected: rgb(0x1f3a73),
            border_tab_selected: rgb(0x8fb3ff),
            bg_tab_selected_inactive: rgb(0x26282c),
            border_tab_selected_inactive: rgb(0x6f737a),
            bg_tab_hover: rgba(0xffffff24),
            bg_stripe_hover: rgba(0xffffff24),
            bg_stripe_selected: rgba(0xffffff38),
            fg_stripe_label: rgb(0xccced3),
            bg_toolbar_hover: rgba(0xffffff24),
            bg_toolbar_pressed: rgba(0xffffff38),
            bg_toolbar_selected: rgb(0x2a4b8f),
            bg_toolbar_selected_hover: rgb(0x3560b0),
            bg_dialog: rgb(0x0e0f11),
            bg_popup_inline: rgb(0x1a1b1e),
            syntax: SyntaxPalette {
                keyword: rgb(0xe8a885),
                string: rgb(0x8ccc94),
                type_: rgb(0xe3e4e8),
                function_: rgb(0x7cc0ff),
                function_call: rgb(0xe3e4e8),
                shell_command: rgb(0xc57633),
                comment: rgb(0xa5a9b0),
                doc_comment: rgb(0x8fb89c),
                doc_comment_tag: rgb(0x8fcca3),
                doc_comment_tag_value: rgb(0xd2d4d9),
                doc_markup: rgb(0x90c9a3),
                docstring: rgb(0x8fb89c),
                annotation: rgb(0xd6d17a),
                decorator: rgb(0xd6d17a),
                number: rgb(0x4fd0dc),
                punct: rgb(0xe3e4e8),
                variable: rgb(0xe3e4e8),
                global_: rgb(0xe3e4e8),
                namespace: rgb(0xe3e4e8),
                go_package: rgb(0xc7db96),
                go_type: rgb(0x6ddef3),
                go_call: rgb(0xebbe83),
                param: rgb(0xe3e4e8),
                property: rgb(0xe0a0d6),
                constant: rgb(0xe0a0d6),
                builtin: rgb(0xb0b0f0),
                self_: rgb(0xd08ac8),
                keyword_arg: rgb(0xe0805c),
                predefined: rgb(0xf080f0),
                escape: rgb(0xe8a885),
                regexp: rgb(0x6ad8e6),
                tag: rgb(0xecd39a),
                custom_tag: rgb(0x4fe0c8),
                attribute: rgb(0xe3e4e8),
                todo: rgb(0xaad35a),
                link_: rgb(0x8fb3ff),
                markup_heading: rgb(0xe8a885),
                markup_code: rgb(0x8ccc94),
                invalid: rgb(0xff8a95),
                inline_value: rgb(0xa5a8ae),
                rainbow_1: rgb(0x8fd0de),
                rainbow_2: rgb(0xf0b88a),
                rainbow_3: rgb(0xbedc8a),
                rainbow_4: rgb(0xe8a8e4),
                rainbow_5: rgb(0xb0bcff),
                bracket_1: rgb(0xffd700),
                bracket_2: rgb(0xee90ee),
                bracket_3: rgb(0x87cefa),
                bracket_4: rgb(0x8fef8f),
                bracket_5: rgb(0xffa07a),
            },
        }
    }
}

/// The `--space-*` gap scale; every step is a multiple of 4px.
pub mod space {
    /// `--space-0-5`
    pub const HALF: f32 = 2.0;
    /// `--space-1`
    pub const ONE: f32 = 4.0;
    /// `--space-1-5`
    pub const ONE_HALF: f32 = 6.0;
    /// `--space-2`
    pub const TWO: f32 = 8.0;
    /// `--space-3`
    pub const THREE: f32 = 12.0;
    /// `--space-4`
    pub const FOUR: f32 = 16.0;
    /// All steps in order, for scale checks and iteration.
    pub const ALL: [f32; 6] = [HALF, ONE, ONE_HALF, TWO, THREE, FOUR];
}

/// The `--radius-*` set, in pixels.
pub mod radius {
    /// `--radius-popup`
    pub const POPUP: f32 = 8.0;
    /// `--radius-popup-large`
    pub const POPUP_LARGE: f32 = 10.0;
    /// `--radius-dialog`
    pub const DIALOG: f32 = 10.0;
    /// `--radius-small`
    pub const SMALL: f32 = 4.0;
    /// `--radius-row`
    pub const ROW: f32 = 4.0;
    /// `--radius-selection`
    pub const SELECTION: f32 = 5.0;
    /// `--radius-control`
    pub const CONTROL: f32 = 4.0;
    /// `--radius-combo`
    pub const COMBO: f32 = 4.0;
    /// `--radius-tab`
    pub const TAB: f32 = 6.0;
    /// `--radius-toolbar-button`
    pub const TOOLBAR_BUTTON: f32 = 6.0;
    /// `--radius-toolbar-dropdown`
    pub const TOOLBAR_DROPDOWN: f32 = 6.0;
    /// `--radius-floating-toolbar`
    pub const FLOATING_TOOLBAR: f32 = 3.0;
    /// `--radius-tooltip`
    pub const TOOLTIP: f32 = 6.0;
    /// `--island-radius`
    pub const ISLAND: f32 = 10.0;
}

/// Named radii as a list, mirroring the CSS token set for completeness checks.
pub const RADII: [(&str, f32); 14] = [
    ("--radius-popup", radius::POPUP),
    ("--radius-popup-large", radius::POPUP_LARGE),
    ("--radius-dialog", radius::DIALOG),
    ("--radius-small", radius::SMALL),
    ("--radius-row", radius::ROW),
    ("--radius-selection", radius::SELECTION),
    ("--radius-control", radius::CONTROL),
    ("--radius-combo", radius::COMBO),
    ("--radius-tab", radius::TAB),
    ("--radius-toolbar-button", radius::TOOLBAR_BUTTON),
    ("--radius-toolbar-dropdown", radius::TOOLBAR_DROPDOWN),
    ("--radius-floating-toolbar", radius::FLOATING_TOOLBAR),
    ("--radius-tooltip", radius::TOOLTIP),
    ("--island-radius", radius::ISLAND),
];

/// The theme global views read colors from, mirroring zed's ActiveTheme.
#[derive(Clone)]
pub struct Theme {
    pub palette: Palette,
    /// `--island-gap`: the gap between content islands.
    pub island_gap: f32,
    /// `--tree-inset`: tree horizontal inset inside an island.
    pub tree_inset: f32,
    /// `--font-ui` (macOS stack: `--ui-platform-fonts` is Windows-only, the
    /// base system stack applies here).
    pub font_ui: &'static str,
    /// `--font-keys`
    pub font_keys: &'static str,
    /// `--font-mono`
    pub font_mono: &'static str,
    /// `--fs-ui` in px.
    pub font_size_ui: f32,
    /// `--fs-small` in px.
    pub font_size_small: f32,
    /// `--fs-tiny` in px.
    pub font_size_tiny: f32,
    /// `--fs-code` in px.
    pub font_size_code: f32,
    /// `--lh-code` in px.
    pub line_height_code: f32,
}

impl Global for Theme {}

pub fn init(cx: &mut App, palette: Palette) {
    cx.set_global(Theme {
        palette,
        island_gap: 6.0,
        tree_inset: 6.0,
        font_ui: "\"Inter Variable\", Inter, system-ui, -apple-system, sans-serif",
        font_keys: "-apple-system, BlinkMacSystemFont, \"Segoe UI Symbol\", system-ui, sans-serif",
        font_mono: "\"JetBrains Mono\", \"JetBrains Mono Variable\", ui-monospace, Menlo, monospace",
        font_size_ui: 13.0,
        font_size_small: 12.0,
        font_size_tiny: 11.0,
        font_size_code: 13.0,
        line_height_code: 22.0,
    });
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

fn rgb(hex: u32) -> Hsla {
    rgba(hex << 8 | 0xff).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_is(color: Hsla, hex: u32, token: &str) {
        let rgba: Rgba = color.into();
        let packed = ((rgba.r * 255.0).round() as u32) << 24
            | ((rgba.g * 255.0).round() as u32) << 16
            | ((rgba.b * 255.0).round() as u32) << 8
            | (rgba.a * 255.0).round() as u32;
        assert_eq!(packed, hex, "{token} must match tokens.css");
    }

    fn hex6(v: u32) -> u32 {
        v << 8 | 0xff
    }

    #[test]
    fn dark_matches_tokens_css() {
        let p = Palette::dark();
        assert_is(p.bg_app, hex6(0x191a1c), "--bg-app");
        assert_is(p.bg_elev, hex6(0x212326), "--bg-elev");
        assert_is(p.bg_popup, hex6(0x26282c), "--bg-popup");
        assert_is(p.fg, hex6(0xd1d3d9), "--fg");
        assert_is(p.accent, hex6(0x3871e1), "--accent");
        assert_is(p.border_strong, hex6(0x40434a), "--border-strong");
        assert_is(p.bg_selected, hex6(0x2a4371), "--bg-selected");
        assert_is(p.bg_hover, hex6(0x2e2f30), "--bg-hover");
        assert_is(p.fg_editor, hex6(0xbcbec4), "--fg-editor");
        assert_is(p.caret, hex6(0xced0d6), "--caret");
        assert_is(p.danger, hex6(0xf57e84), "--danger");
        assert_is(p.syntax.keyword, hex6(0xcf8e6d), "--syn-keyword");
        assert_is(p.syntax.string, hex6(0x6aab73), "--syn-string");
        assert_is(p.syntax.function_, hex6(0x56a8f5), "--syn-function");
        assert_is(p.bg_scrim, 0x00000073, "--bg-scrim");
        assert_is(p.accent_soft, 0x3871e129, "--accent-soft");
        assert_is(p.bg_stripe_selected, 0xffffff29, "--bg-stripe-selected");
    }

    #[test]
    fn light_matches_tokens_css() {
        let p = Palette::light();
        assert_is(p.bg_app, hex6(0xffffff), "--bg-app");
        assert_is(p.bg_elev, hex6(0xf7f8f9), "--bg-elev");
        assert_is(p.fg, hex6(0x000000), "--fg");
        assert_is(p.accent, hex6(0x3871e1), "--accent");
        assert_is(p.link, hex6(0x2f5eb9), "--link");
        assert_is(p.border, hex6(0xe9eaee), "--border");
        assert_is(p.bg_editor_selection, hex6(0xa6d2ff), "--bg-editor-selection");
        assert_is(p.fg_editor, hex6(0x080808), "--fg-editor");
        assert_is(p.bg_hover, hex6(0xededed), "--bg-hover");
        assert_is(p.syntax.keyword, hex6(0x0033b3), "--syn-keyword");
        assert_is(p.syntax.comment, hex6(0x8c8c8c), "--syn-comment");
        assert_is(p.fg_on_accent, hex6(0xffffff), "--fg-on-accent");
        assert_is(p.bg_scrim, 0x00000029, "--bg-scrim");
        assert_is(p.bg_tree_hover, 0x00000008, "--bg-tree-hover");
    }

    #[test]
    fn dark_hc_matches_tokens_css() {
        let p = Palette::dark_hc();
        assert_is(p.bg_app, hex6(0x000000), "--bg-app");
        assert_is(p.fg, hex6(0xe3e4e8), "--fg");
        assert_is(p.accent, hex6(0x8fb3ff), "--accent");
        assert_is(p.border, hex6(0x45474d), "--border");
        assert_is(p.fg_on_accent, hex6(0x000000), "--fg-on-accent");
        assert_is(p.fg_button_primary, hex6(0x000000), "--fg-button-primary");
        assert_is(p.bg_editor_selection, hex6(0x2a5bb8), "--bg-editor-selection");
        assert_is(p.syntax.keyword, hex6(0xe8a885), "--syn-keyword");
        assert_is(p.syntax.bracket_1, hex6(0xffd700), "--syn-bracket-1");
        assert_is(p.bg_scrim, 0x00000099, "--bg-scrim");
    }

    #[test]
    fn light_and_dark_differ_on_core_tokens() {
        let light = Palette::light();
        let dark = Palette::dark();
        assert_ne!(light.bg_app, dark.bg_app, "--bg-app");
        assert_ne!(light.fg, dark.fg, "--fg");
        assert_ne!(light.accent_hover, dark.accent_hover, "--accent-hover");
        assert_ne!(light.bg_hover, dark.bg_hover, "--bg-hover");
        assert_ne!(light.border, dark.border, "--border");
        assert_ne!(light.syntax.keyword, dark.syntax.keyword, "--syn-keyword");
    }

    #[test]
    fn spacing_follows_the_4px_grid() {
        // Half-steps (2px) are on the grid too: `--space-0-5` is 2px.
        for value in space::ALL {
            assert_eq!(value % 2.0, 0.0);
        }
        assert_eq!(space::ONE % 4.0, 0.0);
        assert_eq!(space::TWO % 4.0, 0.0);
        assert_eq!(space::THREE % 4.0, 0.0);
        assert_eq!(space::FOUR % 4.0, 0.0);
        assert_eq!(space::HALF, 2.0);
        assert_eq!(space::ONE, 4.0);
        assert_eq!(space::ONE_HALF, 6.0);
        assert_eq!(space::TWO, 8.0);
        assert_eq!(space::THREE, 12.0);
        assert_eq!(space::FOUR, 16.0);
    }

    #[test]
    fn radius_set_is_complete() {
        assert_eq!(RADII.len(), 14);
        let names: Vec<&str> = RADII.iter().map(|(name, _)| *name).collect();
        for expected in [
            "--radius-popup",
            "--radius-popup-large",
            "--radius-dialog",
            "--radius-small",
            "--radius-row",
            "--radius-selection",
            "--radius-control",
            "--radius-combo",
            "--radius-tab",
            "--radius-toolbar-button",
            "--radius-toolbar-dropdown",
            "--radius-floating-toolbar",
            "--radius-tooltip",
            "--island-radius",
        ] {
            assert!(
                names.contains(&expected),
                "radius token {expected} missing from RADII"
            );
        }
        assert!(RADII.iter().all(|(_, v)| *v > 0.0));
    }

    #[test]
    fn dark_hc_varies_from_dark() {
        let dark = Palette::dark();
        let hc = Palette::dark_hc();
        assert_ne!(dark.bg_app, hc.bg_app, "--bg-app");
        assert_ne!(dark.fg, hc.fg, "--fg");
        assert_ne!(dark.accent, hc.accent, "--accent");
    }
}