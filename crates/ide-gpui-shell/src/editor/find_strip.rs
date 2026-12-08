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
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable as _, IconName, Selectable as _, Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyBinding, KeyDownEvent, Window, div, px, relative,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::key_adapter;

// Tab inside the strip. The kit input binds tab to IndentInline
// (gpui-base input/base/state.rs:225) and its root binds the same
// keystroke to the window-wide focus walk (root.rs:29-32, context
// "Root"), so the raw key never reaches on_key_down. This action is
// bound to tab on the strip's own "FindStrip" key context, the deepest
// node on the dispatch path, so it outranks the root's contextless
// binding (keymap.rs:274-280 depth = predicate depth in the context
// stack) and the strip owns the keystroke while one of its fields is
// focused. A plain comment, not a doc one: the macro emits an item the
// compiler cannot attach it to.
gpui_kit::actions!(find_strip, [TabOut]);

/// FindBar.tsx:577-581: tab moves to the replace field when the second
/// row shows, else to the next focusable in the pill, the Aa.
const STRIP_CONTEXT: &str = "FindStrip";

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
/// the two fields, the Aa focus target and the focus handoffs.
pub(crate) struct FindStrip {
    search_input: Entity<InputState>,
    replace_input: Entity<InputState>,
    case_toggle_focus: FocusHandle,
    /// The last plainInputFocus value published, so render publishes
    /// transitions only (the terminalFocus pattern).
    published_plain_focus: bool,
}

impl FindStrip {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<EditorPane>) -> Entity<Self> {
        // Bind tab to the strip's action once, before the first render
        // paints the STRIP_CONTEXT node the binding resolves against.
        // Later binds would miss frames the same way, so this runs on
        // the pane's first cmd+F, not at app init (main.rs is not this
        // module's to touch).
        cx.bind_keys([KeyBinding::new("tab", TabOut, Some(STRIP_CONTEXT))]);
        // FindBar.tsx:660-668 / :741-746: "Find" / "Replace" placeholders,
        // through the catalog like every other port input (fixed at
        // construction, when the strip is built with its pane).
        // clean_on_escape stays off: the bar's esc closes it
        // (FindBar.tsx:543-546), it does not wipe the query.
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Find", &[])));
        let replace_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::text_catalogs(cx).tx("Replace", &[])));
        let case_toggle_focus = cx.focus_handle();
        cx.new(|_| Self { search_input, replace_input, case_toggle_focus, published_plain_focus: false })
    }

    pub(crate) fn search_input(&self) -> &Entity<InputState> {
        &self.search_input
    }

    /// The D3 bookkeeping for the event-driven focus publishes (the open
    /// and close funnels in editor/mod.rs): keeps the render guard and the
    /// event publishes from double-writing or resurrecting a stale value.
    pub(crate) fn note_plain_focus_published(&mut self, published: bool) {
        self.published_plain_focus = published;
    }

    pub(crate) fn replace_input(&self) -> &Entity<InputState> {
        &self.replace_input
    }

    pub(crate) fn case_toggle_focus(&self) -> &FocusHandle {
        &self.case_toggle_focus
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
/// arrives. Tab never arrives at all: the kit's root binds it to its
/// focus walk (root.rs:29-32), the action handler below owns that case.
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
            // FindBar.tsx:550-558: preventDefault claims the whole Enter
            // family while the bar is up; hasPrimaryModifier (keymap.ts:65)
            // only turns it into replace-ALL in the replace field, from the
            // find field the claimed cmd+enter runs the plain next-match
            // like any other enter.
            if pane.replace_field_focused(window, cx) {
                let replacement = pane.replacement(cx);
                pane.replace_matches(&replacement, true, window, cx);
            } else {
                pane.step_match(!k.modifiers.shift, cx);
            }
            cx.stop_propagation();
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
    }
}

/// Tab out of a strip field, FindBar.tsx:577-581: to the replace field
/// when the second row shows, else the browser default, which lands on
/// the next focusable in the pill, the Aa. Stopping propagation keeps
/// the kit root's own tab handler (root.rs:268-270) from running its
/// window-wide focus walk after this one moved focus already.
pub(crate) fn on_strip_tab(pane: &mut EditorPane, _action: &TabOut, window: &mut Window, cx: &mut Context<EditorPane>) {
    if pane.replace_mode(cx) {
        pane.focus_replace_field(window, cx);
    } else if let Some(strip) = pane.find_strip.as_ref() {
        let case = strip.read(cx).case_toggle_focus().clone();
        window.focus(&case, cx);
    }
    cx.stop_propagation();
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
    cx: &mut Context<EditorPane>,
) -> AnyElement {
    let (query, replace_mode, case_insensitive, mode, regex_error, matches, current) = pane.find_snapshot(cx);
    let p = &theme.palette;
    let s = IslandsTheme::SPACING;
    let ty = &IslandsTheme::TYPOGRAPHY;

    let strip_data = strip.read(cx);
    let search_input = strip_data.search_input().clone();
    let replace_input = strip_data.replace_input().clone();
    let case_focus = strip_data.case_toggle_focus().clone();
    let search_focused = search_input.read(cx).focus_handle(cx).contains_focused(window, cx);
    let replace_focused = replace_input.read(cx).focus_handle(cx).contains_focused(window, cx);

    // The strip's inputs publish the D3 plain-input gate (keymap.ts:696-702):
    // focus in a strip field means printables route to it, not the dispatcher.
    // The case toggle stays out: it is a button, not a plain text field.
    // Transition-guarded like terminalFocus, so focus leave (Escape close,
    // TabOut) publishes the clear.
    let plain_focused = search_focused || replace_focused;
    if plain_focused != strip_data.published_plain_focus {
        if let Some(live) = key_adapter::live(cx) {
            live.plain_input_focus(plain_focused);
        }
        strip.update(cx, |s, _| s.published_plain_focus = plain_focused);
    }

    // Button.module.css .iconButton (:76-90): idle ink --fg-muted, hover
    // --toolbar-hover. The kit Ghost paints foreground ink and an accent
    // hover, and the component Button always registers its own hover
    // style in render (button.rs:774, a second .hover() asserts), so
    // the strip's icon buttons are Custom variants carrying the tokens:
    // color drives bg (rendered at 20% mix, transparent here for the
    // idle ghost), foreground the ink, hover the hover bg.
    let icon_variant = |cx: &App| {
        ButtonCustomVariant::new(cx)
            .color(p.danger.alpha(0.))
            .foreground(p.fg_muted)
            .hover_foreground(p.fg_strong)
            .hover(p.bg_toolbar_hover)
            .active(p.bg_toolbar_pressed)
    };

    // Input.module.css .framed (:23-34) + .searchField (:52-58): the pill
    // is a wrapper div owning the paint, the input inside is bare. Kit
    // Input's .h() is multi-line only (input.rs:439-443), its single-line
    // height comes from with_size, and its appearance(false) paint is
    // input_background() (theme/mod.rs:514-520, a transparent mix in
    // dark), so the wrapper owns bg/border/radius/height and the input
    // owns nothing but the text.
    //
    // .framed:focus, Input.module.css:29-33: a 1px solid --focus-ring
    // inset border plus a 1px solid outer ring, no halo. The kit's
    // focus_ring_style paints a 3px 50%-alpha band (styled.rs:250-330),
    // so the ring here is a plain child div one pixel outside the
    // border, solid color only.
    //
    // .framed.invalid, Input.module.css:36-40 with the danger ring
    // (FindBar.tsx:666 invalid={invalid||none}): a non-empty query with
    // zero matches repaints both slots in --danger, the inset border
    // included.
    let field = |input: Entity<InputState>, aria: &'static str, focused: bool, invalid: bool, toggles: Vec<Button>| {
        let frame = if invalid {
            p.danger
        } else if focused {
            p.focus_ring
        } else {
            p.border_button
        };
        let radius = px(IslandsTheme::RADIUS.control);
        div()
            .id(aria)
            .h(px(28.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(s.half))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(radius)
            .bg(p.bg_field)
            .border_1()
            .border_color(frame)
            .when(focused || invalid, |el| {
                el.child(
                    // The outer 1px of the two-slot frame, painted as a
                    // child so the wrapper's own layout stays put.
                    div()
                        .absolute()
                        .top(px(-2.))
                        .left(px(-2.))
                        .right(px(-2.))
                        .bottom(px(-2.))
                        .rounded(radius + px(2.))
                        .border_1()
                        .border_color(frame)
                        .flex_none(),
                )
            })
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
            .children(toggles)
    };

    // FindBar.tsx:676-703: the toggles live INSIDE the search field
    // (toggles prop on SearchField), after the input, gap --space-0-5.
    // The reference ships three: case (Aa), words (whole-word) and
    // regex. The engine now honors all three through the session's
    // SearchMode (gpui-base input/editor/search.rs), so the strip
    // paints all of them; regex validation surfaces through the
    // session's regex_error and repaints the pill in --danger.
    //
    // The icon_variant closure above carries the .iconButton tokens.
    let case_pressed = !case_insensitive;
    let case_label = i18n::text_catalogs(cx).tx("Match Case", &[]);
    let case_toggle = Button::new("find-case")
        .icon(IconName::CaseSensitive)
        .accessibility_label(case_label.clone())
        .tooltip(case_label)
        .track_focus(&case_focus)
        .xsmall()
        .compact()
        .custom(icon_variant(cx).active(p.accent.opacity(0.15)))
        .selected(case_pressed)
        .toggled(case_pressed)
        .on_click(cx.listener(move |pane, _, _, cx| {
            pane.toggle_case_sensitivity(cx);
        }));

    // FindBar.tsx:705-713 "Words": whole-word matching. The toggle's
    // icons come from the full kit asset catalog (whole-word.svg),
    // not the component subset that carries only the default bundle.
    let word_pressed = mode == gpui_kit::component::input::SearchMode::WholeWord;
    let word_label = i18n::text_catalogs(cx).tx("Words", &[]);
    let word_toggle = Button::new("find-word")
        .icon(gpui_kit::assets::IconName::WholeWord)
        .accessibility_label(word_label.clone())
        .tooltip(word_label)
        .xsmall()
        .compact()
        .custom(icon_variant(cx).active(p.accent.opacity(0.15)))
        .selected(word_pressed)
        .toggled(word_pressed)
        .on_click(cx.listener(|pane, _, _, cx| {
            pane.toggle_whole_word(cx);
        }));

    // FindBar.tsx:714-722 "Regex": regex matching with validation; an
    // invalid pattern keeps the previous matches, the pill repaints in
    // --danger through regex_error below.
    let regex_pressed = mode == gpui_kit::component::input::SearchMode::Regex;
    let regex_label = i18n::text_catalogs(cx).tx("Regex", &[]);
    let regex_toggle = Button::new("find-regex")
        .icon(gpui_kit::assets::IconName::Regex)
        .accessibility_label(regex_label.clone())
        .tooltip(regex_label)
        .xsmall()
        .compact()
        .custom(icon_variant(cx).active(p.accent.opacity(0.15)))
        .selected(regex_pressed)
        .toggled(regex_pressed)
        .on_click(cx.listener(|pane, _, _, cx| {
            pane.toggle_regex(cx);
        }));

    // FindBar.tsx:658-669 / EditorArea.tsx:367: the expand chevron always
    // shows, chevron-right collapsed, chevron-down with the replace row,
    // and it toggles replace mode. EditorArea.module.css:279-284 gives it
    // margin-block-start 4 / margin-inline-end 4.
    let expand_label = i18n::text_catalogs(cx).tx("Toggle Replace", &[]);
    let expand = Button::new("find-expand")
        .icon(if replace_mode { IconName::ChevronDown } else { IconName::ChevronRight })
        .accessibility_label(expand_label.clone())
        .tooltip(expand_label)
        .xsmall()
        .compact()
        .custom(icon_variant(cx))
        .on_click(cx.listener(|pane, _, _, cx| pane.toggle_replace_mode(cx)));

    // FindBar.tsx:598 invalid: a regex toggle with a pattern that does
    // not compile invalidates the pill over the zero-match case.
    let search_none = !query.is_empty() && matches == 0;
    let search_invalid = regex_error.is_some();

    // EditorArea.module.css:268-271: [field] minmax(0, max(240px, 33%)):
    // the pill wrapper is the grid track, 240px floor, 33% width.
    let search_field = div().flex_none().min_w(px(240.)).w(relative(1. / 3.)).child(field(
        search_input.clone(),
        "Find",
        search_focused,
        search_none || search_invalid,
        vec![case_toggle, word_toggle, regex_toggle],
    ));

    let counter = counter_text(&query, current, matches);

    // FindBar.tsx:707-723: counter, prev, next, close. The buttons sit in
    // their own cluster, .findButtons margin-inline-start --space-1-5 and
    // internal gap --space-0-5 (EditorArea.module.css:303-310); the
    // counter keeps min-inline-size 5ch + padding-inline --space-1,
    // font-variant-numeric tabular-nums at fs-small, ink --fg-subtle and
    // --danger when nothing matched (:311-318). A plain styled div, not a
    // kit Label: the Label hardcodes its own foreground
    // (gpui-component label.rs:246) and overrides the inherited ink.
    let counter_div = div()
        .min_w(px(5.0 * ty.fs_small))
        .px(px(s.one))
        .text_size(px(ty.fs_small))
        .text_color(if search_none { p.danger } else { p.fg_subtle })
        .font_features(gpui_kit::FontFeatures(std::sync::Arc::new(vec![("tnum".to_string(), 1)])))
        .flex()
        .items_center()
        .justify_center()
        .child(counter);

    let nav = |id: &'static str, icon: IconName, title: &'static str, forward: bool| {
        Button::new(id)
            .icon(icon)
            .accessibility_label(title)
            .tooltip(title)
            .xsmall()
            .compact()
            .custom(icon_variant(cx))
            .disabled(matches == 0)
            .on_click(cx.listener(move |pane, _, _, cx| pane.step_match(forward, cx)))
    };

    let buttons = div()
        .ml(px(s.one_half))
        .flex()
        .items_center()
        .gap(px(s.half))
        .child(counter_div)
        .child(nav("find-prev", IconName::ArrowUp, "Previous Occurrence", false))
        .child(nav("find-next", IconName::ArrowDown, "Next Occurrence", true))
        .child(
            Button::new("find-close")
                .icon(IconName::Close)
                .accessibility_label(i18n::text_catalogs(cx).tx("Close", &[]))
                .tooltip(i18n::text_catalogs(cx).tx("Close", &[]))
                .xsmall()
                .compact()
                .custom(icon_variant(cx))
                .on_click(cx.listener(|pane, _, window, cx| pane.close_doc_search(window, cx))),
        );

    let find_row = div().flex().items_center().min_h(px(28.)).child(expand).child(search_field).child(buttons);

    // FindBar.tsx:736-781: the replace row only exists when replace mode
    // is on (cmd+R / the chevron), and the engine's replace works only on
    // a replaceable editor (search.rs is_replaceable).
    let replace_row = replace_mode.then(|| {
        // Button.tsx:19 default variant secondary: bg --bg-button, inset
        // 1px --border-button, ink --fg-strong, small h 24px / padding 0
        // 10px (Button.module.css:28-31, :43-46). The kit Secondary
        // paints colors.secondary + border, which are not those tokens,
        // so the paint is pinned here through Styled, rendered after the
        // variant base (button.rs:786). The kit's own hover repaint is
        // left standing: a second .hover() asserts (div.rs:866-869), and
        // --bg-button holds for hover too (Button.module.css sets the
        // hover border, not a new bg).
        let replace_btn = |id: &'static str, label: &'static str, all: bool| {
            Button::new(id)
                .label(label)
                .accessibility_label(label)
                .xsmall()
                .compact()
                .secondary()
                .bg(p.bg_button)
                .border_1()
                .border_color(p.border_button)
                .text_color(p.fg_strong)
                .disabled(query.is_empty() || matches == 0)
                .on_click(cx.listener(move |pane, _, window, cx| {
                    let replacement = pane.replacement(cx);
                    pane.replace_matches(&replacement, all, window, cx);
                }))
        };
        div()
            .flex()
            .items_center()
            .min_h(px(28.))
            .mt(px(s.one))
            // EditorArea.module.css .find: the replace field shares the
            // find field's grid track (row 2 of the same column).
            .child(div().flex_none().min_w(px(240.)).w(relative(1. / 3.)).child(field(
                replace_input.clone(),
                "Replace",
                replace_focused,
                false,
                vec![],
            )))
            .child(
                div()
                    .ml(px(s.one_half))
                    .flex()
                    .items_center()
                    .gap(px(s.half))
                    .child(replace_btn("replace-next", "Replace", false))
                    .child(replace_btn("replace-all", "Replace All", true)),
            )
    });

    div()
        .id("find-strip")
        .key_context(STRIP_CONTEXT)
        .on_key_down(cx.listener(on_strip_key))
        .on_action(cx.listener(on_strip_tab))
        .w_full()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .py(px(s.one_half))
        .px(px(s.two))
        .bg(p.bg_editor_inline)
        .border_b_1()
        .border_color(p.border_editor_tabs)
        .child(find_row)
        .children(replace_row)
        .into_any_element()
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
