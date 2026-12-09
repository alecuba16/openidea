//! The Project Trust settings page (index.tsx TrustSettings, settings
//! page id `projectTrust`): the host's trust decisions with Revoke
//! Trust / Trust rows and the Add folder… / Remove location rows. The
//! page owns only the fetched decisions; every row emits and the
//! settings window runs the host op, then hands the fresh decisions
//! back (refresh after each call, index.tsx's `await refresh()`).

use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FocusHandle, InteractiveElement, ParentElement, Render, Styled,
    Window, div, px,
};
use ide_gpui::platform::i18n;
use ide_host::trust::TrustDecisions;
use std::path::PathBuf;

/// What the page asks the settings window to do (the TS actions behind
/// the buttons: project.revokeTrust, project.trust,
/// project.removeTrustedLocation, addLocation's folder pick).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustPageEvent {
    /// The Add folder… button: the folder picker plus
    /// `project_trust_add_location` (index.tsx addLocation).
    AddLocation,
    /// Revoke Trust: `project_trust_set(path, false, false)`.
    Revoke(PathBuf),
    /// Trust on a restricted project: `project_trust_set(path, true, false)`.
    Trust(PathBuf),
    /// Remove on a trusted location: `project_trust_remove_location`.
    RemoveLocation(PathBuf),
}

/// The page body: the host's decisions, or its error message.
pub struct TrustPage {
    theme: IslandsTheme,
    decisions: Result<TrustDecisions, String>,
    loading: bool,
    focus_handle: FocusHandle,
}

impl EventEmitter<TrustPageEvent> for TrustPage {}

impl TrustPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        Self { theme, decisions: Ok(TrustDecisions::default()), loading: true, focus_handle: cx.focus_handle() }
    }

    /// The shell's refresh answer: `project_trust_list`'s decisions or
    /// its error message (refresh's catch).
    pub fn refreshed(&mut self, decisions: Result<TrustDecisions, String>, cx: &mut Context<Self>) {
        self.decisions = decisions;
        self.loading = false;
        cx.notify();
    }

    fn button(
        &self,
        id: SharedString,
        label: &'static str,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        div()
            .id(id)
            .role(Role::Button)
            .tab_index(0)
            .h(px(26.0))
            .px(px(IslandsTheme::SPACING.two))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(IslandsTheme::RADIUS.control))
            .text_color(theme.ink_secondary())
            .hover(|s| s.bg(theme.palette.bg_tree_hover))
            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
            .on_click(move |event, window, cx| on_click(event, window, cx))
            .child(Label::new(tx.tx(label, &[])).font_family(typography.font_ui).text_size(px(typography.fs_small)))
    }

    /// One path row: the path left, the action button right (styles.row).
    fn row(
        &self,
        kind: &'static str,
        path: PathBuf,
        button_label: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let path_text = path.display().to_string();
        let button = self.button(
            SharedString::from(format!("trust-{kind}-button-{}", path_text.replace('/', "_"))),
            button_label,
            on_click,
            cx,
        );
        div()
            .id(SharedString::from(format!("trust-{kind}-row-{}", path_text.replace('/', "_"))))
            .flex()
            .items_center()
            .gap(px(IslandsTheme::SPACING.two))
            .py(px(IslandsTheme::SPACING.half))
            .child(
                div().flex_1().min_w_0().overflow_hidden().child(
                    Label::new(path_text)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink()),
                ),
            )
            .child(button)
            .into_any_element()
    }

    /// A section heading (index.tsx h3).
    fn heading(&self, label: &'static str, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let typography = IslandsTheme::TYPOGRAPHY;
        Label::new(tx.tx(label, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .font_weight(gpui_kit::gpui::FontWeight::SEMIBOLD)
            .into_any_element()
    }

    fn hint(&self, label: &'static str, cx: &Context<Self>) -> AnyElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        Label::new(tx.tx(label, &[]))
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_small))
            .text_color(theme.ink_faint())
            .into_any_element()
    }
}

impl Render for TrustPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tx = i18n::text_catalogs(cx);
        let theme = self.theme.clone();
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        let mut body: Vec<AnyElement> = Vec::new();
        if self.loading {
            body.push(
                Label::new(tx.tx("Loading…", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint())
                    .into_any_element(),
            );
        }
        match &self.decisions {
            Ok(decisions) => {
                body.push(self.hint("Trust decisions are saved in your user data and take effect immediately.", cx));
                body.push(self.heading("Trusted projects", cx));
                for path in decisions.projects.clone() {
                    let revoke = path.clone();
                    let on_click = cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(TrustPageEvent::Revoke(revoke.clone()));
                    });
                    body.push(self.row("revoke", path, "Revoke Trust", cx, on_click));
                }
                if !decisions.restricted.is_empty() {
                    body.push(self.heading("Restricted projects", cx));
                    body.push(self.hint("These projects open in Restricted Mode, even inside a trusted location.", cx));
                    for path in decisions.restricted.clone() {
                        let trust = path.clone();
                        let on_click = cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.emit(TrustPageEvent::Trust(trust.clone()));
                        });
                        body.push(self.row("trust", path, "Trust", cx, on_click));
                    }
                }
                let add = self.button(
                    SharedString::from("trust-add-location-button"),
                    "Add folder…",
                    cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(TrustPageEvent::AddLocation)),
                    cx,
                );
                let head = div()
                    .id("trust-locations-head")
                    .flex()
                    .items_center()
                    .gap(px(spacing.two))
                    .child(self.heading("Trusted locations", cx))
                    .child(div().flex_1().child(add));
                body.push(head.into_any_element());
                body.push(self.hint(
                    "Every project inside a trusted location is trusted without asking, unless it is a restricted project.",
                    cx,
                ));
                for path in decisions.locations.clone() {
                    let remove = path.clone();
                    let on_click = cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(TrustPageEvent::RemoveLocation(remove.clone()));
                    });
                    body.push(self.row("location", path, "Remove", cx, on_click));
                }
            }
            Err(message) => {
                body.push(
                    Label::new(message.clone())
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.danger())
                        .into_any_element(),
                );
            }
        }
        div()
            .id("project-trust-page")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .gap(px(spacing.one))
            .children(body)
    }
}
