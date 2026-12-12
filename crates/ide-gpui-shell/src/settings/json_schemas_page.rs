//! The Settings › Languages & Frameworks › JSON Schema Mappings page
//! (languages.tsx:227 + JsonSchemasBody.tsx): schemas (a URL or a project
//! file) for the JSON and YAML files matching paths or patterns. The
//! backend hands the mappings to the JSON and YAML language servers
//! (`jsonSchemas`, ide-core settings.rs), Project scope per the TS
//! (languages.tsx:229 defaultScope), so commits write the whole list.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use ide_core::settings::{JsonSchemaMapping, Settings};
use ide_gpui::platform::i18n;

use super::scopes_page::moved;
use super::spelling_page::fresh_mapping_name;

/// The page asks the settings window to persist `jsonSchemas` with `raw`
/// JSON text, Project scope (the ScopesPageEvent contract).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonSchemasPageEvent {
    Commit(String, String),
}

pub struct JsonSchemasPage {
    theme: crate::theme::IslandsTheme,
    settings: Settings,
    selected: usize,
    /// Name / Schema file or URL / Files field states for the selected
    /// mapping, rebuilt on selection change and after a commit.
    fields: Vec<Entity<InputState>>,
    focus_handle: FocusHandle,
}

const FIELD_HEIGHT: f32 = 28.0;
const TOOLBAR_BUTTON: f32 = 20.0;

/// One toolbar button: + / - / up / down (ListToolbar's IconButton rows).
fn toolbar_button(
    cx: &gpui_kit::App,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let tx = i18n::text_catalogs(cx);
    let theme = ide_gpui::platform::theme::theme(cx).clone();
    let on_click = std::rc::Rc::new(on_click);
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
                .on_key_down({
                    let on_click = on_click.clone();
                    move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            on_click(&ClickEvent::default(), window, cx);
                        }
                    }
                })
                .on_click(move |e, window, cx| on_click(e, window, cx))
        })
        .child(
            Label::new(tx.tx(label, &[]))
                .font_family(crate::theme::IslandsTheme::TYPOGRAPHY.font_ui)
                .text_size(px(crate::theme::IslandsTheme::TYPOGRAPHY.fs_small)),
        )
}

impl JsonSchemasPage {
    pub fn new(settings: &Settings, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            settings: settings.clone(),
            selected: 0,
            fields: Vec::new(),
            focus_handle: cx.focus_handle(),
        };
        this.rebuild(window, cx);
        cx.observe_global::<ide_gpui::platform::theme::Theme>(|this, cx| {
            this.theme = ide_gpui::platform::theme::theme(cx).clone();
            cx.notify();
        })
        .detach();
        this
    }

    pub fn settings_updated(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.selected = self.selected.min(self.settings.json_schemas.len().saturating_sub(1));
        self.rebuild(window, cx);
        cx.notify();
    }

    fn current(&self) -> Option<&JsonSchemaMapping> {
        self.settings.json_schemas.get(self.selected)
    }

    /// Name / Schema / Files field states for the selected mapping.
    fn rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields = if let Some(mapping) = self.current() {
            [mapping.name.clone(), mapping.schema.clone(), mapping.files.join("\n")]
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

    /// Sends the next mapping list (JsonSchemasBody.tsx set).
    fn set_mappings(&mut self, mappings: Vec<JsonSchemaMapping>, cx: &mut Context<Self>) {
        let raw = serde_json::to_string(&mappings).unwrap_or_else(|_| "[]".into());
        cx.emit(JsonSchemasPageEvent::Commit("jsonSchemas".into(), raw));
    }

    /// Enter on a field: 0 Name, 1 Schema file or URL, 2 Files.
    fn commit_field(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(input) = self.fields.get(idx) else { return };
        let text = input.read(cx).value().to_string();
        let mappings: Vec<JsonSchemaMapping> = self
            .settings
            .json_schemas
            .iter()
            .enumerate()
            .map(|(i, m)| {
                if i == self.selected {
                    match idx {
                        0 => JsonSchemaMapping { name: text.clone(), schema: m.schema.clone(), files: m.files.clone() },
                        1 => JsonSchemaMapping { name: m.name.clone(), schema: text.clone(), files: m.files.clone() },
                        _ => JsonSchemaMapping {
                            name: m.name.clone(),
                            schema: m.schema.clone(),
                            files: text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect(),
                        },
                    }
                } else {
                    m.clone()
                }
            })
            .collect();
        self.set_mappings(mappings, cx);
    }
}

impl EventEmitter<JsonSchemasPageEvent> for JsonSchemasPage {}

impl Render for JsonSchemasPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let spacing = crate::theme::IslandsTheme::SPACING;
        let typography = crate::theme::IslandsTheme::TYPOGRAPHY;
        let mappings = &self.settings.json_schemas;
        let selected = self.selected;
        let has_selection = !mappings.is_empty();
        // The toolbar (ListToolbar) over the mapping list. The TS's Browse…
        // button (choosePath) has no port counterpart (gap: no file-picker
        // op reachable from the settings window), the schema is typed.
        let mut toolbar = div()
            .id("json-schemas-toolbar")
            .role(Role::Toolbar)
            .aria_label(tx.tx("JSON schema mappings actions", &[]))
            .flex()
            .gap(px(spacing.half))
            .py(px(spacing.half));
        toolbar = toolbar
            .child(toolbar_button(
                cx,
                "json-schemas-add",
                "Add",
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let taken: Vec<String> = this.settings.json_schemas.iter().map(|m| m.name.clone()).collect();
                    let name = fresh_mapping_name(&taken);
                    let next: Vec<JsonSchemaMapping> = this
                        .settings
                        .json_schemas
                        .iter()
                        .cloned()
                        .chain(std::iter::once(JsonSchemaMapping { name, schema: String::new(), files: Vec::new() }))
                        .collect();
                    this.selected = this.settings.json_schemas.len();
                    this.set_mappings(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "json-schemas-remove",
                "Remove",
                !has_selection,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    let next: Vec<JsonSchemaMapping> = this
                        .settings
                        .json_schemas
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != this.selected)
                        .map(|(_, m)| m.clone())
                        .collect();
                    this.selected = this.selected.min(next.len().saturating_sub(1));
                    this.set_mappings(next, cx);
                }),
            ))
            .child(toolbar_button(
                cx,
                "json-schemas-move-up",
                "Move Up",
                selected == 0,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.json_schemas, this.selected, -1) {
                        this.selected -= 1;
                        this.set_mappings(next, cx);
                    }
                }),
            ))
            .child(toolbar_button(
                cx,
                "json-schemas-move-down",
                "Move Down",
                !has_selection || selected + 1 >= mappings.len(),
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    if let Some(next) = moved(&this.settings.json_schemas, this.selected, 1) {
                        this.selected += 1;
                        this.set_mappings(next, cx);
                    }
                }),
            ));
        // The mapping list (JsonSchemasBody.tsx List).
        let mut list = div().id("json-schemas-list").flex().flex_col().gap(px(spacing.half));
        if mappings.is_empty() {
            list = list.child(
                Label::new(tx.tx("No schema mappings. Click + to add one.", &[]))
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            );
        }
        for (i, mapping) in mappings.iter().enumerate() {
            let on = i == selected;
            let mut row = div()
                .id(SharedString::from(format!("json-schemas-row-{i}")))
                .flex()
                .items_center()
                .px(px(spacing.two))
                .h(px(26.0))
                .rounded(px(crate::theme::IslandsTheme::RADIUS.small))
                .child(
                    Label::new(tx.tx(&mapping.name, &[]))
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
                cx.notify();
            }));
            list = list.child(row);
        }
        // The selected mapping's Name / Schema / Files fields (Section
        // "Mapping"). The TS's Files row warns when a pattern matches every
        // file of its type; that catch-all warning needs the host's match
        // semantics (gap), the hint states the plain rule instead.
        let mut fields = div().id("json-schemas-fields").flex().flex_col().gap(px(spacing.one));
        if let Some(mapping) = mappings.get(selected) {
            let _ = mapping;
            let rows: [(&str, &str, f32); 3] = [
                ("Name", "", FIELD_HEIGHT),
                (
                    "Schema file or URL",
                    "A URL, or a path relative to the project. The schema's own $schema picks the JSON Schema version.",
                    FIELD_HEIGHT,
                ),
                (
                    "Files",
                    "Paths or glob patterns, relative to the project: config/*.json, **/*.app.yaml; !pattern leaves files out. Wins over the built-in mapping for the same files.",
                    120.0,
                ),
            ];
            for (idx, (label, hint, height)) in rows.into_iter().enumerate() {
                let Some(input) = self.fields.get(idx) else { continue };
                fields = fields.child(
                    div()
                        .id(SharedString::from(format!("json-schemas-field-{idx}")))
                        .flex()
                        .flex_col()
                        .gap(px(spacing.half))
                        .child(
                            Label::new(tx.tx(label, &[]))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("json-schemas-field-{idx}-value")))
                                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    if event.keystroke.key == "enter" {
                                        this.commit_field(idx, cx);
                                    }
                                }))
                                .child(
                                    Input::new(input)
                                        .h(px(height))
                                        .bordered(true)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui)),
                                ),
                        )
                        .when(!hint.is_empty(), |b| {
                            b.child(
                                Label::new(tx.tx(hint, &[]))
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_faint()),
                            )
                        }),
                );
            }
        }
        div()
            .id("json-schemas-page")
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
    fn moved_swaps_and_bounds_check() {
        let list = vec![1, 2, 3];
        assert_eq!(moved(&list, 0, 1), Some(vec![2, 1, 3]));
        assert_eq!(moved(&list, 2, 1), None, "no move past the end");
    }
}
