//! Port-owned find strip, the cmd+F/cmd+R bar at the top of the editor
//! (FindBar.tsx). The kit's built-in SearchPanel reads tokens.popover
//! (gpui-component input/search.rs:359, --bg-popup) while the reference
//! paints .findContainer with --bg-editor-inline
//! (EditorArea.module.css:266-272), and colors.popover is one knob feeding
//! both that panel and the hover popovers' --bg-popup-inline, so the strip
//! here owns the paint and only borrows the kit's search engine:
//! set_search_query is the documented entry point for a custom search UI
//! (gpui-base input/editor/search.rs:165-171). open_search is never
//! called: it sets session.open, and the kit renders its own panel
//! whenever that holds (gpui-component input/overlay.rs:415-421).

use super::EditorPane;
use crate::theme::IslandsTheme;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::{Disableable as _, IconName, Selectable as _, Sizable, Size, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Focusable, KeyDownEvent, Window, div, px};

/// FindBar.tsx:591-597 counter: nothing for an empty query, "0 results"
/// with no match, else `current/total`. The engine's matcher.label()
/// (search.rs:380-387) gives the same n/m shape; the two special cases
/// are the reference's own strings.
pub(crate) fn counter_text(query: &str, current: Option<usize>, total: usize) -> String {
    if query.is_empty() {
        String::new()
    } else if total == 0 {
        "0 results".into()
    } else {
        let current = current.map(|ix| ix + 1).unwrap_or(0);
        format!("{current}/{total}")
    }
}

/// The strip's own inputs. Created lazily on the first open (a kit
/// InputState needs a window, the pane constructor has none) and kept for
/// the pane's life; the paint lives in the pane's render, this only holds
/// the two fields and the focus handoff.
pub(crate) struct FindStrip {
    search_input: Entity<InputState>,
    replace_input: Entity<InputState>,
}

impl FindStrip {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<EditorPane>) -> Entity<Self> {
        // FindBar.tsx:660-668 / :741-746: "Find" / "Replace" placeholders.
        // clean_on_escape stays off: the bar's esc closes it
        // (FindBar.tsx:543-546), it does not wipe the query.
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let replace_input = cx.new(|cx| InputState::new(window, cx).placeholder("Replace"));
        cx.new(|_| Self { search_input, replace_input })
    }

    pub(crate) fn search_input(&self) -> &Entity<InputState> {
        &self.search_input
    }

    pub(crate) fn replace_input(&self) -> &Entity<InputState> {
        &self.replace_input
    }
}

impl Focusable for FindStrip {
    fn focus_handle(&self, cx: &App) -> gpui_kit::FocusHandle {
        self.search_input.read(cx).focus_handle(cx)
    }
}

/// The strip's key reading, FindBar.tsx:539-581 onKeyDown. It sits on the
/// strip's own container, so only keys bubbling out of the two fields
/// land here; the editor subtree never passes through. The kit input
/// already consumed its own actions (single-line Enter propagates,
/// Escape propagates without clean_on_escape), so the raw bubble is what
/// arrives.
pub(crate) fn on_strip_key(
    pane: &mut EditorPane,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<EditorPane>,
) {
    let k = &event.keystroke;
    if k.key == "escape" {
        // FindBar.tsx:543-546: esc closes the bar, highlights go with it.
        pane.close_doc_search(window, cx);
        cx.stop_propagation();
    } else if k.key == "enter" {
        if k.modifiers.platform {
            // FindBar.tsx:556: a secondary enter in the replace field
            // replaces all; the find field has no such variant.
            if pane.replace_field_focused(window, cx) {
                let replacement = pane.replacement(cx);
                pane.replace_matches(&replacement, true, window, cx);
                cx.stop_propagation();
            }
        } else if pane.replace_field_focused(window, cx) {
            // FindBar.tsx:554-556: enter in the replace field replaces the
            // current match and moves on.
            let replacement = pane.replacement(cx);
            pane.replace_matches(&replacement, false, window, cx);
            cx.stop_propagation();
        } else {
            // FindBar.tsx:552-560: enter next, shift+enter previous.
            pane.step_match(!k.modifiers.shift, cx);
            cx.stop_propagation();
        }
    } else if k.key == "tab" && !k.modifiers.shift && pane.replace_mode(cx) {
        // FindBar.tsx:577-579: tab from the find field moves to the
        // replace field when the second row shows.
        pane.focus_replace_field(window, cx);
        cx.stop_propagation();
    }
}

/// The strip's paint, called from the pane's render while the find
/// session is open. EditorArea.module.css:266-272: background
/// --bg-editor-inline, border-bottom 1px --border-editor-tabs, no top
/// border; the grid paddings are --space-1-5 block / --space-2 inline
/// (:273-278).
pub(crate) fn render_strip(
    pane: &EditorPane,
    theme: &IslandsTheme,
    strip: &Entity<FindStrip>,
    window: &Window,
    cx: &Context<EditorPane>,
) -> impl IntoElement {
    let (query, replace_mode, case_insensitive, matches, current) = pane.find_snapshot(cx);
    let p = &theme.palette;
    let s = IslandsTheme::SPACING;
    let ty = &IslandsTheme::TYPOGRAPHY;

    let strip_data = strip.read(cx);
    let search_input = strip_data.search_input().clone();
    let replace_input = strip_data.replace_input().clone();
    let search_focused = search_input.read(cx).focus_handle(cx).contains_focused(window, cx);
    let replace_focused = replace_input.read(cx).focus_handle(cx).contains_focused(window, cx);

    // Input.module.css .framed (:23-34) + .searchField (:52-58): the pill
    // is a wrapper div owning the paint, the input inside is bare. Kit
    // Input's .h() is multi-line only (input.rs:439-443), its single-line
    // height comes from with_size, and its appearance(false) paint is
    // input_background() (theme/mod.rs:514-520, a transparent mix in
    // dark), so the wrapper owns bg/border/radius/height and the input
    // owns nothing but the text.
    let field = |input: Entity<InputState>,
                 aria: &'static str,
                 focused: bool,
                 toggle: Option<Button>| {
        div()
            .id(aria)
            .h(px(28.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(s.half))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(px(IslandsTheme::RADIUS.control))
            .bg(p.bg_field.hsla())
            .border_1()
            .border_color(if focused { p.focus_ring.hsla() } else { p.border_button.hsla() })
            // .framed:focus, Input.module.css:29-33: --focus-ring.
            .when(focused, |el| el.focus_ring_style(window, cx))
            .child(
                Input::new(&input)
                    .aria_label(aria)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .with_size(Size::Small)
                    .pl_0()
                    .pr_0()
                    .flex_1()
                    .min_w_0(),
            )
            .children(toggle)
    };

    // FindBar.tsx:676-703: the toggles live INSIDE the search field
    // (toggles prop on SearchField), after the input, gap --space-0-5.
    // The reference ships three (case, word, regex); the engine is a
    // literal AhoCorasick (search.rs:352-356), wholeWord and regex cannot
    // be honored, so those two stay out rather than painting dead ones.
    // Case is real through set_search_query's case_insensitive.
    let case_pressed = !case_insensitive;
    let case_toggle = Button::new("find-case")
        .icon(IconName::CaseSensitive)
        .accessibility_label("Match Case")
        .tooltip("Match Case")
        .xsmall()
        .compact()
        .ghost()
        .selected(case_pressed)
        .toggled(case_pressed)
        .on_click(cx.listener(move |pane, _, _, cx| {
            pane.toggle_case_sensitivity(cx);
        }));

    // FindBar.tsx:658-669 / EditorArea.tsx:367: the expand chevron always
    // shows, chevron-right collapsed, chevron-down with the replace row,
    // and it toggles replace mode. EditorArea.module.css:279-284 gives it
    // margin-block-start 4 / margin-inline-end 4.
    let expand = Button::new("find-expand")
        .icon(if replace_mode { IconName::ChevronDown } else { IconName::ChevronRight })
        .accessibility_label("Toggle Replace")
        .tooltip("Toggle Replace")
        .xsmall()
        .compact()
        .ghost()
        .on_click(cx.listener(|pane, _, _, cx| pane.toggle_replace_mode(cx)));

    // EditorArea.module.css:268-271: [field] minmax(0, max(240px, 33%)):
    // the pill wrapper is the grid track, 240px floor, 33% width.
    let search_field = div()
        .flex_none()
        .min_w(px(240.))
        .w(gpui_kit::relative(1. / 3.))
        .child(field(search_input.clone(), "Find", search_focused, Some(case_toggle)));

    let counter = counter_text(&query, current, matches);
    let none = !query.is_empty() && matches == 0;

    // FindBar.tsx:707-723: counter, prev, next, close. The buttons sit in
    // their own cluster, .findButtons margin-inline-start --space-1-5 and
    // internal gap --space-0-5 (EditorArea.module.css:303-310); the
    // counter keeps min-inline-size 5ch + its own padding
    // (:311-318, tabular fs-small, fg-subtle, danger when none).
    let nav = |id: &'static str, icon: IconName, title: &'static str, forward: bool| {
        Button::new(id)
            .icon(icon)
            .accessibility_label(title)
            .tooltip(title)
            .xsmall()
            .compact()
            .ghost()
            .disabled(matches == 0)
            .on_click(cx.listener(move |pane, _, _, cx| pane.step_match(forward, cx)))
    };

    let buttons = div()
        .ml(px(s.one_half))
        .flex()
        .items_center()
        .gap(px(s.half))
        .child(
            div()
                .min_w(px(5.0 * ty.fs_small))
                .px(px(s.one))
                .text_size(px(ty.fs_small))
                .text_color(if none { p.danger.hsla() } else { p.fg_subtle.hsla() })
                .child(Label::new(counter)),
        )
        .child(nav("find-prev", IconName::ArrowUp, "Previous Occurrence", false))
        .child(nav("find-next", IconName::ArrowDown, "Next Occurrence", true))
        .child(
            Button::new("find-close")
                .icon(IconName::Close)
                .accessibility_label("Close")
                .tooltip("Close")
                .xsmall()
                .compact()
                .ghost()
                .on_click(cx.listener(|pane, _, window, cx| pane.close_doc_search(window, cx))),
        );

    let find_row = div()
        .flex()
        .items_center()
        .min_h(px(28.))
        .child(expand)
        .child(search_field)
        .child(buttons);

    // FindBar.tsx:736-781: the replace row only exists when replace mode
    // is on (cmd+R / the chevron), and the engine's replace works only on
    // a replaceable editor (search.rs is_replaceable).
    let replace_row = replace_mode.then(|| {
        div()
            .flex()
            .items_center()
            .min_h(px(28.))
            .mt(px(s.one))
            // EditorArea.module.css .find: the replace field shares the
            // find field's grid track (row 2 of the same column).
            .child(
                div()
                    .flex_none()
                    .min_w(px(240.))
                    .w(gpui_kit::relative(1. / 3.))
                    .child(field(replace_input.clone(), "Replace", replace_focused, None)),
            )
            .child(
                div()
                    .ml(px(s.one_half))
                    .flex()
                    .items_center()
                    .gap(px(s.half))
                    .child(
                        Button::new("replace-next")
                            .label("Replace")
                            .accessibility_label("Replace")
                            .xsmall()
                            .compact()
                            .ghost()
                            .disabled(query.is_empty() || matches == 0)
                            .on_click(cx.listener(|pane, _, window, cx| {
                                let replacement = pane.replacement(cx);
                                pane.replace_matches(&replacement, false, window, cx);
                            })),
                    )
                    .child(
                        Button::new("replace-all")
                            .label("Replace All")
                            .accessibility_label("Replace All")
                            .xsmall()
                            .compact()
                            .ghost()
                            .disabled(query.is_empty() || matches == 0)
                            .on_click(cx.listener(|pane, _, window, cx| {
                                let replacement = pane.replacement(cx);
                                pane.replace_matches(&replacement, true, window, cx);
                            })),
                    ),
            )
    });

    div()
        .id("find-strip")
        .on_key_down(cx.listener(on_strip_key))
        .w_full()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .py(px(s.one_half))
        .px(px(s.two))
        .bg(p.bg_editor_inline.hsla())
        .border_b_1()
        .border_color(p.border_editor_tabs.hsla())
        .child(find_row)
        .children(replace_row)
}

#[cfg(test)]
mod tests {
    use super::counter_text;

    #[test]
    fn counter_matches_the_reference_strings() {
        // FindBar.tsx:591-597: "" empty, "0 results" none, n/m otherwise.
        assert_eq!(counter_text("", None, 0), "");
        assert_eq!(counter_text("foo", None, 0), "0 results");
        assert_eq!(counter_text("foo", Some(0), 3), "1/3");
        assert_eq!(counter_text("foo", Some(2), 3), "3/3");
    }
}