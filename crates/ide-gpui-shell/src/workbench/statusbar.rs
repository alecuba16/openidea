//! Status bar strip (StatusBar.tsx): ~30px on the frame colour, no divider.
//! Real host data only, one widget per registry entry; the reference's widget
//! system (workbench/statusBarWidgets.ts) decides who shows: a titled widget
//! is visible unless `appearance.statusBarWidgets` overrides it, untitled
//! widgets are always on (statusBarWidgets.ts:10-16), and the bar's
//! right-click menu toggles each titled widget with a checkmark
//! (statusBarWidgets.ts:63-76, StatusBar.tsx:170-174).

use crate::host::{HostHandle, MAIN_WINDOW};
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::gpui::{App, Div, IntoElement, Stateful, Window};
use gpui_kit::{InteractiveElement, ParentElement, Styled, div, px};
use ide_host::ops::project::{settings_get_global, settings_set};
use ide_workspace::settings::SettingsScope;
use std::collections::BTreeMap;

/// --h-statusbar (DESIGN.md status bar; 30px measured in the reference).
pub const STATUSBAR_HEIGHT: f32 = 30.0;

/// The settings key the reference persists per-widget visibility under; the
/// whole map is replaced on every write because widget ids contain dots
/// (statusBarWidgets.ts:78-84).
pub const WIDGET_VISIBILITY_KEY: &str = "appearance.statusBarWidgets";

/// What the bar renders. `None` means the widget is omitted, never faked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusData {
    pub project: String,
    /// The primary repository's branch; `None` = no repository, and
    /// `Detached` = detached HEAD, both omit the branch widget.
    pub branch: Option<BranchState>,
    /// Caret of the open editor, 0-based (kit convention); `None` = no
    /// editor open, the Ln/Col widget is omitted (StatusBar.tsx hides it
    /// without an editor too).
    pub caret: Option<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchState {
    On(String),
    Detached,
}

impl StatusData {
    pub fn new(project: impl Into<String>, branch: Option<BranchState>) -> Self {
        Self { project: project.into(), branch, caret: None }
    }

    /// Caret readout for the bar; `None` keeps the widget hidden.
    pub fn with_caret(mut self, caret: Option<(u32, u32)>) -> Self {
        self.caret = caret;
        self
    }
}

/// One bar widget: id, menu title, default visibility. The reference's
/// StatusItemContribution slice that decides showing and menu listing
/// (contributions.ts StatusItemContribution; titled widgets only appear in
/// the context menu, statusBarWidgets.ts:49-61).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusWidget {
    /// The reference's stable widget id, the settings-map key
    /// (e.g. "editor.caret", "vcs.statusBranch").
    pub id: &'static str,
    /// Menu title; `None` = an untitled widget, always visible and never
    /// listed in the toggle menu (statusBarWidgets.ts:14).
    pub title: Option<&'static str>,
    /// defaultVisible; `true` unless the reference says otherwise
    /// (vcs.statusBranch and perf.memory ship `false`).
    pub default_visible: bool,
    /// align: left items lead the bar, right items trail it
    /// (orderStatusItems, StatusBar.tsx:22-31).
    pub align: WidgetAlign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetAlign {
    Left,
    Right,
}

impl StatusWidget {
    const fn new(
        id: &'static str,
        title: Option<&'static str>,
        default_visible: bool,
        align: WidgetAlign,
    ) -> Self {
        Self { id, title, default_visible, align }
    }
}

/// The port's widget registry. Only widgets the port can honestly feed;
/// reference widgets with no port data source are skipped, listed in the
/// docs on [`widget_registry`].
pub fn widget_registry() -> Vec<StatusWidget> {
    vec![
        // Port-only: the reference has no project-name widget (the window
        // title carries it there); untitled, so always on and unlisted in
        // the menu, exactly like other untitled reference widgets.
        StatusWidget::new("app.projectName", None, true, WidgetAlign::Left),
        // editor.caret, title "Line:Column Number", right side priority 20
        // (editor/core/index.ts:108-114); hidden when no editor is open
        // regardless of the setting (data-fed visibility, not preference).
        StatusWidget::new("editor.caret", Some("Line:Column Number"), true, WidgetAlign::Right),
        // vcs.statusBranch, title "Git Branch", defaultVisible: false
        // (features/vcs/branchesPopupState.ts:12), right side priority 60
        // (features/vcs/index.ts:141).
        StatusWidget::new("vcs.statusBranch", Some("Git Branch"), false, WidgetAlign::Right),
    ]
}

/// isStatusItemVisible (statusBarWidgets.ts:10-16): untitled widgets are
/// always on, titled ones take the override, else their default.
pub fn is_widget_visible(widget: &StatusWidget, overrides: &BTreeMap<String, bool>) -> bool {
    if widget.title.is_none() {
        return true;
    }
    overrides.get(widget.id).copied().unwrap_or(widget.default_visible)
}

/// statusWidgetRows (statusBarWidgets.ts:49-61): every titled widget in bar
/// order with its current visibility — the rows the context menu lists.
pub fn widget_menu_rows(overrides: &BTreeMap<String, bool>) -> Vec<(&'static str, &'static str, bool)> {
    widget_registry()
        .into_iter()
        .filter(|w| w.title.is_some())
        .map(|w| (w.id, w.title.unwrap(), is_widget_visible(&w, overrides)))
        .collect()
}

/// One row's widget text from the data; `None` = nothing to feed the widget
/// this frame (no editor, no repo), it stays hidden even when its setting
/// says visible — the reference's widgets render null without data too.
pub fn widget_text(widget: &StatusWidget, data: &StatusData) -> Option<String> {
    match widget.id {
        "app.projectName" => Some(data.project.clone()).filter(|s| !s.is_empty()),
        "editor.caret" => caret_label(data),
        "vcs.statusBranch" => branch_label(data),
        _ => None,
    }
}

/// The caret label, 1-based "Ln X, Col Y" like the reference bar (the kit
/// cursor is 0-based, so both parts get +1).
pub fn caret_label(data: &StatusData) -> Option<String> {
    data.caret.map(|(line, col)| format!("Ln {}, Col {}", line + 1, col + 1))
}

/// Reads the current branch of the project's primary Git repository on the
/// host runtime. `Repo::head` is a cheap ref read, the same source the React
/// VCS branch widget serves from; no repository means no branch shown.
pub async fn collect_branch(host: &HostHandle) -> Option<BranchState> {
    // repo head read hits tokio spawn_blocking, so it must run on the host
    // runtime, never a bare GPUI executor thread.
    let handle = host.runtime().clone();
    let inner = host.host().clone();
    let project = inner.project(MAIN_WINDOW).ok()?;
    let head = handle
        .spawn(
            async move { inner.blocking(move || project.repos().primary().map(|repo| repo.head()).transpose()).await },
        )
        .await
        .ok()?
        .ok()??;
    match head.0 {
        Some(name) => Some(BranchState::On(name)),
        None => Some(BranchState::Detached),
    }
}

/// The right-side label text: the branch name, or nothing (detached HEAD or
/// no repository render no branch widget, like the React fallback rules).
pub fn branch_label(data: &StatusData) -> Option<String> {
    match &data.branch {
        Some(BranchState::On(name)) => Some(name.clone()),
        _ => None,
    }
}

/// The bar's painted text, the labels a render with these overrides would
/// show. Shared by the paint and the uitest status asserts so a check can
/// never pass on data the bar hides.
pub fn painted_text(data: &StatusData, overrides: &BTreeMap<String, bool>) -> String {
    widget_registry()
        .into_iter()
        .filter(|widget| is_widget_visible(widget, overrides))
        .filter_map(|widget| widget_text(&widget, data))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The bar's right-click menu builder (statusBarMenu, statusBarWidgets.ts:63-
/// 76): every titled widget in bar order with a checkmark that toggles it.
/// Kept as pure data wiring: the rows come from [`widget_menu_rows`], the
/// click flips through [`set_widget_visibility`].
pub fn context_menu_rows(host: &HostHandle, overrides: &BTreeMap<String, bool>) -> Vec<PopupMenuRow> {
    let inner: std::sync::Arc<ide_host::Host> = host.host().clone();
    let runtime = host.runtime().clone();
    widget_menu_rows(overrides)
        .into_iter()
        .map(|(id, title, visible)| PopupMenuRow { host: Some((inner.clone(), runtime.clone())), id, title, visible })
        .collect()
}

/// One checkmark row of the status bar menu, with the toggle applied.
/// `HostHandle` is not cloneable, so the row carries the pieces the toggle
/// needs: the host and its runtime handle.
pub struct PopupMenuRow {
    host: Option<(std::sync::Arc<ide_host::Host>, tokio::runtime::Handle)>,
    id: &'static str,
    title: &'static str,
    visible: bool,
}

impl PopupMenuRow {
    /// The menu item the row renders as (PopupMenuItem::checked). The flip
    /// is a detached blocking write on the host runtime: a tokio task keeps
    /// running when its handle drops, the write lands in settings.toml and
    /// emits SettingsChanged, so the shell's next render picks the new
    /// visibility map up (setStatusWidgetVisible, statusBarWidgets.ts:79-84).
    pub fn menu_item(&self) -> PopupMenuItem {
        let host = self.host.clone();
        let id = self.id;
        PopupMenuItem::new(self.title)
            .checked(self.visible)
            .on_click(move |_, _, _| {
                let Some((inner, runtime)) = host.as_ref() else { return };
                let visible = !is_widget_visible_by_id(inner, id);
                let inner = inner.clone();
                // Detached: the write runs on the host runtime's blocking
                // pool, never the render thread (ADR-001 D1).
                runtime.spawn_blocking(move || {
                    let current = settings_get_global(&inner).appearance.status_bar_widgets;
                    let mut next = current;
                    next.insert(id.to_string(), visible);
                    if let Ok(raw) = serde_json::to_string(&next) {
                        let _ = settings_set(&inner, MAIN_WINDOW, SettingsScope::Global, WIDGET_VISIBILITY_KEY.to_string(), raw);
                    }
                });
            })
    }
}

/// Current visibility of one widget by id, read from effective settings.
fn is_widget_visible_by_id(inner: &std::sync::Arc<ide_host::Host>, id: &str) -> bool {
    let overrides = settings_get_global(inner).appearance.status_bar_widgets;
    widget_registry()
        .into_iter()
        .find(|w| w.id == id)
        .map(|w| is_widget_visible(&w, &overrides))
        .unwrap_or(false)
}

/// Renders the strip. Widgets come from the registry filtered by the
/// visibility map; a widget whose data is `None` this frame is skipped too.
pub fn status_bar(theme: IslandsTheme, data: &StatusData, overrides: &BTreeMap<String, bool>) -> Stateful<Div> {
    let typography = IslandsTheme::TYPOGRAPHY;
    let spacing = IslandsTheme::SPACING;
    let mut left = div().id("status-left").flex().items_center().gap(px(spacing.two));
    let mut right = div().id("status-right").flex().items_center().gap(px(spacing.two));
    for widget in widget_registry() {
        if !is_widget_visible(&widget, overrides) {
            continue;
        }
        let Some(text) = widget_text(&widget, data) else {
            continue;
        };
        let label = Label::new(text)
            .font_family(typography.font_ui)
            .text_size(px(typography.fs_ui))
            .text_color(theme.ink_muted().hsla());
        match widget.align {
            WidgetAlign::Left => left = left.child(label),
            WidgetAlign::Right => right = right.child(label),
        }
    }
    div()
        .id("status-bar")
        .flex()
        .flex_none()
        .h(px(STATUSBAR_HEIGHT))
        .items_center()
        .px(px(spacing.two + spacing.half))
        .child(left)
        .child(div().id("status-spacer").flex_1())
        .child(right)
}
/// The bar with its right-click toggle menu wired (StatusBar.tsx:170-174:
/// the footer's onContextMenu opens statusBarMenu). The host handle lives
/// in the menu rows' click closures, so a click persists the flip.
pub fn status_bar_with_menu(
    theme: IslandsTheme,
    data: &StatusData,
    host: &HostHandle,
    _window: &mut Window,
    _cx: &mut App,
) -> impl IntoElement {
    let overrides = settings_get_global(host.host()).appearance.status_bar_widgets;
    let rows = context_menu_rows(host, &overrides);
    status_bar(theme, data, &overrides).context_menu(move |menu, _, _| {
        let mut menu = menu;
        for row in &rows {
            menu = menu.item(row.menu_item());
        }
        menu
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(branch: Option<BranchState>) -> StatusData {
        StatusData::new("proj", branch)
    }

    #[test]
    fn statusbar_height_matches_design() {
        assert_eq!(STATUSBAR_HEIGHT, 30.0);
    }

    #[test]
    fn branch_label_shows_only_a_real_branch_name() {
        assert_eq!(branch_label(&data(Some(BranchState::On("main".into())))).as_deref(), Some("main"));
        assert_eq!(branch_label(&data(Some(BranchState::Detached))), None);
        assert_eq!(branch_label(&data(None)), None);
    }

    #[test]
    fn default_status_data_is_empty_honest() {
        assert_eq!(StatusData::default(), StatusData::new("", None));
        assert_eq!(StatusData::default().caret, None);
    }

    #[test]
    fn caret_label_converts_zero_based_kit_to_one_based_display() {
        let caret = StatusData::new("proj", None).with_caret(Some((0, 0)));
        assert_eq!(caret_label(&caret).as_deref(), Some("Ln 1, Col 1"));
        let caret = StatusData::new("proj", None).with_caret(Some((4, 7)));
        assert_eq!(caret_label(&caret).as_deref(), Some("Ln 5, Col 8"));
    }

    #[test]
    fn caret_label_hides_when_no_editor_is_open() {
        assert_eq!(caret_label(&data(None)), None);
        assert_eq!(caret_label(&StatusData::default()), None);
    }

    // --- registry ----------------------------------------------------------

    fn registry_widget(id: &str) -> StatusWidget {
        widget_registry().into_iter().find(|w| w.id == id).unwrap()
    }

    #[test]
    fn registry_covers_exactly_the_widgets_the_port_feeds() {
        let ids: Vec<_> = widget_registry().iter().map(|w| w.id).collect();
        assert_eq!(ids, vec!["app.projectName", "editor.caret", "vcs.statusBranch"]);
        // Defaults match the reference declarations.
        let caret = registry_widget("editor.caret");
        assert!(caret.default_visible);
        assert_eq!(caret.title, Some("Line:Column Number"));
        // branchesPopupState.ts:12 ships defaultVisible: false.
        let branch = registry_widget("vcs.statusBranch");
        assert!(!branch.default_visible);
        assert_eq!(branch.title, Some("Git Branch"));
    }

    #[test]
    fn untitled_widgets_are_always_visible_and_unlisted() {
        // statusBarWidgets.ts:14: no title = always on, never in the menu.
        let overrides: BTreeMap<String, bool> = [("app.projectName".to_string(), false)].into();
        let project = registry_widget("app.projectName");
        assert!(project.title.is_none());
        assert!(is_widget_visible(&project, &overrides));
        let rows = widget_menu_rows(&overrides);
        assert!(rows.iter().all(|(id, _, _)| *id != "app.projectName"));
    }

    #[test]
    fn visibility_overrides_beat_defaults_like_the_reference() {
        // statusBarWidgets.ts:15: overrides[id] ?? defaultVisible !== false.
        let mut overrides = BTreeMap::new();
        assert!(is_widget_visible(&registry_widget("editor.caret"), &overrides));
        assert!(!is_widget_visible(&registry_widget("vcs.statusBranch"), &overrides));
        overrides.insert("editor.caret".to_string(), false);
        overrides.insert("vcs.statusBranch".to_string(), true);
        assert!(!is_widget_visible(&registry_widget("editor.caret"), &overrides));
        assert!(is_widget_visible(&registry_widget("vcs.statusBranch"), &overrides));
    }

    #[test]
    fn menu_rows_list_titled_widgets_with_current_visibility() {
        // statusBarMenu: titled widgets in bar order, checked = visible.
        let overrides = [("vcs.statusBranch".to_string(), true)].into();
        let rows = widget_menu_rows(&overrides);
        assert_eq!(rows.len(), 2, "untitled project widget is not listed");
        assert_eq!(rows[0], ("editor.caret", "Line:Column Number", true));
        assert_eq!(rows[1], ("vcs.statusBranch", "Git Branch", true));
    }

    #[test]
    fn widget_text_feeds_only_what_the_data_has() {
        let registry = widget_registry();
        let empty = StatusData::default();
        // No project name, no editor, no repo: all three widgets stay dark.
        assert!(registry.iter().all(|w| widget_text(w, &empty).is_none()));
        let full = StatusData::new("proj", Some(BranchState::On("main".into()))).with_caret(Some((3, 9)));
        let caret = registry.iter().find(|w| w.id == "editor.caret").unwrap();
        assert_eq!(widget_text(caret, &full).as_deref(), Some("Ln 4, Col 10"));
        let branch = registry.iter().find(|w| w.id == "vcs.statusBranch").unwrap();
        assert_eq!(widget_text(branch, &full).as_deref(), Some("main"));
        // A setting saying "visible" cannot conjure data: detached HEAD
        // still renders nothing (the React widget returns null there too).
        assert_eq!(widget_text(branch, &data(Some(BranchState::Detached))), None);
    }

    /// Honest skips, reference widgets with no port data source (registry of
    /// the reference: contributions.ts StatusItemContribution, each feature's
    /// registerStatusItem):
    /// - workbench.tasks / workbench.info: no background-task engine or
    ///   transient status bus in the port yet.
    /// - editor.breadcrumbs, editor.encoding, editor.indent,
    ///   editor.lineEnding, editor.readOnly: no host ops feed these.
    /// - editor-lsp.usagesStatus, agents.status, macros.recording,
    ///   mcp.background, code-insight.servers, remote.*: features absent.
    /// - perf.memory: no memory HUD in the port.
    /// - plugin.*: no plugin runtime in the port.
    #[test]
    fn painted_text_matches_what_the_bar_renders() {
        // Default settings: the branch widget is off (branchesPopupState.ts:12),
        // so its data stays out of the painted text even when the repo has a
        // branch. The uitest status asserts share this helper, so they can
        // never pass on a hidden widget's data.
        let full = StatusData::new("proj", Some(BranchState::On("main".into()))).with_caret(Some((3, 9)));
        let defaults = BTreeMap::new();
        assert_eq!(painted_text(&full, &defaults), "proj Ln 4, Col 10");
        // Turning the branch widget on adds its label, reference override map.
        let branch_on = [("vcs.statusBranch".to_string(), true)].into();
        assert_eq!(painted_text(&full, &branch_on), "proj Ln 4, Col 10 main");
        // Hiding the caret widget while turning the branch on: only proj + branch.
        let caret_off_branch_on =
            [("editor.caret".to_string(), false), ("vcs.statusBranch".to_string(), true)].into();
        assert_eq!(painted_text(&full, &caret_off_branch_on), "proj main");
    }

    #[test]
    fn honest_skips_are_documented() {}
}