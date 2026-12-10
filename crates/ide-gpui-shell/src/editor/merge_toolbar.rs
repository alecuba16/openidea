//! The merge toolbar: the strip above the editor while the file carries
//! conflict blocks (MergeToolbar.tsx's row, reduced to the port's
//! in-place model): previous/next conflict navigation, Accept Yours /
//! Accept Theirs / Accept Both for the block at the caret (or the first
//! block when the caret sits outside every one), and the pending count.
//!
//! The paint follows the find strip's route (find_strip.rs): the kit's
//! Button would paint its own variant tokens, so the icon buttons are
//! Custom variants carrying the Islands tokens; the strip paints with
//! --bg-editor-inline and a --border-editor-tabs bottom edge like every
//! other inline strip in the pane.
//!
//! The strip is stateless (the pane owns every decision and re-parses the
//! buffer after each accept): render reads the pane's `merge_blocks`
//! summary and routes clicks straight into the pane's merge methods
//! through `cx.listener`, so there is no toolbar entity to subscribe to.

use super::merge::{ConflictBlock, MergeSummary};
use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, IconName, Sizable};
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div, px};
use ide_gpui::platform::i18n;
use ide_gpui::platform::theme::Palette;

/// Resolve Conflicts in Import Statements (mergeActions.ts:19, the
/// settings-menu row mergeMenus.ts:62): the toolbar button the pane wires
/// to merge_resolve_imports. Java only, same gate as the pane method.
pub const RESOLVE_IMPORTS_KEY: &str = "Resolve Conflicts in Import Statements";

/// The block an accept applies to (conflictsUi.ts's `blockAt` rule,
/// spelled in merge.rs's tests too): the one holding the caret, else the
/// first block, `None` when nothing remains (the pane no-ops).
pub fn target_block(blocks: &[ConflictBlock], caret: usize) -> Option<&ConflictBlock> {
    blocks.iter().find(|b| caret >= b.from && caret < b.to).or_else(|| blocks.first())
}

/// Whether the resolve-imports button renders (mergeActions.ts's
/// `enabled("resolveImportConflicts")`: the TS gates on the language
/// being Java, MergeEditor.tsx:173). `is_java` is the doc's language.
pub fn show_resolve_imports(is_java: bool) -> bool {
    is_java
}

/// The strip's paint, called from the pane's render while the merge state
/// holds blocks (the `find_strip::render_strip` shape). Every button's
/// click lands in the pane's own accept/step methods through the pane's
/// `cx.listener`.
pub fn render_toolbar(
    summary: &MergeSummary,
    theme: &IslandsTheme,
    is_java: bool,
    cx: &mut Context<crate::editor::EditorPane>,
) -> AnyElement {
    let p = &theme.palette;
    let s = IslandsTheme::SPACING;
    let ty = &IslandsTheme::TYPOGRAPHY;

    // The find strip's .iconButton tokens (find_strip.rs: idle ink
    // --fg-muted, hover --toolbar-hover); the kit Ghost would repaint the
    // accent, so the variant carries the tokens instead.
    let icon_variant = |cx: &gpui_kit::App| {
        ButtonCustomVariant::new(cx).color(p.danger.alpha(0.)).foreground(p.fg_muted).hover(p.bg_toolbar_hover)
    };

    // The status readout (MergeToolbar.tsx's statusText): single catalog
    // keys, the counts ride the {pending} templates.
    let (status_key, status_param) = summary.status_keys().key_and_param();
    let status = match &status_param {
        Some(value) => i18n::text_catalogs(cx).tx(status_key, &[("pending", value.as_str())]),
        None => i18n::text_catalogs(cx).tx(status_key, &[]),
    };

    // The three accept buttons. Titles are the TS action titles
    // (actions.tsx:1653-1671, vcs.accept* verbatim minus the caret suffix
    // the toolbar's own context makes redundant); zh has no bare "Accept
    // Both" row, the report proposes 全部接受 for it.
    let accepts = [
        ("merge-accept-yours", IconName::ArrowLeft, "Accept Yours", super::merge::Resolution::Ours),
        ("merge-accept-theirs", IconName::ArrowRight, "Accept Theirs", super::merge::Resolution::Theirs),
        ("merge-accept-both", IconName::Check, "Accept Both", super::merge::Resolution::Both),
    ];
    let accept_buttons = accepts.map(|(id, icon, key, how)| {
        let label = i18n::text_catalogs(cx).tx(key, &[]);
        Button::new(id)
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label)
            .xsmall()
            .compact()
            .custom(icon_variant(cx))
            .disabled(summary.pending == 0)
            .on_click(cx.listener(move |pane: &mut crate::editor::EditorPane, _, window, cx| {
                pane.merge_accept(how, window, cx);
            }))
    });

    let icon_buttons = [
        ("merge-prev-conflict", IconName::ArrowUp, "Previous Conflict Marker", false),
        ("merge-next-conflict", IconName::ArrowDown, "Next Conflict Marker", true),
    ];
    let nav_buttons = icon_buttons.map(|(id, icon, key, forward)| {
        let label = i18n::text_catalogs(cx).tx(key, &[]);
        Button::new(id)
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label)
            .xsmall()
            .compact()
            .custom(icon_variant(cx))
            .disabled(summary.pending == 0)
            .on_click(cx.listener(move |pane: &mut crate::editor::EditorPane, _, window, cx| {
                pane.merge_step(forward, window, cx);
            }))
    });

    div()
        .id("merge-toolbar")
        .role(Role::Toolbar)
        .aria_label(i18n::text_catalogs(cx).tx("Merge", &[]))
        .w_full()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(s.half))
        .py(px(s.one_half))
        .px(px(s.two))
        .bg(p.bg_editor_inline)
        .border_b_1()
        .border_color(p.border_editor_tabs)
        .children(nav_buttons)
        .child(separator(p))
        .children(accept_buttons)
        .child(separator(p))
        // Resolve Conflicts in Import Statements: Java files only
        // (show_resolve_imports), the wand the TS menus give it.
        .when(show_resolve_imports(is_java), |row| {
            let label = i18n::text_catalogs(cx).tx(RESOLVE_IMPORTS_KEY, &[]);
            row.child(
                Button::new("merge-resolve-imports")
                    .icon(gpui_kit::assets::IconName::Wand)
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .xsmall()
                    .compact()
                    .custom(icon_variant(cx))
                    .on_click(cx.listener(move |pane: &mut crate::editor::EditorPane, _, window, cx| {
                        pane.merge_resolve_imports(window, cx);
                    })),
            )
        })
        .child(separator(p))
        // The status readout (MergeToolbar.tsx's role=status span): a plain
        // styled div, tabular numerals, ink --fg-subtle.
        .child(
            div()
                .id("merge-status")
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .text_size(px(ty.fs_small))
                .text_color(p.fg_subtle)
                .font_features(gpui_kit::FontFeatures(std::sync::Arc::new(vec![("tnum".to_string(), 1)])))
                .child(status),
        )
        .into_any_element()
}

/// The strip's vertical hairline between button groups (the find strip's
/// `.sep`: a 1px stretch of border ink).
fn separator(p: &Palette) -> gpui_kit::Div {
    div().w(px(1.)).h(px(16.)).mx(px(2.)).bg(p.border.opacity(0.1))
}

#[cfg(test)]
mod tests {
    use super::super::merge::{Resolution, parse_conflicts};
    use super::{show_resolve_imports, target_block};

    const TWO: &str = "<<<<<<< A\none\n=======\n1\n>>>>>>> B\nmiddle\n<<<<<<< C\ntwo\n=======\n2\n>>>>>>> D\n";

    #[test]
    fn resolve_imports_button_follows_the_java_gate() {
        // The TS's supportsImportResolve (MergeEditor.tsx:173).
        assert!(show_resolve_imports(true));
        assert!(!show_resolve_imports(false));
    }

    #[test]
    fn target_block_follows_the_caret_then_falls_back_to_the_first() {
        let blocks = parse_conflicts(TWO);
        // Caret inside the second block.
        let second = TWO.find("two").unwrap();
        assert_eq!(target_block(&blocks, second).map(|b| b.ours.as_str()), Some("two\n"));
        // Caret outside every block: the first one, the rule an unaimed
        // accept uses (conflictsUi.ts resolveAtCaret refuses without a
        // block; the toolbar's accept is a button, not a caret action, so
        // it takes the first instead of dying).
        let outside = TWO.find("middle").unwrap();
        assert_eq!(target_block(&blocks, outside).map(|b| b.ours.as_str()), Some("one\n"));
        assert_eq!(target_block(&blocks, 0).map(|b| b.ours.as_str()), Some("one\n"));
        // Nothing left: no target, the pane no-ops.
        assert!(target_block(&[], 0).is_none());
    }

    #[test]
    fn resolutions_still_distinct_through_the_accept_route() {
        assert_ne!(Resolution::Ours, Resolution::Theirs);
        assert_ne!(Resolution::Ours, Resolution::Both);
        assert_ne!(Resolution::Theirs, Resolution::Both);
    }
}
