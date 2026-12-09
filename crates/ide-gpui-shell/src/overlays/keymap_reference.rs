//! The Keymap Reference sheet, the shell port of the reference's
//! `KeymapReference.tsx`: every bound action grouped by category, titled
//! from the action registry (keymap ids without a registered action use a
//! humanised id), the effective bindings of the live keymap. Filter field
//! narrows by title, id and shortcut. Escape closes, focus returns
//! through `focus_editor_after_overlay`.

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::ScrollHandle;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::collections::BTreeMap;

const PANEL_WIDTH: f32 = 720.0;
const BUTTON_HEIGHT: f32 = 26.0;

/// How the sheet tells the workbench it is done.
#[derive(Clone, Debug, PartialEq)]
pub enum KeymapReferenceEvent {
    Closed,
}

/// One row: the action id, its title and its formatted shortcuts
/// (`KeymapEntry`, KeymapReference.tsx:21-25).
#[derive(Clone, Debug, PartialEq)]
pub struct KeymapEntry {
    pub id: String,
    pub title: String,
    pub shortcuts: Vec<String>,
}

/// What the group builder asks the registry per id: title, category,
/// hidden flag.
type ActionRow = (String, Option<String>, bool);

/// One category's rows (`KeymapGroup`, KeymapReference.tsx:27-30).
#[derive(Clone, Debug, PartialEq)]
pub struct KeymapGroup {
    pub category: String,
    pub entries: Vec<KeymapEntry>,
}

/// `humanize` (KeymapReference.tsx:40-42): the id's last segment with a
/// space between camel-hump words, first letter upper.
pub fn humanize(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id);
    let mut out = String::new();
    for (i, ch) in last.chars().enumerate() {
        if i > 0 && ch.is_uppercase() {
            out.push(' ');
        }
        out.push(ch);
    }
    if let Some(first) = out.get_mut(0..1) {
        let up: String = first.to_uppercase();
        out.replace_range(0..1, &up);
    }
    out
}

/// `keymapReference` (KeymapReference.tsx:46-80) over the shell's own
/// data: the registry's non-hidden rows against the draft's effective
/// bindings. Categories come from the registry (`Other` for ids with
/// none), groups sort by category (`Other` last) and entries by title.
pub fn keymap_reference(
    actions: &dyn Fn(&str) -> Option<ActionRow>,
    bindings: Vec<(String, Vec<String>)>,
    filter: &str,
    other: &str,
) -> Vec<KeymapGroup> {
    // id -> formatted shortcuts, first binding wins the row order (the
    // byId map of :48-54, dedup by string).
    let mut by_id: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, keys) in bindings {
        let list = by_id.entry(id).or_default();
        for key in keys {
            if !list.contains(&key) {
                list.push(key);
            }
        }
    }
    let q = filter.trim().to_lowercase();
    let mut groups: BTreeMap<String, Vec<KeymapEntry>> = BTreeMap::new();
    for (id, shortcuts) in by_id {
        let Some((title, category, hidden)) = actions(&id) else { continue };
        if hidden {
            continue;
        }
        let category = category.unwrap_or_else(|| other.to_string());
        if !q.is_empty() {
            let hay = format!("{} {} {}", title, id, shortcuts.join(" ")).to_lowercase();
            if !hay.contains(&q) {
                continue;
            }
        }
        groups.entry(category).or_default().push(KeymapEntry { id, title, shortcuts });
    }
    let mut out: Vec<KeymapGroup> = groups
        .into_iter()
        .map(|(category, mut entries)| {
            entries.sort_by(|a, b| a.title.cmp(&b.title));
            KeymapGroup { category, entries }
        })
        .collect();
    // `other` moves last (:79).
    if let Some(pos) = out.iter().position(|g| g.category == other) {
        let group = out.remove(pos);
        out.push(group);
    }
    out
}

pub struct KeymapReferenceDialog {
    /// The unfiltered rows; the filter narrows a copy at render (the TS
    /// useMemo over actions + filter).
    all: Vec<KeymapGroup>,
    preset_title: String,
    filter_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
    close_focus_handle: FocusHandle,
}

impl EventEmitter<KeymapReferenceEvent> for KeymapReferenceDialog {}

impl KeymapReferenceDialog {
    /// `groups` are precomputed (the registry read happens on the shell
    /// side, once per open, matching the TS useMemo).
    pub fn new(groups: Vec<KeymapGroup>, preset_title: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = i18n::text_catalogs(cx).tx("Filter", &[]);
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let this = Self {
            all: groups,
            preset_title,
            filter_input,
            scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            close_focus_handle: tabbable(cx),
        };
        let _ = window;
        cx.subscribe(&this.filter_input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        this
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            cx.emit(KeymapReferenceEvent::Closed);
        }
    }
}

impl Render for KeymapReferenceDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let close_label = tx.tx("Close", &[]).to_string();
        // The filter narrows the precomputed rows (the useMemo re-run).
        let filter = self.filter_input.read(cx).value().to_string();
        let groups: Vec<KeymapGroup> = self
            .all
            .iter()
            .filter_map(|group| {
                let entries: Vec<KeymapEntry> = group
                    .entries
                    .iter()
                    .filter(|entry| {
                        filter.is_empty()
                            || format!("{} {} {}", entry.title, entry.id, entry.shortcuts.join(" "))
                                .to_lowercase()
                                .contains(&filter.trim().to_lowercase())
                    })
                    .cloned()
                    .collect();
                (!entries.is_empty()).then(|| KeymapGroup { category: group.category.clone(), entries })
            })
            .collect();
        let count = groups.iter().map(|g| g.entries.len()).sum::<usize>();
        let meta = format!("{} · {}", self.preset_title, count);

        let mut body = div()
            .id("keymap-body")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .overflow_y_scroll()
            .max_h(px(420.0))
            .track_scroll(&self.scroll_handle);
        for group in &groups {
            let mut section = div()
                .id(SharedString::from(format!("keymap-group-{}", group.category)))
                .flex()
                .flex_col()
                .gap(px(spacing.one))
                .child(
                    Label::new(group.category.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui - 1.0))
                        .text_color(theme.ink_secondary()),
                );
            for entry in &group.entries {
                section = section.child(
                    div()
                        .id(SharedString::from(format!("keymap-row-{}", entry.id)))
                        .flex()
                        .justify_between()
                        .gap(px(spacing.two))
                        .child(
                            Label::new(entry.title.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            Label::new(entry.shortcuts.join("  "))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
            body = body.child(section);
        }
        if groups.is_empty() {
            body = body.child(
                Label::new(tx.tx("No shortcuts match", &[]).to_string())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary()),
            );
        }

        let close = div()
            .id("keymap-close")
            .role(Role::Button)
            .aria_label(close_label.clone())
            .track_focus(&self.close_focus_handle)
            .tab_index(0)
            .h(px(BUTTON_HEIGHT))
            .px(px(spacing.three))
            .flex()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .bg(theme.accent())
            .text_color(theme.palette.fg_on_accent)
            .hover(|s| s.opacity(0.9))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(KeymapReferenceEvent::Closed);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(KeymapReferenceEvent::Closed);
                }
            }))
            .child(Label::new(close_label));

        let panel = div()
            .id("keymap-panel")
            .w(px(PANEL_WIDTH))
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
                    .id("keymap-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        div()
                            .id("keymap-header-row")
                            .flex()
                            .w_full()
                            .items_center()
                            .gap(px(spacing.two))
                            .child(
                                Input::new(&self.filter_input)
                                    .h(px(BUTTON_HEIGHT))
                                    .bordered(true)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .flex_1(),
                            )
                            .child(
                                Label::new(meta)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui - 1.0))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            )
            .child(body)
            .child(
                div()
                    .id("keymap-footer")
                    .flex()
                    .items_center()
                    .justify_end()
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(close),
            );

        div()
            .id("keymap-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_start()
            .justify_center()
            .pt(px(spacing.three))
            .bg(theme.frame().opacity(0.5))
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(id: &str) -> Option<ActionRow> {
        match id {
            "file.settings" => Some(("Settings…".into(), Some("File".into()), false)),
            "editor.toggleSoftWrap" => Some(("Wrap".into(), Some("Editor".into()), false)),
            "hidden.row" => Some(("Hidden".into(), Some("File".into()), true)),
            _ => None,
        }
    }

    #[test]
    fn humanize_splits_and_uppercases() {
        assert_eq!(humanize("file.openRecent"), "Open Recent");
        assert_eq!(humanize("app.quit"), "Quit");
    }

    #[test]
    fn reference_groups_filters_and_skips_hidden() {
        let bindings = vec![
            ("file.settings".into(), vec!["Meta+,".into()]),
            ("editor.toggleSoftWrap".into(), vec!["Meta+W".into(), "Meta+W".into()]),
            ("hidden.row".into(), vec!["Meta+H".into()]),
            ("unregistered.row".into(), vec!["Meta+U".into()]),
        ];
        let groups = keymap_reference(&lookup, bindings.clone(), "", "Other");
        let categories: Vec<&str> = groups.iter().map(|g| g.category.as_str()).collect();
        assert_eq!(categories, vec!["Editor", "File"]);
        // The soft-wrap row dedups its repeated binding.
        assert_eq!(groups[0].entries[0].shortcuts, vec!["Meta+W"]);

        let filtered = keymap_reference(&lookup, bindings, "settings", "Other");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].entries.len(), 1);
        assert_eq!(filtered[0].entries[0].id, "file.settings");
    }
}
