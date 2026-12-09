//! The Settings › Appearance & Behavior › File Colors and › Scopes pages:
//! ScopesBody.tsx's two editors over `settings.scopes` (NamedScope) and
//! `settings.fileColors` (FileColorSettings). Both are project settings
//! (scopes.ts projectScope, defaultScope project); commits go through the
//! same `settings_set` route the row pages use, Project scope.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::{FileColor, FileColorSettings, NamedScope, Settings};
use ide_gpui::platform::i18n;

// ---------------------------------------------------------------------------
// Plain data (fileColors.ts / ScopesBody.tsx ported).

/// Scopes every project has, by name (scopes.ts:28 BUILTIN_SCOPES).
pub const BUILTIN_SCOPES: &[&str] = &["Project Files", "Production", "Tests", "Non-Project Files"];

/// The palette names a stored colour holds (fileColors.ts:8), with the
/// labels their rows show (ScopesBody.tsx COLOR_LABELS).
pub const FILE_COLOR_NAMES: &[(&str, &str)] = &[
    ("blue", "Blue"),
    ("green", "Green"),
    ("orange", "Orange"),
    ("rose", "Rose"),
    ("violet", "Violet"),
    ("yellow", "Yellow"),
    ("gray", "Gray"),
];

/// The label a stored colour name shows; unknown text stays as-is.
pub fn color_label(color: &str) -> &str {
    FILE_COLOR_NAMES.iter().find(|(name, _)| *name == color).map(|(_, label)| *label).unwrap_or(color)
}

/// A pattern for exactly `rel` (a folder: everything in it), or None when
/// the path holds characters a pattern cannot (fileColors.ts pathPattern).
pub fn path_pattern(rel: &str, dir: bool) -> Option<String> {
    if rel.is_empty() || rel.chars().any(|c| matches!(c, ' ' | '(' | ')' | '|' | '&' | '!' | '*' | '[' | ']')) {
        return None;
    }
    Some(if dir { format!("file:{rel}//*") } else { format!("file:{rel}") })
}

/// A fresh name not taken yet: `Scope`, `Scope 2`, ... (ScopesBody.tsx
/// freshName).
pub fn fresh_scope_name(taken: &[String]) -> String {
    for n in 1.. {
        let name = if n == 1 { "Scope".to_string() } else { format!("Scope {n}") };
        if !taken.contains(&name) {
            return name;
        }
    }
    unreachable!()
}

/// The colour given to `rel` itself through its own scope (fileColors.ts
/// ownFileColor), or None.
pub fn own_file_color(settings: &Settings, rel: &str, dir: bool) -> Option<String> {
    let pattern = path_pattern(rel, dir)?;
    let scope = settings.scopes.iter().find(|s| s.name == rel && s.pattern == pattern)?;
    settings.file_colors.colors.iter().find(|c| c.scope == scope.name).map(|c| c.color.clone())
}

/// The project's scopes and File Colors with `rel` given `color` (first in
/// the list, so it wins over broader scopes), or with that colour and its
/// scope removed (fileColors.ts withOwnFileColor).
pub fn with_own_file_color(
    settings: &Settings,
    rel: &str,
    dir: bool,
    color: Option<&str>,
) -> Option<(Vec<NamedScope>, FileColorSettings)> {
    let pattern = path_pattern(rel, dir)?;
    let mut scopes: Vec<NamedScope> = settings.scopes.iter().filter(|s| s.name != rel).cloned().collect();
    let mut file_colors = settings.file_colors.clone();
    file_colors.colors.retain(|c| c.scope != rel);
    if let Some(color) = color {
        scopes.push(NamedScope { name: rel.to_string(), pattern });
        file_colors.colors.insert(0, FileColor { scope: rel.to_string(), color: color.to_string() });
    }
    Some((scopes, file_colors))
}

/// Swaps list entries at `index` and `index + d`, or None when out of
/// bounds (ScopesBody.tsx moved).
pub fn moved<T: Clone>(list: &[T], index: usize, d: isize) -> Option<Vec<T>> {
    let j = index as isize + d;
    if index >= list.len() || j < 0 || j as usize >= list.len() {
        return None;
    }
    let mut next = list.to_vec();
    next.swap(index, j as usize);
    Some(next)
}

/// The scope names the File Colors scope select offers: built-ins plus the
/// project's custom scopes (ScopesBody.tsx scopeOptions).
pub fn scope_names(settings: &Settings) -> Vec<String> {
    let mut out: Vec<String> = BUILTIN_SCOPES.iter().map(|s| s.to_string()).collect();
    for scope in &settings.scopes {
        if !out.contains(&scope.name) {
            out.push(scope.name.clone());
        }
    }
    out
}

/// The scope a new File Colors row takes: the first scope name without a
/// colour (ScopesBody.tsx onAdd).
pub fn next_file_color_scope(settings: &Settings) -> String {
    scope_names(settings)
        .into_iter()
        .find(|n| !settings.file_colors.colors.iter().any(|c| c.scope == *n))
        .unwrap_or_else(|| BUILTIN_SCOPES[0].to_string())
}

// ---------------------------------------------------------------------------
// The pages' shared plumbing.

/// Both editors persist one project-scope key with raw JSON; the settings
/// window owns the connection and refreshes the pages from the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopesPageEvent {
    /// Commit `key` (Project scope) with `raw` JSON text.
    Commit(String, String),
}

/// The File Colors page: the three toggles, the scope → colour list and
/// the selected row's colour swatches (ScopesBody.tsx FileColorsEditor).
pub struct FileColorsPage {
    theme: crate::theme::IslandsTheme,
    settings: Settings,
    selected: usize,
    focus_handle: FocusHandle,
}

/// The Scopes page: the named-scope list with its toolbar and the selected
/// scope's Name / Pattern fields (ScopesBody.tsx ScopesEditor).
pub struct ScopesPage {
    theme: crate::theme::IslandsTheme,
    settings: Settings,
    selected: usize,
    /// Name / Pattern field states for the selected scope, rebuilt on
    /// selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
}

const FIELD_HEIGHT: f32 = 28.0;
const TOOLBAR_BUTTON: f32 = 20.0;
/// The reference's tint strength for a file colour over a surface
/// (`--file-tint-strength`, 9%).
const FILE_TINT_STRENGTH: f32 = 0.09;

/// The tint of a palette colour over a surface: the `--file-color-*`
/// values from the theme's token table, mixed at the reference's tint
/// strength (fileColorCss + --file-tint-strength).
fn file_color_tint(theme: &crate::theme::IslandsTheme, color: &str, surface: gpui_kit::Hsla) -> Option<gpui_kit::Hsla> {
    let palette = match color {
        "blue" => theme.palette.file_color_blue,
        "green" => theme.palette.file_color_green,
        "orange" => theme.palette.file_color_orange,
        "rose" => theme.palette.file_color_rose,
        "violet" => theme.palette.file_color_violet,
        "yellow" => theme.palette.file_color_yellow,
        "gray" => theme.palette.file_color_gray,
        _ => return None,
    };
    Some(surface.blend(palette.opacity(FILE_TINT_STRENGTH)))
}

/// A swatch of a stored colour: the tint over the page surface, or None
/// when the stored text is not a palette name (hex and unknown text render
/// the plain surface; the reference's fileColorCss returns undefined too).
fn swatch_color(theme: &crate::theme::IslandsTheme, color: &str, surface: gpui_kit::Hsla) -> Option<gpui_kit::Hsla> {
    file_color_tint(theme, color, surface)
}

/// One toolbar button: + / - / up / down (ListToolbar's IconButton rows).
fn toolbar_button(
    cx: &App,
    id: &'static str,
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
        .h(px(TOOLBAR_BUTTON))
        .px(px(crate::theme::IslandsTheme::SPACING.two))
        .flex()
        .items_center()
        .rounded(px(crate::theme::IslandsTheme::RADIUS.control))
        .text_color(if disabled { theme.ink_faint() } else { theme.ink_secondary() })
        .when(!disabled, |b| {
            b.hover(|s| s.bg(theme.palette.bg_tree_hover))
                .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()))
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(crate::theme::IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(crate::theme::IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

/// A key event that activates a toolbar row (enter or space).
fn key_activates(event: &KeyDownEvent) -> bool {
    matches!(event.keystroke.key.as_ref(), "enter" | "space")
}

impl FileColorsPage {
    pub fn new(settings: &Settings, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: settings.clone(),
            selected: 0,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn settings_updated(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings;
        self.selected = self.selected.min(self.settings.file_colors.colors.len().saturating_sub(1));
        cx.notify();
    }

    /// Sends the next colour list (ScopesBody.tsx set).
    fn set_colors(&mut self, colors: Vec<FileColor>, cx: &mut Context<Self>) {
        let mut next = self.settings.file_colors.clone();
        next.colors = colors;
        let raw = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
        cx.emit(ScopesPageEvent::Commit("fileColors".into(), raw));
    }

    /// One of the three SettingToggles: commits `fileColors` with the flag
    /// flipped (SettingToggle's own settingsSet of the whole group).
    fn toggle_flag(&mut self, key: &str, cx: &mut Context<Self>) {
        let mut next = self.settings.file_colors.clone();
        match key {
            "enabled" => next.enabled = !next.enabled,
            "editorTabs" => next.editor_tabs = !next.editor_tabs,
            "projectView" => next.project_view = !next.project_view,
            _ => return,
        }
        let raw = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
        cx.emit(ScopesPageEvent::Commit("fileColors".into(), raw));
    }

    /// The selected row's colour swatch click (update({color})).
    fn set_color(&mut self, color: &str, cx: &mut Context<Self>) {
        let colors = self
            .settings
            .file_colors
            .colors
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if i == self.selected {
                    FileColor { scope: c.scope.clone(), color: color.to_string() }
                } else {
                    c.clone()
                }
            })
            .collect();
        self.set_colors(colors, cx);
    }

    /// The selected row's Scope select change (update({scope})).
    fn set_scope(&mut self, scope: String, cx: &mut Context<Self>) {
        let colors = self
            .settings
            .file_colors
            .colors
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if i == self.selected { FileColor { scope: scope.clone(), color: c.color.clone() } } else { c.clone() }
            })
            .collect();
        self.set_colors(colors, cx);
    }
}

impl EventEmitter<ScopesPageEvent> for FileColorsPage {}

impl Render for FileColorsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let colors = &self.settings.file_colors.colors;
        let selected = self.selected;
        let enabled = self.settings.file_colors.enabled;
        let surface = theme.palette.bg_field;
        // The three SettingToggles (ScopesBody.tsx .colorOptions); the two
        // dependent ones disable while the master is off.
        let toggles = [
            ("file-colors-enabled", "Enable file colors", self.settings.file_colors.enabled, true),
            ("file-colors-tabs", "Use in editor tabs", self.settings.file_colors.editor_tabs, enabled),
            ("file-colors-view", "Use in project view", self.settings.file_colors.project_view, enabled),
        ];
        let mut options = div().id("file-colors-options").flex().flex_col().gap(px(spacing.one));
        for (id, label, on, active) in toggles {
            let key = match id {
                "file-colors-enabled" => "enabled",
                "file-colors-tabs" => "editorTabs",
                _ => "projectView",
            };
            let mut row = div()
                .id(id)
                .role(Role::CheckBox)
                .aria_label(tx.tx(label, &[]))
                .aria_toggled(gpui_kit::gpui::accesskit::Toggled::from(on))
                .tab_index(0)
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .text_color(if active { theme.ink() } else { theme.ink_faint() })
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-box")))
                        .w(px(spacing.three))
                        .h(px(spacing.three))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(if on { theme.accent() } else { theme.palette.border_checkbox })
                        .when(on, |b| b.bg(theme.accent()))
                        .when(on, |b| {
                            b.child(
                                Label::new(tx.tx("Add", &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.palette.fg_on_accent),
                            )
                        }),
                )
                .child(Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)));
            if active {
                row = row
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_flag(key, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            this.toggle_flag(key, cx);
                        }
                    }))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()));
            }
            options = options.child(row);
        }
        // The toolbar (ListToolbar) over the colour list.
        let count = colors.len();
        let has_selection = !colors.is_empty();
        let mut toolbar = div()
            .id("file-colors-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("File colors actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "file-colors-add",
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let scope = next_file_color_scope(&this.settings);
                    this.set_colors(
                        this.settings
                            .file_colors
                            .colors
                            .iter()
                            .cloned()
                            .chain(std::iter::once(FileColor { scope, color: "blue".into() }))
                            .collect(),
                        cx,
                    );
                    this.selected = this.settings.file_colors.colors.len();
                }),
            ))
            .child(toolbar_button(
                cx,
                "file-colors-remove",
                "Remove",
                !has_selection,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let next: Vec<FileColor> = this
                        .settings
                        .file_colors
                        .colors
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != this.selected)
                        .map(|(_, c)| c.clone())
                        .collect();
                    this.set_colors(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "file-colors-move-up",
                "Move Up",
                selected == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.file_colors.colors, this.selected, -1) {
                        this.selected -= 1;
                        this.set_colors(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "file-colors-move-down",
                "Move Down",
                !has_selection || selected + 1 >= count,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.file_colors.colors, this.selected, 1) {
                        this.selected += 1;
                        this.set_colors(next, cx);
                    }
                }),
            ));
        // The colour list (ScopesBody.tsx colorRows table: Scope / Color).
        let mut list = div().id("file-colors-list").flex().flex_col().gap(px(spacing.half));
        if colors.is_empty() {
            list = list.child(
                Label::new(tx.tx("No file colors. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, color) in colors.iter().enumerate() {
            let on = i == selected;
            let tint = swatch_color(&theme, &color.color, surface);
            let mut row = div()
                .id(SharedString::from(format!("file-colors-row-{i}")))
                .flex()
                .items_center()
                .gap(px(spacing.two))
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    div()
                        .id(SharedString::from(format!("file-colors-swatch-{i}")))
                        .w(px(spacing.three))
                        .h(px(spacing.three))
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(theme.palette.border)
                        .map(|b| match tint {
                            Some(t) => b.bg(t),
                            None => b,
                        }),
                )
                .child(
                    Label::new(tx.tx(&color.scope, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                )
                .child(
                    Label::new(tx.tx(color_label(&color.color), &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = i;
                cx.notify();
            }));
            list = list.child(row);
        }
        // The selected row's detail (Section "File Color"): the scope rows
        // and the colour swatches.
        let mut detail = div().id("file-colors-detail").flex().flex_col().gap(px(spacing.one));
        if let Some(current) = colors.get(selected) {
            let scope_options: Vec<String> = {
                let mut names = scope_names(&self.settings);
                if !names.contains(&current.scope) {
                    names.push(current.scope.clone());
                }
                names
            };
            let mut scope_list = div()
                .id("file-colors-scope-rows")
                .role(Role::RadioGroup)
                .aria_label(tx.tx("Scope", &[]))
                .flex()
                .flex_col();
            for name in scope_options {
                let on = name == current.scope;
                let mut radio = div()
                    .id(SharedString::from(format!("file-colors-scope-{}", name.clone())))
                    .role(Role::RadioButton)
                    .aria_label(tx.tx(&name, &[]))
                    .aria_selected(on)
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .h(px(22.0))
                    .px(px(spacing.two))
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .text_color(if on { theme.ink() } else { theme.ink_secondary() })
                    .child(
                        div()
                            .w(px(spacing.two))
                            .h(px(spacing.two))
                            .rounded(px(spacing.two))
                            .border_1()
                            .border_color(if on { theme.accent() } else { theme.palette.border })
                            .when(on, |b| b.bg(theme.accent())),
                    )
                    .child(
                        Label::new(tx.tx(&name, &[])).font_family(typography.font_ui).text_size(px(typography.fs_ui)),
                    );
                let name_for_key = name.clone();
                radio = radio
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_scope(name_for_key.clone(), cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            this.set_scope(name.clone(), cx);
                        }
                    }));
                radio = if on {
                    radio.bg(theme.palette.bg_tree_selected)
                } else {
                    radio.hover(|s| s.bg(theme.palette.bg_tree_hover))
                };
                scope_list = scope_list.child(radio);
            }
            detail = detail.child(scope_list);
            let mut swatches = div()
                .id("file-colors-swatches")
                .role(Role::RadioGroup)
                .aria_label(tx.tx("Color", &[]))
                .flex()
                .gap(px(spacing.half));
            for (name, label) in FILE_COLOR_NAMES {
                let on = current.color == *name;
                let mut swatch = div()
                    .id(SharedString::from(format!("file-colors-swatch-{name}")))
                    .role(Role::RadioButton)
                    .aria_label(tx.tx(label, &[]))
                    .aria_selected(on)
                    .tab_index(0)
                    .w(px(spacing.four + spacing.two))
                    .h(px(spacing.three))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                    .border_1()
                    .border_color(if on { theme.accent() } else { theme.palette.border })
                    .child(
                        div()
                            .w(px(spacing.two + spacing.half))
                            .h(px(spacing.two + spacing.half))
                            .rounded(px(2.0))
                            .bg(file_color_tint(&theme, name, theme.palette.bg_field).unwrap_or(theme.palette.border)),
                    );
                swatch = swatch
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_color(name, cx)))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        if key_activates(event) {
                            this.set_color(name, cx);
                        }
                    }))
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.bg(theme.palette.bg_stripe_hover).border_1().border_color(theme.focus_ring()));
                swatches = swatches.child(swatch);
            }
            detail = detail.child(swatches);
        }
        div()
            .id("file-colors-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(options)
            .child(toolbar)
            .child(list)
            .child(detail)
            .track_focus(&self.focus_handle)
    }
}

impl ScopesPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: settings.clone(),
            selected: 0,
            fields: Vec::new(),
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.selected = self.selected.min(self.settings.scopes.len().saturating_sub(1));
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current(&self) -> Option<&NamedScope> {
        self.settings.scopes.get(self.selected)
    }

    /// Name / Pattern field states for the selected scope.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = if let Some(scope) = self.current() {
            [scope.name.clone(), scope.pattern.clone()]
                .into_iter()
                .map(|value| {
                    let input = cx.new(|cx| {
                        let mut state = InputState::new(window, cx);
                        state.set_value(value, window, cx);
                        state
                    });
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()).detach();
                    input
                })
                .collect()
        } else {
            Vec::new()
        };
    }

    /// Sends the next scope list (ScopesBody.tsx set).
    fn set_scopes(&mut self, scopes: Vec<NamedScope>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&scopes).unwrap_or_else(|_| "[]".into());
        cx.emit(ScopesPageEvent::Commit("scopes".into(), raw));
    }

    /// Commits one field (Enter): field 0 is Name, 1 Pattern.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        let scopes: Vec<NamedScope> = self
            .settings
            .scopes
            .iter()
            .enumerate()
            .map(|(i, s)| {
                if i == self.selected {
                    if idx == 0 {
                        NamedScope { name: text.clone(), pattern: s.pattern.clone() }
                    } else {
                        NamedScope { name: s.name.clone(), pattern: text.clone() }
                    }
                } else {
                    s.clone()
                }
            })
            .collect();
        self.set_scopes(scopes, cx);
    }
}

impl EventEmitter<ScopesPageEvent> for ScopesPage {}

impl Render for ScopesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let scopes = &self.settings.scopes;
        let selected = self.selected;
        let has_selection = !scopes.is_empty();
        // The toolbar (ListToolbar) over the scope list.
        let mut toolbar = div()
            .id("scopes-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("Scopes actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "scopes-add",
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let taken: Vec<String> = BUILTIN_SCOPES
                        .iter()
                        .map(|s| s.to_string())
                        .chain(this.settings.scopes.iter().map(|s| s.name.clone()))
                        .collect();
                    let name = fresh_scope_name(&taken);
                    let next: Vec<NamedScope> = this
                        .settings
                        .scopes
                        .iter()
                        .cloned()
                        .chain(std::iter::once(NamedScope { name, pattern: String::new() }))
                        .collect();
                    this.selected = this.settings.scopes.len();
                    this.set_scopes(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "scopes-remove",
                "Remove",
                !has_selection,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let next: Vec<NamedScope> = this
                        .settings
                        .scopes
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != this.selected)
                        .map(|(_, s)| s.clone())
                        .collect();
                    this.selected = this.selected.min(next.len().saturating_sub(1));
                    this.set_scopes(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "scopes-move-up",
                "Move Up",
                selected == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.scopes, this.selected, -1) {
                        this.selected -= 1;
                        this.set_scopes(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "scopes-move-down",
                "Move Down",
                !has_selection || selected + 1 >= scopes.len(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.scopes, this.selected, 1) {
                        this.selected += 1;
                        this.set_scopes(next, cx);
                    }
                }),
            ));
        // The scope list.
        let mut list = div().id("scopes-list").flex().flex_col().gap(px(spacing.half));
        if scopes.is_empty() {
            list = list.child(
                Label::new(tx.tx("No scopes. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, scope) in scopes.iter().enumerate() {
            let on = i == selected;
            let mut row = div()
                .id(SharedString::from(format!("scopes-row-{i}")))
                .flex()
                .items_center()
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&scope.name, &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.ink()),
                );
            if on {
                row = row.bg(theme.palette.bg_tree_selected);
            } else {
                row = row.hover(|s| s.bg(theme.palette.bg_tree_hover));
            }
            row = row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = i;
                let _ = this.current();
                cx.notify();
            }));
            list = list.child(row);
        }
        // The selected scope's Name / Pattern fields (Section "Scope").
        let mut fields = div().id("scopes-fields").flex().flex_col().gap(px(spacing.one));
        if let Some(scope) = scopes.get(selected) {
            let _ = scope;
            for (idx, label) in ["Name", "Pattern"].iter().enumerate() {
                if let Some(input) = self.fields.get(idx) {
                    let commit_idx = idx;
                    fields = fields.child(
                        div()
                            .id(SharedString::from(format!("scopes-field-{idx}")))
                            .flex()
                            .items_center()
                            .gap(px(spacing.two))
                            .child(
                                div().w(px(60.0)).child(
                                    Label::new(tx.tx(label, &[]))
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.ink()),
                                ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("scopes-field-{idx}-value")))
                                    .flex_1()
                                    .max_w(px(280.0))
                                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                        if event.keystroke.key == "enter" {
                                            this.commit_field(commit_idx, cx);
                                        }
                                    }))
                                    .child(
                                        Input::new(input)
                                            .h(px(FIELD_HEIGHT))
                                            .bordered(true)
                                            .font_family(typography.font_ui)
                                            .text_size(px(typography.fs_ui)),
                                    ),
                            ),
                    );
                }
            }
        }
        div()
            .id("scopes-page")
            .flex()
            .flex_col()
            .gap(px(spacing.two))
            .child(toolbar)
            .child(list)
            .child(fields)
            .track_focus(&self.focus_handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_file_color_and_with_own_file_color_round_trip() {
        let mut settings = Settings::default();
        let (scopes, colors) = with_own_file_color(&settings, "src/lib.rs", false, Some("rose")).unwrap();
        assert_eq!(scopes.last().unwrap().name, "src/lib.rs");
        assert_eq!(scopes.last().unwrap().pattern, "file:src/lib.rs");
        assert_eq!(colors.colors.first().unwrap().scope, "src/lib.rs");
        assert_eq!(colors.colors.first().unwrap().color, "rose");
        settings.scopes = scopes;
        settings.file_colors = colors;
        assert_eq!(own_file_color(&settings, "src/lib.rs", false).as_deref(), Some("rose"));
        assert_eq!(own_file_color(&settings, "src/lib.rs", true), None, "a file is not a folder");
        // Clear: the scope and the colour entry both disappear.
        let (scopes, colors) = with_own_file_color(&settings, "src/lib.rs", false, None).unwrap();
        assert!(scopes.iter().all(|s| s.name != "src/lib.rs"));
        assert!(colors.colors.iter().all(|c| c.scope != "src/lib.rs"));
    }

    #[test]
    fn path_pattern_rejects_pattern_characters() {
        assert_eq!(path_pattern("src/main.rs", false).as_deref(), Some("file:src/main.rs"));
        assert_eq!(path_pattern("src", true).as_deref(), Some("file:src//*"));
        assert_eq!(path_pattern("a b", false), None);
        assert_eq!(path_pattern("a(b)", false), None);
        assert_eq!(path_pattern("", false), None);
    }

    #[test]
    fn fresh_scope_name_counts_up_and_avoids_taken() {
        assert_eq!(fresh_scope_name(&[]), "Scope");
        assert_eq!(fresh_scope_name(&["Scope".into()]), "Scope 2");
        assert_eq!(fresh_scope_name(&["Scope".into(), "Scope 2".into()]), "Scope 3");
    }

    #[test]
    fn moved_swaps_and_bounds_check() {
        let list = vec![1, 2, 3];
        assert_eq!(moved(&list, 0, 1), Some(vec![2, 1, 3]));
        assert_eq!(moved(&list, 2, -1), Some(vec![1, 3, 2]));
        assert_eq!(moved(&list, 0, -1), None);
        assert_eq!(moved(&list, 2, 1), None, "no move past the end");
    }

    #[test]
    fn next_file_color_scope_picks_the_first_uncolored_name() {
        let settings = Settings::default();
        // The defaults colour Non-Project Files and Tests; the next built-in wins.
        assert_eq!(next_file_color_scope(&settings), "Project Files");
    }
}
