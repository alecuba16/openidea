//! The three template settings pages (templates/settingsPages.ts):
//! Postfix Completion (PostfixPage.tsx, order 7), File and Code Templates
//! (FileTemplatesPage.tsx, order 26) and Live Templates
//! (LiveTemplatesPage.tsx, order 28). Each page owns its session-local
//! store: the TS app persists them in localStorage (openidea.postfix.v1,
//! openidea.fileTemplates.v1 with its scheme keys, openidea.liveTemplates.v1)
//! while the port keeps edits until restart (templates_builtins.rs's gap).
//! The abbreviation-expansion and New File template-content flows are not
//! part of the port yet: these pages only edit the template tables.

use crate::theme::IslandsTheme;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render,
    Stateful, Styled, Window, div, px,
};
use ide_gpui::platform::i18n;

use super::templates_builtins::{
    BUILTIN_LIVE_TEMPLATES, FileCustomizations, FileTemplate, LiveCustomizations, LiveTemplate, NameStyle,
    POSTFIX_GROUPS, POSTFIX_TEMPLATES, PostfixSettings, TemplateFragment,
};

const FIELD_HEIGHT: f32 = 28.0;

/// One page button (system_pages.rs page_button's shape).
fn page_button(
    cx: &App,
    id: SharedString,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let tx = i18n::text_catalogs(cx);
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(tx.tx(label, &[]))
        .tab_index(0)
        .h(px(IslandsTheme::SPACING.four))
        .px(px(IslandsTheme::SPACING.three))
        .flex()
        .items_center()
        .rounded(px(IslandsTheme::RADIUS.control))
        .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
        .when(!disabled, |b| {
            b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

/// The settings-window events these pages emit: nothing so far. All three
/// pages are self-contained (session-local stores); the enum keeps the
/// window's subscription shape uniform with the other custom pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplatesPageEvent {
    /// Reserved: a future lane wires template edits into the host (for the
    /// New File flow and the expansion engines).
    TemplatesChanged,
}

impl EventEmitter<TemplatesPageEvent> for PostfixPage {}
impl EventEmitter<TemplatesPageEvent> for FileTemplatesPage {}
impl EventEmitter<TemplatesPageEvent> for LiveTemplatesPage {}

/// A small labelled text field row (the TS row label + grow Input).
fn field_row(id: &str, label: &'static str, input: Entity<InputState>, cx: &App) -> gpui_kit::Stateful<Div> {
    let tx = i18n::text_catalogs(cx);
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let typography = IslandsTheme::TYPOGRAPHY;
    div()
        .id(SharedString::from(format!("{id}-row")))
        .flex()
        .items_center()
        .gap(px(IslandsTheme::SPACING.two))
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_secondary()),
        )
        .child(div().flex_1().child(Input::new(&input).h(px(FIELD_HEIGHT))))
}

// ---------------------------------------------------------------------------
// Postfix Completion (PostfixPage.tsx)

/// The Postfix Completion page: the three toggles (postfix/store.ts) and
/// the per-language template browser with its Before/After preview
/// (PostfixPage.tsx PostfixPreview).
pub struct PostfixPage {
    theme: IslandsTheme,
    settings: PostfixSettings,
    /// The selected language group tab (POSTFIX_GROUPS id).
    group: &'static str,
    /// The selected template id per group (PostfixPage selections).
    selections: std::collections::BTreeMap<&'static str, String>,
    focus_handle: FocusHandle,
}

impl PostfixPage {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: PostfixSettings::default(),
            group: POSTFIX_GROUPS[0].0,
            selections: Default::default(),
            focus_handle: cx.focus_handle(),
        }
    }

    /// updatePostfixSettings.
    fn patch(&mut self, patch: impl FnOnce(&mut PostfixSettings), cx: &mut Context<Self>) {
        patch(&mut self.settings);
        cx.notify();
    }

    fn list(&self) -> Vec<&'static super::templates_builtins::PostfixTemplate> {
        super::templates_builtins::postfix_templates_for(self.group, &[])
    }

    fn selected_id(&self) -> String {
        self.selections
            .get(self.group)
            .cloned()
            .unwrap_or_else(|| self.list().first().map(|t| t.id.clone()).unwrap_or_default())
    }
}

impl Render for PostfixPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("postfix-page").flex().flex_col().gap(px(spacing.one));

        // PostfixPage.tsx postfixOptions: the master toggle gates the two
        // dependent ones.
        page = page.child(
            div()
                .id("postfix-options")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Checkbox::new(SharedString::from("postfix-enabled"))
                        .label(tx.tx("Enable postfix completion", &[]))
                        .checked(self.settings.enabled)
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.patch(|s| s.enabled = *on, cx))),
                )
                .child(
                    Checkbox::new(SharedString::from("postfix-completion-list"))
                        .label(tx.tx("Show postfix templates in code completion", &[]))
                        .checked(self.settings.show_in_completion)
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.patch(|s| s.show_in_completion = *on, cx))),
                )
                .child(
                    Checkbox::new(SharedString::from("postfix-expand-tab"))
                        .label(tx.tx("Expand templates with Tab", &[]))
                        .checked(self.settings.expand_with_tab)
                        .on_click(cx.listener(|this, on: &bool, _, cx| this.patch(|s| s.expand_with_tab = *on, cx))),
                ),
        );

        // The language tabs (PostfixPage.tsx tabs role=tablist).
        let group = self.group;
        let mut tabs = div().id("postfix-groups").role(Role::TabList).flex().gap(px(spacing.half));
        for (id, title) in POSTFIX_GROUPS {
            let active = *id == group;
            tabs = tabs.child(
                div()
                    .id(SharedString::from(format!("postfix-group-{id}")))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .tab_index(0)
                    .px(px(spacing.two))
                    .h(px(FIELD_HEIGHT))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.group = id;
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx(title, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        page = page.child(tabs);

        // The template list (role=list) with per-template enable checkboxes.
        let selected_id = self.selected_id();
        let mut rows = Vec::new();
        for t in self.list() {
            let active = t.id == selected_id;
            let tid = t.id.clone();
            let tid_for_click = t.id.clone();
            let disabled = self.settings.disabled.contains(&t.id);
            rows.push(
                div()
                    .id(SharedString::from(format!("postfix-template-{}", t.id)))
                    .role(Role::ListItem)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .h(px(FIELD_HEIGHT))
                    .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .child(
                        Checkbox::new(SharedString::from(format!("postfix-enable-{}", t.id)))
                            .label(format!(".{}", t.key))
                            .aria_label(SharedString::from(format!("{} .{}", tx.tx("Enable", &[]), t.key)))
                            .checked(!disabled)
                            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                // setPostfixTemplateEnabled.
                                let on = *on;
                                this.patch(
                                    |s| {
                                        s.disabled.retain(|d| d != &tid);
                                        if !on {
                                            s.disabled.push(tid.clone());
                                        }
                                    },
                                    cx,
                                );
                            })),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("postfix-choice-{}", t.id)))
                            .role(Role::Button)
                            .aria_label(format!(".{}", t.key))
                            .tab_index(0)
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.selections.insert(this.group, tid_for_click.clone());
                                cx.notify();
                            }))
                            .child(
                                Label::new(format!(".{}", t.key))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            )
                            .child(
                                Label::new(t.description.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    ),
            );
        }
        page = page.child(
            div()
                .id("postfix-template-list")
                .role(Role::List)
                .aria_label(tx.tx("Postfix templates", &[]))
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .children(rows),
        );

        // The selected template's preview (PostfixPreview): Before is
        // `expr.key`; After is the body with $EXPR$/$TYPE$/$PAT$ filled by
        // the TS expandTemplate's predefined values. The port shows the
        // raw body: the expansion engine is not part of the port (an honest
        // gap; live/model.ts expandTemplate).
        let selected = self.list().into_iter().find(|t| t.id == selected_id).or_else(|| self.list().first().copied());
        if let Some(t) = selected {
            let preview = t
                .body
                .replace("$EXPR$", "expr")
                .replace("$TYPE$", "Type")
                .replace("$PAT$", "pattern")
                .replace("$NAME$", "name")
                .replace("$END$", "")
                .replace("$I$", "i");
            page = page.child(
                div()
                    .id("postfix-preview")
                    .aria_label(tx.tx("Template preview", &[]))
                    .flex()
                    .flex_col()
                    .gap(px(spacing.one))
                    .p(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .child(
                        div().flex().gap(px(spacing.two)).child(
                            Label::new(format!(".{} {}", t.key, t.description))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink()),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .child(
                                Label::new(tx.tx("Before", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Label::new(format!("expr.{}", t.key))
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .child(
                                Label::new(tx.tx("After", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(
                                Label::new(preview)
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink()),
                            ),
                    ),
            );
        }
        page
    }
}

// ---------------------------------------------------------------------------
// Live Templates (LiveTemplatesPage.tsx)

/// The Live Templates page: the two options, the grouped, filterable list
/// with enable checkboxes and the selected template's editor
/// (LiveTemplatesPage.tsx TemplateEditor).
pub struct LiveTemplatesPage {
    theme: IslandsTheme,
    custom: LiveCustomizations,
    options: (bool, bool),
    filter: Entity<InputState>,
    /// The selected template id (selectedId).
    selected: Option<String>,
    /// The editor's inputs, rebuilt when the selection changes
    /// (TemplateEditor key={selected.id} remounts).
    editor: Option<LiveEditorInputs>,
    focus_handle: FocusHandle,
}

/// The TemplateEditor's text fields for the selected template
/// (abbreviation, description, group, template text, contexts).
struct LiveEditorInputs {
    template_id: String,
    abbrev: Entity<InputState>,
    description: Entity<InputState>,
    group: Entity<InputState>,
    body: Entity<gpui_kit::component::input::TextareaState>,
    contexts: Entity<InputState>,
}

impl LiveTemplatesPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder("Filter".to_string(), window, cx);
            state
        });
        cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            custom: LiveCustomizations::default(),
            options: (true, true),
            filter,
            selected: None,
            editor: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn templates(&self, cx: &App) -> Vec<LiveTemplate> {
        let q = self.filter.read(cx).value().trim().to_lowercase();
        super::templates_builtins::merge_live_templates(&self.custom)
            .into_iter()
            .filter(|t| {
                q.is_empty() || format!("{} {} {}", t.abbrev, t.description, t.group).to_lowercase().contains(&q)
            })
            .collect()
    }

    /// saveTemplate: overlays a builtin or appends a user template.
    fn save(&mut self, t: LiveTemplate, cx: &mut Context<Self>) {
        self.custom.deleted.retain(|d| d != &t.id);
        self.custom.templates.insert(t.id.clone(), t);
        cx.notify();
    }

    /// removeTemplate: deleting a builtin records the id in `deleted`.
    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.custom.templates.remove(id);
        let builtin = super::templates_builtins::builtin_live_ids().contains(id);
        if builtin && !self.custom.deleted.iter().any(|d| d == id) {
            self.custom.deleted.push(id.to_string());
        }
        cx.notify();
    }

    /// resetTemplate: drops the user's edit of a builtin.
    fn reset(&mut self, id: &str, cx: &mut Context<Self>) {
        self.custom.templates.remove(id);
        self.custom.deleted.retain(|d| d != id);
        cx.notify();
    }

    /// newTemplateId.
    fn new_id(&self) -> String {
        format!("user.{}", self.custom.templates.len() + 1)
    }

    /// Rebuilds the editor inputs for the selected template (the TS
    /// TemplateEditor remount on key={selected.id}).
    fn rebuild_editor(&mut self, t: &LiveTemplate, window: &mut Window, cx: &mut Context<Self>) {
        let abbrev = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(t.abbrev.trim().to_string(), window, cx);
            state
        });
        let description = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(t.description.clone(), window, cx);
            state
        });
        let group = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(t.group.clone(), window, cx);
            state
        });
        let body = cx.new(|cx| {
            let mut state = gpui_kit::component::input::TextareaState::new(window, cx).auto_grow(3, 12);
            state.set_value(t.body.clone(), window, cx);
            state
        });
        let contexts = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(t.contexts.join(", "), window, cx);
            state
        });
        self.editor = Some(LiveEditorInputs { template_id: t.id.clone(), abbrev, description, group, body, contexts });
    }

    /// Applies the editor inputs to the selected template and saves it.
    fn commit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else { return };
        let Some(id) = self.selected.clone() else { return };
        let Some(mut t) =
            self.templates(cx).into_iter().find(|t| t.id == id).or_else(|| self.custom.templates.get(&id).cloned())
        else {
            return;
        };
        let abbrev = editor.abbrev.read(cx).value().trim().to_string();
        if !abbrev.is_empty() {
            t.abbrev = abbrev;
        }
        t.description = editor.description.read(cx).value().to_string();
        let group = editor.group.read(cx).value().trim().to_string();
        t.group = if group.is_empty() { "User".to_string() } else { group };
        t.body = editor.body.read(cx).value().to_string();
        t.contexts = editor
            .contexts
            .read(cx)
            .value()
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let _ = window;
        self.save(t, cx);
    }
}

impl Render for LiveTemplatesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Remount the editor when the selection changed (TemplateEditor's
        // key={selected.id}): done before the catalog borrow below takes
        // `cx` for the rest of the render.
        let editor_matches = self.editor.as_ref().is_some_and(|e| Some(&e.template_id) == self.selected.as_ref());
        if !editor_matches {
            if let Some(id) = self.selected.clone() {
                if let Some(t) = self.templates(cx).iter().find(|t| t.id == id) {
                    let t = t.clone();
                    self.rebuild_editor(&t, window, cx);
                }
            }
        }
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let templates = self.templates(cx);
        let mut page = div().id("live-templates-page").flex().flex_col().gap(px(spacing.one));

        // LiveTemplatesPage.tsx options: expandWithTab, showInCompletion.
        page = page.child(
            div()
                .id("live-options")
                .flex()
                .flex_col()
                .gap(px(spacing.half))
                .child(
                    Checkbox::new(SharedString::from("live-expand-tab"))
                        .label(tx.tx("Expand abbreviations with Tab", &[]))
                        .checked(self.options.0)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.options.0 = *on;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new(SharedString::from("live-completion-list"))
                        .label(tx.tx("Show live templates in code completion", &[]))
                        .checked(self.options.1)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            this.options.1 = *on;
                            cx.notify();
                        })),
                ),
        );

        // The toolbar: Add / Duplicate / Remove and the filter
        // (LiveTemplatesPage.tsx toolbar).
        let has_selected = self.selected.is_some();
        let mut toolbar = div()
            .id("live-toolbar")
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .child(page_button(
                cx,
                "live-add-template".into(),
                "Add Template",
                false,
                cx.listener(|this, _, window, cx| {
                    let id = this.new_id();
                    let t = LiveTemplate {
                        id: id.clone(),
                        group: "User".into(),
                        abbrev: "abbr".into(),
                        description: String::new(),
                        body: "$END$".into(),
                        contexts: vec!["any".into()],
                        enabled: None,
                        variables: Vec::new(),
                    };
                    this.save(t, cx);
                    this.selected = Some(id);
                    let templates = this.templates(cx);
                    if let Some(t) = templates.iter().find(|t| Some(&t.id) == this.selected.as_ref()) {
                        this.rebuild_editor(t, window, cx);
                    }
                }),
            ))
            .child(page_button(
                cx,
                "live-duplicate-template".into(),
                "Duplicate Template",
                !has_selected,
                cx.listener(|this, _, window, cx| {
                    let Some(id) = this.selected.clone() else { return };
                    let Some(t) = this.templates(cx).into_iter().find(|t| t.id == id) else { return };
                    let copy = LiveTemplate {
                        id: this.new_id(),
                        abbrev: "ABBREVIATION".into(),
                        contexts: t.contexts.clone(),
                        variables: t.variables.clone(),
                        ..t
                    };
                    let id = copy.id.clone();
                    this.save(copy, cx);
                    this.selected = Some(id);
                    let templates = this.templates(cx);
                    if let Some(t) = templates.iter().find(|t| Some(&t.id) == this.selected.as_ref()) {
                        this.rebuild_editor(t, window, cx);
                    }
                }),
            ))
            .child(page_button(
                cx,
                "live-remove-template".into(),
                "Remove Template",
                !has_selected,
                cx.listener(|this, _, _, cx| {
                    let Some(id) = this.selected.clone() else { return };
                    this.remove(&id, cx);
                    this.selected = None;
                    this.editor = None;
                }),
            ))
            .child(div().flex_1().child(Input::new(&self.filter).h(px(FIELD_HEIGHT))));
        toolbar = toolbar.child(Label::new(tx.tx("Filter", &[])).font_family(typography.font_ui));
        let _ = &mut toolbar;
        page = page.child(toolbar);

        // The grouped list (groupTemplates: groups in first-appearance
        // order).
        let mut list = div()
            .id("live-template-list")
            .role(Role::ListBox)
            .aria_label(tx.tx("Live templates", &[]))
            .flex()
            .flex_col()
            .gap(px(spacing.half));
        let mut groups: Vec<(String, Vec<LiveTemplate>)> = Vec::new();
        for t in templates.iter() {
            match groups.iter_mut().find(|(g, _)| g == &t.group) {
                Some((_, list)) => list.push(t.clone()),
                None => groups.push((t.group.clone(), vec![t.clone()])),
            }
        }
        for (group, items) in &groups {
            list = list.child(
                Label::new(group.clone())
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.ink_secondary()),
            );
            for t in items {
                let active = Some(t.id.clone()) == self.selected;
                let tid = t.id.clone();
                let tid_toggle = t.id.clone();
                let enabled = t.enabled.unwrap_or(true);
                let modified = super::templates_builtins::builtin_live_ids().contains(t.id.as_str())
                    && self.custom.templates.contains_key(&t.id);
                list = list.child(
                    div()
                        .id(SharedString::from(format!("live-template-{}", t.id)))
                        .role(Role::ListBoxOption)
                        .aria_selected(active)
                        .flex()
                        .items_center()
                        .gap(px(spacing.two))
                        .h(px(FIELD_HEIGHT))
                        .rounded(px(IslandsTheme::RADIUS.control))
                        .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.selected = Some(tid.clone());
                            let templates = this.templates(cx);
                            if let Some(t) = templates.iter().find(|t| t.id == *tid) {
                                this.rebuild_editor(t, window, cx);
                            }
                        }))
                        .child(
                            Checkbox::new(SharedString::from(format!("live-enable-{}", t.id)))
                                .label(t.abbrev.clone())
                                .checked(enabled)
                                .on_click(cx.listener(move |this, on: &bool, window, cx| {
                                    let mut t = this.templates(cx).into_iter().find(|t| t.id == *tid_toggle).unwrap();
                                    t.enabled = Some(*on);
                                    this.save(t, cx);
                                    let _ = window;
                                })),
                        )
                        .child(
                            Label::new(t.abbrev.clone())
                                .font_family(typography.font_mono)
                                .text_size(px(typography.fs_small))
                                .text_color(if modified { theme.accent() } else { theme.ink() }),
                        )
                        .child(
                            Label::new(t.description.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        ),
                );
            }
        }
        page = page.child(list);

        // The editor (TemplateEditor) or the empty state (the remount above
        // already ran).
        if let Some(editor) = self.editor.as_ref() {
            let id = editor.template_id.clone();
            let builtin = super::templates_builtins::builtin_live_ids().contains(id.as_str());
            let modified = builtin && self.custom.templates.contains_key(&id);
            let mut body = div()
                .id("live-template-editor")
                .flex()
                .flex_col()
                .gap(px(spacing.one))
                .p(px(spacing.two))
                .rounded(px(IslandsTheme::RADIUS.small))
                .bg(theme.island())
                .border_1()
                .border_color(theme.hairline())
                .child(field_row("live-abbrev", "Abbreviation", editor.abbrev.clone(), cx))
                .child(field_row("live-description", "Description", editor.description.clone(), cx))
                .child(field_row("live-group", "Group", editor.group.clone(), cx))
                .child(
                    div()
                        .id("live-body-row")
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .child(
                            Label::new(tx.tx("Template text", &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_secondary()),
                        )
                        .child(gpui_kit::component::input::Textarea::new(&editor.body)),
                )
                .child(field_row("live-contexts", "Contexts", editor.contexts.clone(), cx));
            if modified {
                let rid = id.clone();
                body = body.child(page_button(
                    cx,
                    "live-restore-default".into(),
                    "Restore Default",
                    false,
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.reset(&rid, cx);
                        this.editor = None;
                    }),
                ));
            }
            // The edits commit when the fields change (saveTemplate on each
            // input's onChange).
            let editor_ids = "live-template-editor";
            let _ = editor_ids;
            page = page.child(
                div()
                    .id(SharedString::from(format!("live-editor-commit-{id}")))
                    .on_mouse_up(gpui_kit::gpui::MouseButton::Left, {
                        let _ = &id;
                        cx.listener(|this, _, window, cx| {
                            this.commit_editor(window, cx);
                        })
                    })
                    .child(body),
            );
        } else {
            page = page.child(
                div()
                    .id("live-empty")
                    .p(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.small))
                    .bg(theme.island())
                    .border_1()
                    .border_color(theme.hairline())
                    .child(
                        Label::new(tx.tx("Select a template to edit it", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
        }
        page
    }
}

// ---------------------------------------------------------------------------
// File and Code Templates (FileTemplatesPage.tsx)

/// The Files / Includes / Code tabs (FileTemplatesPage.tsx TABS).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FilesTab {
    Files,
    Includes,
    Code,
}

/// The File and Code Templates page: the scheme toggle (Default/Project),
/// the three tabs and each tab's list + editor split.
pub struct FileTemplatesPage {
    theme: IslandsTheme,
    /// TemplateScheme: the Project scheme is a per-project copy in TS; the
    /// port keeps both schemes session-local (store.ts's scheme keys gap).
    scheme: bool,
    custom: FileCustomizations,
    tab: FilesTab,
    selected_template: Option<String>,
    selected_include: Option<String>,
    selected_code: Option<String>,
    /// The active kind row of the selected template (FileTemplateEditor
    /// kindIdx).
    kind_index: usize,
    editor: Option<FileEditorInputs>,
    /// The selected include's body editor (IncludeEditor's textarea,
    /// rebuilt on selection change).
    include_editor: Option<IncludeEditorInputs>,
    /// The selected code template's body editor (CodeTab's textarea).
    code_editor: Option<CodeEditorInputs>,
    focus_handle: FocusHandle,
}

struct IncludeEditorInputs {
    name: String,
    body: Entity<gpui_kit::component::input::TextareaState>,
}

struct CodeEditorInputs {
    name: String,
    body: Entity<gpui_kit::component::input::TextareaState>,
}

struct FileEditorInputs {
    template_id: String,
    kind_index: usize,
    name: Entity<InputState>,
    extension: Entity<InputState>,
    kind_label: Entity<InputState>,
    body: Entity<gpui_kit::component::input::TextareaState>,
}

impl FileTemplatesPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = window;
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            scheme: false,
            custom: FileCustomizations::default(),
            tab: FilesTab::Files,
            selected_template: None,
            selected_include: None,
            selected_code: None,
            kind_index: 0,
            editor: None,
            include_editor: None,
            code_editor: None,
            focus_handle: cx.focus_handle(),
        }
    }

    fn templates(&self) -> Vec<FileTemplate> {
        super::templates_builtins::merge_file_templates(&self.custom)
    }

    fn includes(&self) -> Vec<TemplateFragment> {
        super::templates_builtins::merge_includes(&self.custom)
    }

    fn code(&self) -> Vec<TemplateFragment> {
        super::templates_builtins::merge_code_templates(&self.custom)
    }

    /// saveFileTemplate.
    fn save_template(&mut self, t: FileTemplate, cx: &mut Context<Self>) {
        self.custom.deleted.retain(|d| d != &t.id);
        self.custom.templates.insert(t.id.clone(), t);
        cx.notify();
    }

    /// removeFileTemplate.
    fn remove_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.custom.templates.remove(id);
        let builtin = super::templates_builtins::is_builtin_file_template(id);
        if builtin && !self.custom.deleted.iter().any(|d| d == id) {
            self.custom.deleted.push(id.to_string());
        }
        cx.notify();
    }

    /// resetFileTemplate.
    fn reset_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.custom.templates.remove(id);
        self.custom.deleted.retain(|d| d != id);
        cx.notify();
    }

    /// saveInclude.
    fn save_include(&mut self, f: TemplateFragment, previous: Option<String>, cx: &mut Context<Self>) {
        let name = f.name.clone();
        if let Some(previous) = previous {
            self.custom.includes.remove(&previous);
            if super::templates_builtins::is_builtin_include(&previous)
                && !self.custom.deleted_includes.iter().any(|d| d == &previous)
            {
                self.custom.deleted_includes.push(previous);
            }
        }
        self.custom.deleted_includes.retain(|d| d != &name);
        self.custom.includes.insert(name, f);
        cx.notify();
    }

    /// removeInclude.
    fn remove_include(&mut self, name: &str, cx: &mut Context<Self>) {
        self.custom.includes.remove(name);
        let builtin = super::templates_builtins::is_builtin_include(name);
        if builtin && !self.custom.deleted_includes.iter().any(|d| d == name) {
            self.custom.deleted_includes.push(name.to_string());
        }
        cx.notify();
    }

    /// saveCodeTemplate.
    fn save_code(&mut self, name: &str, body: String, cx: &mut Context<Self>) {
        self.custom.code.insert(name.to_string(), body);
        cx.notify();
    }

    /// Rebuilds the include body editor for the selected include
    /// (IncludeEditor's remount on selection change).
    fn rebuild_include_editor(&mut self, name: &str, body: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| {
            let mut state = gpui_kit::component::input::TextareaState::new(window, cx).auto_grow(3, 12);
            state.set_value(body, window, cx);
            state
        });
        let subscribed = state.clone();
        let name = name.to_string();
        let name_for_sub = name.clone();
        cx.subscribe(&state, move |this, _, _: &InputEvent, cx| {
            let body = subscribed.read(cx).value().to_string();
            this.save_include(
                TemplateFragment { name: name_for_sub.clone(), description: String::new(), body },
                None,
                cx,
            );
        })
        .detach();
        self.include_editor = Some(IncludeEditorInputs { name, body: state });
    }

    /// Rebuilds the code template body editor for the selected entry
    /// (CodeTab's editor remount).
    fn rebuild_code_editor(&mut self, name: &str, body: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| {
            let mut state = gpui_kit::component::input::TextareaState::new(window, cx).auto_grow(3, 12);
            state.set_value(body, window, cx);
            state
        });
        let subscribed = state.clone();
        let name = name.to_string();
        let name_for_sub = name.clone();
        cx.subscribe(&state, move |this, _, _: &InputEvent, cx| {
            let body = subscribed.read(cx).value().to_string();
            this.save_code(&name_for_sub, body, cx);
        })
        .detach();
        self.code_editor = Some(CodeEditorInputs { name, body: state });
    }

    fn rebuild_editor(&mut self, t: &FileTemplate, kind_index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let kind = t.kinds.get(kind_index.min(t.kinds.len().saturating_sub(1)));
        let Some(kind) = kind else {
            self.editor = None;
            return;
        };
        let mut make = |value: &str| {
            cx.new(|cx| {
                let mut state = InputState::new(window, cx);
                state.set_value(value.to_string(), window, cx);
                state
            })
        };
        let name_input = make(&t.name);
        let extension_input = make(&t.extension);
        let kind_label_input = make(&kind.label);
        let body = cx.new(|cx| {
            let mut state = gpui_kit::component::input::TextareaState::new(window, cx).auto_grow(3, 12);
            state.set_value(kind.body.clone(), window, cx);
            state
        });
        self.kind_index = kind_index.min(t.kinds.len().saturating_sub(1));
        self.editor = Some(FileEditorInputs {
            template_id: t.id.clone(),
            kind_index,
            name: name_input,
            extension: extension_input,
            kind_label: kind_label_input,
            body,
        });
    }

    /// Applies the editor inputs to the selected template's active kind and
    /// saves it (FileTemplateEditor update/updateKind on each onChange).
    fn commit_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_ref() else { return };
        let Some(id) = self.selected_template.clone() else { return };
        let Some(mut t) = self.templates().into_iter().find(|t| t.id == id) else { return };
        let kind_index = self.kind_index.min(t.kinds.len().saturating_sub(1));
        t.name = editor.name.read(cx).value().to_string();
        t.extension = editor.extension.read(cx).value().trim().trim_start_matches('.').to_string();
        if let Some(kind) = t.kinds.get_mut(kind_index) {
            kind.label = editor.kind_label.read(cx).value().to_string();
            kind.body = editor.body.read(cx).value().to_string();
        }
        let _ = window;
        self.save_template(t, cx);
    }
}

impl Render for FileTemplatesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Remount the editors when the selections changed (the TS editors'
        // remounts on selection change): done before the catalog borrow
        // below takes `cx` for the rest of the render.
        let editor_matches = self.editor.as_ref().is_some_and(|e| {
            Some(&e.template_id) == self.selected_template.as_ref() && e.kind_index == self.kind_index
        });
        if !editor_matches {
            if let Some(id) = self.selected_template.clone() {
                if let Some(t) = self.templates().iter().find(|t| t.id == id) {
                    let t = t.clone();
                    let kind_index = self.kind_index;
                    self.rebuild_editor(&t, kind_index, window, cx);
                }
            }
        }
        let include_matches =
            self.include_editor.as_ref().is_some_and(|e| Some(&e.name) == self.selected_include.as_ref());
        if !include_matches {
            if let Some(name) = self.selected_include.clone() {
                if let Some(f) = self.includes().iter().find(|f| f.name == name) {
                    self.rebuild_include_editor(&f.name, f.body.clone(), window, cx);
                }
            }
        }
        let code_matches = self.code_editor.as_ref().is_some_and(|e| Some(&e.name) == self.selected_code.as_ref());
        if !code_matches {
            if let Some(name) = self.selected_code.clone() {
                if let Some(f) = self.code().iter().find(|f| f.name == name) {
                    self.rebuild_code_editor(&f.name, f.body.clone(), window, cx);
                }
            }
        }
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut page = div().id("file-templates-page").flex().flex_col().gap(px(spacing.one));

        // The scheme toggle (FileTemplatesPage.tsx Scheme select). The
        // Project scheme stays a session-local copy: TS seeds it from
        // Default per project root (store.ts setTemplateScheme).
        let scheme_project = self.scheme;
        page = page.child(
            div()
                .id("file-templates-scheme-row")
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .child(
                    Label::new(tx.tx("Scheme", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(page_button(
                    cx,
                    "file-templates-scheme-default".into(),
                    "Default",
                    !scheme_project,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.scheme = false;
                        cx.notify();
                    }),
                ))
                .child(page_button(
                    cx,
                    "file-templates-scheme-project".into(),
                    "Project",
                    scheme_project,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.scheme = true;
                        cx.notify();
                    }),
                ))
                .when(scheme_project, |b| {
                    b.child(
                        Label::new(tx.tx("Templates of this project only", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                }),
        );

        // The tabs (Tabs items: Files / Includes / Code).
        let mut tabs = div().id("file-templates-tabs").role(Role::TabList).flex().gap(px(spacing.half));
        for (tab, label) in [(FilesTab::Files, "Files"), (FilesTab::Includes, "Includes"), (FilesTab::Code, "Code")] {
            let active = self.tab == tab;
            tabs = tabs.child(
                div()
                    .id(SharedString::from(format!("file-templates-tab-{label}")))
                    .role(Role::Tab)
                    .aria_selected(active)
                    .tab_index(0)
                    .px(px(spacing.two))
                    .h(px(FIELD_HEIGHT))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                    .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.tab = tab;
                        this.editor = None;
                        cx.notify();
                    }))
                    .child(
                        Label::new(tx.tx(label, &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small)),
                    ),
            );
        }
        page = page.child(tabs);

        match self.tab {
            FilesTab::Files => {
                // The toolbar (Add / Remove Template).
                let has_selected = self.selected_template.is_some();
                page = page.child(
                    div()
                        .id("file-templates-toolbar")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(page_button(
                            cx,
                            "file-templates-add".into(),
                            "Add Template",
                            false,
                            cx.listener(|this, _, window, cx| {
                                let id = format!("user.{}", this.custom.templates.len() + 1);
                                let t = FileTemplate {
                                    id: id.clone(),
                                    name: "New Template".into(),
                                    icon: "file".into(),
                                    extension: "txt".into(),
                                    name_style: NameStyle::Asis,
                                    kinds: vec![super::templates_builtins::TemplateKind {
                                        id: "default".into(),
                                        label: "Default".into(),
                                        body: "$END$\n".into(),
                                    }],
                                    enabled: None,
                                    reformat: false,
                                };
                                this.save_template(t, cx);
                                this.selected_template = Some(id);
                                this.kind_index = 0;
                                let templates = this.templates();
                                if let Some(t) =
                                    templates.iter().find(|t| Some(&t.id) == this.selected_template.as_ref())
                                {
                                    let t = t.clone();
                                    this.rebuild_editor(&t, 0, window, cx);
                                }
                            }),
                        ))
                        .child(page_button(
                            cx,
                            "file-templates-remove".into(),
                            "Remove Template",
                            !has_selected,
                            cx.listener(|this, _, _, cx| {
                                let Some(id) = this.selected_template.clone() else { return };
                                this.remove_template(&id, cx);
                                this.selected_template = None;
                                this.editor = None;
                            }),
                        )),
                );

                // The template list.
                let mut rows = Vec::new();
                for t in self.templates() {
                    let active = Some(t.id.clone()) == self.selected_template;
                    let tid = t.id.clone();
                    let tid_toggle = t.id.clone();
                    let enabled = t.enabled.unwrap_or(true);
                    let modified = super::templates_builtins::is_builtin_file_template(&t.id)
                        && self.custom.templates.contains_key(&t.id);
                    rows.push(
                        div()
                            .id(SharedString::from(format!("file-template-{}", t.id)))
                            .role(Role::ListBoxOption)
                            .aria_selected(active)
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .h(px(FIELD_HEIGHT))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.selected_template = Some(tid.clone());
                                this.kind_index = 0;
                                let templates = this.templates();
                                if let Some(t) = templates.iter().find(|t| t.id == *tid) {
                                    let t = t.clone();
                                    this.rebuild_editor(&t, 0, window, cx);
                                }
                            }))
                            .child(
                                Checkbox::new(SharedString::from(format!("file-template-enable-{}", t.id)))
                                    .label(t.name.clone())
                                    .checked(enabled)
                                    .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                        let mut t = this.templates().into_iter().find(|t| t.id == *tid_toggle).unwrap();
                                        t.enabled = Some(*on);
                                        this.save_template(t, cx);
                                    })),
                            )
                            .child(
                                Label::new(t.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if modified { theme.accent() } else { theme.ink() }),
                            ),
                    );
                }
                page = page.child(
                    div()
                        .id("file-template-list")
                        .role(Role::ListBox)
                        .aria_label(tx.tx("File templates", &[]))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .children(rows),
                );

                // The editor (FileTemplateEditor) or the empty state (the
                // remount at the top of render already ran).
                if let Some(editor) = self.editor.as_ref() {
                    let Some(id) = self.selected_template.clone() else {
                        return page;
                    };
                    let merged = self.templates();
                    let Some(t) = merged.iter().find(|t| t.id == id) else {
                        return page;
                    };
                    let kind_index = self.kind_index.min(t.kinds.len().saturating_sub(1));
                    let builtin = super::templates_builtins::is_builtin_file_template(&id);
                    let modified = builtin && self.custom.templates.contains_key(&id);
                    let mut editor_el = div()
                        .id("file-template-editor")
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .p(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .child(field_row("file-template-name", "Name", editor.name.clone(), cx))
                        .child(field_row("file-template-extension", "Extension", editor.extension.clone(), cx));

                    // The kind tabs (Kinds role=tablist with the label and
                    // body of the active kind).
                    let mut kinds_el =
                        div().id("file-template-kinds").role(Role::TabList).flex().flex_col().gap(px(spacing.one));
                    let mut kind_tabs = div().flex().gap(px(spacing.half));
                    for (i, k) in t.kinds.iter().enumerate() {
                        let active = i == kind_index;
                        kind_tabs = kind_tabs.child(
                            div()
                                .id(SharedString::from(format!("file-template-kind-{}", k.id)))
                                .role(Role::Tab)
                                .aria_selected(active)
                                .tab_index(0)
                                .px(px(spacing.two))
                                .h(px(FIELD_HEIGHT))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.control))
                                .text_color(if active { theme.ink() } else { theme.ink_secondary() })
                                .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    let Some(id) = this.selected_template.clone() else { return };
                                    let kind_index = i;
                                    if let Some(t) = this.templates().iter().find(|t| t.id == id) {
                                        let t = t.clone();
                                        this.rebuild_editor(&t, kind_index, window, cx);
                                    }
                                }))
                                .child(
                                    Label::new(k.label.clone())
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_small)),
                                ),
                        );
                    }
                    kinds_el = kinds_el.child(kind_tabs).child(field_row(
                        "file-template-kind-label",
                        "Kind label",
                        editor.kind_label.clone(),
                        cx,
                    ));
                    editor_el = editor_el.child(kinds_el).child(
                        div()
                            .id("file-template-body-row")
                            .flex()
                            .flex_col()
                            .gap(px(spacing.half))
                            .child(
                                Label::new(tx.tx("Template body", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            )
                            .child(gpui_kit::component::input::Textarea::new(&editor.body)),
                    );
                    if modified {
                        let rid = id.clone();
                        editor_el = editor_el.child(page_button(
                            cx,
                            "file-template-restore".into(),
                            "Restore Default",
                            false,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.reset_template(&rid, cx);
                                this.editor = None;
                            }),
                        ));
                    }
                    page = page.child(
                        div()
                            .id(SharedString::from(format!("file-editor-commit-{id}")))
                            .on_mouse_up(
                                gpui_kit::gpui::MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.commit_editor(window, cx)),
                            )
                            .child(editor_el),
                    );
                } else {
                    page = page.child(
                        div()
                            .id("file-templates-empty")
                            .p(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .bg(theme.island())
                            .border_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx("Select a template to edit it", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                }
            }
            FilesTab::Includes => {
                // The toolbar (Add / Remove Include).
                let has_selected = self.selected_include.is_some();
                page = page.child(
                    div()
                        .id("includes-toolbar")
                        .flex()
                        .items_center()
                        .gap(px(spacing.one))
                        .child(page_button(
                            cx,
                            "includes-add".into(),
                            "Add Include",
                            false,
                            cx.listener(|this, _, _, cx| {
                                let mut name = "New Include".to_string();
                                let mut i = 2;
                                while this.includes().iter().any(|f| f.name == name) {
                                    name = format!("New Include {i}");
                                    i += 1;
                                }
                                let f = TemplateFragment {
                                    name: name.clone(),
                                    description: String::new(),
                                    body: String::new(),
                                };
                                this.save_include(f, None, cx);
                                this.selected_include = Some(name);
                            }),
                        ))
                        .child(page_button(
                            cx,
                            "includes-remove".into(),
                            "Remove Include",
                            !has_selected,
                            cx.listener(|this, _, _, cx| {
                                let Some(name) = this.selected_include.clone() else { return };
                                this.remove_include(&name, cx);
                                this.selected_include = None;
                            }),
                        )),
                );

                let mut rows = Vec::new();
                for f in self.includes() {
                    let active = Some(f.name.clone()) == self.selected_include;
                    let fname = f.name.clone();
                    let modified = super::templates_builtins::is_builtin_include(&f.name)
                        && self.custom.includes.contains_key(&f.name);
                    rows.push(
                        div()
                            .id(SharedString::from(format!("include-{}", f.name)))
                            .role(Role::ListBoxOption)
                            .aria_selected(active)
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .h(px(FIELD_HEIGHT))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.selected_include = Some(fname.clone());
                                if let Some(f) = this.includes().iter().find(|f| f.name == *fname) {
                                    this.rebuild_include_editor(&f.name, f.body.clone(), window, cx);
                                }
                                cx.notify();
                            }))
                            .child(
                                Label::new(f.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if modified { theme.accent() } else { theme.ink() }),
                            ),
                    );
                }
                page = page.child(
                    div()
                        .id("include-list")
                        .role(Role::ListBox)
                        .aria_label(tx.tx("Includes", &[]))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .children(rows),
                );

                // The include editor (IncludeEditor): the body textarea
                // commits through its InputEvent subscription (the TS
                // onChange per keystroke; the remount at the top of render
                // already ran).
                if let Some(editor) = self.include_editor.as_ref() {
                    let name = editor.name.clone();
                    let builtin = super::templates_builtins::is_builtin_include(&name);
                    let modified = builtin && self.custom.includes.contains_key(&name);
                    let mut editor_el = div()
                        .id("include-editor")
                        .flex()
                        .flex_col()
                        .gap(px(spacing.one))
                        .p(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.small))
                        .bg(theme.island())
                        .border_1()
                        .border_color(theme.hairline())
                        .child(
                            Label::new(name.clone())
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.ink()),
                        )
                        .child(gpui_kit::component::input::Textarea::new(&editor.body));
                    if modified {
                        let rname = name.clone();
                        editor_el = editor_el.child(page_button(
                            cx,
                            "include-restore".into(),
                            "Restore Default",
                            false,
                            cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.custom.includes.remove(&rname);
                                this.custom.deleted_includes.retain(|d| d != &rname);
                                cx.notify();
                            }),
                        ));
                    }
                    page = page.child(editor_el);
                } else {
                    page = page.child(
                        div()
                            .id("includes-empty")
                            .p(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .bg(theme.island())
                            .border_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx("Select a template to edit it", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                }
            }
            FilesTab::Code => {
                let mut rows = Vec::new();
                for f in self.code() {
                    let active = Some(f.name.clone()) == self.selected_code;
                    let fname = f.name.clone();
                    let modified = self.custom.code.contains_key(&f.name);
                    rows.push(
                        div()
                            .id(SharedString::from(format!("code-template-{}", f.name)))
                            .role(Role::ListBoxOption)
                            .aria_selected(active)
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .h(px(FIELD_HEIGHT))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .when(active, |b| b.bg(theme.palette.bg_tree_hover))
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.selected_code = Some(fname.clone());
                                if let Some(f) = this.code().iter().find(|f| f.name == *fname) {
                                    this.rebuild_code_editor(&f.name, f.body.clone(), window, cx);
                                }
                                cx.notify();
                            }))
                            .child(
                                Label::new(f.name.clone())
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(if modified { theme.accent() } else { theme.ink() }),
                            ),
                    );
                }
                page = page.child(
                    div()
                        .id("code-template-list")
                        .role(Role::ListBox)
                        .aria_label(tx.tx("Code templates", &[]))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .children(rows),
                );

                // The code template editor (CodeTab's editor): the body
                // textarea commits through its InputEvent subscription (the
                // remount at the top of render already ran).
                if let Some(editor) = self.code_editor.as_ref() {
                    let name = editor.name.clone();
                    if let Some(f) = self.code().iter().find(|f| f.name == name) {
                        let modified = self.custom.code.contains_key(&name);
                        let mut editor_el = div()
                            .id("code-template-editor")
                            .flex()
                            .flex_col()
                            .gap(px(spacing.one))
                            .p(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .bg(theme.island())
                            .border_1()
                            .border_color(theme.hairline());
                        if !f.description.is_empty() {
                            editor_el = editor_el.child(
                                div()
                                    .flex()
                                    .gap(px(spacing.half))
                                    .child(
                                        Label::new(tx.tx("Used by", &[]))
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink_secondary()),
                                    )
                                    .child(
                                        Label::new(f.description.clone())
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_small))
                                            .text_color(theme.ink()),
                                    ),
                            );
                        }
                        editor_el = editor_el.child(gpui_kit::component::input::Textarea::new(&editor.body));
                        if modified {
                            let rname = name.clone();
                            editor_el = editor_el.child(page_button(
                                cx,
                                "code-template-restore".into(),
                                "Restore Default",
                                false,
                                cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.custom.code.remove(&rname);
                                    cx.notify();
                                }),
                            ));
                        }
                        page = page.child(editor_el);
                    }
                } else {
                    page = page.child(
                        div()
                            .id("code-templates-empty")
                            .p(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.small))
                            .bg(theme.island())
                            .border_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(tx.tx("Select a template to edit it", &[]))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            ),
                    );
                }
            }
        }
        page
    }
}
