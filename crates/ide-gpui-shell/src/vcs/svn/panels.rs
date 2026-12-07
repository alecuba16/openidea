//! Working Copies tool window (svn.showWorkingCopies): the
//! svnWorkingCopies.tsx panel over `svn_working_copy_info` — format
//! status, URL, upgrade and the row actions. Registered as a tool
//! window; the shell wires the pane in the vcs lanes.

use super::core::{format_version, older_format};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled,
    Task, Window, div, px,
};
use ide_gpui::platform::window::WindowRegistry;
use ide_host::ops::svn as ops;

/// The panel's state machine.
pub struct SvnWorkingCopiesPanel {
    pub(crate) host: std::sync::Arc<ide_host::Host>,
    pub(crate) theme: IslandsTheme,
    pub(crate) repo: Option<String>,
    format: Option<String>,
    url: String,
    root: String,
    error: Option<String>,
    _load: Option<Task<()>>,
    _op: Option<Task<()>>,
}

/// Events out of the panel (upgrade finished).
#[derive(Debug, Clone)]
pub enum SvnPanelEvent {
    Upgraded,
}

impl EventEmitter<SvnPanelEvent> for SvnWorkingCopiesPanel {}

impl SvnWorkingCopiesPanel {
    /// Creates the panel for the active repository, loading its
    /// working-copy metadata (svnWorkingCopies.tsx useEffect).
    pub fn new(
        host: std::sync::Arc<ide_host::Host>,
        theme: IslandsTheme,
        repo: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self {
            host,
            theme,
            repo,
            format: None,
            url: String::new(),
            root: String::new(),
            error: None,
            _load: None,
            _op: None,
        };
        panel.load_info(window, cx);
        panel
    }

    fn load_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.clone();
        let repo = self.repo.clone().map(std::path::PathBuf::from);
        self._load = Some(cx.spawn_in(window, async move |this, cx| {
            let result =
                ops::svn_working_copy_info(&host, WindowRegistry::MAIN, ide_core::RequestId::next(), repo).await;
            let _ = this.update_in(cx, |this: &mut Self, _window, cx| {
                match result {
                    Ok(infos) => {
                        if let Some(info) = infos.first() {
                            this.format = Some(info.format.clone().unwrap_or_default());
                            this.url = info.url.clone();
                            this.root = info.root.clone();
                        }
                    }
                    Err(e) => this.error = Some(e.message.clone()),
                }
                cx.notify();
            });
        }));
    }

    /// Upgrade's submit (svnWorkingCopies.tsx onUpgrade): `svn_upgrade`
    /// to the newest supported format.
    fn submit_upgrade(&mut self, cx: &mut Context<Self>) {
        if self._op.is_some() || self.root.is_empty() {
            return;
        }
        let host = self.host.clone();
        let repo = std::path::PathBuf::from(self.root.clone());
        self._op = Some(cx.spawn(async move |this, cx| {
            let result =
                ops::svn_upgrade(&host, WindowRegistry::MAIN, ide_core::RequestId::next(), repo, "1.15".to_string())
                    .await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this._op = None;
                if let Err(e) = result {
                    this.error = Some(e.message.clone());
                }
                cx.notify();
            });
        }));
    }

    /// The format status row (svnWorkingCopies.tsx formats map).
    fn format_status(&self) -> String {
        match self.format.as_deref().and_then(|format| format_version(Some(format))) {
            Some(current) if older_format(&current, "1.15") => format!("{current} (upgrade available)"),
            Some(current) => current,
            None => "unknown".to_string(),
        }
    }
}

impl Render for SvnWorkingCopiesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let upgradeable = self
            .format
            .as_deref()
            .and_then(|format| format_version(Some(format)))
            .as_deref()
            .map(|current| older_format(current, "1.15"))
            .unwrap_or(false);
        let status = self.format_status();
        let url = self.url.clone();
        let error = self.error.clone();
        div()
            .id("svn-working-copies")
            .flex()
            .flex_col()
            .p(px(IslandsTheme::SPACING.one_half))
            .gap(px(IslandsTheme::SPACING.one))
            .child(
                div()
                    .id("svn-wc-format")
                    .flex()
                    .items_center()
                    .gap(px(IslandsTheme::SPACING.one))
                    .child(
                        Label::new(SharedString::from(format!("Format: {status}")))
                            .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                            .text_color(theme.ink()),
                    )
                    .when(upgradeable, |this| {
                        this.child(
                            div()
                                .id("svn-wc-upgrade")
                                .role(Role::Button)
                                .tab_index(0)
                                .aria_label("Upgrade")
                                .h(px(super::super::super::vcs::ROW_HEIGHT))
                                .flex()
                                .items_center()
                                .px(px(IslandsTheme::SPACING.two))
                                .rounded(px(IslandsTheme::RADIUS.small))
                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                .text_color(theme.ink())
                                .child(Label::new(SharedString::from("Upgrade".to_string())))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.submit_upgrade(cx);
                                })),
                        )
                    }),
            )
            .child(
                Label::new(SharedString::from(url))
                    .font_family(IslandsTheme::TYPOGRAPHY.font_mono)
                    .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .when(error.is_some(), |this| {
                this.child(
                    Label::new(SharedString::from(error.unwrap_or_default()))
                        .text_size(px(IslandsTheme::TYPOGRAPHY.fs_small))
                        .text_color(theme.danger()),
                )
            })
    }
}
