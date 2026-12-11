//! The Vim Action List overlay, the shell port of `ActionList.tsx`
//! (IdeaVim's `:actionlist [pattern]`): every registered action with
//! its mapped IDEA action ids and active shortcuts, filtered by
//! whitespace-separated terms over id, IDEA ids, title, category,
//! keywords and shortcuts. Enter copies the selected action id,
//! Escape closes, arrows navigate (the Keymap Reference and Search
//! Everywhere keyboard pattern).

use crate::notifications;
use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::gpui::ScrollHandle;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_gpui::platform::keymap::{format_binding, parse_binding};
use std::collections::BTreeMap;

const PANEL_WIDTH: f32 = 680.0;
const BUTTON_HEIGHT: f32 = 26.0;
/// The port's page step for bare pageup/pagedown (SearchEverywhere).
const PAGE_STEP: usize = 10;

/// How the overlay tells the workbench it is done.
#[derive(Clone, Debug, PartialEq)]
pub enum VimActionListEvent {
    Closed,
    /// Run Action (ActionList.tsx:135-138): close first, then execute.
    RunAction(String),
    /// Copy ID / Enter / row click: the text was copied and the
    /// status shown, the shell only needs to close on the button path.
    CopyAndClose,
}

/// One row (`VimActionEntry`, ActionList.tsx:25-31).
#[derive(Clone, Debug, PartialEq)]
pub struct VimActionEntry {
    pub id: String,
    pub idea_ids: Vec<String>,
    pub title: String,
    pub category: String,
    pub shortcuts: Vec<String>,
    /// The raw (unformatted) keys, part of the filter haystack.
    pub raw_keys: Vec<String>,
}

/// One registry row as the builder needs it: id, title, category,
/// keywords, hidden, keymap.
#[derive(Clone)]
pub struct VimActionRow {
    pub id: String,
    pub title: String,
    pub category: Option<String>,
    pub keywords: Vec<String>,
    pub hidden: bool,
    pub keymap: bool,
}

/// `vimActionEntries` (ActionList.tsx:62-91): every user-facing action
/// (`hidden && !keymap` skips), paired with mapped IDEA ids and formatted
/// shortcuts, filtered case-insensitively by whitespace-separated terms
/// (every term must match), sorted by id.
pub fn vim_action_entries(
    rows: &[VimActionRow],
    idea_ids_by_action: &dyn Fn(&str) -> Vec<String>,
    bindings: &[(String, Vec<String>)],
    filter: &str,
) -> Vec<VimActionEntry> {
    let mut by_id: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (id, keys) in bindings {
        let list = by_id.entry(id.as_str()).or_default();
        for key in keys {
            if !list.contains(&key.as_str()) {
                list.push(key.as_str());
            }
        }
    }
    let terms: Vec<String> = filter.trim().to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut entries: Vec<VimActionEntry> = Vec::new();
    for row in rows {
        if row.hidden && !row.keymap {
            continue;
        }
        let idea_ids = idea_ids_by_action(&row.id);
        let raw_keys: Vec<String> =
            by_id.get(row.id.as_str()).map(|l| l.iter().map(|k| k.to_string()).collect()).unwrap_or_default();
        // formatBinding (keymap.ts:498): display glyphs; raw keys stay in
        // the haystack below alongside the formatted ones, like the TS.
        let shortcuts: Vec<String> = raw_keys
            .iter()
            .map(|k| parse_binding(k).map(|b| format_binding(&b, true)).unwrap_or_else(|_| k.clone()))
            .collect();
        let mut hay_parts: Vec<String> = vec![row.id.clone()];
        hay_parts.extend(idea_ids.iter().cloned());
        hay_parts.push(row.title.clone());
        hay_parts.push(row.category.clone().unwrap_or_default());
        hay_parts.extend(row.keywords.iter().cloned());
        hay_parts.extend(shortcuts.iter().cloned());
        hay_parts.extend(raw_keys.iter().cloned());
        let hay = hay_parts.join(" ").to_lowercase();
        if !terms.is_empty() && terms.iter().any(|term| !hay.contains(term)) {
            continue;
        }
        entries.push(VimActionEntry {
            id: row.id.clone(),
            idea_ids,
            title: row.title.clone(),
            category: row.category.clone().unwrap_or_default(),
            shortcuts,
            raw_keys,
        });
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries
}

pub struct VimActionListDialog {
    /// All registry rows; entries re-filter at render (the TS useMemo).
    rows: Vec<VimActionRow>,
    /// The inverted IDEA_ACTIONS map: OpenIDEA id -> sorted IDEA ids
    /// (`IDEA_IDS_BY_ACTION`, ActionList.tsx:33-42).
    idea_ids_by_action: BTreeMap<String, Vec<String>>,
    bindings: Vec<(String, Vec<String>)>,
    #[allow(dead_code)]
    initial_query: String,
    filter_input: Entity<InputState>,
    scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
    active: usize,
    /// The copied text for the footer hint (`copied`, ActionList.tsx:113).
    copied: Option<String>,
    close_focus_handle: FocusHandle,
}

impl EventEmitter<VimActionListEvent> for VimActionListDialog {}

impl VimActionListDialog {
    pub fn new(
        rows: Vec<VimActionRow>,
        idea_ids: &[(String, String)],
        bindings: Vec<(String, Vec<String>)>,
        initial_query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tx = i18n::text_catalogs(cx);
        let placeholder = tx.tx("Filter by action ID, IDEA ID, name, or shortcut", &[]).to_string();
        let filter_input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            state.set_value(initial_query.clone(), window, cx);
            state
        });
        // IDEA_IDS_BY_ACTION (ActionList.tsx:33-42): invert and sort.
        let mut idea_ids_by_action: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (idea_id, id) in idea_ids {
            idea_ids_by_action.entry(id.clone()).or_default().push(idea_id.clone());
        }
        for list in idea_ids_by_action.values_mut() {
            list.sort();
        }
        let this = Self {
            rows,
            idea_ids_by_action,
            bindings,
            initial_query,
            filter_input,
            scroll_handle: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            active: 0,
            copied: None,
            close_focus_handle: tabbable(cx),
        };
        cx.subscribe(&this.filter_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // setQuery also resets the selection and the copied hint
                // (ActionList.tsx:203-207).
                this.active = 0;
                this.copied = None;
                cx.notify();
            }
        })
        .detach();
        this
    }

    fn entries_from(&self, filter: &str) -> Vec<VimActionEntry> {
        let rows = self.rows.clone();
        let bindings = self.bindings.clone();
        let idea_ids_by_action = self.idea_ids_by_action.clone();
        vim_action_entries(&rows, &move |id| idea_ids_by_action.get(id).cloned().unwrap_or_default(), &bindings, filter)
    }

    fn entries(&self, cx: &Context<Self>) -> Vec<VimActionEntry> {
        let filter = self.filter_input.read(cx).value().to_string();
        self.entries_from(&filter)
    }

    fn copy_id(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(text.clone()));
        self.copied = Some(text.clone());
        let tx = i18n::text_catalogs(cx);
        let message = tx.tx("Copied {text}", &[("text", text.as_str())]).to_string();
        // showStatusInfo (ActionList.tsx:132): the copy also surfaces as a
        // status notification, not just the footer hint swap.
        notifications::notify(notifications::NotificationLevel::Info, &message, None);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_ref();
        let entries = self.entries(cx);
        let Some(len) = entries.len().checked_sub(1) else { return };
        let selected = self.active.min(len);
        if key == "escape" {
            cx.stop_propagation();
            cx.emit(VimActionListEvent::Closed);
            return;
        }
        // listNavigate (ActionList.tsx:169, wrap: true): arrows and pages
        // wrap at the list ends; Home/End pin to the first/last row.
        let next = match key {
            "up" => selected.checked_sub(1).unwrap_or(len),
            "down" => (selected + 1) % (len + 1),
            "pageup" | "pagedown" => {
                let forward = key == "pagedown";
                if forward { (selected + PAGE_STEP).min(len) } else { selected.saturating_sub(PAGE_STEP) }
            }
            "home" => 0,
            "end" => len,
            _ => return,
        };
        self.active = next;
        cx.notify();
    }
}

impl Render for VimActionListDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let close_label = tx.tx("Close", &[]).to_string();
        let run_label = tx.tx("Run Action", &[]).to_string();
        let copy_label = tx.tx("Copy ID", &[]).to_string();
        let title_label = tx.tx("Vim Action List", &[]).to_string();
        let empty_label = tx.tx("No matching actions", &[]).to_string();
        let hint_label = tx.tx("Press Enter to copy action ID", &[]).to_string();
        let _placeholder = tx.tx("Filter by action ID, IDEA ID, name, or shortcut", &[]).to_string();

        let filter = self.filter_input.read(cx).value().to_string();
        let entries = self.entries_from(&filter);
        let count = entries.len();
        let count_key = if count == 1 { "{count} matching action" } else { "{count} matching actions" };
        let count_label = tx.tx(count_key, &[("count", &count.to_string())]).to_string();
        let selected = if entries.is_empty() { None } else { Some(self.active.min(entries.len() - 1)) };
        if let Some(sel) = selected {
            self.active = sel;
        }
        let footer_hint = match (&self.copied, selected) {
            (Some(text), _) => tx.tx("Copied {text}", &[("text", text)]).to_string(),
            _ => hint_label,
        };

        let mut body = div()
            .id("vim-action-body")
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.one))
            .overflow_y_scroll()
            .max_h(px(420.0))
            .track_scroll(&self.scroll_handle);
        let weak = cx.entity().downgrade();
        for (index, entry) in entries.iter().enumerate() {
            let is_active = selected.is_some_and(|sel| sel == index);
            let idea_text = entry.idea_ids.join(", ");
            let mut top = div()
                .id(SharedString::from(format!("vim-action-ids-{}", entry.id)))
                .flex()
                .flex_1()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Label::new(entry.id.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .when(!idea_text.is_empty(), |el| {
                    el.child(
                        Label::new(idea_text.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui - 1.0))
                            .text_color(theme.ink_secondary()),
                    )
                });
            if !entry.shortcuts.is_empty() {
                // Per-shortcut chips (ActionList.tsx:183-186's Kbd rows),
                // the Keymap Reference binding chip styling.
                top = top.child(
                    div()
                        .id(SharedString::from(format!("vim-action-shortcuts-{}", entry.id)))
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .children(entry.shortcuts.iter().map(|s| {
                            div()
                                .id(SharedString::from(format!("vim-action-kbd-{}-{s}", entry.id)))
                                .px(px(spacing.one))
                                .h(px(18.0))
                                .flex()
                                .items_center()
                                .border_1()
                                .border_color(theme.hairline())
                                .rounded(px(IslandsTheme::RADIUS.control))
                                .child(
                                    Label::new(s.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small))
                                        .text_color(theme.ink_secondary()),
                                )
                        })),
                );
            }
            let meta_text = if entry.category.is_empty() {
                entry.title.clone()
            } else {
                format!("{} · {}", entry.title, entry.category)
            };
            let row = div()
                .id(SharedString::from(format!("vim-action-row-{}", entry.id)))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                .when(is_active, |el| el.bg(theme.palette.bg_tree_hover))
                // onActivate copies the id (ActionList.tsx:140-152): a
                // double click (or keyboard click) on a row copies it.
                .on_click(cx.listener({
                    let id = entry.id.clone();
                    move |this, event: &ClickEvent, _, cx| {
                        if event.click_count() >= 2 {
                            cx.stop_propagation();
                            this.copy_id(id.clone(), cx);
                        }
                    }
                }))
                // The row context menu (ActionList.tsx:154-168): Copy
                // Action ID, Copy IDEA Action ID (when mapped), Run Action.
                .context_menu({
                    let weak = weak.clone();
                    let id = entry.id.clone();
                    let idea_ids = entry.idea_ids.clone();
                    move |menu, _window, cx: &mut gpui_kit::Context<gpui_kit::component::menu::PopupMenu>| {
                        let tx = i18n::text_catalogs(cx);
                        let copy_id_label = tx.tx("Copy Action ID", &[]);
                        let copy_idea_label = tx.tx("Copy IDEA Action ID", &[]);
                        let run_label = tx.tx("Run Action", &[]);
                        let mut menu = menu.item(PopupMenuItem::new(copy_id_label).on_click({
                            let weak = weak.clone();
                            let id = id.clone();
                            move |_, _, cx| {
                                weak.update(cx, |this, cx| this.copy_id(id.clone(), cx)).ok();
                            }
                        }));
                        if !idea_ids.is_empty() {
                            menu = menu.item(PopupMenuItem::new(copy_idea_label).on_click({
                                let weak = weak.clone();
                                let idea_id = idea_ids[0].clone();
                                move |_, _, cx| {
                                    weak.update(cx, |this, cx| this.copy_id(idea_id.clone(), cx)).ok();
                                }
                            }));
                        }
                        menu.separator().item(PopupMenuItem::new(run_label).on_click({
                            let weak = weak.clone();
                            let id = id.clone();
                            move |_, _, cx| {
                                weak.update(cx, |_, cx| {
                                    cx.emit(VimActionListEvent::RunAction(id.clone()));
                                })
                                .ok();
                            }
                        }))
                    }
                })
                .child(top)
                .child(
                    Label::new(meta_text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui - 1.0))
                        .text_color(theme.ink_secondary()),
                );
            body = body.child(row);
        }
        if entries.is_empty() {
            body = body.child(
                Label::new(empty_label)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_ui))
                    .text_color(theme.ink_secondary()),
            );
        }

        let copied_for_button = selected.map(|sel| entries[sel].id.clone());
        let close = div()
            .id("vim-action-close")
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
                cx.emit(VimActionListEvent::Closed);
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                    cx.stop_propagation();
                    cx.emit(VimActionListEvent::Closed);
                }
            }))
            .child(Label::new(close_label));

        let panel = div()
            .id("vim-action-panel")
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
                    .id("vim-action-header")
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(title_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui + 1.0))
                            .text_color(theme.ink()),
                    )
                    .child(div().flex_1())
                    .child(
                        Label::new(count_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui - 1.0))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            .child(
                div()
                    .id("vim-action-bar")
                    .flex()
                    .w_full()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.one))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        Input::new(&self.filter_input)
                            .h(px(BUTTON_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .flex_1(),
                    ),
            )
            .child(body)
            .child(
                div()
                    .id("vim-action-footer")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .px(px(spacing.two))
                    .py(px(spacing.two))
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(footer_hint)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui - 1.0))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(div().flex_1())
                    .children(copied_for_button.map(|id| {
                        div()
                            .id("vim-action-copy")
                            .role(Role::Button)
                            .aria_label(copy_label.clone())
                            .h(px(BUTTON_HEIGHT))
                            .px(px(spacing.three))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .border_1()
                            .border_color(theme.hairline())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.copy_id(id.clone(), cx);
                            }))
                            .child(Label::new(copy_label.clone()))
                    }))
                    .children(selected.map(|sel| {
                        let id = entries[sel].id.clone();
                        div()
                            .id("vim-action-run")
                            .role(Role::Button)
                            .aria_label(run_label.clone())
                            .h(px(BUTTON_HEIGHT))
                            .px(px(spacing.three))
                            .flex()
                            .items_center()
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .border_1()
                            .border_color(theme.hairline())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink())
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                cx.emit(VimActionListEvent::RunAction(id.clone()));
                            }))
                            .child(Label::new(run_label.clone()))
                    }))
                    .child(close),
            );

        div()
            .id("vim-action-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                // Enter copies the selected action id (ActionList.tsx:140-152);
                // the rest of the navigation rides the same handler.
                let key = event.keystroke.key.as_ref() as &str;
                if key == "enter" {
                    let entries = this.entries(cx);
                    if entries.is_empty() {
                        return;
                    }
                    let sel = this.active.min(entries.len() - 1);
                    let text = entries[sel].id.clone();
                    cx.stop_propagation();
                    this.copy_id(text, cx);
                    return;
                }
                this.handle_key(event, window, cx);
            }))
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

    fn rows() -> Vec<VimActionRow> {
        vec![
            VimActionRow {
                id: "file.settings".into(),
                title: "Settings…".into(),
                category: Some("File".into()),
                keywords: vec!["preferences".into()],
                hidden: false,
                keymap: true,
            },
            VimActionRow {
                id: "editor.toggleSoftWrap".into(),
                title: "Wrap".into(),
                category: Some("Editor".into()),
                keywords: vec![],
                hidden: false,
                keymap: true,
            },
            VimActionRow {
                id: "hidden.row".into(),
                title: "Hidden".into(),
                category: None,
                keywords: vec![],
                hidden: true,
                keymap: false,
            },
            VimActionRow {
                id: "hidden.keymapped".into(),
                title: "Hidden but keymapped".into(),
                category: None,
                keywords: vec![],
                hidden: true,
                keymap: true,
            },
        ]
    }

    fn idea_ids(_id: &str) -> Vec<String> {
        vec![]
    }

    #[test]
    fn entries_skip_hidden_without_keymap_and_sort_by_id() {
        let bindings = vec![("editor.toggleSoftWrap".to_string(), vec!["Meta+W".to_string()])];
        let entries = vim_action_entries(&rows(), &idea_ids, &bindings, "");
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["editor.toggleSoftWrap", "file.settings", "hidden.keymapped"]);
        assert_eq!(entries[0].shortcuts, vec!["⌘W"]);
        assert_eq!(entries[0].raw_keys, vec!["Meta+W"]);
    }

    #[test]
    fn filter_matches_formatted_shortcut_symbols() {
        // formatBinding (keymap.ts:498) feeds the haystack too: "⌘w"
        // matches the formatted chip, not just the raw "meta+w".
        let bindings = vec![("editor.toggleSoftWrap".to_string(), vec!["Meta+W".to_string()])];
        let entries = vim_action_entries(&rows(), &idea_ids, &bindings, "⌘w");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "editor.toggleSoftWrap");
    }

    #[test]
    fn filter_matches_all_whitespace_terms_across_fields() {
        let bindings = vec![];
        let entries = vim_action_entries(&rows(), &idea_ids, &bindings, "settings preferences");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "file.settings");
        // A term matching nothing drops the row.
        let entries = vim_action_entries(&rows(), &idea_ids, &bindings, "settings nomatch");
        assert!(entries.is_empty());
    }

    #[test]
    fn filter_is_case_insensitive_and_covers_idea_ids() {
        let rows = vec![VimActionRow {
            id: "file.settings".into(),
            title: "Settings…".into(),
            category: None,
            keywords: vec![],
            hidden: false,
            keymap: true,
        }];
        let idea = |id: &str| if id == "file.settings" { vec!["ShowSettings".to_string()] } else { Default::default() };
        let entries = vim_action_entries(&rows, &idea, &[], "showsettings");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].idea_ids, vec!["ShowSettings"]);
    }
}
