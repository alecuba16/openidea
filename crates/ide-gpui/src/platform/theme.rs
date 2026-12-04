//! Islands themes ported from `src/styles/tokens.css`. That file stays the
//! source of truth; every value here must trace back to a token. The
//! accessibility attribute groups (`data-compact`, `data-contrast-scrollbars`,
//! `data-red-green`, editor color schemes) are out of scope for this wave and
//! land when the settings surface exists. `--syn-python-docstring-tag-effect`
//! is a text style, not a color, and stays out of the palettes.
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
use gpui_kit::{App, Global, Hsla};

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
        (php_function_call, "syn-php-function-call", rgba(0x56a8f5ff), rgba(0x00627aff), rgba(0x7cc0ffff))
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
