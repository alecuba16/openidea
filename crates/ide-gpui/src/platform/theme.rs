//! Islands themes ported from `src/styles/tokens.css`. That file stays the
//! source of truth; every value here must trace back to a token. The editor
//! color-scheme attribute groups and plugin themes are out of scope here;
//! `data-compact` (Density) is in: the settings surface switches it.
//! `--syn-python-docstring-tag-effect` is a text style, not a color, and
//! stays out of the palettes.
//!
//! The palettes are built from one shared table below, so each color literal
//! exists in exactly one place per token and theme. The struct fields, the
//! three constructors and the exhaustive tests all expand from that table and
//! can never disagree on name or order. `color-mix` values are resolved with
//! the CSS Color 5 srgb interpolation (premultiplied alpha) the browser
//! applies, matching `gpui_kit`'s blending at render time within a rounding
//! step.

// Explicit imports: a `gpui_kit::*` glob would shadow the built-in `#[test]`
// attribute macro with gpui's own test macro.
use gpui_kit::{App, Global, Hsla, px};

/// `rgba` with the alpha byte: every token value is an `Hsla` here, so the
/// palette reads uniformly instead of mixing `Rgba` and `Hsla`.
fn rgba(hex: u32) -> Hsla {
    gpui_kit::rgba(hex).into()
}

/// The shared token table: one row per color token in `Palette` then
/// `SyntaxPalette` field order, carrying the resolved value per theme.
macro_rules! theme_tokens {
    ($macro_name:ident $pick:ident) => {
        $macro_name! { $pick (
        (bg_app, "bg-app", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_elev, "bg-elev", rgba(0x212326ff), rgba(0xf7f8f9ff), rgba(0x0e0f11ff)),
        (bg_popup, "bg-popup", rgba(0x26282cff), rgba(0xffffffff), rgba(0x111214ff)),
        (fg, "fg", rgba(0xd1d3d9ff), rgba(0x000000ff), rgba(0xe3e4e8ff)),
        (fg_subtle, "fg-subtle", rgba(0x73767cff), rgba(0x73767cff), rgba(0x9fa2a9ff)),
        (accent, "accent", rgba(0x3871e1ff), rgba(0x3871e1ff), rgba(0x8fb3ffff)),
        (bg_floating_toolbar, "bg-floating-toolbar", rgba(0x33353bff), rgba(0xffffffff), rgba(0x1a1b1eff)),
        (bg_hover, "bg-hover", rgba(0x2e2f30ff), rgba(0xedededff), rgba(0x1c1e22ff)),
        (bg_selected, "bg-selected", rgba(0x2a4371ff), rgba(0xd0dffeff), rgba(0x1f3a73ff)),
        (bg_selected_strong, "bg-selected-strong", rgba(0x2e4d89ff), rgba(0xbdd3ffff), rgba(0x2a4b8fff)),
        (bg_current_line, "bg-current-line", rgba(0x1f2024ff), rgba(0xf5f8feff), rgba(0x131418ff)),
        (bg_debug_line, "bg-debug-line", rgba(0x2a5091ff), rgba(0xd4e2ffff), rgba(0x1b2c52ff)),
        (bg_breakpoint_line, "bg-breakpoint-line", rgba(0x40252bff), rgba(0xfaeae6ff), rgba(0x4d1f28ff)),
        (bg_backdrop, "bg-backdrop", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x1a1b1eff)),
        (bg_input, "bg-input", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_frame, "bg-frame", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x1a1b1eff)),
        (bg_island, "bg-island", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_editor, "bg-editor", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_scrim, "bg-scrim", rgba(0x00000073), rgba(0x00000029), rgba(0x00000099)),
        (border, "border", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x45474dff)),
        (border_popup, "border-popup", rgba(0x33353bff), rgba(0xd1d3d9ff), rgba(0x55585fff)),
        (border_strong, "border-strong", rgba(0x40434aff), rgba(0xd1d3d9ff), rgba(0x6f737aff)),
        (border_window, "border-window", rgba(0x40434aff), rgba(0xd1d3d9ff), rgba(0x6f737aff)),
        (control_off, "control-off", rgba(0x5f6269ff), rgba(0xc3c5cbff), rgba(0x8b8e94ff)),
        (border_gutter, "border-gutter", rgba(0x26282cff), rgba(0xebecf0ff), rgba(0x45474dff)),
        (border_indent_guide, "border-indent-guide", rgba(0x323438ff), rgba(0xebecf0ff), rgba(0x45474dff)),
        (border_indent_guide_active, "border-indent-guide-active", rgba(0x4e5157ff), rgba(0xaeb3c2ff), rgba(0x8b8e95ff)),
        (border_editor_tabs, "border-editor-tabs", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x45474dff)),
        (fg_strong, "fg-strong", rgba(0xdfe1e5ff), rgba(0x000000ff), rgba(0xffffffff)),
        (fg_emphasis, "fg-emphasis", rgba(0xd1d3d9ff), rgba(0x000000ff), rgba(0xf1f2f4ff)),
        (fg_secondary, "fg-secondary", rgba(0x9fa2a8ff), rgba(0x5f6269ff), rgba(0xccced3ff)),
        (fg_muted, "fg-muted", rgba(0x8c8f95ff), rgba(0x6c707eff), rgba(0xb6b8beff)),
        (fg_faint, "fg-faint", rgba(0x5f6269ff), rgba(0x9fa2a8ff), rgba(0x8b8e95ff)),
        (fg_gutter, "fg-gutter", rgba(0x4b5059ff), rgba(0xaeb3c2ff), rgba(0x8b8e95ff)),
        (fg_icon, "fg-icon", rgba(0xced0d6ff), rgba(0x6c707eff), rgba(0xe3e4e8ff)),
        (fg_editor, "fg-editor", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (fg_tooltip, "fg-tooltip", rgba(0xd1d3d9ff), rgba(0x000000ff), rgba(0xffffffff)),
        (fg_on_accent, "fg-on-accent", rgba(0xffffffff), rgba(0xffffffff), rgba(0x000000ff)),
        (caret, "caret", rgba(0xced0d6ff), rgba(0x000000ff), rgba(0xffffffff)),
        (fg_line_number, "fg-line-number", rgba(0x4b5059ff), rgba(0xaeb3c2ff), rgba(0x8b8e95ff)),
        (fg_line_number_current, "fg-line-number-current", rgba(0xa1a3abff), rgba(0x767a8aff), rgba(0xe3e4e8ff)),
        (fg_inlay, "fg-inlay", rgba(0x868a91ff), rgba(0x73767cff), rgba(0xccced3ff)),
        (accent_hover, "accent-hover", rgba(0x4f81e2ff), rgba(0x3061c2ff), rgba(0x9fbeffff)),
        (accent_soft, "accent-soft", rgba(0x3871e129), rgba(0x3871e129), rgba(0x8fb3ff29)),
        (link, "link", rgba(0x71a1feff), rgba(0x2f5eb9ff), rgba(0xa7c5ffff)),
        (link_hover, "link-hover", rgba(0x92b7ffff), rgba(0x2e4d89ff), rgba(0xd0dffeff)),
        (focus_ring, "focus-ring", rgba(0x3871e1ff), rgba(0x3871e1ff), rgba(0x8fb3ffff)),
        (focus_ring_soft, "focus-ring-soft", rgba(0x3d6185ff), rgba(0x97c3f3ff), rgba(0x5a86c2ff)),
        (danger, "danger", rgba(0xf57e84ff), rgba(0xc54e58ff), rgba(0xff9b9fff)),
        (warning, "warning", rgba(0xd59637ff), rgba(0xa56906ff), rgba(0xf2c55cff)),
        (success, "success", rgba(0x6db083ff), rgba(0x338555ff), rgba(0x8ec39dff)),
        (info, "info", rgba(0x548af7ff), rgba(0x3871e1ff), rgba(0x92b7ffff)),
        (db_connected, "db-connected", rgba(0x2fe02fff), rgba(0x00ff00ff), rgba(0x5cf05cff)),
        (db_connected_ring, "db-connected-ring", rgba(0x1d6b1dff), rgba(0x5b995bff), rgba(0x2b7a2bff)),
        (file_color_blue, "file-color-blue", rgba(0x3b92b8ff), rgba(0x3b92b8ff), rgba(0x3b92b8ff)),
        (file_color_green, "file-color-green", rgba(0x5fad65ff), rgba(0x5fad65ff), rgba(0x5fad65ff)),
        (file_color_orange, "file-color-orange", rgba(0xe08855ff), rgba(0xe08855ff), rgba(0xe08855ff)),
        (file_color_rose, "file-color-rose", rgba(0xe06c88ff), rgba(0xe06c88ff), rgba(0xe06c88ff)),
        (file_color_violet, "file-color-violet", rgba(0x955ae0ff), rgba(0x955ae0ff), rgba(0x955ae0ff)),
        (file_color_yellow, "file-color-yellow", rgba(0xd4b106ff), rgba(0xd4b106ff), rgba(0xd4b106ff)),
        (file_color_gray, "file-color-gray", rgba(0x8c8c8cff), rgba(0x8c8c8cff), rgba(0x8c8c8cff)),
        (vcs_modified, "vcs-modified", rgba(0x70aeffff), rgba(0x0033b3ff), rgba(0x92c3ffff)),
        (vcs_added, "vcs-added", rgba(0x73bd79ff), rgba(0x067d17ff), rgba(0x8ed694ff)),
        (vcs_deleted, "vcs-deleted", rgba(0x6f737aff), rgba(0x6c707eff), rgba(0xa5a8aeff)),
        (vcs_untracked, "vcs-untracked", rgba(0xe88f89ff), rgba(0xb23247ff), rgba(0xffaaa5ff)),
        (vcs_ignored, "vcs-ignored", rgba(0xd69a6bff), rgba(0x8c4f00ff), rgba(0xe5b48cff)),
        (vcs_conflict, "vcs-conflict", rgba(0xde6a66ff), rgba(0xde1b2eff), rgba(0xff8f8aff)),
        (gutter_modified, "gutter-modified", rgba(0x375fadff), rgba(0x88adf7ff), rgba(0x6e95e8ff)),
        (gutter_added, "gutter-added", rgba(0x549159ff), rgba(0x7fc784ff), rgba(0x6fb875ff)),
        (gutter_deleted, "gutter-deleted", rgba(0x868a91ff), rgba(0x767a8aff), rgba(0xa5a8aeff)),
        (bg_editor_selection, "bg-editor-selection", rgba(0x214283ff), rgba(0xa6d2ffff), rgba(0x2a5bb8ff)),
        (bg_editor_selection_inactive, "bg-editor-selection-inactive", rgba(0x1d3460ff), rgba(0xc9e3ffff), rgba(0x1f3f7aff)),
        (bg_text_search_result, "bg-text-search-result", rgba(0x114957ff), rgba(0xfcd47eff), rgba(0x146a7dff)),
        (bg_text_search_result_current, "bg-text-search-result-current", rgba(0x165e70ff), rgba(0xf2bf57ff), rgba(0x1d8aa3ff)),
        (bg_search_result, "bg-search-result", rgba(0x2d543fff), rgba(0xccccffff), rgba(0x006112ff)),
        (bg_matched_brace, "bg-matched-brace", rgba(0x43454aff), rgba(0x93d9d9ff), rgba(0x55585fff)),
        (bg_fold_placeholder, "bg-fold-placeholder", rgba(0x393b40ff), rgba(0xe9f5e6ff), rgba(0x33353bff)),
        (fg_fold_placeholder, "fg-fold-placeholder", rgba(0x868991ff), rgba(0x414d41ff), rgba(0xccced3ff)),
        (wave_error, "wave-error", rgba(0xfa6675ff), rgba(0xf50000ff), rgba(0xff6b78ff)),
        (wave_warning, "wave-warning", rgba(0xf2c55cff), rgba(0xf2bf57ff), rgba(0xffd36bff)),
        (fg_deprecated, "fg-deprecated", rgba(0x8c8f95ff), rgba(0x6c707eff), rgba(0xb6b8beff)),
        (fg_unused, "fg-unused", rgba(0x6f737aff), rgba(0x8c8c8cff), rgba(0x8b8e95ff)),
        (bg_identifier_under_caret, "bg-identifier-under-caret", rgba(0x373b39ff), rgba(0xedebfcff), rgba(0x3f4a44ff)),
        (scrollbar_thumb, "scrollbar-thumb", rgba(0xffffff33), rgba(0x00000033), rgba(0xffffff4d)),
        (scrollbar_thumb_hover, "scrollbar-thumb-hover", rgba(0xffffff59), rgba(0x00000080), rgba(0xffffff80)),
        (bg_search_match, "bg-search-match", rgba(0xba9752ff), rgba(0xfee6b1ff), rgba(0xe5bf5cff)),
        (bg_search_match_current, "bg-search-match-current", rgba(0xf2c55cff), rgba(0xfcd47eff), rgba(0xffd36bff)),
        (fg_search_match, "fg-search-match", rgba(0x191a1cff), rgba(0x000000ff), rgba(0x000000ff)),
        (bg_editor_inline, "bg-editor-inline", rgba(0x212326ff), rgba(0xf7f8f9ff), rgba(0x1a1b1eff)),
        (bg_editor_banner, "bg-editor-banner", rgba(0x233558ff), rgba(0xf7f8ffff), rgba(0x1b2c52ff)),
        (fg_completion_match, "fg-completion-match", rgba(0x538af9ff), rgba(0x2f5eb9ff), rgba(0x8fb3ffff)),
        (fg_bulb, "fg-bulb", rgba(0xf2c55cff), rgba(0xffaf0fff), rgba(0xffd36bff)),
        (bg_button, "bg-button", rgba(0x00000000), rgba(0xffffffff), rgba(0x00000000)),
        (border_button, "border-button", rgba(0x40434aff), rgba(0xd1d3d9ff), rgba(0x8b8e95ff)),
        (bg_button_primary, "bg-button-primary", rgba(0x3871e1ff), rgba(0x3871e1ff), rgba(0x8fb3ffff)),
        (fg_button_primary, "fg-button-primary", rgba(0xffffffff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_control, "bg-control", rgba(0x26282cff), rgba(0xffffffff), rgba(0x1c1e22ff)),
        (bg_control_hover, "bg-control-hover", rgba(0x33353bff), rgba(0xf7f8f9ff), rgba(0x26292eff)),
        (bg_active, "bg-active", rgba(0x40434aff), rgba(0xdddfe4ff), rgba(0x30343cff)),
        (bg_toggle_on, "bg-toggle-on", rgba(0x338555ff), rgba(0x4e9d6cff), rgba(0x4e9d6cff)),
        (fg_toggle_on, "fg-toggle-on", rgba(0xffffffff), rgba(0xffffffff), rgba(0xffffffff)),
        (bg_toggle_off, "bg-toggle-off", rgba(0x191a1cff), rgba(0xf7f8f9ff), rgba(0x000000ff)),
        (fg_toggle_off, "fg-toggle-off", rgba(0x73767cff), rgba(0x73767cff), rgba(0xb6b8beff)),
        (border_toggle, "border-toggle", rgba(0x5f6269ff), rgba(0xc3c5cbff), rgba(0x8b8e95ff)),
        (bg_toggle_knob, "bg-toggle-knob", rgba(0x5f6269ff), rgba(0xc3c5cbff), rgba(0xb6b8beff)),
        (border_checkbox, "border-checkbox", rgba(0x5f6269ff), rgba(0xa8adbdff), rgba(0x8b8e95ff)),
        (bg_field, "bg-field", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_checkbox, "bg-checkbox", rgba(0x191a1cff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_counter, "bg-counter", rgba(0x73767cff), rgba(0x8b8e94ff), rgba(0xb6b8beff)),
        (fg_counter, "fg-counter", rgba(0x000000ff), rgba(0xffffffff), rgba(0x000000ff)),
        (bg_progress_track, "bg-progress-track", rgba(0x40434aff), rgba(0xdddfe4ff), rgba(0x55585fff)),
        (bg_tooltip, "bg-tooltip", rgba(0x33353bff), rgba(0xffffffff), rgba(0x24262bff)),
        (border_tooltip, "border-tooltip", rgba(0x33353bff), rgba(0xd1d3d9ff), rgba(0x6f737aff)),
        (bg_tree_selected, "bg-tree-selected", rgba(0x2a4371ff), rgba(0xd0dffeff), rgba(0x1f3a73ff)),
        (bg_tree_selected_inactive, "bg-tree-selected-inactive", rgba(0x33353bff), rgba(0xe9eaeeff), rgba(0x33353bff)),
        (bg_tree_hover, "bg-tree-hover", rgba(0xffffff10), rgba(0x00000008), rgba(0xffffff1a)),
        (bg_tab_selected, "bg-tab-selected", rgba(0x233558ff), rgba(0xe3ebfeff), rgba(0x1f3a73ff)),
        (border_tab_selected, "border-tab-selected", rgba(0x2e4d89ff), rgba(0xa7c5ffff), rgba(0x8fb3ffff)),
        (bg_tab_selected_inactive, "bg-tab-selected-inactive", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x26282cff)),
        (border_tab_selected_inactive, "border-tab-selected-inactive", rgba(0x40434aff), rgba(0xd1d3d9ff), rgba(0x6f737aff)),
        (bg_tab_hover, "bg-tab-hover", rgba(0xffffff17), rgba(0x00000012), rgba(0xffffff24)),
        (bg_stripe_hover, "bg-stripe-hover", rgba(0xffffff17), rgba(0x00000012), rgba(0xffffff24)),
        (bg_stripe_selected, "bg-stripe-selected", rgba(0xffffff29), rgba(0x00000020), rgba(0xffffff38)),
        (fg_stripe_label, "fg-stripe-label", rgba(0x9fa2a8ff), rgba(0x5f6269ff), rgba(0xccced3ff)),
        (bg_toolbar_hover, "bg-toolbar-hover", rgba(0xffffff17), rgba(0x00000012), rgba(0xffffff24)),
        (bg_toolbar_pressed, "bg-toolbar-pressed", rgba(0xffffff29), rgba(0x00000020), rgba(0xffffff38)),
        (bg_toolbar_selected, "bg-toolbar-selected", rgba(0x2e4d89ff), rgba(0xd0dffeff), rgba(0x2a4b8fff)),
        (bg_toolbar_selected_hover, "bg-toolbar-selected-hover", rgba(0x2f5eb9ff), rgba(0xbdd3ffff), rgba(0x3560b0ff)),
        (bg_dialog, "bg-dialog", rgba(0x191a1cff), rgba(0xf7f8f9ff), rgba(0x0e0f11ff)),
        (bg_popup_inline, "bg-popup-inline", rgba(0x26282cff), rgba(0xf7f8f9ff), rgba(0x1a1b1eff)),
        (flame_1, "flame-1", rgba(0x72572eff), rgba(0xd2b88cff), rgba(0x756133ff)),
        (flame_2, "flame-2", rgba(0x5b482bff), rgba(0xddcaabff), rgba(0x574929ff)),
        (flame_3, "flame-3", rgba(0x6d4448ff), rgba(0xe5bbbfff), rgba(0x654144ff)),
        (flame_4, "flame-4", rgba(0x583b3eff), rgba(0xeacccfff), rgba(0x4d3336ff)),
        (flame_match, "flame-match", rgba(0x2f5296ff), rgba(0x84a7ebff), rgba(0x5b71a0ff)),
        (flame_type, "flame-type", rgba(0x283a5eff), rgba(0xbed0f2ff), rgba(0x354058ff)),
        (flame_fg, "flame-fg", rgba(0xdfe1e5ff), rgba(0x000000ff), rgba(0xffffffff)),
        (bg_log_current_branch, "bg-log-current-branch", rgba(0x1b212cff), rgba(0xeff4fdff), rgba(0x0b0e14ff)),
        (keyword, "syn-keyword", rgba(0xcf8e6dff), rgba(0x0033b3ff), rgba(0xe8a885ff)),
        (string, "syn-string", rgba(0x6aab73ff), rgba(0x067d17ff), rgba(0x8ccc94ff)),
        (type_, "syn-type", rgba(0xbcbec4ff), rgba(0x000000ff), rgba(0xe3e4e8ff)),
        (function_, "syn-function", rgba(0x56a8f5ff), rgba(0x00627aff), rgba(0x7cc0ffff)),
        (function_call, "syn-function-call", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (shell_command, "syn-shell-command", rgba(0xc57633ff), rgba(0x0073bfff), rgba(0xc57633ff)),
        (comment, "syn-comment", rgba(0x7a7e85ff), rgba(0x8c8c8cff), rgba(0xa5a9b0ff)),
        (doc_comment, "syn-doc-comment", rgba(0x5f826bff), rgba(0x8c8c8cff), rgba(0x8fb89cff)),
        (doc_comment_tag, "syn-doc-comment-tag", rgba(0x67a37cff), rgba(0x8c8c8cff), rgba(0x8fcca3ff)),
        (doc_comment_tag_value, "syn-doc-comment-tag-value", rgba(0xabadb3ff), rgba(0x3d3d3dff), rgba(0xd2d4d9ff)),
        (doc_markup, "syn-doc-markup", rgba(0x68a67eff), rgba(0x8c8c8cff), rgba(0x90c9a3ff)),
        (docstring, "syn-docstring", rgba(0x5f826bff), rgba(0x067d17ff), rgba(0x8fb89cff)),
        (annotation, "syn-annotation", rgba(0xb3ae60ff), rgba(0x9e880dff), rgba(0xd6d17aff)),
        (decorator, "syn-decorator", rgba(0xb3ae60ff), rgba(0x9e880dff), rgba(0xd6d17aff)),
        (number, "syn-number", rgba(0x2aacb8ff), rgba(0x1750ebff), rgba(0x4fd0dcff)),
        (punct, "syn-punct", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (variable, "syn-variable", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (global_, "syn-global", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (namespace, "syn-namespace", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (go_package, "syn-go-package", rgba(0xa9bb75ff), rgba(0x526a25ff), rgba(0xc7db96ff)),
        (go_type, "syn-go-type", rgba(0x6bb7c8ff), rgba(0x007083ff), rgba(0x6ddef3ff)),
        (go_call, "syn-go-call", rgba(0xbda77aff), rgba(0x7d5d26ff), rgba(0xebbe83ff)),
        (param, "syn-param", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (property, "syn-property", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (constant, "syn-constant", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (builtin, "syn-builtin", rgba(0x8888c6ff), rgba(0x000080ff), rgba(0xb0b0f0ff)),
        (self_, "syn-self", rgba(0x94558dff), rgba(0x94558dff), rgba(0xd08ac8ff)),
        (keyword_arg, "syn-keyword-arg", rgba(0xaa4926ff), rgba(0x660099ff), rgba(0xe0805cff)),
        (predefined, "syn-predefined", rgba(0xb200b2ff), rgba(0xb200b2ff), rgba(0xf080f0ff)),
        (escape, "syn-escape", rgba(0xcf8e6dff), rgba(0x0037a6ff), rgba(0xe8a885ff)),
        (regexp, "syn-regexp", rgba(0x42c3d4ff), rgba(0x264effff), rgba(0x6ad8e6ff)),
        (tag, "syn-tag", rgba(0xd5b778ff), rgba(0x0033b3ff), rgba(0xecd39aff)),
        (custom_tag, "syn-custom-tag", rgba(0x2fbaa3ff), rgba(0xb21dbfff), rgba(0x4fe0c8ff)),
        (attribute, "syn-attribute", rgba(0xbcbec4ff), rgba(0x174ad4ff), rgba(0xe3e4e8ff)),
        (todo, "syn-todo", rgba(0x8bb33dff), rgba(0x008ddeff), rgba(0xaad35aff)),
        (link_, "syn-link", rgba(0x548af7ff), rgba(0x006dccff), rgba(0x8fb3ffff)),
        (markup_heading, "syn-markup-heading", rgba(0xcf8e6dff), rgba(0x871094ff), rgba(0xe8a885ff)),
        (markup_code, "syn-markup-code", rgba(0x6aab73ff), rgba(0x067d17ff), rgba(0x8ccc94ff)),
        (invalid, "syn-invalid", rgba(0xf75464ff), rgba(0xf50000ff), rgba(0xff8a95ff)),
        (inline_value, "syn-inline-value", rgba(0x868a91ff), rgba(0x8c8c8cff), rgba(0xa5a8aeff)),
        (rainbow_1, "syn-rainbow-1", rgba(0x6fafbdff), rgba(0x9b3b6aff), rgba(0x8fd0deff)),
        (rainbow_2, "syn-rainbow-2", rgba(0xd79b6eff), rgba(0x114d77ff), rgba(0xf0b88aff)),
        (rainbow_3, "syn-rainbow-3", rgba(0x9fbf6bff), rgba(0x9c6a2cff), rgba(0xbedc8aff)),
        (rainbow_4, "syn-rainbow-4", rgba(0xc98bc6ff), rgba(0x005910ff), rgba(0xe8a8e4ff)),
        (rainbow_5, "syn-rainbow-5", rgba(0x8e9cf0ff), rgba(0xbc5150ff), rgba(0xb0bcffff)),
        (bracket_1, "syn-bracket-1", rgba(0xe8c25bff), rgba(0x0431faff), rgba(0xffd700ff)),
        (bracket_2, "syn-bracket-2", rgba(0xd78bd6ff), rgba(0x319331ff), rgba(0xee90eeff)),
        (bracket_3, "syn-bracket-3", rgba(0x4ea7f0ff), rgba(0x7b3814ff), rgba(0x87cefaff)),
        (bracket_4, "syn-bracket-4", rgba(0x6fc28bff), rgba(0xa3157fff), rgba(0x8fef8fff)),
        (bracket_5, "syn-bracket-5", rgba(0xe5906fff), rgba(0x00737dff), rgba(0xffa07aff)),
        (python_local_variable, "syn-python-local-variable", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_global_variable, "syn-python-global-variable", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_instance_attribute, "syn-python-instance-attribute", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_class_attribute, "syn-python-class-attribute", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (python_constant, "syn-python-constant", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (python_property, "syn-python-property", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (python_type_parameter, "syn-python-type-parameter", rgba(0xbcbec4ff), rgba(0x000000ff), rgba(0xe3e4e8ff)),
        (python_parentheses, "syn-python-parentheses", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_brackets, "syn-python-brackets", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_braces, "syn-python-braces", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_nested_function, "syn-python-nested-function", rgba(0x56a8f5ff), rgba(0x00627aff), rgba(0x7cc0ffff)),
        (python_method_call, "syn-python-method-call", rgba(0xbcbec4ff), rgba(0x080808ff), rgba(0xe3e4e8ff)),
        (python_annotation, "syn-python-annotation", rgba(0xbcbec4ff), rgba(0x000000ff), rgba(0xe3e4e8ff)),
        (python_format, "syn-python-format", rgba(0xcf8e6dff), rgba(0x0037a6ff), rgba(0xe8a885ff)),
        (python_builtin, "syn-python-builtin", rgba(0x8888c6ff), rgba(0x000080ff), rgba(0xb0b0f0ff)),
        (python_predefined_definition, "syn-python-predefined-definition", rgba(0xb200b2ff), rgba(0xb200b2ff), rgba(0xf080f0ff)),
        (python_predefined_usage, "syn-python-predefined-usage", rgba(0xb200b2ff), rgba(0xb200b2ff), rgba(0xf080f0ff)),
        (python_fstring, "syn-python-fstring", rgba(0xa5c261ff), rgba(0x067d17ff), rgba(0x8ccc94ff)),
        (python_bytes, "syn-python-bytes", rgba(0xa5c261ff), rgba(0x067d17ff), rgba(0x8ccc94ff)),
        (python_docstring_tag, "syn-python-docstring-tag", rgba(0x67a37cff), rgba(0x8c8c8cff), rgba(0x8fcca3ff)),
        (python_docstring_keyword, "syn-python-docstring-keyword", rgba(0xabadb3ff), rgba(0x3d3d3dff), rgba(0xd2d4d9ff)),
        (php_variable, "syn-php-variable", rgba(0xc77dbbff), rgba(0x871094ff), rgba(0xe0a0d6ff)),
        (php_function_call, "syn-php-function-call", rgba(0x56a8f5ff), rgba(0x00627aff), rgba(0x7cc0ffff)),
        (bg_matched_tag, "bg-matched-tag", rgba(0x3f4045ff), rgba(0xc9ececff), rgba(0x45474dff)),
        (fg_fold_marker, "fg-fold-marker", rgba(0x6f737aff), rgba(0x8b8e94ff), rgba(0x9fa2a9ff)),
        (fg_whitespace, "fg-whitespace", rgba(0x6f737aff), rgba(0xb5b7bdff), rgba(0x8b8e95ff)),
        (border_right_margin, "border-right-margin", rgba(0x323438ff), rgba(0xebecf0ff), rgba(0x45474dff)),
        (wave_typo, "wave-typo", rgba(0x59a869ff), rgba(0x3d9950ff), rgba(0x6cbb7dff)),
        (bg_identifier_under_caret_write, "bg-identifier-under-caret-write", rgba(0x402f33ff), rgba(0xfce8f4ff), rgba(0x553840ff)),
        (bg_inlay, "bg-inlay", rgba(0x393b40ff), rgba(0x00000012), rgba(0x33353bff)),
        (fg_weak_warning, "fg-weak-warning", rgba(0x6f737aff), rgba(0xa8adbdff), rgba(0x9fa2a9ff)),
        (shadow_popup, "shadow-popup", rgba(0x00000073), rgba(0x0000001f), rgba(0x00000073)),
        (chart_series, "chart-series", rgba(0xe07a7cff), rgba(0xd9686aff), rgba(0xff9b9fff)),
        (diff_modified, "diff-modified", rgba(0x385570ff), rgba(0xc2d8f2ff), rgba(0x000099ff)),
        (diff_inserted, "diff-inserted", rgba(0x294436ff), rgba(0xbee6beff), rgba(0x00400fff)),
        (diff_deleted, "diff-deleted", rgba(0x484a4aff), rgba(0xd6d6d6ff), rgba(0x4d2e08ff)),
        (diff_modified_stripe, "diff-modified-stripe", rgba(0x43698dff), rgba(0xb6d2f2ff), rgba(0x1aabffff)),
        (diff_inserted_stripe, "diff-inserted-stripe", rgba(0x447152ff), rgba(0xaadeaaff), rgba(0x009924ff)),
        (diff_deleted_stripe, "diff-deleted-stripe", rgba(0x656e76ff), rgba(0xc8c8c8ff), rgba(0xa66a32ff)),
        (diff_conflict_stripe, "diff-conflict-stripe", rgba(0x8f5247ff), rgba(0xffc8bdff), rgba(0xff0d25ff)),
        (diff_separator_wave, "diff-separator-wave", rgba(0x73767cff), rgba(0x73767cff), rgba(0x9fa2a9ff)),
        (bg_feedback_info, "bg-feedback-info", rgba(0x233558ff), rgba(0xf7f8ffff), rgba(0x1b2c52ff)),
        (border_feedback_info, "border-feedback-info", rgba(0x2e4d89ff), rgba(0xbdd3ffff), rgba(0x4a6fb8ff)),
        (bg_feedback_error, "bg-feedback-error", rgba(0x56272bff), rgba(0xfff6f5ff), rgba(0x4d1f24ff)),
        (border_feedback_error, "border-feedback-error", rgba(0x80383eff), rgba(0xffc4c5ff), rgba(0xa0464eff)),
        (bg_feedback_warning, "bg-feedback-warning", rgba(0x44321dff), rgba(0xfff6e9ff), rgba(0x3d2c17ff)),
        (border_feedback_warning, "border-feedback-warning", rgba(0x694820ff), rgba(0xf4cd9aff), rgba(0x8c6227ff)),
        (bg_feedback_success, "bg-feedback-success", rgba(0x203b2aff), rgba(0xf5faf3ff), rgba(0x1a3323ff)),
        (border_feedback_success, "border-feedback-success", rgba(0x29583cff), rgba(0xbbdbc2ff), rgba(0x3d7a52ff)),
        (bg_list_match, "bg-list-match", rgba(0xba9752ff), rgba(0xfee6b1ff), rgba(0xe5bf5cff)),
        (fg_list_match, "fg-list-match", rgba(0x191a1cff), rgba(0x000000ff), rgba(0x000000ff)),
        (bg_popup_advertiser, "bg-popup-advertiser", rgba(0x26282cff), rgba(0xf7f8f9ff), rgba(0x1a1b1eff)),
        (bg_stripe, "bg-stripe", rgba(0x26282cff), rgba(0xe9eaeeff), rgba(0x1a1b1eff)),
        (bg_stripe_selected_active, "bg-stripe-selected-active", rgba(0x3871e1ff), rgba(0x3871e1ff), rgba(0x3871e1ff)),
        (fg_stripe_selected_active, "fg-stripe-selected-active", rgba(0xffffffff), rgba(0xffffffff), rgba(0x000000ff)),
        (ansi_black, "ansi-black", rgba(0x000000ff), rgba(0x000000ff), rgba(0x000000ff)),
        (ansi_red, "ansi-red", rgba(0xf0524fff), rgba(0xe5372aff), rgba(0xff6b68ff)),
        (ansi_green, "ansi-green", rgba(0x5c962cff), rgba(0x367a29ff), rgba(0x7ac74fff)),
        (ansi_yellow, "ansi-yellow", rgba(0xa68a0dff), rgba(0xad8d2bff), rgba(0xe5c33fff)),
        (ansi_blue, "ansi-blue", rgba(0x3993d4ff), rgba(0x3866d1ff), rgba(0x5aaaf0ff)),
        (ansi_magenta, "ansi-magenta", rgba(0xa771bfff), rgba(0xa33caeff), rgba(0xc79be0ff)),
        (ansi_cyan, "ansi-cyan", rgba(0x00a3a3ff), rgba(0x3c8b8dff), rgba(0x2fc7c7ff)),
        (ansi_white, "ansi-white", rgba(0x808080ff), rgba(0x8b8e94ff), rgba(0xb6b8beff)),
        (ansi_bright_black, "ansi-bright-black", rgba(0x595959ff), rgba(0x73767cff), rgba(0x8b8e95ff)),
        (ansi_bright_red, "ansi-bright-red", rgba(0xff4050ff), rgba(0xf05046ff), rgba(0xff8080ff)),
        (ansi_bright_green, "ansi-bright-green", rgba(0x4fc414ff), rgba(0x2e9b3fff), rgba(0x7ae04aff)),
        (ansi_bright_yellow, "ansi-bright-yellow", rgba(0xe5bf00ff), rgba(0xb58e00ff), rgba(0xffd84dff)),
        (ansi_bright_blue, "ansi-bright-blue", rgba(0x1fb0ffff), rgba(0x3d82f0ff), rgba(0x6cc8ffff)),
        (ansi_bright_magenta, "ansi-bright-magenta", rgba(0xed7eedff), rgba(0xc04bcfff), rgba(0xff9cffff)),
        (ansi_bright_cyan, "ansi-bright-cyan", rgba(0x00e5e5ff), rgba(0x1b9ea3ff), rgba(0x4ff0f0ff)),
        (ansi_bright_white, "ansi-bright-white", rgba(0xffffffff), rgba(0x5f6269ff), rgba(0xffffffff)),
        (terminal_ansi_black, "terminal-ansi-black", rgba(0x000000ff), rgba(0x000000ff), rgba(0x000000ff)),
        (terminal_ansi_red, "terminal-ansi-red", rgba(0xf27481ff), rgba(0xc93645ff), rgba(0xff6b68ff)),
        (terminal_ansi_green, "terminal-ansi-green", rgba(0x6bcc62ff), rgba(0x357d1fff), rgba(0x7ac74fff)),
        (terminal_ansi_yellow, "terminal-ansi-yellow", rgba(0xe0ce70ff), rgba(0xb2a400ff), rgba(0xe5c33fff)),
        (terminal_ansi_blue, "terminal-ansi-blue", rgba(0x5594faff), rgba(0x225cd6ff), rgba(0x5aaaf0ff)),
        (terminal_ansi_magenta, "terminal-ansi-magenta", rgba(0xc092faff), rgba(0x6e32e5ff), rgba(0xc79be0ff)),
        (terminal_ansi_cyan, "terminal-ansi-cyan", rgba(0x47ccbdff), rgba(0x007a80ff), rgba(0x2fc7c7ff)),
        (terminal_ansi_white, "terminal-ansi-white", rgba(0xced0d6ff), rgba(0xbec0c5ff), rgba(0xb6b8beff)),
        (terminal_ansi_bright_black, "terminal-ansi-bright-black", rgba(0x4e5157ff), rgba(0x6c707eff), rgba(0x8b8e95ff)),
        (terminal_ansi_bright_red, "terminal-ansi-bright-red", rgba(0xff6b7aff), rgba(0xff5462ff), rgba(0xff8080ff)),
        (terminal_ansi_bright_green, "terminal-ansi-bright-green", rgba(0x67ff59ff), rgba(0x3dcc3dff), rgba(0x7ae04aff)),
        (terminal_ansi_bright_yellow, "terminal-ansi-bright-yellow", rgba(0xffec1aff), rgba(0xd4bb00ff), rgba(0xffd84dff)),
        (terminal_ansi_bright_blue, "terminal-ansi-bright-blue", rgba(0x3399ffff), rgba(0x009dffff), rgba(0x6cc8ffff)),
        (terminal_ansi_bright_magenta, "terminal-ansi-bright-magenta", rgba(0xd970ffff), rgba(0xd659ffff), rgba(0xff9cffff)),
        (terminal_ansi_bright_cyan, "terminal-ansi-bright-cyan", rgba(0x40ffe9ff), rgba(0x31c4b3ff), rgba(0x4ff0f0ff)),
        (terminal_ansi_bright_white, "terminal-ansi-bright-white", rgba(0xffffffff), rgba(0xd2d4d9ff), rgba(0xffffffff))
        ) }
    };
}

/// Expands the token table into the two palette structs.
macro_rules! palette_fields {
    ($_pick:ident ( $( ($field:ident, $token:literal, $dark:expr, $light:expr, $dark_hc:expr) ),* )) => {
        /// Editor syntax colors, one group per language-agnostic token class.
        #[derive(Clone, Copy)]
        pub struct SyntaxPalette {
            $(
                #[doc = concat!("`--", $token, "`")]
                pub $field: Hsla,
            )*
        }

        /// The semantic colour tokens of one Islands appearance.
        #[derive(Clone, Copy)]
        pub struct Palette {
            $(
                #[doc = concat!("`--", $token, "`")]
                pub $field: Hsla,
            )*
            /// The `--syn-*` group.
            pub syntax: SyntaxPalette,
        }
    };
}

theme_tokens!(palette_fields __unused);

/// Fills `Palette` from the table rows, invoking `$pick!` per row with the
/// three theme values to select one.
macro_rules! palette_from_tokens {
    ($pick:ident ( $( ($field:ident, $token:literal, $dark:expr, $light:expr, $dark_hc:expr) ),* )) => {
        Palette {
            $($field: $pick!($dark, $light, $dark_hc),)*
            syntax: SyntaxPalette {
                $($field: $pick!($dark, $light, $dark_hc),)*
            },
        }
    };
}

/// Islands Dark: the `:root` values in `tokens.css`.
macro_rules! dark_values {
    ($dark:expr, $_light:expr, $_dark_hc:expr) => {
        $dark
    };
}

/// Islands Light: `:root[data-theme="light"]`, the default.
macro_rules! light_values {
    ($_dark:expr, $light:expr, $_dark_hc:expr) => {
        $light
    };
}

/// Islands Dark, high contrast: `:root[data-theme="dark-hc"]`.
macro_rules! dark_hc_values {
    ($_dark:expr, $_light:expr, $dark_hc:expr) => {
        $dark_hc
    };
}

impl Palette {
    /// Islands Dark: the `:root` values in `tokens.css`.
    pub fn dark() -> Self {
        theme_tokens!(palette_from_tokens dark_values)
    }

    /// Islands Light: `:root[data-theme="light"]`, the default.
    pub fn light() -> Self {
        theme_tokens!(palette_from_tokens light_values)
    }

    /// Islands Dark, high contrast: `:root[data-theme="dark-hc"]`.
    pub fn dark_hc() -> Self {
        theme_tokens!(palette_from_tokens dark_hc_values)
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

/// The Islands appearances `tokens.css` defines: `:root` (dark),
/// `:root[data-theme="light"]` and `:root[data-theme="dark-hc"]`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Light,
    Dark,
    /// High-contrast dark: `data-theme="dark-hc"`.
    DarkHc,
}

/// Settings › Appearance › Compact mode: `:root[data-compact]` in tokens.css,
/// `useCompactMode` in the reference's ui/density.ts. Off by default there.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Density {
    #[default]
    Normal,
    /// tokens.css `:root[data-compact]`.
    Compact,
}

/// The sizes that change with Density: tokens.css `:root[data-compact]`
/// (1590-1612) overriding the normal values at 338, 353-356, 367 and 438.
#[derive(Clone, Copy, Debug)]
pub struct DensityTokens {
    /// --h-tab: 28px (353) / 24px (1592)
    pub h_tab: f32,
    /// --h-row: 24px (354) / 22px (1593)
    pub h_row: f32,
    /// --h-statusbar: 30px (356) / 24px (1595)
    pub h_statusbar: f32,
    /// --island-radius: 10px (438) / 8px (1601)
    pub island_radius: f32,
    /// --radius-control: 4px (367) / 3px (1608)
    pub radius_control: f32,
    /// --fs-chrome = --fs-ui (338) / --fs-ui - 1px = 12px (1599)
    pub fs_chrome: f32,
}

/// Typography, from tokens.css --font-* / --fs-* / --lh-* and DESIGN.md.
#[derive(Clone, Copy, Debug)]
pub struct Typography {
    /// --font-ui
    pub font_ui: &'static str,
    /// --font-mono
    pub font_mono: &'static str,
    /// --fs-ui (DESIGN.md body/title 13px)
    pub fs_ui: f32,
    /// --fs-small (DESIGN.md label 12px)
    pub fs_small: f32,
    /// --fs-tiny (DESIGN.md label-tiny 11px)
    pub fs_tiny: f32,
    /// --fs-code (DESIGN.md code 13px)
    pub fs_code: f32,
    /// --fs-input-large (DESIGN.md input-large 15px)
    pub fs_input_large: f32,
    /// --lh-code (DESIGN.md code lineHeight 22px)
    pub lh_code: f32,
    /// DESIGN.md title weight
    pub fw_title: u16,
}

/// Radius scale, tokens.css --radius-* / --island-radius.
#[derive(Clone, Copy, Debug)]
pub struct Radius {
    /// --radius-small
    pub small: f32,
    /// --radius-control
    pub control: f32,
    /// --radius-row
    pub row: f32,
    /// --radius-selection
    pub selection: f32,
    /// --radius-tab
    pub tab: f32,
    /// --radius-toolbar-button
    pub toolbar_button: f32,
    /// --radius-tooltip
    pub tooltip: f32,
    /// --radius-popup
    pub popup: f32,
    /// --island-radius
    pub island: f32,
    /// --radius-popup-large
    pub popup_large: f32,
    /// --radius-dialog
    pub dialog: f32,
    /// --radius-combo
    pub combo: f32,
    /// --radius-floating-toolbar
    pub floating_toolbar: f32,
}

/// Spacing on the 4px grid, tokens.css --space-*.
#[derive(Clone, Copy, Debug)]
pub struct Spacing {
    /// --space-0-5
    pub half: f32,
    /// --space-1
    pub one: f32,
    /// --space-1-5
    pub one_half: f32,
    /// --space-2
    pub two: f32,
    /// --space-3
    pub three: f32,
    /// --space-4
    pub four: f32,
    /// --island-gap
    pub island_gap: f32,
}

/// The theme global views read colors from, mirroring zed's ActiveTheme.
#[derive(Clone)]
pub struct Theme {
    pub mode: ThemeMode,
    pub palette: Palette,
    /// Settings › Appearance › Compact mode (`:root[data-compact]`).
    pub density: Density,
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
    /// A deliberate accent override (workbench/theme.ts:117-120: only a
    /// choice that differs from the theme's own `--accent` lands); None keeps
    /// the palette accent.
    pub accent_override: Option<Hsla>,
}

impl Theme {
    /// --font-* / --fs-* / --lh-* of the shared Typography view.
    pub const TYPOGRAPHY: Typography = Typography {
        font_ui: "Inter Variable",
        font_mono: "JetBrains Mono",
        fs_ui: 13.0,
        fs_small: 12.0,
        fs_tiny: 11.0,
        fs_code: 13.0,
        fs_input_large: 15.0,
        lh_code: 22.0,
        fw_title: 600,
    };

    /// --radius-* / --island-radius scale.
    pub const RADIUS: Radius = Radius {
        small: radius::SMALL,
        control: radius::CONTROL,
        row: radius::ROW,
        selection: radius::SELECTION,
        tab: radius::TAB,
        toolbar_button: radius::TOOLBAR_BUTTON,
        tooltip: radius::TOOLTIP,
        popup: radius::POPUP,
        island: radius::ISLAND,
        popup_large: radius::POPUP_LARGE,
        dialog: radius::DIALOG,
        combo: radius::COMBO,
        floating_toolbar: radius::FLOATING_TOOLBAR,
    };

    /// --space-* scale.
    pub const SPACING: Spacing = Spacing {
        half: space::HALF,
        one: space::ONE,
        one_half: space::ONE_HALF,
        two: space::TWO,
        three: space::THREE,
        four: space::FOUR,
        island_gap: 6.0,
    };

    pub fn light() -> Self {
        Self::from_palette(ThemeMode::Light, Palette::light())
    }

    pub fn dark() -> Self {
        Self::from_palette(ThemeMode::Dark, Palette::dark())
    }

    pub fn dark_hc() -> Self {
        Self::from_palette(ThemeMode::DarkHc, Palette::dark_hc())
    }

    /// The built-in palette a mode maps to (light/dark/dark-hc).
    pub fn new(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::DarkHc => Self::dark_hc(),
        }
    }

    fn from_palette(mode: ThemeMode, palette: Palette) -> Self {
        Self {
            mode,
            palette,
            density: Density::Normal,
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
            accent_override: None,
        }
    }

    /// The same theme under another density, for the settings switch that
    /// flips `:root[data-compact]`.
    pub fn with_density(&self, density: Density) -> Self {
        Self { density, ..self.clone() }
    }

    /// The same theme under an IDE zoom percent (appearanceRuntime.ts's
    /// zoom half): the font sizes scale, lh_code keeps its ratio to
    /// fs_code. The percent itself is not stored on the theme — callers
    /// keep the settings value and re-derive.
    pub fn with_zoom(&self, percent: u32) -> Self {
        let factor = percent as f32 / 100.0;
        let mut theme = self.clone();
        theme.font_size_ui *= factor;
        theme.font_size_small *= factor;
        theme.font_size_tiny *= factor;
        theme.font_size_code *= factor;
        theme.line_height_code *= factor;
        theme
    }

    /// The theme's font metrics as the Typography the render sites use
    /// (`IslandsTheme::TYPOGRAPHY` is the un-zoomed base; this carries the
    /// density/zoom the theme instance holds).
    pub fn typography(&self) -> Typography {
        Typography {
            font_ui: self.font_ui,
            font_mono: self.font_mono,
            fs_ui: self.font_size_ui,
            fs_small: self.font_size_small,
            fs_tiny: self.font_size_tiny,
            fs_code: self.font_size_code,
            fs_input_large: Self::TYPOGRAPHY.fs_input_large * (self.font_size_ui / Self::TYPOGRAPHY.fs_ui),
            lh_code: self.line_height_code,
            fw_title: Self::TYPOGRAPHY.fw_title,
        }
    }

    /// The size tokens under the theme's density (tokens.css normal block vs
    /// `:root[data-compact]`).
    pub fn density_tokens(&self) -> DensityTokens {
        match self.density {
            Density::Normal => DensityTokens {
                h_tab: 28.0,
                h_row: 24.0,
                h_statusbar: 30.0,
                island_radius: 10.0,
                radius_control: 4.0,
                fs_chrome: 13.0,
            },
            Density::Compact => DensityTokens {
                h_tab: 24.0,
                h_row: 22.0,
                h_statusbar: 24.0,
                island_radius: 8.0,
                radius_control: 3.0,
                fs_chrome: 12.0,
            },
        }
    }

    // Semantic accessors, matching how the React app composes tokens
    // (DESIGN.md colors + app usage).

    /// The window background around the islands: --bg-frame.
    pub fn frame(&self) -> Hsla {
        self.palette.bg_frame
    }

    /// Content surfaces sitting on the frame: --bg-island.
    pub fn island(&self) -> Hsla {
        self.palette.bg_island
    }

    /// Slightly elevated paper (dialogs popups on light): --bg-elev.
    pub fn raised_paper(&self) -> Hsla {
        self.palette.bg_elev
    }

    /// Popup surface ink for the --shadow-popup single-layer box shadow:
    /// --shadow-popup.
    pub fn shadow_popup(&self) -> Hsla {
        self.palette.shadow_popup
    }

    /// Primary text ink: --fg.
    pub fn ink(&self) -> Hsla {
        self.palette.fg
    }

    /// --fg-secondary.
    pub fn ink_secondary(&self) -> Hsla {
        self.palette.fg_secondary
    }

    /// --fg-muted.
    pub fn ink_muted(&self) -> Hsla {
        self.palette.fg_muted
    }

    /// --fg-faint.
    pub fn ink_faint(&self) -> Hsla {
        self.palette.fg_faint
    }

    /// 1px separators: --border.
    pub fn hairline(&self) -> Hsla {
        self.palette.border
    }

    /// Control outlines: --border-strong.
    pub fn control_edge(&self) -> Hsla {
        self.palette.border_strong
    }

    /// List/tree selected wash: --bg-selected.
    pub fn selection_wash(&self) -> Hsla {
        self.palette.bg_selected
    }

    /// Workbench blue: --accent, or the deliberate override
    /// (workbench/theme.ts:117-120).
    pub fn accent(&self) -> Hsla {
        self.accent_override.unwrap_or(self.palette.accent)
    }

    pub fn danger(&self) -> Hsla {
        self.palette.danger
    }

    pub fn warning(&self) -> Hsla {
        self.palette.warning
    }

    pub fn success(&self) -> Hsla {
        self.palette.success
    }

    /// --focus-ring (resolves to --accent).
    pub fn focus_ring(&self) -> Hsla {
        self.palette.focus_ring
    }

    pub fn link(&self) -> Hsla {
        self.palette.link
    }

    /// Writes the Islands tokens onto the kit's global Theme so kit-owned
    /// chrome (find bar, hover popover, completion, dialog controls) follows
    /// the app theme. The reference swaps CSS variables on :root; the kit
    /// equivalent is its ThemeColor/ThemeTokens fields. The unmapped kit
    /// fields keep the mode's registered defaults: the caller first loads
    /// the mode through Theme::change, this push lands after, in its own
    /// Theme::update (mode set inside the same edit would have its config
    /// apply overwrite the push, kit theme/mod.rs edit contract).
    pub fn apply_to_kit(&self, kit: &mut gpui_kit::component::theme::Theme) {
        kit.mode = match self.mode {
            ThemeMode::Light => gpui_kit::component::theme::ThemeMode::Light,
            ThemeMode::Dark | ThemeMode::DarkHc => gpui_kit::component::theme::ThemeMode::Dark,
        };
        let p = &self.palette;
        kit.colors.background = p.bg_app;
        kit.colors.foreground = p.fg;
        kit.colors.popover = p.bg_popup;
        kit.colors.popover_foreground = p.fg;
        kit.colors.title_bar = p.bg_app;
        kit.colors.title_bar_border = p.border;
        kit.colors.status_bar = p.bg_app;
        kit.colors.status_bar_border = p.border;
        kit.colors.sidebar = p.bg_app;
        kit.colors.sidebar_border = p.border;
        kit.colors.sidebar_foreground = p.fg;
        kit.colors.muted = p.bg_hover;
        kit.colors.muted_foreground = p.fg_muted;
        kit.colors.accent = self.accent();
        kit.colors.accent_foreground = p.fg_on_accent;
        kit.colors.primary = self.accent();
        kit.colors.primary_foreground = p.fg_on_accent;
        kit.colors.secondary = p.bg_control;
        kit.colors.secondary_foreground = p.fg;
        kit.colors.border = p.border;
        // --border-button: the kit's `input` ink is a control frame
        // (Input/Combobox/Checkbox borders read `theme().input`, the TS
        // `.framed` box-shadow's --border-button), not a field background.
        kit.colors.input = p.border_button;
        kit.colors.button = p.bg_control;
        kit.colors.button_foreground = p.fg;
        kit.colors.button_hover = p.bg_control_hover;
        kit.colors.ring = p.focus_ring;
        kit.colors.selection = p.bg_selected;
        kit.colors.caret = p.caret;
        kit.colors.link = p.link;
        kit.colors.link_hover = p.link_hover;
        // Status families map their base color; kit derives hover/active
        // offsets from them (danger, warning, success, info).
        kit.colors.danger = p.danger;
        kit.colors.danger_foreground = p.fg_on_accent;
        kit.colors.warning = p.warning;
        kit.colors.warning_foreground = p.fg_on_accent;
        kit.colors.success = p.success;
        kit.colors.success_foreground = p.fg_on_accent;
        kit.colors.info = p.info;
        kit.colors.info_foreground = p.fg_on_accent;
        // Scrollbar thumbs: --scrollbar-thumb / hover variant.
        kit.colors.scrollbar_thumb = p.scrollbar_thumb;
        kit.colors.scrollbar_thumb_hover = p.scrollbar_thumb_hover;
        // --fg-completion-match, the completion menu's matched-text ink
        // (tokens.css:265/:758). The kit's own completion highlight paints
        // cx.theme().blue (completion_menu.rs:138), unmapped until now.
        kit.colors.blue = p.fg_completion_match;
        kit.radius = px(Self::RADIUS.control);
        kit.radius_lg = px(Self::RADIUS.dialog);
    }
}

impl Global for Theme {}

pub fn init(cx: &mut App, theme: Theme) {
    // An explicit mode's registered config first, so the Islands push below
    // is not overwritten by it (kit Theme::edit contract; see apply_to_kit).
    gpui_kit::component::theme::Theme::change(
        match theme.mode {
            ThemeMode::Light => gpui_kit::component::theme::ThemeMode::Light,
            ThemeMode::Dark | ThemeMode::DarkHc => gpui_kit::component::theme::ThemeMode::Dark,
        },
        None,
        cx,
    );
    sync_kit_theme(&theme, cx);
    cx.set_global(theme);
}

pub fn theme(cx: &App) -> &Theme {
    cx.global::<Theme>()
}

/// Swaps the global Theme (the React app's instant CSS-variable swap,
/// workbench/theme.ts:106-125): kit chrome follows through the same
/// change-then-push pair as init, every observer (the shell re-renders on
/// the global update) picks it up. Call from the entity that owns the
/// settings change, with a notify of its own if it renders too.
pub fn switch(cx: &mut App, theme: Theme) {
    sync_kit_theme(&theme, cx);
    cx.set_global(theme);
}

/// The change-then-push pair the kit's edit contract needs (theme/mod.rs
/// Theme::edit): `change` reloads the mode's registered config, the separate
/// `update` pushes the Islands mapping on top.
fn sync_kit_theme(theme: &Theme, cx: &mut App) {
    gpui_kit::component::theme::Theme::change(
        match theme.mode {
            ThemeMode::Light => gpui_kit::component::theme::ThemeMode::Light,
            ThemeMode::Dark | ThemeMode::DarkHc => gpui_kit::component::theme::ThemeMode::Dark,
        },
        None,
        cx,
    );
    gpui_kit::component::theme::Theme::update(cx, |kit| theme.apply_to_kit(kit));
}

/// Resolves a stored `appearance.theme` / `appearance.syncWithOs` pair to the
/// mode that takes effect, the port of workbench/theme.ts `resolveThemeId`
/// (62-69): "system" (or syncWithOs) follows the OS appearance; plugin ids and
/// unknown values keep their stored text and fall back to the kind TS assigns
/// them, which for the built-ins is the id's own.
pub fn resolve_mode(setting: &str, system_light: bool) -> ThemeMode {
    match setting {
        "dark" => ThemeMode::Dark,
        "dark-hc" => ThemeMode::DarkHc,
        "system" => os_mode(system_light),
        // Plugin themes ("plugin:<id>/<theme>") and other built-ins render over
        // their kind's base palette; the shell has no plugin palettes yet.
        _ => ThemeMode::Light,
    }
}

/// The mode a "system" follow resolves to right now.
pub fn os_mode(system_light: bool) -> ThemeMode {
    if system_light { ThemeMode::Light } else { ThemeMode::Dark }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Rgba;

    fn assert_is(color: Hsla, hex: u32, token: &str) {
        let rgba: Rgba = color.into();
        let packed = ((rgba.r * 255.0).round() as u32) << 24
            | ((rgba.g * 255.0).round() as u32) << 16
            | ((rgba.b * 255.0).round() as u32) << 8
            | (rgba.a * 255.0).round() as u32;
        assert_eq!(packed, hex, "{token} must match tokens.css");
    }

    /// Every `Palette` token, expanded from the shared table.
    #[test]
    fn dark_matches_tokens_css() {
        let p = Palette::dark();
        assert_is(p.bg_app, 0x191a1cff, "--bg-app");
        assert_is(p.bg_elev, 0x212326ff, "--bg-elev");
        assert_is(p.bg_popup, 0x26282cff, "--bg-popup");
        assert_is(p.fg, 0xd1d3d9ff, "--fg");
        assert_is(p.fg_subtle, 0x73767cff, "--fg-subtle");
        assert_is(p.accent, 0x3871e1ff, "--accent");
        assert_is(p.bg_floating_toolbar, 0x33353bff, "--bg-floating-toolbar");
        assert_is(p.bg_hover, 0x2e2f30ff, "--bg-hover");
        assert_is(p.bg_selected, 0x2a4371ff, "--bg-selected");
        assert_is(p.bg_selected_strong, 0x2e4d89ff, "--bg-selected-strong");
        assert_is(p.bg_current_line, 0x1f2024ff, "--bg-current-line");
        assert_is(p.bg_debug_line, 0x2a5091ff, "--bg-debug-line");
        assert_is(p.bg_breakpoint_line, 0x40252bff, "--bg-breakpoint-line");
        assert_is(p.bg_backdrop, 0x26282cff, "--bg-backdrop");
        assert_is(p.bg_input, 0x191a1cff, "--bg-input");
        assert_is(p.bg_frame, 0x26282cff, "--bg-frame");
        assert_is(p.bg_island, 0x191a1cff, "--bg-island");
        assert_is(p.bg_editor, 0x191a1cff, "--bg-editor");
        assert_is(p.bg_scrim, 0x00000073, "--bg-scrim");
        assert_is(p.border, 0x26282cff, "--border");
        assert_is(p.border_popup, 0x33353bff, "--border-popup");
        assert_is(p.border_strong, 0x40434aff, "--border-strong");
        assert_is(p.border_window, 0x40434aff, "--border-window");
        assert_is(p.control_off, 0x5f6269ff, "--control-off");
        assert_is(p.border_gutter, 0x26282cff, "--border-gutter");
        assert_is(p.border_indent_guide, 0x323438ff, "--border-indent-guide");
        assert_is(p.border_indent_guide_active, 0x4e5157ff, "--border-indent-guide-active");
        assert_is(p.border_editor_tabs, 0x26282cff, "--border-editor-tabs");
        assert_is(p.fg_strong, 0xdfe1e5ff, "--fg-strong");
        assert_is(p.fg_emphasis, 0xd1d3d9ff, "--fg-emphasis");
        assert_is(p.fg_secondary, 0x9fa2a8ff, "--fg-secondary");
        assert_is(p.fg_muted, 0x8c8f95ff, "--fg-muted");
        assert_is(p.fg_faint, 0x5f6269ff, "--fg-faint");
        assert_is(p.fg_gutter, 0x4b5059ff, "--fg-gutter");
        assert_is(p.fg_icon, 0xced0d6ff, "--fg-icon");
        assert_is(p.fg_editor, 0xbcbec4ff, "--fg-editor");
        assert_is(p.fg_tooltip, 0xd1d3d9ff, "--fg-tooltip");
        assert_is(p.fg_on_accent, 0xffffffff, "--fg-on-accent");
        assert_is(p.caret, 0xced0d6ff, "--caret");
        assert_is(p.fg_line_number, 0x4b5059ff, "--fg-line-number");
        assert_is(p.fg_line_number_current, 0xa1a3abff, "--fg-line-number-current");
        assert_is(p.fg_inlay, 0x868a91ff, "--fg-inlay");
        assert_is(p.accent_hover, 0x4f81e2ff, "--accent-hover");
        assert_is(p.accent_soft, 0x3871e129, "--accent-soft");
        assert_is(p.link, 0x71a1feff, "--link");
        assert_is(p.link_hover, 0x92b7ffff, "--link-hover");
        assert_is(p.focus_ring, 0x3871e1ff, "--focus-ring");
        assert_is(p.focus_ring_soft, 0x3d6185ff, "--focus-ring-soft");
        assert_is(p.danger, 0xf57e84ff, "--danger");
        assert_is(p.warning, 0xd59637ff, "--warning");
        assert_is(p.success, 0x6db083ff, "--success");
        assert_is(p.info, 0x548af7ff, "--info");
        assert_is(p.db_connected, 0x2fe02fff, "--db-connected");
        assert_is(p.db_connected_ring, 0x1d6b1dff, "--db-connected-ring");
        assert_is(p.vcs_modified, 0x70aeffff, "--vcs-modified");
        assert_is(p.vcs_added, 0x73bd79ff, "--vcs-added");
        assert_is(p.vcs_deleted, 0x6f737aff, "--vcs-deleted");
        assert_is(p.vcs_untracked, 0xe88f89ff, "--vcs-untracked");
        assert_is(p.vcs_ignored, 0xd69a6bff, "--vcs-ignored");
        assert_is(p.vcs_conflict, 0xde6a66ff, "--vcs-conflict");
        assert_is(p.gutter_modified, 0x375fadff, "--gutter-modified");
        assert_is(p.gutter_added, 0x549159ff, "--gutter-added");
        assert_is(p.gutter_deleted, 0x868a91ff, "--gutter-deleted");
        assert_is(p.bg_editor_selection, 0x214283ff, "--bg-editor-selection");
        assert_is(p.bg_editor_selection_inactive, 0x1d3460ff, "--bg-editor-selection-inactive");
        assert_is(p.bg_text_search_result, 0x114957ff, "--bg-text-search-result");
        assert_is(p.bg_text_search_result_current, 0x165e70ff, "--bg-text-search-result-current");
        assert_is(p.bg_search_result, 0x2d543fff, "--bg-search-result");
        assert_is(p.bg_matched_brace, 0x43454aff, "--bg-matched-brace");
        assert_is(p.bg_fold_placeholder, 0x393b40ff, "--bg-fold-placeholder");
        assert_is(p.fg_fold_placeholder, 0x868991ff, "--fg-fold-placeholder");
        assert_is(p.wave_error, 0xfa6675ff, "--wave-error");
        assert_is(p.wave_warning, 0xf2c55cff, "--wave-warning");
        assert_is(p.fg_deprecated, 0x8c8f95ff, "--fg-deprecated");
        assert_is(p.fg_unused, 0x6f737aff, "--fg-unused");
        assert_is(p.bg_identifier_under_caret, 0x373b39ff, "--bg-identifier-under-caret");
        assert_is(p.scrollbar_thumb, 0xffffff33, "--scrollbar-thumb");
        assert_is(p.scrollbar_thumb_hover, 0xffffff59, "--scrollbar-thumb-hover");
        assert_is(p.bg_search_match, 0xba9752ff, "--bg-search-match");
        assert_is(p.bg_search_match_current, 0xf2c55cff, "--bg-search-match-current");
        assert_is(p.fg_search_match, 0x191a1cff, "--fg-search-match");
        assert_is(p.bg_editor_inline, 0x212326ff, "--bg-editor-inline");
        assert_is(p.bg_editor_banner, 0x233558ff, "--bg-editor-banner");
        assert_is(p.fg_completion_match, 0x538af9ff, "--fg-completion-match");
        assert_is(p.fg_bulb, 0xf2c55cff, "--fg-bulb");
        assert_is(p.bg_button, 0x00000000, "--bg-button");
        assert_is(p.border_button, 0x40434aff, "--border-button");
        assert_is(p.bg_button_primary, 0x3871e1ff, "--bg-button-primary");
        assert_is(p.fg_button_primary, 0xffffffff, "--fg-button-primary");
        assert_is(p.bg_control, 0x26282cff, "--bg-control");
        assert_is(p.bg_control_hover, 0x33353bff, "--bg-control-hover");
        assert_is(p.bg_active, 0x40434aff, "--bg-active");
        assert_is(p.bg_toggle_on, 0x338555ff, "--bg-toggle-on");
        assert_is(p.fg_toggle_on, 0xffffffff, "--fg-toggle-on");
        assert_is(p.bg_toggle_off, 0x191a1cff, "--bg-toggle-off");
        assert_is(p.fg_toggle_off, 0x73767cff, "--fg-toggle-off");
        assert_is(p.border_toggle, 0x5f6269ff, "--border-toggle");
        assert_is(p.bg_toggle_knob, 0x5f6269ff, "--bg-toggle-knob");
        assert_is(p.border_checkbox, 0x5f6269ff, "--border-checkbox");
        assert_is(p.bg_field, 0x191a1cff, "--bg-field");
        assert_is(p.bg_checkbox, 0x191a1cff, "--bg-checkbox");
        assert_is(p.bg_counter, 0x73767cff, "--bg-counter");
        assert_is(p.fg_counter, 0x000000ff, "--fg-counter");
        assert_is(p.bg_progress_track, 0x40434aff, "--bg-progress-track");
        assert_is(p.bg_tooltip, 0x33353bff, "--bg-tooltip");
        assert_is(p.border_tooltip, 0x33353bff, "--border-tooltip");
        assert_is(p.bg_tree_selected, 0x2a4371ff, "--bg-tree-selected");
        assert_is(p.bg_tree_selected_inactive, 0x33353bff, "--bg-tree-selected-inactive");
        assert_is(p.bg_tree_hover, 0xffffff10, "--bg-tree-hover");
        assert_is(p.bg_tab_selected, 0x233558ff, "--bg-tab-selected");
        assert_is(p.border_tab_selected, 0x2e4d89ff, "--border-tab-selected");
        assert_is(p.bg_tab_selected_inactive, 0x26282cff, "--bg-tab-selected-inactive");
        assert_is(p.border_tab_selected_inactive, 0x40434aff, "--border-tab-selected-inactive");
        assert_is(p.bg_tab_hover, 0xffffff17, "--bg-tab-hover");
        assert_is(p.bg_stripe_hover, 0xffffff17, "--bg-stripe-hover");
        assert_is(p.bg_stripe_selected, 0xffffff29, "--bg-stripe-selected");
        assert_is(p.fg_stripe_label, 0x9fa2a8ff, "--fg-stripe-label");
        assert_is(p.bg_toolbar_hover, 0xffffff17, "--bg-toolbar-hover");
        assert_is(p.bg_toolbar_pressed, 0xffffff29, "--bg-toolbar-pressed");
        assert_is(p.bg_toolbar_selected, 0x2e4d89ff, "--bg-toolbar-selected");
        assert_is(p.bg_toolbar_selected_hover, 0x2f5eb9ff, "--bg-toolbar-selected-hover");
        assert_is(p.bg_dialog, 0x191a1cff, "--bg-dialog");
        assert_is(p.bg_popup_inline, 0x26282cff, "--bg-popup-inline");
        assert_is(p.flame_1, 0x72572eff, "--flame-1");
        assert_is(p.flame_2, 0x5b482bff, "--flame-2");
        assert_is(p.flame_3, 0x6d4448ff, "--flame-3");
        assert_is(p.flame_4, 0x583b3eff, "--flame-4");
        assert_is(p.flame_match, 0x2f5296ff, "--flame-match");
        assert_is(p.flame_type, 0x283a5eff, "--flame-type");
        assert_is(p.flame_fg, 0xdfe1e5ff, "--flame-fg");
        assert_is(p.bg_log_current_branch, 0x1b212cff, "--bg-log-current-branch");
        assert_is(p.syntax.keyword, 0xcf8e6dff, "--syn-keyword");
        assert_is(p.syntax.string, 0x6aab73ff, "--syn-string");
        assert_is(p.syntax.type_, 0xbcbec4ff, "--syn-type");
        assert_is(p.syntax.function_, 0x56a8f5ff, "--syn-function");
        assert_is(p.syntax.function_call, 0xbcbec4ff, "--syn-function-call");
        assert_is(p.syntax.shell_command, 0xc57633ff, "--syn-shell-command");
        assert_is(p.syntax.comment, 0x7a7e85ff, "--syn-comment");
        assert_is(p.syntax.doc_comment, 0x5f826bff, "--syn-doc-comment");
        assert_is(p.syntax.doc_comment_tag, 0x67a37cff, "--syn-doc-comment-tag");
        assert_is(p.syntax.doc_comment_tag_value, 0xabadb3ff, "--syn-doc-comment-tag-value");
        assert_is(p.syntax.doc_markup, 0x68a67eff, "--syn-doc-markup");
        assert_is(p.syntax.docstring, 0x5f826bff, "--syn-docstring");
        assert_is(p.syntax.annotation, 0xb3ae60ff, "--syn-annotation");
        assert_is(p.syntax.decorator, 0xb3ae60ff, "--syn-decorator");
        assert_is(p.syntax.number, 0x2aacb8ff, "--syn-number");
        assert_is(p.syntax.punct, 0xbcbec4ff, "--syn-punct");
        assert_is(p.syntax.variable, 0xbcbec4ff, "--syn-variable");
        assert_is(p.syntax.global_, 0xbcbec4ff, "--syn-global");
        assert_is(p.syntax.namespace, 0xbcbec4ff, "--syn-namespace");
        assert_is(p.syntax.go_package, 0xa9bb75ff, "--syn-go-package");
        assert_is(p.syntax.go_type, 0x6bb7c8ff, "--syn-go-type");
        assert_is(p.syntax.go_call, 0xbda77aff, "--syn-go-call");
        assert_is(p.syntax.param, 0xbcbec4ff, "--syn-param");
        assert_is(p.syntax.property, 0xc77dbbff, "--syn-property");
        assert_is(p.syntax.constant, 0xc77dbbff, "--syn-constant");
        assert_is(p.syntax.builtin, 0x8888c6ff, "--syn-builtin");
        assert_is(p.syntax.self_, 0x94558dff, "--syn-self");
        assert_is(p.syntax.keyword_arg, 0xaa4926ff, "--syn-keyword-arg");
        assert_is(p.syntax.predefined, 0xb200b2ff, "--syn-predefined");
        assert_is(p.syntax.escape, 0xcf8e6dff, "--syn-escape");
        assert_is(p.syntax.regexp, 0x42c3d4ff, "--syn-regexp");
        assert_is(p.syntax.tag, 0xd5b778ff, "--syn-tag");
        assert_is(p.syntax.custom_tag, 0x2fbaa3ff, "--syn-custom-tag");
        assert_is(p.syntax.attribute, 0xbcbec4ff, "--syn-attribute");
        assert_is(p.syntax.todo, 0x8bb33dff, "--syn-todo");
        assert_is(p.syntax.link_, 0x548af7ff, "--syn-link");
        assert_is(p.syntax.markup_heading, 0xcf8e6dff, "--syn-markup-heading");
        assert_is(p.syntax.markup_code, 0x6aab73ff, "--syn-markup-code");
        assert_is(p.syntax.invalid, 0xf75464ff, "--syn-invalid");
        assert_is(p.syntax.inline_value, 0x868a91ff, "--syn-inline-value");
        assert_is(p.syntax.rainbow_1, 0x6fafbdff, "--syn-rainbow-1");
        assert_is(p.syntax.rainbow_2, 0xd79b6eff, "--syn-rainbow-2");
        assert_is(p.syntax.rainbow_3, 0x9fbf6bff, "--syn-rainbow-3");
        assert_is(p.syntax.rainbow_4, 0xc98bc6ff, "--syn-rainbow-4");
        assert_is(p.syntax.rainbow_5, 0x8e9cf0ff, "--syn-rainbow-5");
        assert_is(p.syntax.bracket_1, 0xe8c25bff, "--syn-bracket-1");
        assert_is(p.syntax.bracket_2, 0xd78bd6ff, "--syn-bracket-2");
        assert_is(p.syntax.bracket_3, 0x4ea7f0ff, "--syn-bracket-3");
        assert_is(p.syntax.bracket_4, 0x6fc28bff, "--syn-bracket-4");
        assert_is(p.syntax.bracket_5, 0xe5906fff, "--syn-bracket-5");
        assert_is(p.syntax.python_local_variable, 0xbcbec4ff, "--syn-python-local-variable");
        assert_is(p.syntax.python_global_variable, 0xbcbec4ff, "--syn-python-global-variable");
        assert_is(p.syntax.python_instance_attribute, 0xbcbec4ff, "--syn-python-instance-attribute");
        assert_is(p.syntax.python_class_attribute, 0xc77dbbff, "--syn-python-class-attribute");
        assert_is(p.syntax.python_constant, 0xc77dbbff, "--syn-python-constant");
        assert_is(p.syntax.python_property, 0xc77dbbff, "--syn-python-property");
        assert_is(p.syntax.python_type_parameter, 0xbcbec4ff, "--syn-python-type-parameter");
        assert_is(p.syntax.python_parentheses, 0xbcbec4ff, "--syn-python-parentheses");
        assert_is(p.syntax.python_brackets, 0xbcbec4ff, "--syn-python-brackets");
        assert_is(p.syntax.python_braces, 0xbcbec4ff, "--syn-python-braces");
        assert_is(p.syntax.python_nested_function, 0x56a8f5ff, "--syn-python-nested-function");
        assert_is(p.syntax.python_method_call, 0xbcbec4ff, "--syn-python-method-call");
        assert_is(p.syntax.python_annotation, 0xbcbec4ff, "--syn-python-annotation");
        assert_is(p.syntax.python_format, 0xcf8e6dff, "--syn-python-format");
        assert_is(p.syntax.python_builtin, 0x8888c6ff, "--syn-python-builtin");
        assert_is(p.syntax.python_predefined_definition, 0xb200b2ff, "--syn-python-predefined-definition");
        assert_is(p.syntax.python_predefined_usage, 0xb200b2ff, "--syn-python-predefined-usage");
        assert_is(p.syntax.python_fstring, 0xa5c261ff, "--syn-python-fstring");
        assert_is(p.syntax.python_bytes, 0xa5c261ff, "--syn-python-bytes");
        assert_is(p.syntax.python_docstring_tag, 0x67a37cff, "--syn-python-docstring-tag");
        assert_is(p.syntax.python_docstring_keyword, 0xabadb3ff, "--syn-python-docstring-keyword");
        assert_is(p.syntax.php_variable, 0xc77dbbff, "--syn-php-variable");
        assert_is(p.syntax.php_function_call, 0x56a8f5ff, "--syn-php-function-call");
        assert_is(p.bg_matched_tag, 0x3f4045ff, "--bg-matched-tag");
        assert_is(p.fg_fold_marker, 0x6f737aff, "--fg-fold-marker");
        assert_is(p.fg_whitespace, 0x6f737aff, "--fg-whitespace");
        assert_is(p.border_right_margin, 0x323438ff, "--border-right-margin");
        assert_is(p.wave_typo, 0x59a869ff, "--wave-typo");
        assert_is(p.bg_identifier_under_caret_write, 0x402f33ff, "--bg-identifier-under-caret-write");
        assert_is(p.bg_inlay, 0x393b40ff, "--bg-inlay");
        assert_is(p.fg_weak_warning, 0x6f737aff, "--fg-weak-warning");
        assert_is(p.shadow_popup, 0x00000073, "--shadow-popup");
        assert_is(p.chart_series, 0xe07a7cff, "--chart-series");
        assert_is(p.diff_modified, 0x385570ff, "--diff-modified");
        assert_is(p.diff_inserted, 0x294436ff, "--diff-inserted");
        assert_is(p.diff_deleted, 0x484a4aff, "--diff-deleted");
        assert_is(p.diff_modified_stripe, 0x43698dff, "--diff-modified-stripe");
        assert_is(p.diff_inserted_stripe, 0x447152ff, "--diff-inserted-stripe");
        assert_is(p.diff_deleted_stripe, 0x656e76ff, "--diff-deleted-stripe");
        assert_is(p.diff_conflict_stripe, 0x8f5247ff, "--diff-conflict-stripe");
        assert_is(p.diff_separator_wave, 0x73767cff, "--diff-separator-wave");
        assert_is(p.bg_feedback_info, 0x233558ff, "--bg-feedback-info");
        assert_is(p.border_feedback_info, 0x2e4d89ff, "--border-feedback-info");
        assert_is(p.bg_feedback_error, 0x56272bff, "--bg-feedback-error");
        assert_is(p.border_feedback_error, 0x80383eff, "--border-feedback-error");
        assert_is(p.bg_feedback_warning, 0x44321dff, "--bg-feedback-warning");
        assert_is(p.border_feedback_warning, 0x694820ff, "--border-feedback-warning");
        assert_is(p.bg_feedback_success, 0x203b2aff, "--bg-feedback-success");
        assert_is(p.border_feedback_success, 0x29583cff, "--border-feedback-success");
        assert_is(p.bg_list_match, 0xba9752ff, "--bg-list-match");
        assert_is(p.fg_list_match, 0x191a1cff, "--fg-list-match");
        assert_is(p.bg_popup_advertiser, 0x26282cff, "--bg-popup-advertiser");
        assert_is(p.bg_stripe, 0x26282cff, "--bg-stripe");
        assert_is(p.bg_stripe_selected_active, 0x3871e1ff, "--bg-stripe-selected-active");
        assert_is(p.fg_stripe_selected_active, 0xffffffff, "--fg-stripe-selected-active");
        assert_is(p.ansi_black, 0x000000ff, "--ansi-black");
        assert_is(p.ansi_red, 0xf0524fff, "--ansi-red");
        assert_is(p.ansi_green, 0x5c962cff, "--ansi-green");
        assert_is(p.ansi_yellow, 0xa68a0dff, "--ansi-yellow");
        assert_is(p.ansi_blue, 0x3993d4ff, "--ansi-blue");
        assert_is(p.ansi_magenta, 0xa771bfff, "--ansi-magenta");
        assert_is(p.ansi_cyan, 0x00a3a3ff, "--ansi-cyan");
        assert_is(p.ansi_white, 0x808080ff, "--ansi-white");
        assert_is(p.ansi_bright_black, 0x595959ff, "--ansi-bright-black");
        assert_is(p.ansi_bright_red, 0xff4050ff, "--ansi-bright-red");
        assert_is(p.ansi_bright_green, 0x4fc414ff, "--ansi-bright-green");
        assert_is(p.ansi_bright_yellow, 0xe5bf00ff, "--ansi-bright-yellow");
        assert_is(p.ansi_bright_blue, 0x1fb0ffff, "--ansi-bright-blue");
        assert_is(p.ansi_bright_magenta, 0xed7eedff, "--ansi-bright-magenta");
        assert_is(p.ansi_bright_cyan, 0x00e5e5ff, "--ansi-bright-cyan");
        assert_is(p.ansi_bright_white, 0xffffffff, "--ansi-bright-white");
        assert_is(p.terminal_ansi_black, 0x000000ff, "--terminal-ansi-black");
        assert_is(p.terminal_ansi_red, 0xf27481ff, "--terminal-ansi-red");
        assert_is(p.terminal_ansi_green, 0x6bcc62ff, "--terminal-ansi-green");
        assert_is(p.terminal_ansi_yellow, 0xe0ce70ff, "--terminal-ansi-yellow");
        assert_is(p.terminal_ansi_blue, 0x5594faff, "--terminal-ansi-blue");
        assert_is(p.terminal_ansi_magenta, 0xc092faff, "--terminal-ansi-magenta");
        assert_is(p.terminal_ansi_cyan, 0x47ccbdff, "--terminal-ansi-cyan");
        assert_is(p.terminal_ansi_white, 0xced0d6ff, "--terminal-ansi-white");
        assert_is(p.terminal_ansi_bright_black, 0x4e5157ff, "--terminal-ansi-bright-black");
        assert_is(p.terminal_ansi_bright_red, 0xff6b7aff, "--terminal-ansi-bright-red");
        assert_is(p.terminal_ansi_bright_green, 0x67ff59ff, "--terminal-ansi-bright-green");
        assert_is(p.terminal_ansi_bright_yellow, 0xffec1aff, "--terminal-ansi-bright-yellow");
        assert_is(p.terminal_ansi_bright_blue, 0x3399ffff, "--terminal-ansi-bright-blue");
        assert_is(p.terminal_ansi_bright_magenta, 0xd970ffff, "--terminal-ansi-bright-magenta");
        assert_is(p.terminal_ansi_bright_cyan, 0x40ffe9ff, "--terminal-ansi-bright-cyan");
        assert_is(p.terminal_ansi_bright_white, 0xffffffff, "--terminal-ansi-bright-white");
    }

    /// Every `Palette` token, expanded from the shared table.
    #[test]
    fn light_matches_tokens_css() {
        let p = Palette::light();
        assert_is(p.bg_app, 0xffffffff, "--bg-app");
        assert_is(p.bg_elev, 0xf7f8f9ff, "--bg-elev");
        assert_is(p.bg_popup, 0xffffffff, "--bg-popup");
        assert_is(p.fg, 0x000000ff, "--fg");
        assert_is(p.fg_subtle, 0x73767cff, "--fg-subtle");
        assert_is(p.accent, 0x3871e1ff, "--accent");
        assert_is(p.bg_floating_toolbar, 0xffffffff, "--bg-floating-toolbar");
        assert_is(p.bg_hover, 0xedededff, "--bg-hover");
        assert_is(p.bg_selected, 0xd0dffeff, "--bg-selected");
        assert_is(p.bg_selected_strong, 0xbdd3ffff, "--bg-selected-strong");
        assert_is(p.bg_current_line, 0xf5f8feff, "--bg-current-line");
        assert_is(p.bg_debug_line, 0xd4e2ffff, "--bg-debug-line");
        assert_is(p.bg_breakpoint_line, 0xfaeae6ff, "--bg-breakpoint-line");
        assert_is(p.bg_backdrop, 0xe9eaeeff, "--bg-backdrop");
        assert_is(p.bg_input, 0xffffffff, "--bg-input");
        assert_is(p.bg_frame, 0xe9eaeeff, "--bg-frame");
        assert_is(p.bg_island, 0xffffffff, "--bg-island");
        assert_is(p.bg_editor, 0xffffffff, "--bg-editor");
        assert_is(p.bg_scrim, 0x00000029, "--bg-scrim");
        assert_is(p.border, 0xe9eaeeff, "--border");
        assert_is(p.border_popup, 0xd1d3d9ff, "--border-popup");
        assert_is(p.border_strong, 0xd1d3d9ff, "--border-strong");
        assert_is(p.border_window, 0xd1d3d9ff, "--border-window");
        assert_is(p.control_off, 0xc3c5cbff, "--control-off");
        assert_is(p.border_gutter, 0xebecf0ff, "--border-gutter");
        assert_is(p.border_indent_guide, 0xebecf0ff, "--border-indent-guide");
        assert_is(p.border_indent_guide_active, 0xaeb3c2ff, "--border-indent-guide-active");
        assert_is(p.border_editor_tabs, 0xe9eaeeff, "--border-editor-tabs");
        assert_is(p.fg_strong, 0x000000ff, "--fg-strong");
        assert_is(p.fg_emphasis, 0x000000ff, "--fg-emphasis");
        assert_is(p.fg_secondary, 0x5f6269ff, "--fg-secondary");
        assert_is(p.fg_muted, 0x6c707eff, "--fg-muted");
        assert_is(p.fg_faint, 0x9fa2a8ff, "--fg-faint");
        assert_is(p.fg_gutter, 0xaeb3c2ff, "--fg-gutter");
        assert_is(p.fg_icon, 0x6c707eff, "--fg-icon");
        assert_is(p.fg_editor, 0x080808ff, "--fg-editor");
        assert_is(p.fg_tooltip, 0x000000ff, "--fg-tooltip");
        assert_is(p.fg_on_accent, 0xffffffff, "--fg-on-accent");
        assert_is(p.caret, 0x000000ff, "--caret");
        assert_is(p.fg_line_number, 0xaeb3c2ff, "--fg-line-number");
        assert_is(p.fg_line_number_current, 0x767a8aff, "--fg-line-number-current");
        assert_is(p.fg_inlay, 0x73767cff, "--fg-inlay");
        assert_is(p.accent_hover, 0x3061c2ff, "--accent-hover");
        assert_is(p.accent_soft, 0x3871e129, "--accent-soft");
        assert_is(p.link, 0x2f5eb9ff, "--link");
        assert_is(p.link_hover, 0x2e4d89ff, "--link-hover");
        assert_is(p.focus_ring, 0x3871e1ff, "--focus-ring");
        assert_is(p.focus_ring_soft, 0x97c3f3ff, "--focus-ring-soft");
        assert_is(p.danger, 0xc54e58ff, "--danger");
        assert_is(p.warning, 0xa56906ff, "--warning");
        assert_is(p.success, 0x338555ff, "--success");
        assert_is(p.info, 0x3871e1ff, "--info");
        assert_is(p.db_connected, 0x00ff00ff, "--db-connected");
        assert_is(p.db_connected_ring, 0x5b995bff, "--db-connected-ring");
        assert_is(p.vcs_modified, 0x0033b3ff, "--vcs-modified");
        assert_is(p.vcs_added, 0x067d17ff, "--vcs-added");
        assert_is(p.vcs_deleted, 0x6c707eff, "--vcs-deleted");
        assert_is(p.vcs_untracked, 0xb23247ff, "--vcs-untracked");
        assert_is(p.vcs_ignored, 0x8c4f00ff, "--vcs-ignored");
        assert_is(p.vcs_conflict, 0xde1b2eff, "--vcs-conflict");
        assert_is(p.gutter_modified, 0x88adf7ff, "--gutter-modified");
        assert_is(p.gutter_added, 0x7fc784ff, "--gutter-added");
        assert_is(p.gutter_deleted, 0x767a8aff, "--gutter-deleted");
        assert_is(p.bg_editor_selection, 0xa6d2ffff, "--bg-editor-selection");
        assert_is(p.bg_editor_selection_inactive, 0xc9e3ffff, "--bg-editor-selection-inactive");
        assert_is(p.bg_text_search_result, 0xfcd47eff, "--bg-text-search-result");
        assert_is(p.bg_text_search_result_current, 0xf2bf57ff, "--bg-text-search-result-current");
        assert_is(p.bg_search_result, 0xccccffff, "--bg-search-result");
        assert_is(p.bg_matched_brace, 0x93d9d9ff, "--bg-matched-brace");
        assert_is(p.bg_fold_placeholder, 0xe9f5e6ff, "--bg-fold-placeholder");
        assert_is(p.fg_fold_placeholder, 0x414d41ff, "--fg-fold-placeholder");
        assert_is(p.wave_error, 0xf50000ff, "--wave-error");
        assert_is(p.wave_warning, 0xf2bf57ff, "--wave-warning");
        assert_is(p.fg_deprecated, 0x6c707eff, "--fg-deprecated");
        assert_is(p.fg_unused, 0x8c8c8cff, "--fg-unused");
        assert_is(p.bg_identifier_under_caret, 0xedebfcff, "--bg-identifier-under-caret");
        assert_is(p.scrollbar_thumb, 0x00000033, "--scrollbar-thumb");
        assert_is(p.scrollbar_thumb_hover, 0x00000080, "--scrollbar-thumb-hover");
        assert_is(p.bg_search_match, 0xfee6b1ff, "--bg-search-match");
        assert_is(p.bg_search_match_current, 0xfcd47eff, "--bg-search-match-current");
        assert_is(p.fg_search_match, 0x000000ff, "--fg-search-match");
        assert_is(p.bg_editor_inline, 0xf7f8f9ff, "--bg-editor-inline");
        assert_is(p.bg_editor_banner, 0xf7f8ffff, "--bg-editor-banner");
        assert_is(p.fg_completion_match, 0x2f5eb9ff, "--fg-completion-match");
        assert_is(p.fg_bulb, 0xffaf0fff, "--fg-bulb");
        assert_is(p.bg_button, 0xffffffff, "--bg-button");
        assert_is(p.border_button, 0xd1d3d9ff, "--border-button");
        assert_is(p.bg_button_primary, 0x3871e1ff, "--bg-button-primary");
        assert_is(p.fg_button_primary, 0xffffffff, "--fg-button-primary");
        assert_is(p.bg_control, 0xffffffff, "--bg-control");
        assert_is(p.bg_control_hover, 0xf7f8f9ff, "--bg-control-hover");
        assert_is(p.bg_active, 0xdddfe4ff, "--bg-active");
        assert_is(p.bg_toggle_on, 0x4e9d6cff, "--bg-toggle-on");
        assert_is(p.fg_toggle_on, 0xffffffff, "--fg-toggle-on");
        assert_is(p.bg_toggle_off, 0xf7f8f9ff, "--bg-toggle-off");
        assert_is(p.fg_toggle_off, 0x73767cff, "--fg-toggle-off");
        assert_is(p.border_toggle, 0xc3c5cbff, "--border-toggle");
        assert_is(p.bg_toggle_knob, 0xc3c5cbff, "--bg-toggle-knob");
        assert_is(p.border_checkbox, 0xa8adbdff, "--border-checkbox");
        assert_is(p.bg_field, 0xffffffff, "--bg-field");
        assert_is(p.bg_checkbox, 0xffffffff, "--bg-checkbox");
        assert_is(p.bg_counter, 0x8b8e94ff, "--bg-counter");
        assert_is(p.fg_counter, 0xffffffff, "--fg-counter");
        assert_is(p.bg_progress_track, 0xdddfe4ff, "--bg-progress-track");
        assert_is(p.bg_tooltip, 0xffffffff, "--bg-tooltip");
        assert_is(p.border_tooltip, 0xd1d3d9ff, "--border-tooltip");
        assert_is(p.bg_tree_selected, 0xd0dffeff, "--bg-tree-selected");
        assert_is(p.bg_tree_selected_inactive, 0xe9eaeeff, "--bg-tree-selected-inactive");
        assert_is(p.bg_tree_hover, 0x00000008, "--bg-tree-hover");
        assert_is(p.bg_tab_selected, 0xe3ebfeff, "--bg-tab-selected");
        assert_is(p.border_tab_selected, 0xa7c5ffff, "--border-tab-selected");
        assert_is(p.bg_tab_selected_inactive, 0xe9eaeeff, "--bg-tab-selected-inactive");
        assert_is(p.border_tab_selected_inactive, 0xd1d3d9ff, "--border-tab-selected-inactive");
        assert_is(p.bg_tab_hover, 0x00000012, "--bg-tab-hover");
        assert_is(p.bg_stripe_hover, 0x00000012, "--bg-stripe-hover");
        assert_is(p.bg_stripe_selected, 0x00000020, "--bg-stripe-selected");
        assert_is(p.fg_stripe_label, 0x5f6269ff, "--fg-stripe-label");
        assert_is(p.bg_toolbar_hover, 0x00000012, "--bg-toolbar-hover");
        assert_is(p.bg_toolbar_pressed, 0x00000020, "--bg-toolbar-pressed");
        assert_is(p.bg_toolbar_selected, 0xd0dffeff, "--bg-toolbar-selected");
        assert_is(p.bg_toolbar_selected_hover, 0xbdd3ffff, "--bg-toolbar-selected-hover");
        assert_is(p.bg_dialog, 0xf7f8f9ff, "--bg-dialog");
        assert_is(p.bg_popup_inline, 0xf7f8f9ff, "--bg-popup-inline");
        assert_is(p.flame_1, 0xd2b88cff, "--flame-1");
        assert_is(p.flame_2, 0xddcaabff, "--flame-2");
        assert_is(p.flame_3, 0xe5bbbfff, "--flame-3");
        assert_is(p.flame_4, 0xeacccfff, "--flame-4");
        assert_is(p.flame_match, 0x84a7ebff, "--flame-match");
        assert_is(p.flame_type, 0xbed0f2ff, "--flame-type");
        assert_is(p.flame_fg, 0x000000ff, "--flame-fg");
        assert_is(p.bg_log_current_branch, 0xeff4fdff, "--bg-log-current-branch");
        assert_is(p.syntax.keyword, 0x0033b3ff, "--syn-keyword");
        assert_is(p.syntax.string, 0x067d17ff, "--syn-string");
        assert_is(p.syntax.type_, 0x000000ff, "--syn-type");
        assert_is(p.syntax.function_, 0x00627aff, "--syn-function");
        assert_is(p.syntax.function_call, 0x080808ff, "--syn-function-call");
        assert_is(p.syntax.shell_command, 0x0073bfff, "--syn-shell-command");
        assert_is(p.syntax.comment, 0x8c8c8cff, "--syn-comment");
        assert_is(p.syntax.doc_comment, 0x8c8c8cff, "--syn-doc-comment");
        assert_is(p.syntax.doc_comment_tag, 0x8c8c8cff, "--syn-doc-comment-tag");
        assert_is(p.syntax.doc_comment_tag_value, 0x3d3d3dff, "--syn-doc-comment-tag-value");
        assert_is(p.syntax.doc_markup, 0x8c8c8cff, "--syn-doc-markup");
        assert_is(p.syntax.docstring, 0x067d17ff, "--syn-docstring");
        assert_is(p.syntax.annotation, 0x9e880dff, "--syn-annotation");
        assert_is(p.syntax.decorator, 0x9e880dff, "--syn-decorator");
        assert_is(p.syntax.number, 0x1750ebff, "--syn-number");
        assert_is(p.syntax.punct, 0x080808ff, "--syn-punct");
        assert_is(p.syntax.variable, 0x080808ff, "--syn-variable");
        assert_is(p.syntax.global_, 0x080808ff, "--syn-global");
        assert_is(p.syntax.namespace, 0x080808ff, "--syn-namespace");
        assert_is(p.syntax.go_package, 0x526a25ff, "--syn-go-package");
        assert_is(p.syntax.go_type, 0x007083ff, "--syn-go-type");
        assert_is(p.syntax.go_call, 0x7d5d26ff, "--syn-go-call");
        assert_is(p.syntax.param, 0x080808ff, "--syn-param");
        assert_is(p.syntax.property, 0x871094ff, "--syn-property");
        assert_is(p.syntax.constant, 0x871094ff, "--syn-constant");
        assert_is(p.syntax.builtin, 0x000080ff, "--syn-builtin");
        assert_is(p.syntax.self_, 0x94558dff, "--syn-self");
        assert_is(p.syntax.keyword_arg, 0x660099ff, "--syn-keyword-arg");
        assert_is(p.syntax.predefined, 0xb200b2ff, "--syn-predefined");
        assert_is(p.syntax.escape, 0x0037a6ff, "--syn-escape");
        assert_is(p.syntax.regexp, 0x264effff, "--syn-regexp");
        assert_is(p.syntax.tag, 0x0033b3ff, "--syn-tag");
        assert_is(p.syntax.custom_tag, 0xb21dbfff, "--syn-custom-tag");
        assert_is(p.syntax.attribute, 0x174ad4ff, "--syn-attribute");
        assert_is(p.syntax.todo, 0x008ddeff, "--syn-todo");
        assert_is(p.syntax.link_, 0x006dccff, "--syn-link");
        assert_is(p.syntax.markup_heading, 0x871094ff, "--syn-markup-heading");
        assert_is(p.syntax.markup_code, 0x067d17ff, "--syn-markup-code");
        assert_is(p.syntax.invalid, 0xf50000ff, "--syn-invalid");
        assert_is(p.syntax.inline_value, 0x8c8c8cff, "--syn-inline-value");
        assert_is(p.syntax.rainbow_1, 0x9b3b6aff, "--syn-rainbow-1");
        assert_is(p.syntax.rainbow_2, 0x114d77ff, "--syn-rainbow-2");
        assert_is(p.syntax.rainbow_3, 0x9c6a2cff, "--syn-rainbow-3");
        assert_is(p.syntax.rainbow_4, 0x005910ff, "--syn-rainbow-4");
        assert_is(p.syntax.rainbow_5, 0xbc5150ff, "--syn-rainbow-5");
        assert_is(p.syntax.bracket_1, 0x0431faff, "--syn-bracket-1");
        assert_is(p.syntax.bracket_2, 0x319331ff, "--syn-bracket-2");
        assert_is(p.syntax.bracket_3, 0x7b3814ff, "--syn-bracket-3");
        assert_is(p.syntax.bracket_4, 0xa3157fff, "--syn-bracket-4");
        assert_is(p.syntax.bracket_5, 0x00737dff, "--syn-bracket-5");
        assert_is(p.syntax.python_local_variable, 0x080808ff, "--syn-python-local-variable");
        assert_is(p.syntax.python_global_variable, 0x080808ff, "--syn-python-global-variable");
        assert_is(p.syntax.python_instance_attribute, 0x080808ff, "--syn-python-instance-attribute");
        assert_is(p.syntax.python_class_attribute, 0x871094ff, "--syn-python-class-attribute");
        assert_is(p.syntax.python_constant, 0x871094ff, "--syn-python-constant");
        assert_is(p.syntax.python_property, 0x871094ff, "--syn-python-property");
        assert_is(p.syntax.python_type_parameter, 0x000000ff, "--syn-python-type-parameter");
        assert_is(p.syntax.python_parentheses, 0x080808ff, "--syn-python-parentheses");
        assert_is(p.syntax.python_brackets, 0x080808ff, "--syn-python-brackets");
        assert_is(p.syntax.python_braces, 0x080808ff, "--syn-python-braces");
        assert_is(p.syntax.python_nested_function, 0x00627aff, "--syn-python-nested-function");
        assert_is(p.syntax.python_method_call, 0x080808ff, "--syn-python-method-call");
        assert_is(p.syntax.python_annotation, 0x000000ff, "--syn-python-annotation");
        assert_is(p.syntax.python_format, 0x0037a6ff, "--syn-python-format");
        assert_is(p.syntax.python_builtin, 0x000080ff, "--syn-python-builtin");
        assert_is(p.syntax.python_predefined_definition, 0xb200b2ff, "--syn-python-predefined-definition");
        assert_is(p.syntax.python_predefined_usage, 0xb200b2ff, "--syn-python-predefined-usage");
        assert_is(p.syntax.python_fstring, 0x067d17ff, "--syn-python-fstring");
        assert_is(p.syntax.python_bytes, 0x067d17ff, "--syn-python-bytes");
        assert_is(p.syntax.python_docstring_tag, 0x8c8c8cff, "--syn-python-docstring-tag");
        assert_is(p.syntax.python_docstring_keyword, 0x3d3d3dff, "--syn-python-docstring-keyword");
        assert_is(p.syntax.php_variable, 0x871094ff, "--syn-php-variable");
        assert_is(p.syntax.php_function_call, 0x00627aff, "--syn-php-function-call");
        assert_is(p.bg_matched_tag, 0xc9ececff, "--bg-matched-tag");
        assert_is(p.fg_fold_marker, 0x8b8e94ff, "--fg-fold-marker");
        assert_is(p.fg_whitespace, 0xb5b7bdff, "--fg-whitespace");
        assert_is(p.border_right_margin, 0xebecf0ff, "--border-right-margin");
        assert_is(p.wave_typo, 0x3d9950ff, "--wave-typo");
        assert_is(p.bg_identifier_under_caret_write, 0xfce8f4ff, "--bg-identifier-under-caret-write");
        assert_is(p.bg_inlay, 0x00000012, "--bg-inlay");
        assert_is(p.fg_weak_warning, 0xa8adbdff, "--fg-weak-warning");
        assert_is(p.shadow_popup, 0x0000001f, "--shadow-popup");
        assert_is(p.chart_series, 0xd9686aff, "--chart-series");
        assert_is(p.diff_modified, 0xc2d8f2ff, "--diff-modified");
        assert_is(p.diff_inserted, 0xbee6beff, "--diff-inserted");
        assert_is(p.diff_deleted, 0xd6d6d6ff, "--diff-deleted");
        assert_is(p.diff_modified_stripe, 0xb6d2f2ff, "--diff-modified-stripe");
        assert_is(p.diff_inserted_stripe, 0xaadeaaff, "--diff-inserted-stripe");
        assert_is(p.diff_deleted_stripe, 0xc8c8c8ff, "--diff-deleted-stripe");
        assert_is(p.diff_conflict_stripe, 0xffc8bdff, "--diff-conflict-stripe");
        assert_is(p.diff_separator_wave, 0x73767cff, "--diff-separator-wave");
        assert_is(p.bg_feedback_info, 0xf7f8ffff, "--bg-feedback-info");
        assert_is(p.border_feedback_info, 0xbdd3ffff, "--border-feedback-info");
        assert_is(p.bg_feedback_error, 0xfff6f5ff, "--bg-feedback-error");
        assert_is(p.border_feedback_error, 0xffc4c5ff, "--border-feedback-error");
        assert_is(p.bg_feedback_warning, 0xfff6e9ff, "--bg-feedback-warning");
        assert_is(p.border_feedback_warning, 0xf4cd9aff, "--border-feedback-warning");
        assert_is(p.bg_feedback_success, 0xf5faf3ff, "--bg-feedback-success");
        assert_is(p.border_feedback_success, 0xbbdbc2ff, "--border-feedback-success");
        assert_is(p.bg_list_match, 0xfee6b1ff, "--bg-list-match");
        assert_is(p.fg_list_match, 0x000000ff, "--fg-list-match");
        assert_is(p.bg_popup_advertiser, 0xf7f8f9ff, "--bg-popup-advertiser");
        assert_is(p.bg_stripe, 0xe9eaeeff, "--bg-stripe");
        assert_is(p.bg_stripe_selected_active, 0x3871e1ff, "--bg-stripe-selected-active");
        assert_is(p.fg_stripe_selected_active, 0xffffffff, "--fg-stripe-selected-active");
        assert_is(p.ansi_black, 0x000000ff, "--ansi-black");
        assert_is(p.ansi_red, 0xe5372aff, "--ansi-red");
        assert_is(p.ansi_green, 0x367a29ff, "--ansi-green");
        assert_is(p.ansi_yellow, 0xad8d2bff, "--ansi-yellow");
        assert_is(p.ansi_blue, 0x3866d1ff, "--ansi-blue");
        assert_is(p.ansi_magenta, 0xa33caeff, "--ansi-magenta");
        assert_is(p.ansi_cyan, 0x3c8b8dff, "--ansi-cyan");
        assert_is(p.ansi_white, 0x8b8e94ff, "--ansi-white");
        assert_is(p.ansi_bright_black, 0x73767cff, "--ansi-bright-black");
        assert_is(p.ansi_bright_red, 0xf05046ff, "--ansi-bright-red");
        assert_is(p.ansi_bright_green, 0x2e9b3fff, "--ansi-bright-green");
        assert_is(p.ansi_bright_yellow, 0xb58e00ff, "--ansi-bright-yellow");
        assert_is(p.ansi_bright_blue, 0x3d82f0ff, "--ansi-bright-blue");
        assert_is(p.ansi_bright_magenta, 0xc04bcfff, "--ansi-bright-magenta");
        assert_is(p.ansi_bright_cyan, 0x1b9ea3ff, "--ansi-bright-cyan");
        assert_is(p.ansi_bright_white, 0x5f6269ff, "--ansi-bright-white");
        assert_is(p.terminal_ansi_black, 0x000000ff, "--terminal-ansi-black");
        assert_is(p.terminal_ansi_red, 0xc93645ff, "--terminal-ansi-red");
        assert_is(p.terminal_ansi_green, 0x357d1fff, "--terminal-ansi-green");
        assert_is(p.terminal_ansi_yellow, 0xb2a400ff, "--terminal-ansi-yellow");
        assert_is(p.terminal_ansi_blue, 0x225cd6ff, "--terminal-ansi-blue");
        assert_is(p.terminal_ansi_magenta, 0x6e32e5ff, "--terminal-ansi-magenta");
        assert_is(p.terminal_ansi_cyan, 0x007a80ff, "--terminal-ansi-cyan");
        assert_is(p.terminal_ansi_white, 0xbec0c5ff, "--terminal-ansi-white");
        assert_is(p.terminal_ansi_bright_black, 0x6c707eff, "--terminal-ansi-bright-black");
        assert_is(p.terminal_ansi_bright_red, 0xff5462ff, "--terminal-ansi-bright-red");
        assert_is(p.terminal_ansi_bright_green, 0x3dcc3dff, "--terminal-ansi-bright-green");
        assert_is(p.terminal_ansi_bright_yellow, 0xd4bb00ff, "--terminal-ansi-bright-yellow");
        assert_is(p.terminal_ansi_bright_blue, 0x009dffff, "--terminal-ansi-bright-blue");
        assert_is(p.terminal_ansi_bright_magenta, 0xd659ffff, "--terminal-ansi-bright-magenta");
        assert_is(p.terminal_ansi_bright_cyan, 0x31c4b3ff, "--terminal-ansi-bright-cyan");
        assert_is(p.terminal_ansi_bright_white, 0xd2d4d9ff, "--terminal-ansi-bright-white");
    }

    /// Every `Palette` token, expanded from the shared table.
    #[test]
    fn dark_hc_matches_tokens_css() {
        let p = Palette::dark_hc();
        assert_is(p.bg_app, 0x000000ff, "--bg-app");
        assert_is(p.bg_elev, 0x0e0f11ff, "--bg-elev");
        assert_is(p.bg_popup, 0x111214ff, "--bg-popup");
        assert_is(p.fg, 0xe3e4e8ff, "--fg");
        assert_is(p.fg_subtle, 0x9fa2a9ff, "--fg-subtle");
        assert_is(p.accent, 0x8fb3ffff, "--accent");
        assert_is(p.bg_floating_toolbar, 0x1a1b1eff, "--bg-floating-toolbar");
        assert_is(p.bg_hover, 0x1c1e22ff, "--bg-hover");
        assert_is(p.bg_selected, 0x1f3a73ff, "--bg-selected");
        assert_is(p.bg_selected_strong, 0x2a4b8fff, "--bg-selected-strong");
        assert_is(p.bg_current_line, 0x131418ff, "--bg-current-line");
        assert_is(p.bg_debug_line, 0x1b2c52ff, "--bg-debug-line");
        assert_is(p.bg_breakpoint_line, 0x4d1f28ff, "--bg-breakpoint-line");
        assert_is(p.bg_backdrop, 0x1a1b1eff, "--bg-backdrop");
        assert_is(p.bg_input, 0x000000ff, "--bg-input");
        assert_is(p.bg_frame, 0x1a1b1eff, "--bg-frame");
        assert_is(p.bg_island, 0x000000ff, "--bg-island");
        assert_is(p.bg_editor, 0x000000ff, "--bg-editor");
        assert_is(p.bg_scrim, 0x00000099, "--bg-scrim");
        assert_is(p.border, 0x45474dff, "--border");
        assert_is(p.border_popup, 0x55585fff, "--border-popup");
        assert_is(p.border_strong, 0x6f737aff, "--border-strong");
        assert_is(p.border_window, 0x6f737aff, "--border-window");
        assert_is(p.control_off, 0x8b8e94ff, "--control-off");
        assert_is(p.border_gutter, 0x45474dff, "--border-gutter");
        assert_is(p.border_indent_guide, 0x45474dff, "--border-indent-guide");
        assert_is(p.border_indent_guide_active, 0x8b8e95ff, "--border-indent-guide-active");
        assert_is(p.border_editor_tabs, 0x45474dff, "--border-editor-tabs");
        assert_is(p.fg_strong, 0xffffffff, "--fg-strong");
        assert_is(p.fg_emphasis, 0xf1f2f4ff, "--fg-emphasis");
        assert_is(p.fg_secondary, 0xccced3ff, "--fg-secondary");
        assert_is(p.fg_muted, 0xb6b8beff, "--fg-muted");
        assert_is(p.fg_faint, 0x8b8e95ff, "--fg-faint");
        assert_is(p.fg_gutter, 0x8b8e95ff, "--fg-gutter");
        assert_is(p.fg_icon, 0xe3e4e8ff, "--fg-icon");
        assert_is(p.fg_editor, 0xe3e4e8ff, "--fg-editor");
        assert_is(p.fg_tooltip, 0xffffffff, "--fg-tooltip");
        assert_is(p.fg_on_accent, 0x000000ff, "--fg-on-accent");
        assert_is(p.caret, 0xffffffff, "--caret");
        assert_is(p.fg_line_number, 0x8b8e95ff, "--fg-line-number");
        assert_is(p.fg_line_number_current, 0xe3e4e8ff, "--fg-line-number-current");
        assert_is(p.fg_inlay, 0xccced3ff, "--fg-inlay");
        assert_is(p.accent_hover, 0x9fbeffff, "--accent-hover");
        assert_is(p.accent_soft, 0x8fb3ff29, "--accent-soft");
        assert_is(p.link, 0xa7c5ffff, "--link");
        assert_is(p.link_hover, 0xd0dffeff, "--link-hover");
        assert_is(p.focus_ring, 0x8fb3ffff, "--focus-ring");
        assert_is(p.focus_ring_soft, 0x5a86c2ff, "--focus-ring-soft");
        assert_is(p.danger, 0xff9b9fff, "--danger");
        assert_is(p.warning, 0xf2c55cff, "--warning");
        assert_is(p.success, 0x8ec39dff, "--success");
        assert_is(p.info, 0x92b7ffff, "--info");
        assert_is(p.db_connected, 0x5cf05cff, "--db-connected");
        assert_is(p.db_connected_ring, 0x2b7a2bff, "--db-connected-ring");
        assert_is(p.vcs_modified, 0x92c3ffff, "--vcs-modified");
        assert_is(p.vcs_added, 0x8ed694ff, "--vcs-added");
        assert_is(p.vcs_deleted, 0xa5a8aeff, "--vcs-deleted");
        assert_is(p.vcs_untracked, 0xffaaa5ff, "--vcs-untracked");
        assert_is(p.vcs_ignored, 0xe5b48cff, "--vcs-ignored");
        assert_is(p.vcs_conflict, 0xff8f8aff, "--vcs-conflict");
        assert_is(p.gutter_modified, 0x6e95e8ff, "--gutter-modified");
        assert_is(p.gutter_added, 0x6fb875ff, "--gutter-added");
        assert_is(p.gutter_deleted, 0xa5a8aeff, "--gutter-deleted");
        assert_is(p.bg_editor_selection, 0x2a5bb8ff, "--bg-editor-selection");
        assert_is(p.bg_editor_selection_inactive, 0x1f3f7aff, "--bg-editor-selection-inactive");
        assert_is(p.bg_text_search_result, 0x146a7dff, "--bg-text-search-result");
        assert_is(p.bg_text_search_result_current, 0x1d8aa3ff, "--bg-text-search-result-current");
        assert_is(p.bg_search_result, 0x006112ff, "--bg-search-result");
        assert_is(p.bg_matched_brace, 0x55585fff, "--bg-matched-brace");
        assert_is(p.bg_fold_placeholder, 0x33353bff, "--bg-fold-placeholder");
        assert_is(p.fg_fold_placeholder, 0xccced3ff, "--fg-fold-placeholder");
        assert_is(p.wave_error, 0xff6b78ff, "--wave-error");
        assert_is(p.wave_warning, 0xffd36bff, "--wave-warning");
        assert_is(p.fg_deprecated, 0xb6b8beff, "--fg-deprecated");
        assert_is(p.fg_unused, 0x8b8e95ff, "--fg-unused");
        assert_is(p.bg_identifier_under_caret, 0x3f4a44ff, "--bg-identifier-under-caret");
        assert_is(p.scrollbar_thumb, 0xffffff4d, "--scrollbar-thumb");
        assert_is(p.scrollbar_thumb_hover, 0xffffff80, "--scrollbar-thumb-hover");
        assert_is(p.bg_search_match, 0xe5bf5cff, "--bg-search-match");
        assert_is(p.bg_search_match_current, 0xffd36bff, "--bg-search-match-current");
        assert_is(p.fg_search_match, 0x000000ff, "--fg-search-match");
        assert_is(p.bg_editor_inline, 0x1a1b1eff, "--bg-editor-inline");
        assert_is(p.bg_editor_banner, 0x1b2c52ff, "--bg-editor-banner");
        assert_is(p.fg_completion_match, 0x8fb3ffff, "--fg-completion-match");
        assert_is(p.fg_bulb, 0xffd36bff, "--fg-bulb");
        assert_is(p.bg_button, 0x00000000, "--bg-button");
        assert_is(p.border_button, 0x8b8e95ff, "--border-button");
        assert_is(p.bg_button_primary, 0x8fb3ffff, "--bg-button-primary");
        assert_is(p.fg_button_primary, 0x000000ff, "--fg-button-primary");
        assert_is(p.bg_control, 0x1c1e22ff, "--bg-control");
        assert_is(p.bg_control_hover, 0x26292eff, "--bg-control-hover");
        assert_is(p.bg_active, 0x30343cff, "--bg-active");
        assert_is(p.bg_toggle_on, 0x4e9d6cff, "--bg-toggle-on");
        assert_is(p.fg_toggle_on, 0xffffffff, "--fg-toggle-on");
        assert_is(p.bg_toggle_off, 0x000000ff, "--bg-toggle-off");
        assert_is(p.fg_toggle_off, 0xb6b8beff, "--fg-toggle-off");
        assert_is(p.border_toggle, 0x8b8e95ff, "--border-toggle");
        assert_is(p.bg_toggle_knob, 0xb6b8beff, "--bg-toggle-knob");
        assert_is(p.border_checkbox, 0x8b8e95ff, "--border-checkbox");
        assert_is(p.bg_field, 0x000000ff, "--bg-field");
        assert_is(p.bg_checkbox, 0x000000ff, "--bg-checkbox");
        assert_is(p.bg_counter, 0xb6b8beff, "--bg-counter");
        assert_is(p.fg_counter, 0x000000ff, "--fg-counter");
        assert_is(p.bg_progress_track, 0x55585fff, "--bg-progress-track");
        assert_is(p.bg_tooltip, 0x24262bff, "--bg-tooltip");
        assert_is(p.border_tooltip, 0x6f737aff, "--border-tooltip");
        assert_is(p.bg_tree_selected, 0x1f3a73ff, "--bg-tree-selected");
        assert_is(p.bg_tree_selected_inactive, 0x33353bff, "--bg-tree-selected-inactive");
        assert_is(p.bg_tree_hover, 0xffffff1a, "--bg-tree-hover");
        assert_is(p.bg_tab_selected, 0x1f3a73ff, "--bg-tab-selected");
        assert_is(p.border_tab_selected, 0x8fb3ffff, "--border-tab-selected");
        assert_is(p.bg_tab_selected_inactive, 0x26282cff, "--bg-tab-selected-inactive");
        assert_is(p.border_tab_selected_inactive, 0x6f737aff, "--border-tab-selected-inactive");
        assert_is(p.bg_tab_hover, 0xffffff24, "--bg-tab-hover");
        assert_is(p.bg_stripe_hover, 0xffffff24, "--bg-stripe-hover");
        assert_is(p.bg_stripe_selected, 0xffffff38, "--bg-stripe-selected");
        assert_is(p.fg_stripe_label, 0xccced3ff, "--fg-stripe-label");
        assert_is(p.bg_toolbar_hover, 0xffffff24, "--bg-toolbar-hover");
        assert_is(p.bg_toolbar_pressed, 0xffffff38, "--bg-toolbar-pressed");
        assert_is(p.bg_toolbar_selected, 0x2a4b8fff, "--bg-toolbar-selected");
        assert_is(p.bg_toolbar_selected_hover, 0x3560b0ff, "--bg-toolbar-selected-hover");
        assert_is(p.bg_dialog, 0x0e0f11ff, "--bg-dialog");
        assert_is(p.bg_popup_inline, 0x1a1b1eff, "--bg-popup-inline");
        assert_is(p.flame_1, 0x756133ff, "--flame-1");
        assert_is(p.flame_2, 0x574929ff, "--flame-2");
        assert_is(p.flame_3, 0x654144ff, "--flame-3");
        assert_is(p.flame_4, 0x4d3336ff, "--flame-4");
        assert_is(p.flame_match, 0x5b71a0ff, "--flame-match");
        assert_is(p.flame_type, 0x354058ff, "--flame-type");
        assert_is(p.flame_fg, 0xffffffff, "--flame-fg");
        assert_is(p.bg_log_current_branch, 0x0b0e14ff, "--bg-log-current-branch");
        assert_is(p.syntax.keyword, 0xe8a885ff, "--syn-keyword");
        assert_is(p.syntax.string, 0x8ccc94ff, "--syn-string");
        assert_is(p.syntax.type_, 0xe3e4e8ff, "--syn-type");
        assert_is(p.syntax.function_, 0x7cc0ffff, "--syn-function");
        assert_is(p.syntax.function_call, 0xe3e4e8ff, "--syn-function-call");
        assert_is(p.syntax.shell_command, 0xc57633ff, "--syn-shell-command");
        assert_is(p.syntax.comment, 0xa5a9b0ff, "--syn-comment");
        assert_is(p.syntax.doc_comment, 0x8fb89cff, "--syn-doc-comment");
        assert_is(p.syntax.doc_comment_tag, 0x8fcca3ff, "--syn-doc-comment-tag");
        assert_is(p.syntax.doc_comment_tag_value, 0xd2d4d9ff, "--syn-doc-comment-tag-value");
        assert_is(p.syntax.doc_markup, 0x90c9a3ff, "--syn-doc-markup");
        assert_is(p.syntax.docstring, 0x8fb89cff, "--syn-docstring");
        assert_is(p.syntax.annotation, 0xd6d17aff, "--syn-annotation");
        assert_is(p.syntax.decorator, 0xd6d17aff, "--syn-decorator");
        assert_is(p.syntax.number, 0x4fd0dcff, "--syn-number");
        assert_is(p.syntax.punct, 0xe3e4e8ff, "--syn-punct");
        assert_is(p.syntax.variable, 0xe3e4e8ff, "--syn-variable");
        assert_is(p.syntax.global_, 0xe3e4e8ff, "--syn-global");
        assert_is(p.syntax.namespace, 0xe3e4e8ff, "--syn-namespace");
        assert_is(p.syntax.go_package, 0xc7db96ff, "--syn-go-package");
        assert_is(p.syntax.go_type, 0x6ddef3ff, "--syn-go-type");
        assert_is(p.syntax.go_call, 0xebbe83ff, "--syn-go-call");
        assert_is(p.syntax.param, 0xe3e4e8ff, "--syn-param");
        assert_is(p.syntax.property, 0xe0a0d6ff, "--syn-property");
        assert_is(p.syntax.constant, 0xe0a0d6ff, "--syn-constant");
        assert_is(p.syntax.builtin, 0xb0b0f0ff, "--syn-builtin");
        assert_is(p.syntax.self_, 0xd08ac8ff, "--syn-self");
        assert_is(p.syntax.keyword_arg, 0xe0805cff, "--syn-keyword-arg");
        assert_is(p.syntax.predefined, 0xf080f0ff, "--syn-predefined");
        assert_is(p.syntax.escape, 0xe8a885ff, "--syn-escape");
        assert_is(p.syntax.regexp, 0x6ad8e6ff, "--syn-regexp");
        assert_is(p.syntax.tag, 0xecd39aff, "--syn-tag");
        assert_is(p.syntax.custom_tag, 0x4fe0c8ff, "--syn-custom-tag");
        assert_is(p.syntax.attribute, 0xe3e4e8ff, "--syn-attribute");
        assert_is(p.syntax.todo, 0xaad35aff, "--syn-todo");
        assert_is(p.syntax.link_, 0x8fb3ffff, "--syn-link");
        assert_is(p.syntax.markup_heading, 0xe8a885ff, "--syn-markup-heading");
        assert_is(p.syntax.markup_code, 0x8ccc94ff, "--syn-markup-code");
        assert_is(p.syntax.invalid, 0xff8a95ff, "--syn-invalid");
        assert_is(p.syntax.inline_value, 0xa5a8aeff, "--syn-inline-value");
        assert_is(p.syntax.rainbow_1, 0x8fd0deff, "--syn-rainbow-1");
        assert_is(p.syntax.rainbow_2, 0xf0b88aff, "--syn-rainbow-2");
        assert_is(p.syntax.rainbow_3, 0xbedc8aff, "--syn-rainbow-3");
        assert_is(p.syntax.rainbow_4, 0xe8a8e4ff, "--syn-rainbow-4");
        assert_is(p.syntax.rainbow_5, 0xb0bcffff, "--syn-rainbow-5");
        assert_is(p.syntax.bracket_1, 0xffd700ff, "--syn-bracket-1");
        assert_is(p.syntax.bracket_2, 0xee90eeff, "--syn-bracket-2");
        assert_is(p.syntax.bracket_3, 0x87cefaff, "--syn-bracket-3");
        assert_is(p.syntax.bracket_4, 0x8fef8fff, "--syn-bracket-4");
        assert_is(p.syntax.bracket_5, 0xffa07aff, "--syn-bracket-5");
        assert_is(p.syntax.python_local_variable, 0xe3e4e8ff, "--syn-python-local-variable");
        assert_is(p.syntax.python_global_variable, 0xe3e4e8ff, "--syn-python-global-variable");
        assert_is(p.syntax.python_instance_attribute, 0xe3e4e8ff, "--syn-python-instance-attribute");
        assert_is(p.syntax.python_class_attribute, 0xe0a0d6ff, "--syn-python-class-attribute");
        assert_is(p.syntax.python_constant, 0xe0a0d6ff, "--syn-python-constant");
        assert_is(p.syntax.python_property, 0xe0a0d6ff, "--syn-python-property");
        assert_is(p.syntax.python_type_parameter, 0xe3e4e8ff, "--syn-python-type-parameter");
        assert_is(p.syntax.python_parentheses, 0xe3e4e8ff, "--syn-python-parentheses");
        assert_is(p.syntax.python_brackets, 0xe3e4e8ff, "--syn-python-brackets");
        assert_is(p.syntax.python_braces, 0xe3e4e8ff, "--syn-python-braces");
        assert_is(p.syntax.python_nested_function, 0x7cc0ffff, "--syn-python-nested-function");
        assert_is(p.syntax.python_method_call, 0xe3e4e8ff, "--syn-python-method-call");
        assert_is(p.syntax.python_annotation, 0xe3e4e8ff, "--syn-python-annotation");
        assert_is(p.syntax.python_format, 0xe8a885ff, "--syn-python-format");
        assert_is(p.syntax.python_builtin, 0xb0b0f0ff, "--syn-python-builtin");
        assert_is(p.syntax.python_predefined_definition, 0xf080f0ff, "--syn-python-predefined-definition");
        assert_is(p.syntax.python_predefined_usage, 0xf080f0ff, "--syn-python-predefined-usage");
        assert_is(p.syntax.python_fstring, 0x8ccc94ff, "--syn-python-fstring");
        assert_is(p.syntax.python_bytes, 0x8ccc94ff, "--syn-python-bytes");
        assert_is(p.syntax.python_docstring_tag, 0x8fcca3ff, "--syn-python-docstring-tag");
        assert_is(p.syntax.python_docstring_keyword, 0xd2d4d9ff, "--syn-python-docstring-keyword");
        assert_is(p.syntax.php_variable, 0xe0a0d6ff, "--syn-php-variable");
        assert_is(p.syntax.php_function_call, 0x7cc0ffff, "--syn-php-function-call");
        assert_is(p.bg_matched_tag, 0x45474dff, "--bg-matched-tag");
        assert_is(p.fg_fold_marker, 0x9fa2a9ff, "--fg-fold-marker");
        assert_is(p.fg_whitespace, 0x8b8e95ff, "--fg-whitespace");
        assert_is(p.border_right_margin, 0x45474dff, "--border-right-margin");
        assert_is(p.wave_typo, 0x6cbb7dff, "--wave-typo");
        assert_is(p.bg_identifier_under_caret_write, 0x553840ff, "--bg-identifier-under-caret-write");
        assert_is(p.bg_inlay, 0x33353bff, "--bg-inlay");
        assert_is(p.fg_weak_warning, 0x9fa2a9ff, "--fg-weak-warning");
        // --shadow-popup is not redefined in the high-contrast block; the dark
        // value (tokens.css:388) applies.
        assert_is(p.shadow_popup, 0x00000073, "--shadow-popup");
        assert_is(p.chart_series, 0xff9b9fff, "--chart-series");
        assert_is(p.diff_modified, 0x000099ff, "--diff-modified");
        assert_is(p.diff_inserted, 0x00400fff, "--diff-inserted");
        assert_is(p.diff_deleted, 0x4d2e08ff, "--diff-deleted");
        assert_is(p.diff_modified_stripe, 0x1aabffff, "--diff-modified-stripe");
        assert_is(p.diff_inserted_stripe, 0x009924ff, "--diff-inserted-stripe");
        assert_is(p.diff_deleted_stripe, 0xa66a32ff, "--diff-deleted-stripe");
        assert_is(p.diff_conflict_stripe, 0xff0d25ff, "--diff-conflict-stripe");
        assert_is(p.diff_separator_wave, 0x9fa2a9ff, "--diff-separator-wave");
        assert_is(p.bg_feedback_info, 0x1b2c52ff, "--bg-feedback-info");
        assert_is(p.border_feedback_info, 0x4a6fb8ff, "--border-feedback-info");
        assert_is(p.bg_feedback_error, 0x4d1f24ff, "--bg-feedback-error");
        assert_is(p.border_feedback_error, 0xa0464eff, "--border-feedback-error");
        assert_is(p.bg_feedback_warning, 0x3d2c17ff, "--bg-feedback-warning");
        assert_is(p.border_feedback_warning, 0x8c6227ff, "--border-feedback-warning");
        assert_is(p.bg_feedback_success, 0x1a3323ff, "--bg-feedback-success");
        assert_is(p.border_feedback_success, 0x3d7a52ff, "--border-feedback-success");
        assert_is(p.bg_list_match, 0xe5bf5cff, "--bg-list-match");
        assert_is(p.fg_list_match, 0x000000ff, "--fg-list-match");
        assert_is(p.bg_popup_advertiser, 0x1a1b1eff, "--bg-popup-advertiser");
        assert_is(p.bg_stripe, 0x1a1b1eff, "--bg-stripe");
        assert_is(p.bg_stripe_selected_active, 0x3871e1ff, "--bg-stripe-selected-active");
        assert_is(p.fg_stripe_selected_active, 0x000000ff, "--fg-stripe-selected-active");
        assert_is(p.ansi_black, 0x000000ff, "--ansi-black");
        assert_is(p.ansi_red, 0xff6b68ff, "--ansi-red");
        assert_is(p.ansi_green, 0x7ac74fff, "--ansi-green");
        assert_is(p.ansi_yellow, 0xe5c33fff, "--ansi-yellow");
        assert_is(p.ansi_blue, 0x5aaaf0ff, "--ansi-blue");
        assert_is(p.ansi_magenta, 0xc79be0ff, "--ansi-magenta");
        assert_is(p.ansi_cyan, 0x2fc7c7ff, "--ansi-cyan");
        assert_is(p.ansi_white, 0xb6b8beff, "--ansi-white");
        assert_is(p.ansi_bright_black, 0x8b8e95ff, "--ansi-bright-black");
        assert_is(p.ansi_bright_red, 0xff8080ff, "--ansi-bright-red");
        assert_is(p.ansi_bright_green, 0x7ae04aff, "--ansi-bright-green");
        assert_is(p.ansi_bright_yellow, 0xffd84dff, "--ansi-bright-yellow");
        assert_is(p.ansi_bright_blue, 0x6cc8ffff, "--ansi-bright-blue");
        assert_is(p.ansi_bright_magenta, 0xff9cffff, "--ansi-bright-magenta");
        assert_is(p.ansi_bright_cyan, 0x4ff0f0ff, "--ansi-bright-cyan");
        assert_is(p.ansi_bright_white, 0xffffffff, "--ansi-bright-white");
        // --terminal-ansi-* are var(--ansi-*) in the high-contrast block.
        assert_is(p.terminal_ansi_black, 0x000000ff, "--terminal-ansi-black");
        assert_is(p.terminal_ansi_red, 0xff6b68ff, "--terminal-ansi-red");
        assert_is(p.terminal_ansi_green, 0x7ac74fff, "--terminal-ansi-green");
        assert_is(p.terminal_ansi_yellow, 0xe5c33fff, "--terminal-ansi-yellow");
        assert_is(p.terminal_ansi_blue, 0x5aaaf0ff, "--terminal-ansi-blue");
        assert_is(p.terminal_ansi_magenta, 0xc79be0ff, "--terminal-ansi-magenta");
        assert_is(p.terminal_ansi_cyan, 0x2fc7c7ff, "--terminal-ansi-cyan");
        assert_is(p.terminal_ansi_white, 0xb6b8beff, "--terminal-ansi-white");
        assert_is(p.terminal_ansi_bright_black, 0x8b8e95ff, "--terminal-ansi-bright-black");
        assert_is(p.terminal_ansi_bright_red, 0xff8080ff, "--terminal-ansi-bright-red");
        assert_is(p.terminal_ansi_bright_green, 0x7ae04aff, "--terminal-ansi-bright-green");
        assert_is(p.terminal_ansi_bright_yellow, 0xffd84dff, "--terminal-ansi-bright-yellow");
        assert_is(p.terminal_ansi_bright_blue, 0x6cc8ffff, "--terminal-ansi-bright-blue");
        assert_is(p.terminal_ansi_bright_magenta, 0xff9cffff, "--terminal-ansi-bright-magenta");
        assert_is(p.terminal_ansi_bright_cyan, 0x4ff0f0ff, "--terminal-ansi-bright-cyan");
        assert_is(p.terminal_ansi_bright_white, 0xffffffff, "--terminal-ansi-bright-white");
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
    fn dark_hc_varies_from_dark() {
        let dark = Palette::dark();
        let hc = Palette::dark_hc();
        assert_ne!(dark.bg_app, hc.bg_app, "--bg-app");
        assert_ne!(dark.fg, hc.fg, "--fg");
        assert_ne!(dark.accent, hc.accent, "--accent");
    }

    #[test]
    fn density_tokens_match_tokens_css() {
        // tokens.css: --h-tab 28 (353), --h-row 24 (354), --h-statusbar 30 (356),
        // --island-radius 10 (438), --radius-control 4 (367), --fs-chrome 13 (338);
        // compact block: 24/22/24/8/3/12 (1592-1608).
        for theme in [Theme::light(), Theme::dark(), Theme::dark_hc()] {
            assert_eq!(theme.density, Density::Normal);
            let normal = theme.density_tokens();
            assert_eq!(normal.h_tab, 28.0);
            assert_eq!(normal.h_row, 24.0);
            assert_eq!(normal.h_statusbar, 30.0);
            assert_eq!(normal.island_radius, 10.0);
            assert_eq!(normal.radius_control, 4.0);
            assert_eq!(normal.fs_chrome, 13.0);
            let compact = theme.with_density(Density::Compact).density_tokens();
            assert_eq!(compact.h_tab, 24.0);
            assert_eq!(compact.h_row, 22.0);
            assert_eq!(compact.h_statusbar, 24.0);
            assert_eq!(compact.island_radius, 8.0);
            assert_eq!(compact.radius_control, 3.0);
            assert_eq!(compact.fs_chrome, 12.0);
        }
    }

    #[test]
    fn semantic_accessors_match_design_md() {
        let light = Theme::light();
        assert_is(light.frame(), 0xe9eaeeff, "--bg-frame light");
        assert_is(light.island(), 0xffffffff, "--bg-island light");
        assert_is(light.raised_paper(), 0xf7f8f9ff, "--bg-elev light");
        assert_is(light.ink(), 0x000000ff, "--fg light");
        assert_is(light.hairline(), 0xe9eaeeff, "--border light");
        assert_is(light.control_edge(), 0xd1d3d9ff, "--border-strong light");
        assert_is(light.selection_wash(), 0xd0dffeff, "--bg-selected light");
        let dark = Theme::dark();
        assert_is(dark.frame(), 0x26282cff, "--bg-frame dark");
        assert_is(dark.island(), 0x191a1cff, "--bg-island dark");
        assert_is(dark.ink(), 0xd1d3d9ff, "--fg dark");
        assert_is(dark.hairline(), 0x26282cff, "--border dark");
    }

    #[test]
    fn accent_is_workbench_blue_in_both_modes_and_overridable() {
        assert_is(Theme::light().accent(), 0x3871e1ff, "--accent light");
        assert_is(Theme::dark().accent(), 0x3871e1ff, "--accent dark");
        // workbench/theme.ts:117-120: only a deliberate choice overrides it.
        let teal = rgba(0x24a394ff);
        let theme = Theme { accent_override: Some(teal), ..Theme::light() };
        assert_eq!(theme.accent(), teal);
    }

    #[test]
    fn resolve_mode_follows_workbench_theme_ts() {
        assert_eq!(resolve_mode("light", false), ThemeMode::Light);
        assert_eq!(resolve_mode("dark", true), ThemeMode::Dark);
        assert_eq!(resolve_mode("dark-hc", true), ThemeMode::DarkHc);
        assert_eq!(resolve_mode("system", true), ThemeMode::Light);
        assert_eq!(resolve_mode("system", false), ThemeMode::Dark);
        // Plugin ids fall back to their kind's base; the port has no plugin
        // palettes, so the light base (theme_mode_of's default) applies.
        assert_eq!(resolve_mode("plugin:acme/night", false), ThemeMode::Light);
        assert_eq!(resolve_mode("solarized-dark", true), ThemeMode::Light);
    }

    #[test]
    fn typography_and_radius_scales_match_tokens_css() {
        let t = Theme::TYPOGRAPHY;
        assert_eq!(t.fs_ui, 13.0);
        assert_eq!(t.fs_input_large, 15.0);
        assert_eq!(t.lh_code, 22.0);
        let r = Theme::RADIUS;
        assert_eq!(r.island, 10.0);
        assert_eq!(r.control, 4.0);
        assert_eq!(r.dialog, 10.0);
        let s = Theme::SPACING;
        assert_eq!(s.island_gap, 6.0);
        for v in [s.half, s.one, s.one_half, s.two, s.three, s.four] {
            assert_eq!(v % 2.0, 0.0);
        }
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
            assert!(names.contains(&expected), "radius token {expected} missing from RADII");
        }
        assert!(RADII.iter().all(|(_, v)| *v > 0.0));
    }
}
