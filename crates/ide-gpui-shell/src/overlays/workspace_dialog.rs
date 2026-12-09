//! The workspace dialog, the shell port of the reference's `WorkspaceDialog`
//! (src/features/app/WorkspaceDialog.tsx:28): create a workspace from
//! folders, or manage the linked projects of the open one. The dialog is
//! pure UI state (name, location, linked projects, busy/error); host work
//! (folder picking, `workspace_discover_projects`, `workspace_create`,
//! `workspace_update` through `ide_host::ops::project::save_workspace`)
//! belongs to the shell, which drives it through `set_*` and reacts to
//! `WorkspaceDialogEvent` - the same split the TS dialog's async handlers
//! imply. Discovery results land through `show_discovery`; Add Projects…
//! emits `WorkspaceDialogEvent::AddProjects` and the shell picks the
//! folders and runs the discovery (the picker stays an OS dialog).

use crate::tabbable;
use crate::theme::IslandsTheme;
use gpui_kit::component::label::Label;
use gpui_kit::gpui::SharedString;
use gpui_kit::gpui::accesskit::Role;
use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, KeyDownEvent, ParentElement, Render,
    Styled, Window, div, px,
};
use ide_gpui::platform::i18n;
use std::path::{Path, PathBuf};

/// Create a new workspace or manage the open one (`mode`, WorkspaceDialog.tsx:27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceMode {
    Create,
    Manage,
}

/// One discovered project (`DiscoveredProject`, project_discovery.rs:13):
/// its absolute path, the path relative to the searched folder and the
/// project's own root.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredProjectView {
    pub path: PathBuf,
    pub relative_path: String,
    pub root: PathBuf,
}

/// How the dialog tells the shell what to do; both sides keep the TS
/// handler order (`save`, WorkspaceDialog.tsx:82).
#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceDialogEvent {
    /// Create (create mode) or Apply (manage mode): save the workspace
    /// with this name, location and projects.
    Save { name: String, location: PathBuf, projects: Vec<PathBuf> },
    /// Add Projects… (`browse("project")`, :61): the shell picks folders
    /// and runs `workspace_discover_projects`, feeding `show_discovery`.
    AddProjects,
    /// Cancel, Escape or Close.
    Cancelled,
}

const PANEL_WIDTH: f32 = 640.0;
const INPUT_HEIGHT: f32 = 26.0;
const LIST_HEIGHT: f32 = 160.0;
const ROW_HEIGHT: f32 = 30.0;

/// `basename` (platform/project.ts): the path's last component.
fn basename(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub struct WorkspaceDialog {
    mode: WorkspaceMode,
    /// The workspace's name (`name`, WorkspaceDialog.tsx:30).
    name: Entity<gpui_kit::component::input::InputState>,
    /// The workspace folder (`path`, :31); fixed in manage mode.
    location: Entity<gpui_kit::component::input::InputState>,
    /// The linked project roots (`projects`, :33).
    projects: Vec<PathBuf>,
    /// The Add-row's pending text (`adding`, :34).
    adding: Entity<gpui_kit::component::input::InputState>,
    busy: bool,
    error: Option<String>,
    /// The discovery step's found projects (`discovery`, :37).
    discovery: Vec<DiscoveredProjectView>,
    selected: Vec<PathBuf>,
    truncated: bool,
    focus_handle: FocusHandle,
    name_focus_handle: FocusHandle,
}

impl EventEmitter<WorkspaceDialogEvent> for WorkspaceDialog {}

impl WorkspaceDialog {
    /// Create mode's defaults (`useState`, :30-33): the name "Workspace",
    /// the location beside the current project, the project itself linked.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mode: WorkspaceMode,
        default_name: String,
        default_location: String,
        projects: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            let mut state = input_state(window, cx);
            state.set_value(default_name, window, cx);
            state
        });
        let location = cx.new(|cx| {
            let mut state = input_state(window, cx);
            state.set_value(default_location, window, cx);
            state
        });
        let adding = cx.new(|cx| {
            let mut state = input_state(window, cx);
            state.set_placeholder(i18n::text_catalogs(cx).tx("Project folder path", &[]).to_string(), window, cx);
            state
        });
        Self {
            mode,
            name,
            location,
            projects,
            adding,
            busy: false,
            error: None,
            discovery: Vec::new(),
            selected: Vec::new(),
            truncated: false,
            focus_handle: cx.focus_handle(),
            name_focus_handle: tabbable(cx),
        }
    }

    /// Marks the save in flight (`busy`, :35); the shell sets it around the
    /// host calls and reports the outcome.
    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    /// A failed save (`setError`, :104).
    pub fn set_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    /// Enters the discovery step (`setDiscovery`, :70) with the found
    /// projects preselected (the not-yet-linked ones, :72).
    pub fn show_discovery(&mut self, found: Vec<DiscoveredProjectView>, truncated: bool, cx: &mut Context<Self>) {
        self.selected = found.iter().filter(|p| !self.projects.contains(&p.path)).map(|p| p.path.clone()).collect();
        self.discovery = found;
        self.truncated = truncated;
        cx.notify();
    }

    /// True when the shell must keep the dialog open after a save.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// The discovery's direct-add folders (`found.direct`, :79): paths
    /// that are projects (or folders with nothing inside) join the linked
    /// list right away.
    pub fn add_direct(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            if !self.projects.contains(&path) {
                self.projects.push(path);
            }
        }
        cx.notify();
    }

    /// Focus lands in the name field (the first input).
    pub fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |state, cx| state.focus(window, cx));
    }

    fn add_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.adding.read(cx).value().to_string();
        let path = PathBuf::from(value.trim());
        if !path.as_os_str().is_empty() && !self.projects.contains(&path) {
            self.projects.push(path);
            self.adding.update(cx, |state, cx| state.set_value(String::new(), window, cx));
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let location = PathBuf::from(self.location.read(cx).value().trim());
        if name.is_empty() || location.as_os_str().is_empty() {
            return;
        }
        // A pending Add row folds into the save (`save`, :85).
        self.add_pending(window, cx);
        let projects = self.projects.clone();
        cx.emit(WorkspaceDialogEvent::Save { name, location, projects });
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !self.busy {
            cx.stop_propagation();
            cx.emit(WorkspaceDialogEvent::Cancelled);
        }
    }
}

fn input_state(
    window: &mut Window,
    cx: &mut Context<'_, gpui_kit::component::input::InputState>,
) -> gpui_kit::component::input::InputState {
    gpui_kit::component::input::InputState::new(window, cx)
}

impl Render for WorkspaceDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ide_gpui::platform::theme::theme(cx).clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let tx = i18n::text_catalogs(cx);
        let name = self.name.clone();
        let location = self.location.clone();
        let adding = self.adding.clone();
        let disabled = self.busy;
        let busy = self.busy;
        let truncated = self.truncated;

        let title = match self.mode {
            WorkspaceMode::Create => tx.tx("New Workspace", &[]),
            WorkspaceMode::Manage => tx.tx("Manage Workspace", &[]),
        }
        .to_string();
        let confirm_label = match self.mode {
            WorkspaceMode::Create => tx.tx("Create", &[]),
            WorkspaceMode::Manage => tx.tx("Apply", &[]),
        }
        .to_string();
        let name_label = tx.tx("Workspace name", &[]).to_string();
        let location_label = tx.tx("Workspace location", &[]).to_string();
        let linked_label = tx.tx("Linked projects", &[]).to_string();
        let add_label = tx.tx("Add", &[]).to_string();
        let add_projects_label = tx.tx("Add Projects…", &[]).to_string();
        let empty_hint = tx.tx("Add the projects you want to work on together.", &[]).to_string();
        let keep_hint =
            tx.tx("Project folders stay in place. Removing a project here keeps its files.", &[]).to_string();
        let remove_label = tx.tx("Remove {name}", &[("name", "")]).to_string();
        let cancel_label = tx.tx("Cancel", &[]).to_string();
        let name_focus = self.name_focus_handle.clone();

        let mut body = div().id("workspace-body").flex().flex_col().gap(px(spacing.two)).p(px(spacing.two));

        if !self.discovery.is_empty() {
            // The discovery step (`discovery` render, :128-174): the found
            // projects as checkboxes, Select All / Select None.
            let select_all_label = tx.tx("Select All", &[]).to_string();
            let select_none_label = tx.tx("Select None", &[]).to_string();
            let back_label = tx.tx("Back", &[]).to_string();
            let add_selected_label = tx.tx("Add Selected", &[]).to_string();
            let choose_hint = tx.tx("Choose the projects to link to this workspace.", &[]).to_string();
            let already_label = tx.tx("Already linked", &[]).to_string();
            let truncated_hint = tx.tx(
                "Search stopped at the entry limit. More projects may exist; choose a smaller folder to search again.",
                &[],
            )
            .to_string();
            let discovery_title = tx.tx("Projects found", &[]).to_string();
            let found = self.discovery.clone();
            let selected = self.selected.clone();
            let linked = self.projects.clone();
            body = body
                .child(
                    div().id("workspace-discovery-heading").flex().items_center().child(
                        Label::new(discovery_title)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    ),
                )
                .child(
                    Label::new(choose_hint)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                )
                .child(
                    div()
                        .id("workspace-discovery-list")
                        .flex()
                        .flex_col()
                        .h(px(LIST_HEIGHT))
                        .overflow_y_scroll()
                        .children(found.iter().cloned().map(|candidate| {
                            let is_selected = selected.contains(&candidate.path);
                            let is_linked = linked.contains(&candidate.path);
                            div()
                                .id(SharedString::from(format!("workspace-discovery-{}", candidate.path.display())))
                                .flex()
                                .items_center()
                                .gap(px(spacing.two))
                                .h(px(ROW_HEIGHT))
                                .px(px(spacing.two))
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .when(is_selected, |s| s.bg(theme.palette.bg_stripe_hover))
                                .when(!is_selected, |s| s.hover(|s| s.bg(theme.palette.bg_tree_hover)))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    if let Some(position) = this.selected.iter().position(|p| *p == candidate.path) {
                                        this.selected.remove(position);
                                    } else {
                                        this.selected.push(candidate.path.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    Label::new(format!(
                                        "{} {}",
                                        candidate.relative_path,
                                        if is_linked { already_label.as_str() } else { "" }
                                    ))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(if is_selected {
                                        theme.ink()
                                    } else {
                                        theme.ink_secondary()
                                    }),
                                )
                        })),
                )
                .child(div().id("workspace-discovery-truncated").when(truncated, |s| {
                    s.child(
                        Label::new(truncated_hint)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    )
                }))
                .child(
                    div()
                        .id("workspace-discovery-select")
                        .flex()
                        .gap(px(spacing.one))
                        .child(
                            div()
                                .id("workspace-select-all")
                                .role(Role::Button)
                                .aria_label(select_all_label.clone())
                                .tab_index(0)
                                .h(px(INPUT_HEIGHT))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .bg(theme.palette.bg_tree_hover)
                                .text_color(theme.ink())
                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.selected = this
                                        .discovery
                                        .iter()
                                        .map(|p| p.path.clone())
                                        .filter(|p| !this.projects.contains(p))
                                        .collect();
                                    cx.notify();
                                }))
                                .child(Label::new(select_all_label.clone())),
                        )
                        .child(
                            div()
                                .id("workspace-select-none")
                                .role(Role::Button)
                                .aria_label(select_none_label.clone())
                                .tab_index(0)
                                .h(px(INPUT_HEIGHT))
                                .px(px(spacing.two))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .bg(theme.palette.bg_tree_hover)
                                .text_color(theme.ink())
                                .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.selected.clear();
                                    cx.notify();
                                }))
                                .child(Label::new(select_none_label.clone())),
                        ),
                );

            let footer = div()
                .id("workspace-footer")
                .flex()
                .justify_end()
                .gap(px(spacing.one))
                .px(px(spacing.two))
                .py(px(spacing.two))
                .border_t_1()
                .border_color(theme.hairline())
                .child(
                    div()
                        .id("workspace-back")
                        .role(Role::Button)
                        .aria_label(back_label.clone())
                        .tab_index(0)
                        .h(px(INPUT_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .bg(theme.palette.bg_tree_hover)
                        .text_color(theme.ink())
                        .hover(|s| s.bg(theme.palette.bg_stripe_hover))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.discovery.clear();
                            this.selected.clear();
                            cx.notify();
                        }))
                        .child(Label::new(back_label.clone())),
                )
                .child(
                    div()
                        .id("workspace-add-selected")
                        .role(Role::Button)
                        .aria_label(add_selected_label.clone())
                        .tab_index(0)
                        .h(px(INPUT_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .bg(theme.accent())
                        .text_color(theme.palette.fg_on_accent)
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            for path in this.selected.drain(..) {
                                if !this.projects.contains(&path) {
                                    this.projects.push(path);
                                }
                            }
                            this.discovery.clear();
                            cx.notify();
                        }))
                        .child(Label::new(add_selected_label.clone())),
                );

            return div()
                .id("workspace-overlay")
                .track_focus(&self.focus_handle)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.handle_key(event, window, cx);
                }))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme.frame().opacity(0.5))
                .child(
                    div()
                        .id("workspace-panel")
                        .w(px(PANEL_WIDTH))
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
                                .id("workspace-header")
                                .h(px(spacing.four + spacing.two))
                                .flex()
                                .items_center()
                                .px(px(spacing.two))
                                .border_b_1()
                                .border_color(theme.hairline())
                                .child(
                                    Label::new(title)
                                        .font_family(typography.font_ui)
                                        .text_size(px(typography.fs_ui))
                                        .text_color(theme.ink()),
                                ),
                        )
                        .child(body)
                        .child(footer),
                );
        }

        // The main step.
        body = body
            .child(
                div()
                    .id("workspace-name-wrap")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(name_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        gpui_kit::component::input::Input::new(&name)
                            .h(px(INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(
                div()
                    .id("workspace-location-wrap")
                    .flex()
                    .flex_col()
                    .gap(px(spacing.half))
                    .child(
                        Label::new(location_label)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    )
                    .child(
                        gpui_kit::component::input::Input::new(&location)
                            .h(px(INPUT_HEIGHT))
                            .bordered(true)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui)),
                    ),
            )
            .child(
                div()
                    .id("workspace-linked-heading")
                    .flex()
                    .items_center()
                    .child(
                        Label::new(linked_label)
                            .mr_auto()
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink()),
                    )
                    .child(
                        div()
                            .id("workspace-add-projects")
                            .role(Role::Button)
                            .aria_label(add_projects_label.clone())
                            .tab_index(0)
                            .py(px(spacing.half))
                            .px(px(spacing.one))
                            .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary())
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                cx.emit(WorkspaceDialogEvent::AddProjects);
                            }))
                            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                                if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                    cx.stop_propagation();
                                    cx.emit(WorkspaceDialogEvent::AddProjects);
                                }
                            }))
                            .child(Label::new(add_projects_label)),
                    ),
            );

        let projects = self.projects.clone();
        let list = if projects.is_empty() {
            div().id("workspace-projects-empty").child(
                Label::new(empty_hint)
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_faint()),
            )
        } else {
            div().id("workspace-projects").flex().flex_col().h(px(LIST_HEIGHT)).overflow_y_scroll().children(
                projects.iter().enumerate().map(|(index, root)| {
                    let label = remove_label.replace("{name}", &basename(root));
                    div()
                        .id(SharedString::from(format!("workspace-project-{index}")))
                        .flex()
                        .items_center()
                        .h(px(ROW_HEIGHT))
                        .px(px(spacing.two))
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .hover(|s| s.bg(theme.palette.bg_tree_hover))
                        .child(
                            Label::new(basename(root))
                                .mr_auto()
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui))
                                .text_color(theme.ink()),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("workspace-remove-{index}")))
                                .role(Role::Button)
                                .aria_label(label.clone())
                                .tab_index(0)
                                .h(px(INPUT_HEIGHT))
                                .px(px(spacing.one))
                                .flex()
                                .items_center()
                                .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                                .text_color(theme.ink_secondary())
                                .hover(|s| s.bg(theme.palette.bg_tree_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.projects.remove(index);
                                    cx.notify();
                                }))
                                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                    if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                        cx.stop_propagation();
                                        this.projects.remove(index);
                                        cx.notify();
                                    }
                                }))
                                .child(Label::new(label)),
                        )
                }),
            )
        };
        body = body.child(list).child(
            div()
                .id("workspace-add-row")
                .flex()
                .gap(px(spacing.one))
                .child(
                    div()
                        .id("workspace-add-input-wrap")
                        .flex_1()
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "enter" {
                                cx.stop_propagation();
                                this.add_pending(window, cx);
                            }
                        }))
                        .child(
                            gpui_kit::component::input::Input::new(&adding)
                                .h(px(INPUT_HEIGHT))
                                .bordered(true)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_ui)),
                        ),
                )
                .child(
                    div()
                        .id("workspace-add")
                        .role(Role::Button)
                        .aria_label(add_label.clone())
                        .track_focus(&name_focus)
                        .tab_index(0)
                        .h(px(INPUT_HEIGHT))
                        .px(px(spacing.two))
                        .flex()
                        .items_center()
                        .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                        .bg(theme.palette.bg_tree_hover)
                        .text_color(theme.ink())
                        .when(disabled, |s| s.opacity(0.5))
                        .when(!disabled, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.add_pending(window, cx);
                        }))
                        .child(Label::new(add_label)),
                ),
        );

        body = body.child(
            Label::new(keep_hint)
                .font_family(typography.font_ui)
                .text_size(px(typography.fs_small))
                .text_color(theme.ink_faint()),
        );
        if let Some(error) = self.error.clone() {
            body = body.child(
                div().id("workspace-error").role(Role::Alert).child(
                    Label::new(error)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        .text_color(theme.danger()),
                ),
            );
        }

        let footer = div()
            .id("workspace-footer")
            .flex()
            .justify_end()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .py(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("workspace-cancel")
                    .role(Role::Button)
                    .aria_label(cancel_label.clone())
                    .tab_index(0)
                    .h(px(INPUT_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.palette.bg_tree_hover)
                    .text_color(theme.ink())
                    .when(busy, |s| s.opacity(0.5))
                    .when(!busy, |s| s.hover(|s| s.bg(theme.palette.bg_stripe_hover)))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.emit(WorkspaceDialogEvent::Cancelled);
                    }))
                    .child(Label::new(cancel_label)),
            )
            .child(
                div()
                    .id("workspace-confirm")
                    .role(Role::Button)
                    .aria_label(confirm_label.clone())
                    .tab_index(0)
                    .h(px(INPUT_HEIGHT))
                    .px(px(spacing.two))
                    .flex()
                    .items_center()
                    .rounded(px(IslandsTheme::RADIUS.toolbar_button))
                    .bg(theme.accent())
                    .text_color(theme.palette.fg_on_accent)
                    .when(busy, |s| s.opacity(0.5))
                    .when(!busy, |s| s.hover(|s| s.opacity(0.9)))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.submit(window, cx);
                    }))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            cx.stop_propagation();
                            this.submit(window, cx);
                        }
                    }))
                    .child(Label::new(confirm_label)),
            );

        div()
            .id("workspace-overlay")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.handle_key(event, window, cx)))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.frame().opacity(0.5))
            .child(
                div()
                    .id("workspace-panel")
                    .w(px(PANEL_WIDTH))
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
                            .id("workspace-header")
                            .h(px(spacing.four + spacing.two))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                Label::new(title)
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_ui))
                                    .text_color(theme.ink()),
                            ),
                    )
                    .child(body)
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::basename;
    use std::path::Path;

    #[test]
    fn basename_is_last_component() {
        assert_eq!(basename(Path::new("/a/b/My Project")), "My Project");
        assert_eq!(basename(Path::new("/")), "/");
    }
}
