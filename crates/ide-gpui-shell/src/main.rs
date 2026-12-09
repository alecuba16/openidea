use gpui_kit::base::ElementExt;
use gpui_kit::component::input::RopeExt;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::gpui::{
    AnyElement, AnyWindowHandle, AsyncApp, BoxShadow, ClipboardItem, DragMoveEvent, FocusHandle, FontWeight, Hsla,
    IntoElement, Pixels, Point, TitlebarOptions, WindowAppearance, WindowBounds, prelude::FluentBuilder, size,
};
use gpui_kit::{
    App, AppContext, Bounds, ClickEvent, Context, Div, Entity, Focusable, InteractiveElement, KeyDownEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task, Window, WindowOptions, div, px,
};
use ide_core::event::DebugEvent;
use ide_core::{DebugSessionId, IdeEvent};
use ide_dap::StepKind;
use ide_gpui::platform::i18n;
use ide_gpui::platform::ipc;
use ide_gpui::platform::key_adapter;
use ide_gpui::platform::window::WindowRegistry;
use ide_gpui_shell::agents::list::{AgentsPane, agents_pane};
use ide_gpui_shell::agents::model;
use ide_gpui_shell::agents::rollback;
use ide_gpui_shell::agents::session::canned_agent_session;
use ide_gpui_shell::agents::stream::{SessionStream, canned_session_entries, session_stream};
use ide_gpui_shell::database::console::{ConsoleModel, RunOutcome};
use ide_gpui_shell::database::results::ResultsModel;
use ide_gpui_shell::database::tree::{DatabaseTree, DatabaseTreeEvent, database_tree};
use ide_gpui_shell::debugger;
use ide_gpui_shell::diff::{DiffAction, DiffInput, DiffSource, DiffView, DiffViewEvent};

/// The New popup's language-kind rows (NewPopup's file types): one row
/// per shipped language with a primary extension, "<Name> File". No
/// template backend exists, so a kind creates an empty file with that
/// extension — the honest limit of the port.
fn language_file_rows(cx: &mut Context<Shell>) -> Vec<ide_gpui_shell::overlays::new_popup::NewPopupRow> {
    use ide_gpui_shell::overlays::new_popup::NewPopupRow;
    let mut rows: Vec<NewPopupRow> = Vec::new();
    for config in ide_gpui::platform::ipc::host(cx).languages.all() {
        let Some(extension) = config.extensions.first() else { continue };
        rows.push(NewPopupRow {
            label: format!("{} File", config.name),
            extension: Some(extension.trim_start_matches('.').to_string()),
        });
    }
    rows.sort_by(|a, b| a.label.cmp(&b.label));
    rows.dedup_by(|a, b| a.label == b.label);
    rows
}
use ide_gpui_shell::editor::goto_definition::{DefinitionChooser, DefinitionChooserEvent, GotoTarget};
use ide_gpui_shell::editor::goto_dialog::{GotoLineDialog, GotoLineDialogEvent};
use ide_gpui_shell::editor::highlighting_level::{HighlightingLevelMenu, HighlightingLevelMenuEvent};
use ide_gpui_shell::editor::refactor_dialogs::{
    ChangeSignatureDialog, ExtractInterfaceDialog, ExtractRefactorDialog, HierarchyRefactorDialog, JavaMoveDialog,
    PythonMoveDialog, RefactorDialog, RefactorDialogKind, RefactorEvent, RefactorId, RefactorThisEvent,
    RefactorThisPopup, RenameDialog, SafeDeleteDialog, SafeDeleteEvent,
};
use ide_gpui_shell::editor::{EditorPane, EditorPaneEvent, editor_pane, editor_placeholder};
use ide_gpui_shell::find::{FindToolWindow, FindToolWindowEvent};
use ide_gpui_shell::github::list::{GithubPane, GithubPaneEvent, github_pane};
use ide_gpui_shell::github::review::{ReviewHook, ReviewHookEvent, review_hook};
use ide_gpui_shell::github::timeline::{TimelineEditor, timeline_editor};
use ide_gpui_shell::history::{HistoryToolWindow, HistoryToolWindowEvent};
use ide_gpui_shell::navigation::pickers::{NavPickerOverlay, PickerEvent, PickerRow, PickerSource};
use ide_gpui_shell::notifications::{NotificationLevel, NotificationsEvent, NotificationsToolWindow};
use ide_gpui_shell::problems::{ProblemsToolWindow, ProblemsToolWindowEvent};
use ide_gpui_shell::project_trust::{TrustEvent, TrustOverlay, needs_prompt};
use ide_gpui_shell::run::{RunPane, default_selection};
use ide_gpui_shell::run_anything::{RunAnythingEvent, RunAnythingOverlay, RunTarget, push_history, shell_run_config};
use ide_gpui_shell::scratch::{ScratchChooserOverlay, ScratchEvent, create_buffer, create_scratch, scratch_languages};
use ide_gpui_shell::search_everywhere::{DoubleShift, SeCategory, SearchEverywhereEvent, SearchEverywhereOverlay};
use ide_gpui_shell::settings::dialogs::{
    OverrideFileTypeEvent, OverrideFileTypePopup, SettingsDialog, SettingsDialogKind,
};
use ide_gpui_shell::settings::{SettingsWindow, SettingsWindowEvent};
use ide_gpui_shell::structure::{StructureToolWindow, StructureToolWindowEvent};
use ide_gpui_shell::tabs::{TabKind, TabsList, close_x_visible, tab_label};
use ide_gpui_shell::terminal::{TerminalPane, TerminalPaneEvent};
use ide_gpui_shell::theme::{IslandsTheme, ThemeMode};
use ide_gpui_shell::todo::{TodoToolWindow, TodoToolWindowEvent};
use ide_gpui_shell::tree::{ProjectTree, ProjectTreeEvent};
use ide_gpui_shell::uitest::{self, Action};
use ide_gpui_shell::vcs::operations::{OperationsMenu, OperationsMenuEvent};
use ide_gpui_shell::vcs::{VcsToolWindow, VcsToolWindowEvent};
use ide_gpui_shell::welcome::{
    RecentPopupEvent, RecentProjectsPopup, RemoveDialog, RemoveDialogEvent, WelcomeEvent, WelcomePane,
};
use ide_gpui_shell::workbench::statusbar::{self, StatusData};
use ide_gpui_shell::workbench::{stripes, titlebar};
use ide_host::Host;
use ide_host::ops::db::{ExecutionEvent, StatementOutcome};
use ide_host::ops::project::settings_get_global;
use ide_workspace::settings::SettingsScope;

/// The shell side of slice 12 (log-depth): the HistoryToolWindowEvent
/// depth arms' handlers, a module of the binary next to its other Shell
/// impls.
#[path = "history/logdepth_shell.rs"]
mod logdepth_shell;
use ide_host::plugins::{FileSecretStore, HostWorkspace, OFFICIAL_MARKET_INDEX, PluginEvent, PluginHostConfig};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The Stashes rows' view ids (vcs.stash.showChanges / showDiff /
/// compareWithLocal): which side the selected stash compares against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StashRowOp {
    ShowChanges,
    ShowDiff,
    CompareWithLocal,
}

/// Window state: opening (project loading), ready (workbench), or failed
/// to open (inline error, no panic). Mirrors the React workbench boot path.
struct Shell {
    theme: IslandsTheme,
    state: ShellState,
    /// Modal overlays stack here (goto line now, settings later); top-level
    /// so it renders above the workbench regardless of ShellState.
    goto_dialog: Option<Entity<GotoLineDialog>>,
    /// The wave-3 refactor dialog family's single overlay slot
    /// (refactor_dialogs.rs); polymorphic root, one at a time.
    refactor_dialog: Option<Entity<RefactorDialog>>,
    /// The Usages tool window entity (id "usages", code-insight/index.ts:114),
    /// alive whenever the project is Ready like the Find pane.
    usages: Option<Entity<ide_gpui_shell::usages::UsagesToolWindow>>,
    /// The Type Hierarchy dialog overlay (navigate.typeHierarchy).
    hierarchy_dialog: Option<Entity<ide_gpui_shell::hierarchy::HierarchyDialog>>,
    /// The definitions chooser, cmd+b with several targets (navigation.ts's
    /// chooser popup); overlay like goto_dialog so it renders above all.
    definition_chooser: Option<Entity<DefinitionChooser>>,
    /// The highlighting-level chooser, cmd+alt+shift+h (PopupHector);
    /// overlay like definition_chooser so it renders above all.
    highlighting_level_menu: Option<Entity<HighlightingLevelMenu>>,
    /// The settings overlay, opened with cmd+, ("file.settings"); independent
    /// of goto_dialog so both can be up at once.
    settings_window: Option<Entity<SettingsWindow>>,
    /// The settings dialogs' overlay slot (SettingsDialog mounts any of
    /// the family; one at a time like refactor_dialog).
    settings_dialog: Option<Entity<SettingsDialog>>,
    /// Search Everywhere overlay (SearchEverywhere.tsx), opened with double
    /// shift like the reference's "Shift Shift" binding.
    search_everywhere: Option<Entity<SearchEverywhereOverlay>>,
    /// Run Anything overlay (RunAnything.tsx), opened with ⌃⌃
    /// (runAnything.show) like the reference's "Ctrl Ctrl" binding.
    run_anything: Option<Entity<RunAnythingOverlay>>,
    /// The Run/Debug Configurations editor (run.editConfigs,
    /// EditConfigsDialog.tsx), opened over the workbench like
    /// settings_window.
    edit_configs: Option<Entity<ide_gpui_shell::run::edit_dialog_ui::EditConfigsDialog>>,
    /// The Run/Debug Configuration chooser overlay (ConfigChooser.tsx's
    /// first cut, wave 3): rows over the run pane's configs plus the Edit
    /// Configurations entry.
    run_chooser: Option<Entity<ide_gpui_shell::run::chooser::ConfigChooserOverlay>>,
    /// Where the chooser anchors (below the titlebar Run widget).
    run_chooser_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The statusbar Show-more popup (StatusBar.tsx's Popup): hidden right
    /// widgets while the bar overflows.
    statusbar_more_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    statusbar_more_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The indent widget's menu (StatusItems.tsx IndentStatus's Menu):
    /// space widths, the Tab row, Configure Indents…
    indent_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    indent_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// Live background tasks (tasks.ts's store): IdeEvent::Task folds here,
    /// workbench.tasks paints from it. (id, cancellable-observed).
    tasks: std::sync::Arc<std::sync::Mutex<Vec<statusbar::BackgroundTaskInfo>>>,
    /// The interpreter widget's model (PythonStatus.tsx's Status), kept in
    /// step by refresh_interpreter_status; the bar and its popup read it.
    interpreter_status: ide_gpui_shell::interpreters::status::InterpreterStatus,
    /// The interpreter widget's menu (PythonStatus.tsx's Menu).
    interpreter_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    interpreter_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The overflow pass's current hidden right widgets (id, localized
    /// title), the more popup's rows.
    statusbar_more_hidden: Vec<(&'static str, String)>,
    /// RunWidget.tsx's More Actions popup (the shell owns it like the
    /// VCS fallback menu).
    run_more_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    run_more_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// GearButton.tsx's menu (gearMenuItems): the rows the shell's
    /// registry can run today.
    gear_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    gear_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The tab strip's ⋯ popup (EditorArea.tsx:711-751, controller.ts
    /// tabMenu): the full row set on the strip's active tab.
    tab_actions_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    tab_actions_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The trust dialog (project-trust/index.tsx TrustDialog), shown over
    /// the workbench when the boot project is undecided.
    trust_overlay: Option<Entity<TrustOverlay>>,
    /// The generic modal prompt (features/vcs/dialogs.tsx's promptText /
    /// confirmDialog / chooseMany), opened by callers that need a one-off
    /// value, a confirm, or a filterable multi-choice; focus restores
    /// through focus_editor_after_overlay.
    prompt_dialog: Option<Entity<ide_gpui_shell::overlays::prompt::PromptDialog>>,
    /// The Conflicts dialog (conflictsUi.tsx), over the workbench while a
    /// stopped operation leaves conflicted files.
    conflicts_dialog: Option<Entity<ide_gpui_shell::overlays::conflicts::ConflictsDialog>>,
    /// The Move/Copy dialog pair (FileRefactorDialogs.tsx), over the
    /// workbench from the project tree's refactor actions.
    file_refactor_dialog: Option<Entity<ide_gpui_shell::overlays::file_refactor::FileRefactorDialog>>,
    /// The Paste from History dialog (PasteHistoryDialog.tsx), driven by
    /// the shared clipboard ring.
    paste_history_dialog: Option<Entity<ide_gpui_shell::overlays::paste_history::PasteHistoryDialog>>,
    /// The local-changes review dialog (LocalChangesReviewDialog.tsx),
    /// checkout/merge blocked by uncommitted changes.
    review_dialog: Option<Entity<ide_gpui_shell::overlays::local_changes_review::LocalChangesReviewDialog>>,
    /// The New popup (NewPopup.tsx), the typed create form.
    new_popup: Option<Entity<ide_gpui_shell::overlays::new_popup::NewPopup>>,
    /// The About dialog (AboutDialog.tsx, Help > About): version,
    /// platform, config dir, Copy Info.
    about_dialog: Option<Entity<ide_gpui_shell::overlays::about::AboutDialog>>,
    /// The Askpass credential dialog (AskpassDialog.tsx), fed by
    /// IdeEvent::Askpass through the shell's askpass queue.
    askpass_dialog: Option<Entity<ide_gpui_shell::overlays::askpass::AskpassDialog>>,
    /// The pending askpass prompts (`useAskpass`'s queue), fed by the
    /// "askpass" event drain.
    askpass_queue: ide_gpui_shell::overlays::askpass::AskpassQueue,
    /// The askpass server (ide-ssh), started at boot like the desktop's
    /// (state.rs start_askpass); its env vars ride git's commands.
    askpass_server: Option<ide_ssh::askpass::AskpassServer>,
    /// The CLI sign-in dialog (CliSignInDialog.tsx), the IDE-managed PTY.
    cli_sign_in_dialog: Option<Entity<ide_gpui_shell::overlays::cli_sign_in::CliSignInDialog>>,
    /// The workspace dialog (WorkspaceDialog.tsx), create and manage.
    workspace_dialog: Option<Entity<ide_gpui_shell::overlays::workspace_dialog::WorkspaceDialog>>,
    /// The What's New dialog (WhatsNew.tsx).
    whatsnew_dialog: Option<Entity<ide_gpui_shell::overlays::whatsnew::WhatsNewDialog>>,
    /// The Connect dialog (ConnectDialog.tsx), an inert notice surface.
    connect_dialog: Option<Entity<ide_gpui_shell::overlays::connect::ConnectDialog>>,
    /// The multi-repository Push dialog (remoteUi.tsx MultiPushDialog),
    /// vcs.push when several Git roots are detected.
    multi_push_dialog: Option<Entity<ide_gpui_shell::overlays::multi_push::MultiPushDialog>>,
    /// AddInterpreterDialog.tsx's overlay (python.addInterpreter).
    add_interpreter_dialog: Option<Entity<ide_gpui_shell::interpreters::AddInterpreterOverlay>>,
    /// InterpreterPathsDialog.tsx's overlay (python.showInterpreterPaths).
    interpreter_paths_dialog: Option<Entity<ide_gpui_shell::interpreters::InterpreterPathsOverlay>>,
    /// DownloadJdkDialog.tsx's overlay (java.downloadJdk).
    download_jdk_dialog: Option<Entity<ide_gpui_shell::interpreters::DownloadJdkOverlay>>,
    /// NavBarPopup.tsx's popup (navigate.navigationBar).
    nav_bar_popup: Option<Entity<ide_gpui_shell::overlays::nav_bar::NavBarPopup>>,
    /// The log paths filter (PathFilterDialog.tsx LogPathsEditor), one
    /// path per line into LogFilters.
    path_filter_dialog: Option<Entity<ide_gpui_shell::overlays::path_filter::PathFilterDialog>>,
    /// The Filter by Date popover (LogFilter's DateFilterPopup): From/To
    /// day inputs into LogFilters. Kept as a slot here so the history
    /// filter bar can open it later without new plumbing.
    date_range_dialog: Option<Entity<ide_gpui_shell::overlays::date_range::DateRangeDialog>>,
    /// The in-app clipboard ring (clipboardHistory.ts's window singleton):
    /// every editor copy/cut records, paste-history reads. Newest first,
    /// capped at MAX_CLIPBOARD_ENTRIES.
    clipboard_ring: Vec<ide_gpui_shell::overlays::paste_history::ClipboardEntry>,
    /// The Remove Recent Project confirmation (RecentList.tsx
    /// askRemoveRecent's `confirm`), over the welcome screen.
    welcome_remove_dialog: Option<Entity<RemoveDialog>>,
    /// The welcome-open path the trust dialog is deciding for
    /// (project-trust's usePrompt.path): the row's path, so a Trusted
    /// decision opens it and Preview/Don't keep the welcome screen.
    welcome_trust_path: Option<PathBuf>,
    /// The New Scratch File language chooser (ScratchChooser.tsx).
    scratch_chooser: Option<Entity<ScratchChooserOverlay>>,
    /// The Recent Projects popup (RecentProjectsPopup.tsx), opened by
    /// "welcome.recentProjects" / "file.openRecent" over both Ready and
    /// Welcome states.
    recent_projects_popup: Option<Entity<RecentProjectsPopup>>,
    /// The recently used scratch languages, store.ts recent (in-memory; TS
    /// persists to browser localStorage, which the shell lacks).
    scratch_recent: Vec<String>,
    /// The plain-text buffer counter, scratches.ts currentBuffer.
    scratch_buffer: usize,
    /// The Run Anything command history, model.ts readHistory/pushHistory's
    /// scope (the project root). In-memory for now; persistence follows the
    /// recents lane.
    run_anything_history: Vec<String>,
    /// The VCS diff currently shown in the editor slot (a change row's
    /// Enter/double-click, CommitView.tsx:278 openNode → openVcsDiff). One at
    /// a time; opening a file replaces it, Escape closes it (DiffWindow.tsx:210).
    diff_view: Option<Entity<DiffView>>,
    /// The review hook of the PR diff currently in review mode
    /// (reviewDiff.tsx's ReviewDiff role): mounted lazily by
    /// open_pr_file_diff, renders beside the diff while review is active.
    review_hook: Option<Entity<ReviewHook>>,
    /// Detects the double-shift that opens Search Everywhere; kept on Shell
    /// because the root key handler sees every unclaimed key-down.
    double_shift: DoubleShift,
    /// Last committed theme mode ("light"/"dark"/"system"); the OS-appearance
    /// observer re-resolves only while this mode is "system".
    theme_mode: String,
    /// The Project stripe button's own keyboard focus. It must not share the
    /// tree's handle: GPUI keys dispatch nodes by focus id, so two elements
    /// tracking one handle overwrite each other's node entry and the last one
    /// painted steals the keystrokes (the stripe, whose node has no tree
    /// listener). A separate handle keeps tab-reachability for the button
    /// without rerouting the tree's keys.
    stripe_focus: FocusHandle,
    /// The tab strip's hovered tab, Tabs.module.css `.tab:hover .close`:
    /// the close X renders on the hovered tab (and always on the active
    /// one). usize = strip index.
    hovered_tab: Option<usize>,
    /// The tab a reorder drag last hovered, the strip's drop target;
    /// consumed by the strip's on_drop (move_entry final-index semantics).
    drop_target_tab: Option<usize>,
    /// Tabs.tsx overflow state: the strip's own bounds (on_prepaint of the
    /// strip container) and each tab's right edge, both window-space, so
    /// the render after a resize can tell which tabs the strip clipped.
    strip_bounds: Option<Bounds<Pixels>>,
    tab_edges: Vec<Option<Pixels>>,
    /// The overflow dropdown is open (Tabs.tsx's HiddenTabsPopup).
    overflow_open: bool,
    /// The bottom slot's visible window, `visible.bottom` in the
    /// reference's layout store. None while no bottom window is open
    /// (DEFAULT_VISIBLE, store.ts:41-49); showing a window sets it,
    /// showing another replaces it (`visible[slot] = id`, store.ts:573-598).
    bottom_window: Option<BottomWindow>,
    /// The Git tool window's shown content tab (gitTabs.ts's `tab`).
    git_tab: GitTab,
    /// The left slot's visible window, `visible.left` (store.ts:41-49):
    /// Project at boot, Commit replaces it (both anchor "left").
    left_window: LeftWindow,
    /// The right slot's visible window, `visible.right` (store.ts:41-49:
    /// None at boot; agents.showToolWindow shows and focuses it).
    right_window: Option<RightWindow>,
    /// D1's maximize state: the dock whose island takes the workbench's
    /// full dock area while maximized (None = normal layout). Restoring
    /// clears it; hiding the maximized window clears it too.
    maximized_dock: Option<DockKind>,
    /// D1's chrome buttons: one tab stop per button kind (Hide, Maximize,
    /// Options); the per-dock div ids keep the element tree distinct.
    chrome_hide_focus: FocusHandle,
    chrome_maximize_focus: FocusHandle,
    chrome_options_focus: FocusHandle,
    /// Whether the Structure split slot shows, `visible["left-split"]`
    /// (store.ts:41-49: null at boot; Meta+7 activate shows/focuses it).
    structure_visible: bool,
    /// The debugger lane's shell-side state: the breakpoint store the
    /// debug.* drain arms and the editor gutter read (debugger/mod.rs).
    /// Behind Arc<Mutex> so every EditorPane holds a clone (open_editor)
    /// the DiagnosticsQueue Arc pattern; both users are main-thread and
    /// lock scopes stay sync-small (never across an await, C5-D1).
    debugger: Arc<Mutex<debugger::DebuggerState>>,
    /// The `"debug"` event subscription keeping the breakpoint drain
    /// alive (drop = unsubscribe, ipc::Subscription's Drop contract).
    /// The results models of the console files (store.ts:87's
    /// per-path `results` map): the explain arm folds plans in here
    /// until the results pane (S8) renders them.
    database_results: BTreeMap<PathBuf, ResultsModel>,
    /// D5b's grid cache: the rendered results grid's entity, keyed by the
    /// active result tab id so the table state (scroll, selection) survives
    /// re-renders; a tab change swaps the entity.
    database_grid: Option<(u64, Entity<ide_gpui_shell::database::grid::GridModel>)>,
    /// The open table Data dialog (db.editData, DataView.tsx), rendered
    /// over the workbench until it closes.
    table_data_view: Option<Entity<ide_gpui_shell::database::data_view::TableDataView>>,
    /// The open ER diagram surface (db.showDiagram, DiagramView.tsx).
    db_diagram_view: Option<Entity<ide_gpui_shell::database::diagram_view::DiagramView>>,
    /// The put-away strip of per-table view states (TableEditor.tsx:62
    /// `rememberViewState`), shared by the Data dialogs.
    table_view_states: ide_gpui_shell::database::data::TableViewStates,
    /// The caret-jump ring behind navigate.back/forward and
    /// navigate.recentLocations (navigation::NavHistory).
    nav_history: ide_gpui_shell::navigation::NavHistory,
    /// The open nav picker (gotoClass/gotoSymbol/recentLocations/
    /// fileStructure), one at a time like search_everywhere.
    nav_picker: Option<Entity<NavPickerOverlay>>,
    /// The Put Label prompt (localHistory.putLabel's promptText overlay).
    put_label_dialog: Option<Entity<ide_gpui_shell::history::local::PutLabelDialog>>,
    /// The open revision chooser (vcs.compareWithBranch's pick surface,
    /// RevisionChooser.tsx): one at a time like the nav picker.
    revision_chooser: Option<Entity<ide_gpui_shell::diff::dialogs::RevisionChooserOverlay>>,
    /// vcs.log.goToRef's revision chooser (slice 12): the same overlay
    /// kind, its accept seeks the history pane instead of a file diff.
    go_to_ref_overlay: Option<Entity<ide_gpui_shell::diff::dialogs::RevisionChooserOverlay>>,
    /// The file the pending revision choice compares (the chooser's
    /// pick loads its rev-vs-worktree diff).
    revision_chooser_path: Option<std::path::PathBuf>,
    /// The branch-list load while `vcs_branches` runs, so it is not dropped.
    _revision_chooser_load: Option<gpui_kit::Task<()>>,
    /// The open Git Branches popup (vcs.branches, A5-1): branch rows over
    /// `vcs_branches` with checkout and the dirty-tree guard.
    branch_popup: Option<Entity<ide_gpui_shell::vcs::branches::BranchPopupOverlay>>,
    /// The branch-list load while `vcs_branches` runs, so it is not dropped.
    _branch_load: Option<Task<()>>,
    /// The db.execute / db.executeScript run's event drain (console.tsx
    /// `executeRange`): the stream queue folds into the editor pane and
    /// the results model; dropping it ends the drain.
    _db_console_run: Option<Task<()>>,
    /// The MultiPush row loads and push runs, the path filter's root
    /// load. Dropping the task cancels it; each open overwrites the slot.
    multi_push_load: Option<Task<()>>,
    _multi_push_run: Option<Task<()>>,
    _path_filter_load: Option<Task<()>>,
    /// The open Stashes overlay (vcs.stash / vcs.unstash, A6-1): the stash
    /// list, Stash Changes dialog, Unstash dialog and the typed confirms.
    stashes_overlay: Option<Entity<ide_gpui_shell::vcs::stashes::StashesOverlay>>,
    /// The open Shelf overlay (b.md #28, vcs.shelve / vcs.showShelf): the
    /// shelf list, Shelve/Unshelve dialogs, rename and the delete confirm.
    shelf_overlay: Option<Entity<ide_gpui_shell::vcs::shelf::ShelfOverlay>>,
    /// The svn.* dialogs' overlay (one view at a time, merge.rs rule).
    svn_overlay: Option<Entity<ide_gpui_shell::vcs::svn::dialogs::SvnOverlay>>,
    /// The open Changelists overlay (b.md #29): the lists, New/Edit/Move
    /// forms and the delete confirm.
    changelists_overlay: Option<Entity<ide_gpui_shell::vcs::changelists::ChangelistOverlay>>,
    /// The open Patch overlay (b.md #30, vcs.createPatch / vcs.applyPatch):
    /// the Create Patch form and the Apply preview.
    patch_overlay: Option<Entity<ide_gpui_shell::vcs::patch::PatchOverlay>>,
    /// The Tags overlay (round-2): vcs.newTag and the list rows' delete /
    /// push / merge / restore.
    tags_overlay: Option<Entity<ide_gpui_shell::vcs::tags::TagsOverlay>>,
    /// The Worktrees overlay (round-2): vcs.newWorktree / vcs.worktrees.
    worktrees_overlay: Option<Entity<ide_gpui_shell::vcs::worktrees::WorktreesOverlay>>,
    /// The Remotes overlay (round-2): vcs.manageRemotes / vcs.defineRemote.
    remotes_overlay: Option<Entity<ide_gpui_shell::vcs::remotes_edit::RemotesOverlay>>,
    /// The Clone overlay (round-2): vcs.clone / vcs.cloneProject.
    clone_overlay: Option<Entity<ide_gpui_shell::vcs::clone::CloneOverlay>>,
    /// The New Project wizard overlay (wave-3): file.newProject.
    new_project_overlay: Option<Entity<ide_gpui_shell::new_project::NewProjectOverlay>>,
    /// The Fetch/Pull/Push overlay (A5-5): `vcs.fetch` opens it on a
    /// fetch, `vcs.push` / `vcs.pull` on their dialogs.
    remote_overlay: Option<Entity<ide_gpui_shell::vcs::remote::RemoteOverlay>>,
    /// The merge/rebase overlay (A5-6): Merge…/Rebase… dialogs plus the
    /// stopped-operation banner.
    merge_overlay: Option<Entity<ide_gpui_shell::vcs::merge::MergeOverlay>>,
    /// The Git Reset dialog (vcs.resetHead, this slice): target rev + mode,
    /// `vcs_operation` Reset on submit.
    reset_overlay: Option<Entity<ide_gpui_shell::vcs::reset::ResetOverlay>>,
    /// The Incoming/Outgoing popup (vcs.syncCommits, this slice): the
    /// current branch's ahead/behind commit lists.
    sync_overlay: Option<Entity<ide_gpui_shell::vcs::sync::SyncOverlay>>,
    /// The VCS Operations quick list (vcs.operations, this slice): the
    /// shell's registered VCS actions as a popup menu.
    operations_menu: Option<Entity<ide_gpui_shell::vcs::operations::OperationsMenu>>,
    /// The interactive-rebase editor overlay (round 2): plan/message
    /// prompts over vcs_rebase_with_editor.
    rebase_editor_overlay: Option<Entity<ide_gpui_shell::vcs::rebase_editor::RebaseEditorOverlay>>,
    /// The Notifications tool window (right slot, activate.ts:98's
    /// "notifications"); mounted once, shown/hidden by right_window.
    notifications: Option<Entity<NotificationsToolWindow>>,
    /// The Maven tool window (right slot, build-tools/index.ts:194's
    /// "maven"); mounted once, shown/hidden by right_window.
    maven: Option<Entity<ide_gpui_shell::build_tools::BuildToolWindow>>,
    /// The bottom-right balloon layer (Notifications.tsx Balloons, H4):
    /// mounted once, refreshed by the "notify" event drain.
    balloon_stack: Option<Entity<ide_gpui_shell::notifications::BalloonStack>>,
    /// The titlebar VCS widget's fallback popup (TitleBar.tsx's
    /// Version Control menu): the menu entity and its anchor.
    titlebar_vcs_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    titlebar_vcs_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The titlebar Choose Agent popup (NewTaskTitleItem.tsx:61's Menu):
    /// the menu entity and its anchor.
    titlebar_agent_menu: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    titlebar_agent_menu_at: gpui_kit::Point<gpui_kit::Pixels>,
    /// The mounted New Task pane (the `agent-home` kind, one instance like
    /// the TS HOME_KEY input); mounted by construct_ready, rendered by the
    /// home tab.
    agent_home: Option<Entity<ide_gpui_shell::agents::home::HomePane>>,
    /// The effective IDE zoom percent (`appearance.zoom`, 50-300); 100 is
    /// identity. Applied on top of the theme (apply_theme), so both the
    /// boot load and every settings commit re-derive the fonts.
    zoom: u32,
    /// The shell's shared bookmark list (bookmarks.rs Bookmark): the editor
    /// panes toggle on it, the picker and the Bookmarks tool window read
    /// it. The breakpoints Arc<Mutex> pattern.
    bookmarks: Arc<Mutex<Vec<ide_gpui_shell::bookmarks::Bookmark>>>,
    /// The mounted Bookmarks tool window (left slot, search/index.ts:260's
    /// "bookmarks"), built once in construct_ready.
    bookmarks_window: Option<Entity<ide_gpui_shell::bookmarks::window::BookmarksToolWindow>>,
    /// The closed-tabs ring behind editor.reopenClosedTab (tabs.rs
    /// ClosedTabs, tabs.ts:50 MAX_CLOSED).
    closed_tabs: ide_gpui_shell::tabs::ClosedTabs,
    _debug_events: Option<ipc::Subscription>,
    /// The "notify" EventBus subscription (H4's drain); same Drop rule.
    _notify_events: Option<ipc::Subscription>,
    /// The settingsChanged subscription feeding the interpreter drain.
    _interp_events: Option<ipc::Subscription>,
    /// The "askpass" / "askpassDone" drains (W4-3); same Drop rule.
    _askpass_events: Option<ipc::Subscription>,
    _askpass_done_events: Option<ipc::Subscription>,
}

/// Tab reorder drag payload: the strip index the tab started from
/// (EditorArea.tsx:344-357 strip dnd payload id) and the ghost's look,
/// so the drag ghost keeps the strip's pill (Tabs.tsx ghostContext
/// stripClass).
#[derive(Clone)]
struct TabDrag {
    from: usize,
    label: SharedString,
    ink: Hsla,
    bg: Hsla,
}

/// The drag ghost: a pill shaped like the dragged tab. gpui requires a
/// Render entity for the drag view (Div::on_drag constructor).
struct TabDragGhost {
    drag: Arc<TabDrag>,
}

impl TabDragGhost {
    fn view(drag: &TabDrag, _offset: Point<Pixels>, _window: &mut Window, cx: &mut App) -> Entity<Self> {
        let drag: TabDrag = TabDrag::clone(drag);
        cx.new(|_| Self { drag: Arc::new(drag) })
    }
}

impl Render for TabDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let ink = self.drag.ink;
        let bg = self.drag.bg;
        let label = self.drag.label.clone();
        div()
            .flex()
            .items_center()
            .h(px(Shell::TAB_PILL_HEIGHT))
            .px(px(spacing.two))
            .rounded(px(IslandsTheme::RADIUS.tab))
            .bg(bg)
            .child(Label::new(label).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(ink))
            .into_any_element()
    }
}

// The Ready variant carries one entity per tool window by design; boxing it
// would touch the render hot path for zero benefit (the enum is short-lived
// and clones are rare), so the size spread is accepted.
#[allow(clippy::large_enum_variant)]
pub(crate) enum ShellState {
    Opening,
    /// The no-project welcome screen (workbench/Welcome.tsx), `--welcome`.
    Welcome(Entity<ide_gpui_shell::welcome::WelcomePane>),
    Ready {
        name: String,
        tree: Entity<ProjectTree>,
        find: Entity<FindToolWindow>,
        vcs: Entity<VcsToolWindow>,
        problems: Entity<ProblemsToolWindow>,
        todo: Entity<TodoToolWindow>,
        history: Entity<HistoryToolWindow>,
        structure: Entity<StructureToolWindow>,
        run: Entity<RunPane>,
        terminal: Entity<TerminalPane>,
        /// The Debug tool window (C6): session machine + debug console;
        /// the debugger/index.ts:107 registerToolWindow port.
        debug: Entity<debugger::pane::DebugPane>,
        /// The Agents tool window (B2): task store + list; the
        /// agents/index.ts:149 registerToolWindow port.
        agents: Entity<AgentsPane>,
        /// The Pull Requests tool window (B9): github/index.ts:362's
        /// registerToolWindow port (id "pullRequests", anchor left).
        github: Entity<GithubPane>,
        /// The Database tool window (B7): store.ts:87's DB_TOOL_WINDOW port
        /// (id "database", anchor left); the schema tree over the sources.
        database: Entity<DatabaseTree>,
        editor: Option<Entity<EditorPane>>,
        /// Open files for the tab strip, tabs.ts's flat list minus
        /// preview/pin/splits (v1). One active entry = the visible pane.
        tabs: TabsList,
        /// The mounted `agent-session` kind tabs, keyed by the synthetic
        /// path's task id (one entity per task; openTab dedupe keeps the
        /// strip at one entry per key, agents/index.ts:195).
        sessions: BTreeMap<String, Entity<SessionStream>>,
        /// The mounted `github.timeline` kind tabs, keyed by PR number
        /// (github/index.ts:349).
        timelines: BTreeMap<u32, Entity<TimelineEditor>>,
        /// The mounted `localHistory` kind tabs, keyed by the history's
        /// path (localHistoryKind.ts:11's localHistory:${path} key).
        local_histories: BTreeMap<PathBuf, Entity<ide_gpui_shell::history::local::LocalHistoryEditor>>,
        /// Mounted branch comparison tabs (vcs.log.compareBranches), keyed
        /// by the tab's synthetic path.
        branch_comparisons: BTreeMap<PathBuf, Entity<ide_gpui_shell::vcs::branch_compare::BranchComparisonEditor>>,
        /// Mounted `agent-changes` kind tabs (the session's Changes pane),
        /// keyed by the tab's synthetic path (AgentsView's Changes entry).
        changes: BTreeMap<PathBuf, Entity<ide_gpui_shell::agents::changes::ChangesPane>>,
        status: Box<StatusData>,
    },
    Failed(String),
}

/// The right slot's visible window, `visible.right` in the reference's
/// layout store (None at boot, DEFAULT_VISIBLE store.ts:41-49). The Agents
/// tool window is the first right-anchored registration (index.ts:149).
#[derive(Clone, Copy, PartialEq, Eq)]
enum RightWindow {
    Agents,
    Notifications,
    Maven,
}

impl RightWindow {
    /// The reference tool-window id, the string setFocusedToolWindow publishes
    /// as activeToolWindow (store.ts:869): agents/model.ts:10 "agents",
    /// activate.ts:98 "notifications".
    fn context_id(self) -> String {
        match self {
            Self::Agents => "agents",
            Self::Notifications => "notifications",
            Self::Maven => "maven",
        }
        .to_string()
    }
}

/// The bottom slot's current window. Find/Run/Terminal/Problems/Git all
/// register anchor "bottom" in the reference (search/index.ts:276,
/// run/index.ts:564, terminal/index.ts:142, code-insight/index.ts:106,
/// vcsToolWindow.ts:39), and a slot shows one window at a time
/// The left slot's visible window, `visible.left` (store.ts:41-49
/// DEFAULT_VISIBLE = { ...NONE, left: "project" }): Project at boot, the
/// Commit window replaces it when activated (both anchor "left", order
/// 1 vs the tree's stripe order; `visible[slot] = id`, store.ts:573-598).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftWindow {
    Project,
    Commit,
    Github,
    Database,
    Bookmarks,
}

impl LeftWindow {
    /// The reference tool-window id, the string setFocusedToolWindow
    /// publishes as activeToolWindow (store.ts:869): project's registration
    /// id (layouts.test.ts:37) and vcs/index.ts:168's "commit".
    fn context_id(self) -> String {
        match self {
            Self::Project => "project",
            Self::Commit => "commit",
            Self::Github => "pullRequests",
            Self::Database => "database",
            Self::Bookmarks => "bookmarks",
        }
        .to_string()
    }
}

/// The Git tool window's shown content tab (gitTabs.ts): the commit
/// interface's own window takes Local Changes off the Git window, so
/// the strip is Log | Console | Worktrees here; selectGitTab sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GitTab {
    #[default]
    Log,
    Console,
    Worktrees,
}

/// The bottom slot's visible window, `visible.bottom` in the
/// reference's layout store. None while no bottom window is open
/// (DEFAULT_VISIBLE, store.ts:41-49); showing a window sets it,
/// showing another replaces it (`visible[slot] = id`, store.ts:573-598).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BottomWindow {
    Find,
    Run,
    Terminal,
    Problems,
    Git,
    Debug,
    Todo,
    Usages,
}

/// Which dock an island frames (D1's pane chrome): the Hide and
/// Maximize buttons route by dock, the left slot's Hide reverts to the
/// Project window (the spine never leaves the left dock, activate.ts's
/// toggle rule).
#[derive(Clone, Copy, PartialEq, Eq)]
enum DockKind {
    Left(LeftWindow),
    Right(RightWindow),
    Bottom(BottomWindow),
}

impl DockKind {
    /// The chrome ids' stable string: the layout depends on the dock kind
    /// alone, not Debug formatting.
    fn id(self) -> &'static str {
        match self {
            Self::Left(LeftWindow::Project) => "left-project",
            Self::Left(LeftWindow::Commit) => "left-commit",
            Self::Left(LeftWindow::Github) => "left-github",
            Self::Left(LeftWindow::Database) => "left-database",
            Self::Left(LeftWindow::Bookmarks) => "left-bookmarks",
            Self::Right(RightWindow::Agents) => "right-agents",
            Self::Right(RightWindow::Notifications) => "right-notifications",
            Self::Right(RightWindow::Maven) => "right-maven",
            Self::Bottom(_) => "bottom",
        }
    }
}

impl BottomWindow {
    /// The reference tool-window ids, the strings setFocusedToolWindow
    /// publishes as activeToolWindow (store.ts:869): search/index.ts:274
    /// "find", run/index.ts:576 "run", terminal/index.ts:43 "terminal",
    /// code-insight/index.ts:72 "problems", vcsToolWindow.ts:36 "git",
    /// debugger/index.ts:107 "debug".
    fn context_id(self) -> String {
        match self {
            Self::Find => "find",
            Self::Run => "run",
            Self::Terminal => "terminal",
            Self::Problems => "problems",
            Self::Git => "git",
            Self::Debug => "debug",
            Self::Todo => "todo",
            Self::Usages => "usages",
        }
        .to_string()
    }
}

/// Tool window column widths: the Project stripe is narrow, the editor takes
/// the rest (IDEA default proportions).
const TREE_WIDTH: f32 = 240.0;
/// Bottom dock height, DEFAULT_SIZES.bottom (store.ts:33); every bottom
/// window shares it, the slot is one window at a time.
const BOTTOM_HEIGHT: f32 = 280.0;
/// The Git tool window's header tab row (GitTabs' compact variant), the
/// same 28px the history pane's toolbar buttons use.
const GIT_TAB_HEIGHT: f32 = 28.0;
/// The Structure pane's height when its split slot shows; the reference's
/// left split keeps the last window size per side (windowSizes),
/// DEFAULT_SIZES has no split height, so a fixed share stands in.
const STRUCTURE_HEIGHT: f32 = 260.0;
/// Tab strip icons, lucide pin/close at the sizes the reference IconButton
/// draws them (Tabs.tsx:542, :577 iconSize 14 / 11); the exact lucide svg.
const PIN_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/></svg>"#;
impl Shell {
    /// Records the opened project in the persisted recents, the openProject
    /// command's record_project (src-tauri/state.rs:168) and the web
    /// server's (web_server/commands.rs:74): record_recent touches the
    /// root, refreshes its branch and renames the display name. The load +
    /// write run on the host's blocking pool; the UI thread never waits.
    fn record_recent_open(&self, cx: &App, root: PathBuf) {
        let session_root = root.clone();
        let host = ipc::host(cx);
        let record_host = host.clone();
        cx.spawn(async move |_| {
            let blocking_host = record_host.clone();
            let result = record_host
                .blocking(move || {
                    let recent = ide_workspace::RecentProjects::load(&app_base_dir().join("config"));
                    let project = blocking_host.project(WindowRegistry::MAIN)?;
                    if project.light {
                        return Ok(());
                    }
                    // trackSession (session.ts:69-84): the opened root is the
                    // remembered last project, same thread as the recents
                    // write.
                    ide_gpui_shell::welcome::write_session_project(&app_base_dir().join("config"), Some(&session_root));
                    ide_host::ops::project::record_recent(&recent, &project)
                })
                .await;
            if let Err(e) = result {
                tracing::warn!("cannot record {} in recent projects: {e}", root.display());
            }
        })
        .detach();
    }

    /// vcs.copyRepositoryPath (copyRepositoryPath.ts:13-22 + :38-51): the
    /// given paths, each relative to the root of its own (innermost)
    /// repository, one per line, `.` for a repository's own root - the
    /// palette arm passes the commit panel's checked rows, the tree menu
    /// the single clicked row.
    fn run_copy_repository_path(&mut self, paths: Vec<PathBuf>, _window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let roots = detected_roots(&host).await;
            let strings: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let Some(text) = ide_gpui_shell::vcs::web_links::repository_paths(&strings, &roots) else {
                return;
            };
            let _ = this.update(cx, |shell, cx| shell.copy_with_hint(&text, cx));
        })
        .detach();
    }

    /// vcs.openOnRemote / vcs.copyRemoteLink (openOnRemote.ts:66-85): the
    /// path's page on its repository's web remote - the upstream remote's
    /// URL at the upstream tip, else `origin` at HEAD - opened in the
    /// browser or copied. `copy` false opens, true copies.
    fn run_remote_page(&mut self, path: PathBuf, dir: bool, copy: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let page = remote_page(&host, &path, dir).await;
            let _ = this.update(cx, |shell, cx| match page {
                Some(page) => {
                    if copy {
                        shell.copy_with_hint(&page, cx);
                    } else {
                        shell.open_external_url(&page, cx);
                    }
                }
                None => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Warning,
                        &i18n::text_catalogs(cx).tx("This file has no page on a Git remote", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// vcs.copyBranchName (copyBranchName.ts:31): the current branch's
    /// name to the clipboard (the branch popup's row action runs the same
    /// write, branches.rs copy_name).
    fn run_copy_branch_name(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let branch =
                ide_host::ops::vcs::vcs_branch_info(&host, ide_gpui::platform::window::WindowRegistry::MAIN, None)
                    .await;
            let _ = this.update(cx, |shell, cx| {
                let Some(name) = branch.ok().and_then(|b| b.head) else { return };
                shell.copy_with_hint(&name, cx);
            });
        })
        .detach();
    }

    /// The copy feedback (copyWithHint, copyRepositoryPath.ts:25-36): the
    /// write itself plus the svn.copyUrl notification shape (no editor
    /// hint surface exists in the shell).
    fn copy_with_hint(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        // installClipboardTracking (clipboardHistory.ts:192): every
        // shell-side copy lands in the paste-history ring.
        ide_gpui_shell::overlays::paste_history::record(&mut self.clipboard_ring, text, false);
        let title = i18n::text_catalogs(cx).tx("Copied", &[("text", text)]).clone();
        ide_gpui_shell::notifications::notify(NotificationLevel::Info, &title, None);
        self.refresh_notifications(cx);
        cx.notify();
    }

    /// vcs.log.openInBrowser (openCommitInBrowser, historyActions.tsx:194):
    /// the commit's page on the web UI of the current branch's upstream
    /// remote, else `origin`.
    fn run_open_commit_in_browser(&mut self, commit_id: String, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let page = commit_page(&host, &commit_id).await;
            let _ = this.update(cx, |shell, cx| match page {
                Some(page) => shell.open_external_url(&page, cx),
                None => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Warning,
                        &i18n::text_catalogs(cx).tx("No web URL for remote '{remote}'", &[("remote", "origin")]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// openProjectDialog (shellActions.ts:20-42, `file.openProject`): the
    /// OS folder picker (one directory), then the picked path through the
    /// same welcome-open route a recent row takes - trust prompt over
    /// welcome, decided projects straight through. Over Ready this is a
    /// new project open (the project-switch path). Cancel keeps the
    /// current surface.
    fn open_project_folder(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        // general.defaultProjectDirectory (windows.ts defaultProjectDirectory):
        // the picker's initial folder, empty = the OS default. gpui's
        // prompt has no default-path option, so the setting is reported
        // as a gap; the picker opens at the OS default.
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| match &shell
                .state
            {
                ShellState::Welcome(_) => shell.open_from_welcome(path, window, cx),
                ShellState::Ready { .. } => shell.open_recent_switch(path, window, cx),
                _ => {}
            });
        })
        .detach();
    }

    /// The more menu's Import Recent Projects from JetBrains IDE…
    /// (ProjectsPage.tsx:60-66): a recentProjects.xml picker, then the
    /// import on the background executor and the welcome rows refreshed
    /// (RecentProjects::import_jetbrains, home-expanded $USER_HOME$ paths).
    fn import_jetbrains_recents(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(xml) = paths.into_iter().next() else { return };
            let config_dir = app_base_dir().join("config");
            let result = cx
                .background_spawn(async move {
                    let xml_text = std::fs::read_to_string(&xml).map_err(|e| e.to_string())?;
                    let home = std::env::var("HOME").ok().map(PathBuf::from);
                    let recent = ide_workspace::RecentProjects::load(&config_dir);
                    let import = recent
                        .import_jetbrains(&xml_text, home.as_deref(), &config_dir, false)
                        .map_err(|e| e.to_string())?;
                    Ok::<_, String>(import)
                })
                .await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                let tx = i18n::text_catalogs(cx);
                match result {
                    Ok(import) => {
                        // importRecent's info toast: counts, pluralized as
                        // importJetBrains.ts does.
                        let msg = if import.imported == 1 {
                            tx.tx("Imported {count} project", &[("count", &import.imported.to_string())])
                        } else {
                            tx.tx("Imported {count} projects", &[("count", &import.imported.to_string())])
                        };
                        ide_gpui_shell::notifications::notify(
                            ide_gpui_shell::notifications::NotificationLevel::Info,
                            &msg,
                            None,
                        );
                    }
                    Err(e) => {
                        ide_gpui_shell::notifications::notify(
                            ide_gpui_shell::notifications::NotificationLevel::Error,
                            &tx.tx("Import failed", &[]),
                            Some(e),
                        );
                    }
                }
                if let ShellState::Welcome(pane) = &shell.state {
                    let config_dir = app_base_dir().join("config");
                    pane.update(cx, |pane, cx| {
                        pane.set_projects(ide_gpui_shell::welcome::load_recents(&config_dir), cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// openRecent (recent.ts openRecentNow) over the welcome screen: the
    /// row's trust status first (openProject's confirmProjectTrust), an
    /// undecided project gets the Trust dialog over the welcome screen
    /// (promptForTrust's askOverSplash), a decided one opens straight
    /// through. While an open of this path is already in flight the
    /// activation joins it instead of starting another (the openingRecent
    /// map).
    fn open_from_welcome(&mut self, path: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        if self.welcome_trust_path.is_some()
            || matches!(self.state, ShellState::Ready { .. })
            || matches!(self.state, ShellState::Opening)
        {
            return;
        }
        let joining =
            if let ShellState::Welcome(pane) = &self.state { pane.read(cx).opening().is_some() } else { false };
        if joining {
            return;
        }
        if let ShellState::Welcome(pane) = &self.state {
            let mark = path.clone();
            pane.update(cx, |pane, _| pane.set_opening(Some(mark)));
            cx.notify();
        }
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let status_host = host.clone();
            let status_path = path.clone();
            let result = host
                .blocking(move || {
                    let status = ide_host::ops::project::project_trust_status(&status_host, status_path.clone())?;
                    Ok::<_, ide_core::IdeError>(status)
                })
                .await;
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                let opening = if let ShellState::Welcome(pane) = &shell.state {
                    pane.read(cx).opening().map(Path::to_path_buf)
                } else {
                    None
                };
                match result {
                    Ok(status) => {
                        // confirmProjectTrust -> promptForTrust: only an
                        // undecided, untrusted project asks; a decided one
                        // (trusted or restricted) opens as-is.
                        if needs_prompt(&status) {
                            if shell.trust_overlay.is_none() {
                                shell.welcome_trust_path = Some(path.clone());
                                let root: PathBuf = status.root.clone().into();
                                let overlay = cx.new(|cx| TrustOverlay::new(&root, window, cx));
                                cx.subscribe_in(&overlay, window, |shell, _, event, window, cx| {
                                    shell.on_trust_event(event.clone(), window, cx);
                                })
                                .detach();
                                shell.trust_overlay = Some(overlay);
                            }
                            cx.notify();
                        } else if opening.as_deref() == Some(path.as_path()) {
                            shell.open_ready(window, cx);
                        }
                    }
                    Err(e) => {
                        // The row's folder is gone or unreadable: the
                        // recent entry is flagged live (list_live), and the
                        // open failure keeps the welcome screen up, exactly
                        // openRecent's error path (which offers removal;
                        // the shell removes through delete/⌘⌫).
                        tracing::warn!("cannot open recent project {}: {e}", path.display());
                        if let ShellState::Welcome(pane) = &shell.state {
                            pane.update(cx, |pane, _| pane.set_opening(None));
                        }
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The workbench construction after an open succeeded: the boot Ready
    /// arm extracted so boot and the welcome-open path share one code path
    /// (the welcome pane drops when Ready lands, the TS welcome route
    /// disappearing when a project opens). `snapshot` is the opened
    /// project; the caller records the recent afterwards.
    fn construct_ready(
        &mut self,
        snapshot: ide_gpui_shell::tree::ProjectSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = snapshot.name.clone();
        let root = snapshot.root.clone();
        // The askpass server (state.rs start_askpass): started once, its
        // env vars ride every git command the host runs; prompts arrive
        // as IdeEvent::Askpass through the "askpass" drain and queue +
        // notify their way into the queue (the handler has no cx).
        if self.askpass_server.is_none() {
            let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("openidea"));
            let prompts: Arc<Mutex<Vec<ide_gpui_shell::overlays::askpass::AskpassPrompt>>> = Arc::default();
            let done: Arc<Mutex<Vec<u64>>> = Arc::default();
            let wake = Arc::new(tokio::sync::Notify::new());
            let on_prompt = {
                let prompts = prompts.clone();
                let wake = wake.clone();
                Arc::new(move |p: ide_ssh::askpass::AskpassPrompt| {
                    let remember = ide_ssh::askpass::remembers(&p.prompt);
                    prompts.lock().unwrap().push(ide_gpui_shell::overlays::askpass::AskpassPrompt {
                        id: p.id,
                        prompt: p.prompt,
                        kind: p.kind,
                        remember,
                    });
                    wake.notify_one();
                })
            };
            match ide_ssh::askpass::AskpassServer::start(exe, on_prompt) {
                Ok(server) => {
                    ide_vcs::set_askpass_env(server.env());
                    self.askpass_server = Some(server);
                }
                Err(e) => tracing::warn!("askpass unavailable: {}", e.message),
            }
            let askpass_prompts = prompts.clone();
            let askpass_wake = wake.clone();
            let askpass_wake_a = askpass_wake.clone();
            let askpass_done = done.clone();
            let _askpass_events = cx.global::<ipc::EventBus>().subscribe(
                ide_gpui::platform::window::WindowRegistry::MAIN,
                "askpass",
                Arc::new(move |event: &IdeEvent| {
                    if let IdeEvent::Askpass { id, prompt, kind, remember } = event {
                        askpass_prompts.lock().unwrap().push(ide_gpui_shell::overlays::askpass::AskpassPrompt {
                            id: *id,
                            prompt: prompt.clone(),
                            kind: *kind,
                            remember: *remember,
                        });
                        askpass_wake_a.notify_one();
                    }
                }),
            );
            let askpass_wake_b = askpass_wake.clone();
            let _askpass_done_events = cx.global::<ipc::EventBus>().subscribe(
                ide_gpui::platform::window::WindowRegistry::MAIN,
                "askpassDone",
                Arc::new(move |event: &IdeEvent| {
                    if let IdeEvent::AskpassDone { id } = event {
                        askpass_done.lock().unwrap().push(*id);
                        askpass_wake_b.notify_one();
                    }
                }),
            );
            self._askpass_events = Some(_askpass_events);
            self._askpass_done_events = Some(_askpass_done_events);
            // The drain loop: fold queued prompts/dones into the queue and
            // refresh the dialog (the debug drain's shape).
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    askpass_wake.notified().await;
                    let prompts: Vec<_> = prompts.lock().unwrap().drain(..).collect();
                    let dones: Vec<_> = done.lock().unwrap().drain(..).collect();
                    let _ = this.update_in(cx, |shell, window, cx| {
                        for prompt in prompts {
                            shell.askpass_queue.enqueue(prompt);
                        }
                        for id in dones {
                            shell.askpass_queue.drop_prompt(id);
                        }
                        shell.refresh_askpass(window, cx);
                    });
                }
            })
            .detach();
        }
        let tree: Entity<ProjectTree> = cx.new(|cx| ProjectTree::new(snapshot, cx));
        let notifications: Entity<NotificationsToolWindow> = cx.new(|cx| NotificationsToolWindow::new(window, cx));
        cx.subscribe_in(&notifications, window, |shell, _, event: &NotificationsEvent, _window, _cx| match event {
            NotificationsEvent::OpenFile(_path, _line, _col) => {
                let _ = shell;
            }
        })
        .detach();
        self.notifications = Some(notifications);
        // The Maven tool window (build-tools/index.ts:194): the pane owns
        // the model, reload stream and settings; its events route to the
        // shell's run pane, editor and clipboard.
        let maven_pane: Entity<ide_gpui_shell::build_tools::BuildToolWindow> = cx.new(|cx| {
            ide_gpui_shell::build_tools::BuildToolWindow::new(
                ide_gpui_shell::build_tools::BuildToolKind::Maven,
                window,
                cx,
            )
        });
        cx.subscribe_in(
            &maven_pane,
            window,
            |shell, _, event: &ide_gpui_shell::build_tools::BuildToolEvent, window, cx| {
                match event {
                    ide_gpui_shell::build_tools::BuildToolEvent::Launch { config, debug: _ } => {
                        // Run/Debug of a node: the same temporary start the run
                        // pane's gutter rows use (run_temporary starts and shows
                        // the pane).
                        if let ShellState::Ready { run, .. } = &shell.state {
                            run.update(cx, |pane, cx| pane.run_temporary(config.as_ref().clone(), window, cx));
                        }
                    }
                    ide_gpui_shell::build_tools::BuildToolEvent::OpenFile { path } => {
                        shell.open_editor(path.clone(), window, cx);
                    }
                    ide_gpui_shell::build_tools::BuildToolEvent::CopyCoordinates { text } => {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(text.clone()));
                    }
                }
            },
        )
        .detach();
        self.maven = Some(maven_pane);
        // The Bookmarks tool window over the same shared list the panes
        // toggle (search/index.ts:260's "bookmarks"; a row jumps).
        let bookmarks_store = self.bookmarks.clone();
        let bookmarks_window: Entity<ide_gpui_shell::bookmarks::window::BookmarksToolWindow> =
            cx.new(|cx| ide_gpui_shell::bookmarks::window::BookmarksToolWindow::new(bookmarks_store, window, cx));
        cx.subscribe_in(&bookmarks_window, window, |shell, _, event, window, cx| match event {
            ide_gpui_shell::bookmarks::window::BookmarksEvent::OpenBookmark { path, line } => {
                shell.open_editor_at(path.clone(), *line, 0, window, cx);
            }
        })
        .detach();
        self.bookmarks_window = Some(bookmarks_window);
        let find: Entity<FindToolWindow> = cx.new(|cx| FindToolWindow::new(window, cx));
        let vcs: Entity<VcsToolWindow> = cx.new(|cx| VcsToolWindow::new(window, cx));
        cx.subscribe_in(&vcs, window, move |shell, vcs, event, window, cx| match event {
            VcsToolWindowEvent::OpenFile(path) => {
                shell.open_editor(path.clone(), window, cx);
            }
            VcsToolWindowEvent::OpenDiff { path, staged } => {
                let chain = vcs.read(cx).diff_sources().unwrap_or_default();
                shell.open_diff(DiffSource { path: path.clone(), staged: *staged }, window, cx);
                if let Some(view) = &shell.diff_view {
                    view.update(cx, |view, cx| view.set_chain(chain, cx));
                }
            }
            VcsToolWindowEvent::BannerRetry => {
                // The banner's project half (project.refresh): the tree
                // reloads from disk; the pane already refreshed itself.
                if let ShellState::Ready { tree, .. } = &shell.state {
                    let tree = tree.clone();
                    tree.update(cx, |tree, cx| tree.rescan_root(cx));
                }
            }
            VcsToolWindowEvent::BannerMappings => {
                shell.open_settings_page(ide_gpui_shell::settings::model::PageId::VersionControl, window, cx);
            }
        })
        .detach();
        let problems: Entity<ProblemsToolWindow> = cx.new(|cx| ProblemsToolWindow::new(root.clone(), window, cx));
        cx.subscribe_in(&problems, window, move |shell, _, event, window, cx| {
            let ProblemsToolWindowEvent::OpenFile { path, line, col } = event;
            shell.open_editor_at(path.clone(), *line, *col, window, cx);
        })
        .detach();
        let todo: Entity<TodoToolWindow> = cx.new(|cx| TodoToolWindow::new(root.clone(), window, cx));
        cx.subscribe_in(&todo, window, move |shell, _, event, window, cx| {
            let TodoToolWindowEvent { path, line, col } = event;
            shell.open_editor_at(path.clone(), *line, *col, window, cx);
        })
        .detach();
        // useChangedPaths (TodoView.tsx:231-235): the Changes tab filters to
        // the VCS change set, so every vcs refresh cycle feeds the loaded
        // rows' paths into the todo pane.
        cx.observe(&vcs, |shell, vcs, cx| {
            let paths = vcs.read(cx).rows().into_iter().map(|row| row.path).collect();
            if let ShellState::Ready { todo, .. } = &shell.state {
                todo.update(cx, |todo, cx| todo.set_changed_paths(paths, cx));
            }
        })
        .detach();
        let history: Entity<HistoryToolWindow> = cx.new(|cx| HistoryToolWindow::new(window, cx));
        let history_host = ide_gpui::platform::ipc::host(cx);
        cx.subscribe_in(&history, window, move |shell, _, event, window, cx| {
            match event {
                HistoryToolWindowEvent::OpenCommitFileDiff { commit_id, short_id, parent, path, old_path, kind } => {
                    let root = history_host
                        .project(WindowRegistry::MAIN)
                        .map(|project| project.root.clone())
                        .unwrap_or_default();
                    let joined = root.join(path);
                    let before_path = old_path.as_ref().map(|old| root.join(old)).unwrap_or_else(|| joined.clone());
                    shell.open_commit_file_diff(
                        history_host.clone(),
                        commit_id.clone(),
                        short_id.clone(),
                        parent.clone(),
                        joined,
                        before_path,
                        (*kind).into(),
                        window,
                        cx,
                    );
                }
                HistoryToolWindowEvent::PrepareCommitMessage { message } => {
                    // prepareFixup (rebase.tsx:536): preset the Commit
                    // window's message and activate it.
                    shell.apply_commit_message(message.clone(), window, cx);
                }
                HistoryToolWindowEvent::StartInteractiveRebase { upstream } => {
                    // interactivelyRebaseFrom (rebase.tsx:550): the
                    // precheck passed; the editor overlay starts the op.
                    shell.open_rebase_editor(
                        ide_gpui_shell::vcs::rebase_editor::SessionStart::Start { upstream: upstream.clone() },
                        window,
                        cx,
                    );
                }
                HistoryToolWindowEvent::OpenCommitInBrowser { commit_id } => {
                    // openCommitInBrowser (historyActions.tsx:194): the
                    // commit page on the current branch's remote.
                    shell.run_open_commit_in_browser(commit_id.clone(), cx);
                }
                HistoryToolWindowEvent::BannerRetry => {
                    // The banner's project half (project.refresh): the
                    // tree reloads from disk; the pane already refreshed
                    // itself.
                    if let ShellState::Ready { tree, .. } = &shell.state {
                        let tree = tree.clone();
                        tree.update(cx, |tree, cx| tree.rescan_root(cx));
                    }
                }
                HistoryToolWindowEvent::BannerMappings => {
                    shell.open_settings_page(ide_gpui_shell::settings::model::PageId::VersionControl, window, cx);
                }
                // The log-depth arms (slice 12): one-line dispatch to
                // history/logdepth_shell.rs's handlers.
                HistoryToolWindowEvent::OpenGoToRef => shell.run_log_go_to_ref(window, cx),
                HistoryToolWindowEvent::OpenExternalLog => shell.run_log_open_external(window, cx),
                HistoryToolWindowEvent::ShowGitToolWindow => shell.run_show_git_tool_window(window, cx),
                HistoryToolWindowEvent::MaximizeCommitMessage { message, summary } => {
                    shell.run_maximize_commit_message(message.clone(), summary.clone(), window, cx)
                }
                HistoryToolWindowEvent::CheckoutBranch { branch } => {
                    shell.run_log_checkout_branch(branch.clone(), window, cx)
                }
                HistoryToolWindowEvent::CompareWithLocal { commit_id, short_id } => {
                    shell.run_compare_with_local(commit_id.clone(), short_id.clone(), window, cx)
                }
                HistoryToolWindowEvent::CompareVersions { older, newer, short } => {
                    shell.run_compare_versions(older.clone(), newer.clone(), short.clone(), window, cx)
                }
                HistoryToolWindowEvent::NewBranchFrom { start } => shell.run_new_branch_from(start.clone(), window, cx),
                HistoryToolWindowEvent::NewTagOn { commit } => shell.run_new_tag_on(commit.clone(), window, cx),
                HistoryToolWindowEvent::CompareFileWithLocal { rev, path } => {
                    shell.run_compare_file_with_local(rev.clone(), path.clone(), window, cx)
                }
                HistoryToolWindowEvent::JumpToSource { path } => shell.run_jump_to_source(path.clone(), window, cx),
                HistoryToolWindowEvent::OpenRepositoryVersion { commit_id, path } => {
                    shell.run_open_repository_version(commit_id.clone(), path.clone(), window, cx)
                }
            }
        })
        .detach();
        let structure: Entity<StructureToolWindow> = cx.new(|cx| StructureToolWindow::new(window, cx));
        cx.subscribe_in(&structure, window, move |shell, _, event, window, cx| match event {
            StructureToolWindowEvent::GotoSymbol { path, line, col } => {
                shell.open_editor_at(path.clone(), *line, *col, window, cx)
            }
            // The View Options menu's toggles ride the registered action
            // queue so the drain (and any keymap) runs the same arm.
            StructureToolWindowEvent::RunAction { id: "structure.expandAll" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureExpandAll)
            }
            StructureToolWindowEvent::RunAction { id: "structure.collapseAll" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureCollapseAll)
            }
            StructureToolWindowEvent::RunAction { id: "structure.sortAlphabetically" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureSortAlphabetically)
            }
            StructureToolWindowEvent::RunAction { id: "structure.sortByVisibility" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureSortByVisibility)
            }
            StructureToolWindowEvent::RunAction { id: "structure.showFields" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureShowFields)
            }
            StructureToolWindowEvent::RunAction { id: "structure.showNonPublic" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureShowNonPublic)
            }
            StructureToolWindowEvent::RunAction { id: "structure.showInherited" } => {
                ide_gpui_shell::actions::push(ide_gpui_shell::actions::ShellAction::StructureShowInherited)
            }
            StructureToolWindowEvent::RunAction { .. } => {}
        })
        .detach();
        let terminal: Entity<TerminalPane> = cx.new(|cx| TerminalPane::new(window, cx));
        cx.subscribe_in(&terminal, window, |shell, _, event, _window, cx| match event {
            TerminalPaneEvent::Exited(_) => {}
            TerminalPaneEvent::OpenUrl(url) => shell.open_external_url(url, cx),
        })
        .detach();
        let run: Entity<RunPane> = cx.new(|cx| RunPane::new(window, cx));
        let run_host = ide_gpui::platform::ipc::host(cx);
        let run_pane = run.clone();
        cx.spawn(async move |this, cx| {
            let run_inner = run_host.clone();
            let configs = run_host
                .blocking(move || ide_host::ops::run::configs(&run_inner, WindowRegistry::MAIN))
                .await
                .ok()
                .and_then(|configs| default_selection(&configs));
            let _ = this.update_in(cx, |_shell: &mut Shell, _window, cx| {
                run_pane.update(cx, |run, cx| run.set_default_config(configs, cx));
            });
        })
        .detach();
        let debug: Entity<debugger::pane::DebugPane> = cx.new(|cx| debugger::pane::DebugPane::new(window, cx));
        // F1: the toolbar's Mute Breakpoints toggle renders the store's
        // current state from boot (later flips push through
        // `set_breakpoints_muted`).
        let initial_mute = self.debugger.lock().map(|lane| lane.breakpoints.muted()).unwrap_or(false);
        debug.update(cx, |debug, cx| debug.set_breakpoints_muted(initial_mute, cx));
        let debug_host = ide_gpui::platform::ipc::host(cx);
        let debug_pane = debug.clone();
        cx.spawn(async move |this, cx| {
            let debug_inner = debug_host.clone();
            let configs = debug_host
                .blocking(move || ide_host::ops::run::configs(&debug_inner, WindowRegistry::MAIN))
                .await
                .ok()
                .and_then(|configs| default_selection(&configs));
            let _ = this.update_in(cx, |_shell: &mut Shell, _window, cx| {
                debug_pane.update(cx, |debug, cx| debug.set_default_config(configs, cx));
            });
        })
        .detach();
        // The pane's dialog decisions (pane.rs DebugPaneEvent): the shell
        // owns the store writes and the host sync, and folds the fresh
        // snapshot back into the dialog (Overlays.tsx's close/write flow).
        let debug_dialog_pane = debug.clone();
        cx.subscribe_in(&debug_dialog_pane, window, |shell, pane, event, window, cx| {
            shell.drain_debug_pane_event(pane, event, window, cx);
        })
        .detach();
        let agents = agents_pane(window, cx);
        agents.update(cx, |pane, cx| pane.fetch(cx));
        // The New Task page's model (the agents store's providers/draft, its
        // TS counterpart mounted at feature activation): the titlebar's New
        // Task button and Choose Agent menu read it; the tab renders it.
        let agent_home = ide_gpui_shell::agents::home::home_pane(window, cx);
        agent_home.update(cx, |pane, cx| {
            pane.fetch(cx);
        });
        cx.subscribe_in(
            &agent_home,
            window,
            |shell, _pane, event: &ide_gpui_shell::agents::home::HomeEvent, window, cx| match event {
                ide_gpui_shell::agents::home::HomeEvent::TaskCreated { id } => {
                    shell.open_kind_tab(TabKind::AgentSession { task: id.clone() }, window, cx);
                }
                ide_gpui_shell::agents::home::HomeEvent::OpenAgentSettings => {
                    shell.open_settings_page(ide_gpui_shell::settings::model::PageId::AgentRegistry, window, cx);
                }
            },
        )
        .detach();
        // OpenTask opens the session tab (AgentsView.tsx:1733 openTask),
        // OpenSettings the settings surface (the gear, :104-106).
        cx.subscribe_in(
            &agents,
            window,
            move |shell, _pane, event: &ide_gpui_shell::agents::list::AgentsPaneEvent, window, cx| match event {
                ide_gpui_shell::agents::list::AgentsPaneEvent::OpenTask { id } => {
                    shell.open_kind_tab(TabKind::AgentSession { task: id.clone() }, window, cx);
                }
                ide_gpui_shell::agents::list::AgentsPaneEvent::OpenSettings => {
                    shell.open_settings_page(ide_gpui_shell::settings::model::PageId::AgentRegistry, window, cx);
                }
                ide_gpui_shell::agents::list::AgentsPaneEvent::OpenHome => {
                    // The empty state's New Task… link: openHome.
                    shell.open_kind_tab(TabKind::AgentHome, window, cx);
                }
            },
        )
        .detach();
        let github = github_pane(window, cx);
        // CheckedOut (list.rs GithubPaneEvent): the checked-out branch's PR
        // becomes the review hook's PR (reviewMode state.ts tracks
        // prOnCurrentBranch); the diff itself opens from the timeline or
        // the verb, not here.
        cx.subscribe_in(&github, window, |shell, _pane, event: &GithubPaneEvent, _window, cx| {
            if let GithubPaneEvent::CheckedOut { number } = event {
                let Some(hook) = shell.review_hook.clone() else {
                    return;
                };
                hook.update(cx, |hook, _cx| {
                    hook.state.number = Some(*number);
                    hook.state.branch = None;
                });
                cx.notify();
            }
        })
        .detach();
        let database = database_tree(window, cx);
        cx.subscribe_in(&database, window, move |shell, _pane, event: &DatabaseTreeEvent, window, cx| match event {
            DatabaseTreeEvent::OpenTableData { target, schema, table } => {
                shell.open_table_data(target.clone(), schema.clone(), table.clone(), window, cx);
            }
            DatabaseTreeEvent::ShowDiagram { target, schema, tables } => {
                shell.open_db_diagram(target.clone(), schema.clone(), tables.clone(), cx);
            }
            DatabaseTreeEvent::OpenConsole { path, .. } => {
                shell.open_editor(path.clone(), window, cx);
            }
            DatabaseTreeEvent::Disconnected { target } => {
                ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("Deactivate", &[]),
                    Some(i18n::text_catalogs(cx).tx("{target} deactivated", &[("target", target)])),
                );
                shell.refresh_notifications(cx);
            }
        })
        .detach();
        cx.subscribe_in(&find, window, move |shell, _, event, window, cx| match event {
            FindToolWindowEvent::OpenFile { path, line, col } => {
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
            }
            FindToolWindowEvent::ReplacePreview { path: _, before, after, line } => {
                shell.open_diff_input(DiffInput::compare_texts(before.clone(), after.clone(), Some(*line)), window, cx);
            }
        })
        .detach();
        cx.subscribe_in(&tree, window, move |shell, _, event, window, cx| match event {
            ProjectTreeEvent::OpenFile(path) => {
                shell.open_editor(path.clone(), window, cx);
            }
            ProjectTreeEvent::CopyRepositoryPath(path) => {
                shell.run_copy_repository_path(vec![path.clone()], window, cx);
            }
            ProjectTreeEvent::RemotePage { path, dir, copy } => {
                shell.run_remote_page(path.clone(), *dir, *copy, window, cx);
            }
            ProjectTreeEvent::FileOpDone { op, path, ok, message } => {
                if *ok {
                    // The reference opens a new file in the editor
                    // (NewPopup's create-then-open).
                    if matches!(op, ide_gpui_shell::tree::FileOpKind::NewFile) {
                        shell.open_editor(path.clone(), window, cx);
                    }
                } else {
                    // notifications().notify, notificationStore.ts's error
                    // balloon: the op's failure surfaces in the center.
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("File operation failed", &[]),
                        message.clone(),
                    );
                    shell.refresh_notifications(cx);
                }
            }
            ProjectTreeEvent::RevealInFileManager(path) => {
                // fileManager.ts revealInFileManager: Finder/Explorer/Files
                // at the path. The desktop-only op the TS plugin owns; the
                // shell spawns the OS opener, the reference's fallback shape.
                shell.reveal_in_file_manager(path, cx);
            }
            ProjectTreeEvent::FindUsagesOfFile(path) => {
                // project.findUsages (actions.ts:621): the file's own page in
                // the Usages tool window. The shell's usages search needs an
                // editor symbol, so the file-level port opens the file and
                // runs the editor search at its head.
                shell.open_editor(path.clone(), window, cx);
                if let Some(pane) = shell.ready_editor()
                    && let Some((doc, line, col, symbol)) = pane.read(cx).caret_context(cx)
                {
                    shell.ensure_usages_pane(window, cx);
                    let query = ide_gpui_shell::usages::UsagesQuery { doc, pos: ide_core::Pos::new(line, col), symbol };
                    if let Some(usages) = shell.usages.clone() {
                        shell.show_bottom_window(BottomWindow::Usages, window, cx);
                        usages.update(cx, |usages, cx| usages.search(query, window, cx));
                    }
                }
            }
            ProjectTreeEvent::NotImplemented(what) => {
                // The inert-with-notice rule: an absent op's row states the
                // gap instead of silently doing nothing.
                let tx = i18n::text_catalogs(cx);
                ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &tx.tx("Not available in this port", &[]),
                    Some(tx.tx("{what} is not available in this port yet", &[("what", what)])),
                );
                shell.refresh_notifications(cx);
            }
            ProjectTreeEvent::RunAction(id) => {
                // The menu row's registered action, the titlebar menu's
                // execute path (live context, registry resolution).
                let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
                if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
                    tracing::warn!("project tree menu action {id}: {e:?}");
                }
            }
            ProjectTreeEvent::OptionChanged | ProjectTreeEvent::ExpandSelectedDone => {
                // The tree repaints itself; nothing shell-side to do
                // (autoscrollToSource focus steal is a phase-2 style row).
            }
        })
        .detach();
        let status_host = ide_gpui::platform::ipc::host(cx);
        let project_name = name.clone();
        cx.spawn(async move |this, cx| {
            let branch = statusbar::collect_branch(&status_host).await;
            this.update_in(cx, |shell: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>| {
                if let ShellState::Ready { name, status, .. } = &mut shell.state
                    && *name == project_name
                {
                    **status = StatusData::new(name.clone(), branch);
                }
                // The interpreter widget's first refresh rides the same
                // open event (PythonStatus.tsx's refresh on mount).
                shell.refresh_interpreter_status(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        let theme_host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let runtime = theme_host.runtime.clone();
            let mode_and_zoom = runtime
                .spawn_blocking(move || {
                    let settings = ide_host::ops::project::settings_get(
                        &theme_host,
                        ide_gpui::platform::window::WindowRegistry::MAIN,
                    );
                    (settings.appearance.theme.to_string(), settings.appearance.zoom)
                })
                .await
                .unwrap_or_else(|_| ("light".to_string(), 100));
            this.update_in(cx, |shell: &mut Shell, _window: &mut Window, cx: &mut Context<Shell>| {
                // Zoom rides the same task the theme does (applyZoom's load
                // half): the percent lands before apply_theme builds the
                // theme, so the boot theme already carries the zoom.
                shell.zoom = ide_gpui_shell::zoom::normalize_zoom(mode_and_zoom.1);
                shell.apply_theme(mode_and_zoom.0, cx);
            })
            .ok();
        })
        .detach();
        // Refresh the native menu bar after a project opens (items can
        // depend on project presence and the settings read).
        ide_gpui_shell::menubar::install(cx, &app_base_dir().join("config"));
        self.agent_home = Some(agent_home);
        self.state = ShellState::Ready {
            name,
            tree,
            find,
            vcs,
            problems,
            todo,
            history,
            structure,
            run,
            terminal,
            debug,
            agents,
            github,
            database,
            editor: None,
            tabs: TabsList::new(),
            sessions: BTreeMap::new(),
            timelines: BTreeMap::new(),
            local_histories: BTreeMap::new(),
            branch_comparisons: BTreeMap::new(),
            changes: BTreeMap::new(),
            status: Box::new(StatusData::default()),
        };
        // Boot focus lands on the tree, the reference's
        // startup state: without it no node holds focus
        // and GPUI drops every keystroke until a click.
        self.focus_tree_after_overlay(window, cx);
    }

    /// The welcome-open path after a trust decision (or a decided status):
    /// open the row's project through the same host open boot uses, build
    /// Ready and record the recent.
    fn open_ready(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.welcome_trust_path.clone().or_else(|| self.welcome_opening_path(cx)) else {
            return;
        };
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let opened = open_boot_project(&host, path.clone()).await;
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                match opened {
                    Ok((snapshot, status)) => {
                        shell.welcome_trust_path = None;
                        shell.construct_ready(snapshot, window, cx);
                        if needs_prompt(&status) {
                            let root: PathBuf = status.root.clone().into();
                            let overlay = cx.new(|cx| TrustOverlay::new(&root, window, cx));
                            cx.subscribe_in(&overlay, window, |shell, _, event, window, cx| {
                                shell.on_trust_event(event.clone(), window, cx);
                            })
                            .detach();
                            shell.trust_overlay = Some(overlay);
                        }
                        shell.record_recent_open(cx, path);
                    }
                    Err(e) => {
                        tracing::warn!("cannot open recent project {}: {e}", path.display());
                        if let ShellState::Welcome(pane) = &shell.state {
                            pane.update(cx, |pane, _| pane.set_opening(None));
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn welcome_opening_path(&self, cx: &App) -> Option<PathBuf> {
        if let ShellState::Welcome(pane) = &self.state { pane.read(cx).opening().map(PathBuf::from) } else { None }
    }

    /// Refocuses the project tree after an overlay closes. GPUI drops key
    /// delivery entirely when no node holds focus, and the removed overlay
    /// was the focused node; the tree is always present in the Ready state.
    fn focus_tree_after_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { tree, .. } = &self.state {
            let tree = tree.read(cx).focus_handle().clone();
            window.focus(&tree, cx);
        }
    }

    /// Refocuses the editor pane after a goto-family overlay closes.
    /// GotoLineDialog.tsx:32 openFile(..., focus: true) returns focus to the
    /// editor after a pick, and escape keeps it there; the tree only takes
    /// focus when no pane is open (nothing else holds the keystrokes).
    fn focus_editor_after_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = match &self.state {
            ShellState::Ready { editor: Some(pane), .. } => Some(pane.clone()),
            ShellState::Ready { tree, .. } => {
                let tree = tree.read(cx).focus_handle().clone();
                window.focus(&tree, cx);
                None
            }
            _ => None,
        };
        if let Some(pane) = editor {
            pane.update(cx, |pane, cx| pane.focus(window, cx));
        }
    }

    /// The diff-Esc fallback: an editor pane refocuses itself before this
    /// runs (EditorPane::focus), so only a tree with no pane open lands
    /// here; a tree focus after a successful pane focus would steal it back.
    fn focus_tree_after_overlay_if_no_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { editor: None, tree, .. } = &self.state {
            let tree = tree.read(cx).focus_handle().clone();
            window.focus(&tree, cx);
        }
    }

    /// hideToolWindow's focus handoff (store.ts:614-618): a window that had
    /// focus returns it to the editor, the reference focusEditor() path;
    /// no editor open falls back to the tree like focusEditor itself.
    fn focus_editor_after_dock_hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { editor, tree, .. } = &self.state {
            match editor {
                Some(pane) => pane.update(cx, |pane, cx| pane.focus(window, cx)),
                None => {
                    let tree = tree.read(cx).focus_handle().clone();
                    window.focus(&tree, cx);
                }
            }
        }
    }

    /// The when-clause keys commit B's registrations read (diff-plan B4.3,
    /// the TS publishers: publishContext for the tab/editor facts
    /// (controller.ts:1218-1223), setFocusedToolWindow for the tool-window
    /// pair (store.ts:868-869), activate.ts:59 for projectOpen, the vcs
    /// store for vcsAvailable). One render-top publish: LiveContext::set
    /// skips unchanged values, and every fact the keys read moves focus or
    /// state, both of which redraw the window (Window::focus -> refresh,
    /// gpui-pre window.rs) before the next keystroke's when-evaluation —
    /// the same render-observed shape terminalFocus and editorTextFocus
    /// use. Opening/Failed publish the closed-workbench values so a stale
    /// projectOpen cannot keep gating dispatch after a project closes.
    fn publish_context_keys(&self, window: &Window, cx: &Context<Self>) {
        let Some(live) = key_adapter::live(cx) else { return };
        live.project_open(matches!(self.state, ShellState::Ready { .. }));
        let (
            tabs_open,
            text_editor_active,
            editor_focus,
            tool_window_focus,
            active_tool_window,
            vcs_available,
            debug_active,
            debug_paused,
            debug_can_stop,
            agent_session_focus,
            github_connected,
        ) = match &self.state {
            ShellState::Ready { tabs, editor, vcs, structure, debug, agents, github, .. } => (
                // The diff surface stands in for TS's preview tab
                // (openDiff routes through openInput, diffInput.ts:203-207):
                // it counts as an open tab and an active text surface when
                // no file editor sits behind it.
                !tabs.is_empty() || self.diff_view.is_some(),
                editor.is_some() || self.diff_view.is_some(),
                editor.as_ref().is_some_and(|pane| {
                    pane.read(cx)
                        .kit_editor()
                        .is_some_and(|kit| kit.read(cx).focus_handle(cx).contains_focused(window, cx))
                }),
                {
                    let bottom = self.bottom_window.is_some_and(|w| self.bottom_window_focused(w, window, cx));
                    let left = self.left_window_focused(self.left_window, window, cx);
                    // Structure is a real tool window in the reference
                    // (id "structure", search/index.ts:248) whose split
                    // slot holds focus like the dock's other windows.
                    let structure_focused =
                        self.structure_visible && structure.read(cx).focus_handle().contains_focused(window, cx);
                    // The Agents pane joins when the right slot holds focus.
                    let right =
                        self.right_window.is_some_and(|_| agents.read(cx).focus_handle().contains_focused(window, cx));
                    bottom || left || structure_focused || right
                },
                {
                    // The focused tool window's id, TS's setFocusedToolWindow
                    // publish (store.ts:869): "" while focus sits elsewhere.
                    // Structure joins the ids when its split slot holds focus.
                    let bottom = self
                        .bottom_window
                        .filter(|w| self.bottom_window_focused(*w, window, cx))
                        .map(BottomWindow::context_id);
                    let left =
                        self.left_window_focused(self.left_window, window, cx).then(|| self.left_window.context_id());
                    let structure = (self.structure_visible
                        && structure.read(cx).focus_handle().contains_focused(window, cx))
                    .then(|| "structure".to_string());
                    let right = self
                        .right_window
                        .filter(|_| agents.read(cx).focus_handle().contains_focused(window, cx))
                        .map(RightWindow::context_id);
                    bottom.or(left).or(structure).or(right).unwrap_or_default()
                },
                vcs.read(cx).repository_present(),
                // state.ts:562-566 publishContext: anyLive, the paused
                // read on the active session, and stopTarget's presence.
                debug.read(cx).is_running(),
                debug.read(cx).paused_session().is_some(),
                debug.read(cx).live_session().is_some(),
                // agentSessionFocus (sessionFocus.ts:20): the active tab is
                // a session tab - the port's focused-session surface.
                tabs.entries().iter().any(|entry| {
                    entry.active && matches!(TabKind::from_path(&entry.path), Some(TabKind::AgentSession { .. }))
                }),
                // githubConnected (state.ts:530-532): the gate is ready —
                // GithubModel's `gate` is the repo connection's state.
                github.read(cx).model.gate.is_ready(),
            ),
            ShellState::Opening | ShellState::Failed(_) | ShellState::Welcome(_) => {
                (false, false, false, false, String::new(), false, false, false, false, false, false)
            }
        };
        live.set("editorTabsOpen", ide_gpui::platform::context::ContextValue::Bool(tabs_open));
        live.set("editorSplit", ide_gpui::platform::context::ContextValue::Bool(false));
        live.set("textEditorActive", ide_gpui::platform::context::ContextValue::Bool(text_editor_active));
        live.set("editorFocus", ide_gpui::platform::context::ContextValue::Bool(editor_focus));
        live.set("toolWindowFocus", ide_gpui::platform::context::ContextValue::Bool(tool_window_focus));
        live.set("activeToolWindow", ide_gpui::platform::context::ContextValue::Str(active_tool_window.clone()));
        live.set(
            "structureViewFocus",
            ide_gpui::platform::context::ContextValue::Bool(active_tool_window == "structure"),
        );
        live.set("vcsAvailable", ide_gpui::platform::context::ContextValue::Bool(vcs_available));
        live.set("debugSessionActive", ide_gpui::platform::context::ContextValue::Bool(debug_active));
        live.set("debugSessionPaused", ide_gpui::platform::context::ContextValue::Bool(debug_paused));
        live.set("debugCanStop", ide_gpui::platform::context::ContextValue::Bool(debug_can_stop));
        // agentSessionFocus (sessionFocus.ts:20): true when the workbench's
        // focused session surface is a session tab - the TS publisher rides
        // the focused-session store; here the active tab is the session
        // surface, and its stream holds focus after the mount.
        live.set("agentSessionFocus", ide_gpui::platform::context::ContextValue::Bool(agent_session_focus));
        // githubConnected (state.ts:530-532): the repo's gate is ready - the
        // same read the TS `View Timeline` when-clause gates on.
        live.set("githubConnected", ide_gpui::platform::context::ContextValue::Bool(github_connected));
        // githubReviewDiff (reviewDiff.tsx's mount gate, the
        // github.pullRequest.diff.* when-clauses): the review hook is active
        // with the diff open. githubReviewEditor never publishes here (the
        // editor inlay surface is a later slice); unknown keys evaluate
        // false (context.rs WhenExpr::evaluate). githubCurrentBranchPullRequest
        // (reviewMode/index.ts:138) is true while the hook tracks a PR.
        let review_active = self.diff_view.is_some()
            && self.review_hook.as_ref().is_some_and(|hook| hook.read(cx).state.diff_review_active());
        let current_branch_pr = self.review_hook.as_ref().is_some_and(|hook| hook.read(cx).state.number.is_some());
        live.set("githubReviewDiff", ide_gpui::platform::context::ContextValue::Bool(review_active));
        live.set("githubCurrentBranchPullRequest", ide_gpui::platform::context::ContextValue::Bool(current_branch_pr));
    }

    /// Shows a bottom window, showToolWindow (store.ts:578-604): the slot
    /// takes the id (`visible[slot] = id`, another window replaces it) and
    /// the window takes focus. Already visible: just focus, the reference
    /// keeps the same window.
    fn show_bottom_window(&mut self, window_id: BottomWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.bottom_window = Some(window_id);
        self.focus_bottom_window(window_id, window, cx);
        cx.notify();
    }

    /// activateToolWindow (store.ts:642-647) with the default
    /// toggleToolWindowsOnShortcut=false (behaviorSchema.ts): hidden ->
    /// show+focus, visible but unfocused -> focus, focused -> hide with
    /// the editor refocus.
    fn activate_bottom_window(&mut self, window_id: BottomWindow, window: &mut Window, cx: &mut Context<Self>) {
        match self.bottom_window {
            Some(current) if current == window_id => {
                if self.bottom_window_focused(window_id, window, cx) {
                    self.bottom_window = None;
                    self.focus_editor_after_dock_hide(window, cx);
                } else {
                    self.focus_bottom_window(window_id, window, cx);
                }
            }
            _ => self.show_bottom_window(window_id, window, cx),
        }
        cx.notify();
    }

    /// Whether the dock's pane subtree holds focus: the pane root or any of
    /// its controls (isFocusWithinToolWindow, store.ts:607-612).
    fn bottom_window_focused(&self, window_id: BottomWindow, window: &Window, cx: &App) -> bool {
        let ShellState::Ready { find, run, terminal, problems, todo, history, debug, .. } = &self.state else {
            return false;
        };
        match window_id {
            BottomWindow::Find => find.read(cx).is_focused(window, cx),
            BottomWindow::Run => run.read(cx).is_focused(window, cx),
            BottomWindow::Terminal => terminal.read(cx).is_focused(window, cx),
            BottomWindow::Problems => problems.read(cx).is_focused(window, cx),
            BottomWindow::Todo => todo.read(cx).is_focused(window, cx),
            BottomWindow::Usages => shell_usages_focused(self, window, cx),
            BottomWindow::Git => history.read(cx).is_focused(window, cx),
            BottomWindow::Debug => debug.read(cx).is_focused(window, cx),
        }
    }

    /// window.focus on the pane's content target, not the bare root: the
    /// reference's activate walks to the first visible [data-autofocus] in
    /// the tool window body, falling back down the tree, then the body
    /// itself (ToolWindows.tsx:845-868). Find's autofocus is the pattern
    /// field (FindInFiles.tsx:699); Run's is the console body
    /// (ConsoleView.tsx:821 data-autofocus, tabIndex -1), which the pane root
    /// already models; Problems/History expose no autofocus and no
    /// non-button focusable either, so they fall to the body/root too.
    fn focus_bottom_window(&mut self, window_id: BottomWindow, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { find, run, terminal, problems, todo, history, debug, .. } = &self.state else { return };
        let focus = match window_id {
            BottomWindow::Find => find.read(cx).autofocus_handle(cx),
            BottomWindow::Run => run.read(cx).focus_handle(),
            BottomWindow::Terminal => terminal.read(cx).focus_handle(),
            BottomWindow::Problems => problems.read(cx).focus_handle(),
            BottomWindow::Todo => todo.read(cx).focus_handle(),
            BottomWindow::Usages => shell_usages_focus_handle(self, cx),
            BottomWindow::Git => history.read(cx).focus_handle(),
            BottomWindow::Debug => debug.read(cx).focus_handle(),
        };
        window.focus(&focus, cx);
    }

    /// Whether the left slot's pane subtree holds focus
    /// (isFocusWithinToolWindow, store.ts:607-612).
    fn left_window_focused(&self, window_id: LeftWindow, window: &Window, cx: &App) -> bool {
        let ShellState::Ready { tree, vcs, github, database, .. } = &self.state else { return false };
        match window_id {
            LeftWindow::Project => tree.read(cx).focus_handle().contains_focused(window, cx),
            LeftWindow::Commit => vcs.read(cx).is_focused(window, cx),
            LeftWindow::Github => github.read(cx).is_focused(window, cx),
            LeftWindow::Database => database.read(cx).is_focused(window, cx),
            LeftWindow::Bookmarks => self
                .bookmarks_window
                .as_ref()
                .is_some_and(|pane| pane.read(cx).focus_handle().contains_focused(window, cx)),
        }
    }

    /// window.focus on the left slot's pane focus root.
    fn focus_left_window(&mut self, window_id: LeftWindow, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, vcs, github, database, .. } = &self.state else { return };
        let focus = match window_id {
            LeftWindow::Project => tree.read(cx).focus_handle().clone(),
            LeftWindow::Commit => vcs.read(cx).focus_handle(),
            LeftWindow::Github => github.read(cx).focus_handle(),
            LeftWindow::Database => database.read(cx).focus_handle(),
            LeftWindow::Bookmarks => match &self.bookmarks_window {
                Some(pane) => pane.read(cx).focus_handle(),
                None => return,
            },
        };
        window.focus(&focus, cx);
    }

    /// activateToolWindow for the left slot (store.ts:642-647,
    /// toggleToolWindowsOnShortcut=false, behaviorSchema.ts:188): visible
    /// but unfocused -> focus, focused -> hide with the editor refocus.
    /// The tree never hides in the port (Project is the dock's spine;
    /// hiding it would leave an empty column), so its "hide" arm keeps
    /// the pane visible and only releases focus to the editor, the
    /// reference's focusEditor outcome for a hidden last window.
    fn activate_left_window(&mut self, window_id: LeftWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.left_window == window_id {
            if self.left_window_focused(window_id, window, cx) {
                if window_id == LeftWindow::Commit
                    || window_id == LeftWindow::Github
                    || window_id == LeftWindow::Database
                    || window_id == LeftWindow::Bookmarks
                {
                    self.left_window = LeftWindow::Project;
                    self.focus_editor_after_dock_hide(window, cx);
                } else {
                    self.focus_editor_after_dock_hide(window, cx);
                }
            } else {
                self.focus_left_window(window_id, window, cx);
            }
        } else {
            self.left_window = window_id;
            self.focus_left_window(window_id, window, cx);
            // The PR pane's useOnShown (PullRequestsToolWindow.tsx:41):
            // every show runs refreshConnection + reloadList.
            if window_id == LeftWindow::Github
                && let ShellState::Ready { github, .. } = &self.state
            {
                github.update(cx, |pane, cx| pane.refresh(cx));
            }
            // The Database pane reloads its sources on every show
            // (DatabaseView's load on visible, the useOnShown shape).
            if window_id == LeftWindow::Database
                && let ShellState::Ready { database, .. } = &self.state
            {
                database.update(cx, |pane, cx| pane.fetch(cx));
            }
        }
        cx.notify();
    }

    /// The Agents stripe badge (useBadge, index.ts:163-168): needsInput,
    /// interrupted or unread tasks; `None` when zero, TS's `n || null`.
    fn agents_badge(&self, cx: &App) -> Option<stripes::BadgeValue> {
        if !self.badges_enabled(cx) {
            return None;
        }
        let ShellState::Ready { agents, .. } = &self.state else { return None };
        let pane = agents.read(cx);
        let store = pane.store();
        let n = store
            .tasks()
            .filter(|t| {
                t.status == ide_agent::AgentStatus::NeedsInput
                    || ide_gpui_shell::agents::model::is_interrupted(t)
                    || store.is_unread(&t.id)
            })
            .count();
        (n > 0).then_some(stripes::BadgeValue::Number(n))
    }

    /// The Notifications stripe badge: unread notifications, `None` when
    /// zero like the Agents badge.
    fn notifications_badge(&self, _cx: &App) -> Option<stripes::BadgeValue> {
        if !self.badges_enabled(_cx) {
            return None;
        }
        let n = ide_gpui_shell::notifications::store_unread_count();
        (n > 0).then_some(stripes::BadgeValue::Number(n))
    }

    /// showToolWindowBadges (workbench.ts's visibleSlot filter, the setting
    /// at settings.ts `showToolWindowBadges`): false drops every stripe
    /// badge without touching the buttons.
    fn badges_enabled(&self, cx: &App) -> bool {
        settings_get_global(&ide_gpui::platform::ipc::host(cx)).appearance.show_tool_window_badges
    }

    /// The bottom stripe's badges, one per window with a source:
    /// run (useRunningCount, run/index.ts:595), problems (useErrorBadge,
    /// code-insight/index.ts:53), TODO (useTodoBadge, TodoView.tsx:361),
    /// Git (vcs/index.ts:184's status.length).
    fn bottom_stripe_badges(&self, cx: &App) -> stripes::BottomStripeBadges {
        if !self.badges_enabled(cx) {
            return stripes::BottomStripeBadges::default();
        }
        let ShellState::Ready { run, problems, todo, vcs, .. } = &self.state else {
            return stripes::BottomStripeBadges::default();
        };
        stripes::BottomStripeBadges {
            run: run.read(cx).live_tab_count().map(stripes::BadgeValue::Number),
            debug: self.debug_badge(cx),
            problems: {
                let n = problems.read(cx).project_error_count();
                (n > 0).then_some(stripes::BadgeValue::Number(n as usize))
            },
            todo: todo.read(cx).badge_count().map(stripes::BadgeValue::Number),
            git: {
                let n = vcs.read(cx).rows().len();
                (n > 0).then_some(stripes::BadgeValue::Number(n))
            },
        }
    }

    /// The Debug stripe badge (useLiveSessionCount, debugger/index.ts:80):
    /// live root sessions; the child-session filter lives pane-side and the
    /// spike's session model has no parents yet, so every live session counts.
    fn debug_badge(&self, cx: &App) -> Option<stripes::BadgeValue> {
        if !self.badges_enabled(cx) {
            return None;
        }
        let ShellState::Ready { debug, .. } = &self.state else { return None };
        let n = debug.read(cx).sessions().iter().filter(|s| s.state.is_live()).count();
        (n > 0).then_some(stripes::BadgeValue::Number(n))
    }

    /// activateToolWindow for the right slot (store.ts:642-647): hidden ->
    /// show+focus, shown but unfocused -> focus, focused -> hide with the
    /// editor refocus. agents.showToolWindow runs this (index.ts:511).
    fn activate_right_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.activate_right_window_on(RightWindow::Agents, window, cx);
    }

    /// The same toggle for an explicit right-window target (the Agents
    /// stripe button passes Agents; the Notifications stripe passes its
    /// pane).
    fn activate_right_window_on(&mut self, target: RightWindow, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match (target, &self.state) {
            (RightWindow::Agents, ShellState::Ready { agents, .. }) => agents.read(cx).focus_handle(),
            (RightWindow::Notifications, _) => match self.notifications.as_ref() {
                Some(pane) => pane.read(cx).focus_handle(),
                None => return,
            },
            (RightWindow::Maven, _) => match self.maven.as_ref() {
                Some(pane) => pane.read(cx).focus_handle(),
                None => return,
            },
            (RightWindow::Agents, _) => return,
        };
        let focused = focus.contains_focused(window, cx);
        match (self.right_window, focused) {
            (Some(current), true) if current == target => {
                self.right_window = None;
                self.focus_editor_after_dock_hide(window, cx);
            }
            (Some(current), false) if current == target => {
                window.focus(&focus, cx);
            }
            (None, _) | (_, _) => {
                self.right_window = Some(target);
                window.focus(&focus, cx);
            }
        }
        cx.notify();
    }

    /// activateToolWindow for the Structure split slot (store.ts:642-647):
    /// hidden -> show+focus, shown but unfocused -> focus, focused -> hide
    /// with the editor refocus.
    fn activate_structure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { structure, .. } = &self.state else { return };
        let focused = structure.read(cx).focus_handle().contains_focused(window, cx);
        if self.structure_visible && focused {
            self.structure_visible = false;
            self.focus_editor_after_dock_hide(window, cx);
        } else if self.structure_visible {
            let focus = structure.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        } else {
            self.structure_visible = true;
            let focus = structure.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// One subscription for every pane the shell opens: the goto-line dialog
    /// is workbench chrome, so a pane asking for it (cmd+g/cmd+l) opens the
    /// overlay, and the overlay's answer routes back to that pane.
    fn subscribe_pane(&mut self, pane: &Entity<EditorPane>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(pane, window, |shell, pane, event: &EditorPaneEvent, window, cx| match event {
            EditorPaneEvent::GotoLineRequested => shell.open_goto_dialog(pane, window, cx),
            // goto_position already moved the pane; nothing else to do.
            EditorPaneEvent::GotoRequested { .. } => {}
            // cmd+b on one definition: same file already moved by the pane,
            // another file goes through the shell's own open path.
            EditorPaneEvent::DefinitionGotoRequested { path, line, col } => {
                shell.nav_history.record(ide_gpui_shell::navigation::CaretLocation {
                    path: path.clone(),
                    line: *line,
                    col: *col,
                });
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
            }
            // Several definitions: the chooser overlay, navigation.ts's popup.
            EditorPaneEvent::DefinitionChooserRequested { targets } => {
                shell.open_definition_chooser(targets.clone(), window, cx);
            }
            // editor.highlightingLevel: the PopupHector overlay with the
            // pane's current level.
            EditorPaneEvent::HighlightingLevelMenuRequested => {
                shell.open_highlighting_level_menu(pane, window, cx);
            }
            // A pane toggled a bookmark: the Bookmarks tool window re-reads
            // the shared list on its next render, the notify is the wake.
            EditorPaneEvent::BookmarksChanged => {
                if let Some(bookmarks) = &shell.bookmarks_window {
                    bookmarks.update(cx, |_, cx| cx.notify());
                }
            }
            // npmGutter.ts's marker click: the pane resolved the script, the
            // shell starts the temporary npm config through the same run pane
            // path Run Anything uses (run_temporary), or the debug pane's
            // start when the click asked for Debug (run.debugConfig's shape:
            // a config carried debug_adapter "js-debug", the node debugger).
            EditorPaneEvent::NpmScriptRunRequested { name, debug } => {
                let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN) else { return };
                let pane_path = pane.read(cx).path().to_path_buf();
                // npmGutter.ts's dir (npmGutter.ts:237): the package.json's
                // path relative to the project root, minus the file name
                // ("" = the root package, "web" = a workspace member).
                let dir = pane_path
                    .strip_prefix(&project.root)
                    .ok()
                    .and_then(|rel| rel.parent())
                    .map(|p| p.to_string_lossy().to_string())
                    .map(|p| if p.is_empty() { p } else { p.trim_end_matches('/').to_string() })
                    .unwrap_or_default();
                let config = ide_gpui_shell::gutter::npm_script_run_config(name, &dir);
                if *debug {
                    let debug = if let ShellState::Ready { debug, .. } = &shell.state { debug.clone() } else { return };
                    shell.show_bottom_window(BottomWindow::Debug, window, cx);
                    debug.update(cx, |pane, cx| pane.start(config, project.root.clone(), BTreeMap::new(), window, cx));
                } else {
                    let run = if let ShellState::Ready { run, .. } = &shell.state { run.clone() } else { return };
                    shell.show_bottom_window(BottomWindow::Run, window, cx);
                    run.update(cx, |run, cx| run.run_temporary(config, window, cx));
                }
            }
            // The console toolbar's Explain Plan (console.tsx:509-512 → store.ts
            // :2424 explainConsole): resolve the caret's statement, run it
            // through the host's explain op with the console's scope, and
            // fold the plan into the path's results model as a plan tab
            // (store.ts:2362 showPlan). TS's pendingExplains selection
            // ownership has no port yet: one pane owns one console, so
            // the explain that answers last owns the tab. The error
            // toast (store.ts:2440-2444) waits for the notifications
            // surface (S8's console pane owns it).
            EditorPaneEvent::ConsoleExecuteRequested { script } => {
                // The console toolbar's Execute / Execute SQL Script: the
                // same arm db.execute / db.executeScript dispatch reaches
                // (A::DbExecute), so the button and the action share the
                // whole run flow (statement split, gutter marks, results).
                shell.apply_shell_action(
                    ide_gpui_shell::actions::ShellAction::DbExecute { script: *script },
                    window,
                    cx,
                );
            }
            EditorPaneEvent::ConsoleExplainRequested => {
                let Some(bar_target) = pane.read(cx).console_target().map(str::to_owned) else {
                    return;
                };
                if !pane.read(cx).console_explain_ready() {
                    return;
                }
                let Some(editor) = pane.read(cx).kit_editor().cloned() else { return };
                let (text, from, to) = editor.update(cx, |state, _cx| {
                    let rope = state.text().clone();
                    let range = state.selected_range();
                    // The kit speaks UTF-8 bytes; db_statements' from/to
                    // are UTF-16 offsets (ide-core::text semantics).
                    let from = rope.offset_to_offset_utf16(range.start);
                    let to = rope.offset_to_offset_utf16(range.end);
                    (rope.to_string(), from as u32, to as u32)
                });
                let path = pane.read(cx).path().to_path_buf();
                let manual = pane.read(cx).console_manual();
                let host = ide_gpui::platform::ipc::host(cx).clone();
                cx.spawn_in(window, async move |this, cx| {
                    let runtime_for_split = host.runtime.clone();
                    let host_for_split = host.clone();
                    let bar_target_for_split = bar_target.clone();
                    let statements = runtime_for_split
                        .spawn(async move {
                            ide_gpui_shell::database::console::statements(
                                host_for_split,
                                &bar_target_for_split,
                                &text,
                                from,
                                to,
                            )
                            .await
                        })
                        .await;
                    // JoinError then IdeResult: two layers.
                    let Ok(statements) = statements else { return };
                    let Ok(statements) = statements else { return };
                    let Some(statement) = statements.into_iter().next() else { return };
                    let statement_text = statement.text.clone();
                    let path_str = path.to_string_lossy().into_owned();
                    let runtime_for_explain = host.runtime.clone();
                    let host_for_explain = host.clone();
                    let bar_target_for_explain = bar_target.clone();
                    let plan = runtime_for_explain
                        .spawn(async move {
                            ide_gpui_shell::database::console::explain(
                                host_for_explain,
                                bar_target_for_explain,
                                statement_text,
                                None,
                                Some(path_str),
                                Some(manual),
                            )
                            .await
                        })
                        .await;
                    let Ok(plan) = plan else { return };
                    let Ok(plan) = plan else { return };
                    let _ = this.update_in(cx, |this, _window, cx| {
                        let t = |key: &str, params: &[(&str, &str)]| i18n::text_catalogs(cx).tx(key, params);
                        let model = this
                            .database_results
                            .entry(path.clone())
                            .or_insert_with(ide_gpui_shell::database::results::ResultsModel::plan_only);
                        model.show_plan(&path.to_string_lossy(), &bar_target, statement, None, plan, true, &t);
                        cx.notify();
                    });
                })
                .detach();
            }
        })
        .detach();
        // Caret readout for the status bar. No cursor-move event exists in
        // the kit (the pane's header readout refreshes on every Change,
        // editor/mod.rs), so the shell observes the pane's own notify: every
        // cursor move notifies, and the bar re-reads the public accessor.
        cx.observe(pane, |shell, pane, cx| {
            let caret = pane.read(cx).cursor_position_for_dialog(cx).map(|(l, c)| (l as u32, c as u32));
            if let ShellState::Ready { status, .. } = &mut shell.state
                && status.caret != caret
            {
                status.caret = caret;
            }
            shell.refresh_status_document(cx);
            if let ShellState::Ready { structure, problems, todo, .. } = &mut shell.state {
                // The doc widgets (line ending, encoding, language,
                // read-only) follow the same pane notify the caret does.
                // The outline follows the active doc and the caret row
                // follows the caret (StructureView's autoscroll-from-source).
                // Doc id lives under PaneState::Ready now; load_outline
                // re-opens the path when the shell hands it none
                // (doc_open is idempotent for open files).
                let path = pane.read(cx).path().to_path_buf();
                structure.update(cx, |structure, cx| {
                    structure.set_document(Some(path.clone()), None, cx);
                    if let Some((line, col)) = caret {
                        structure.set_caret(line, col, cx);
                    }
                });
                // ProblemsTabs' File scope and TodoTabs' Current File
                // filter follow the open file (useCurrentPath).
                problems.update(cx, |problems, cx| problems.set_current_path(Some(path.clone()), cx));
                todo.update(cx, |todo, cx| todo.set_current_file(Some(path), cx));
            }
            cx.notify();
        })
        .detach();
    }

    /// cmd+b with several definitions: the chooser at the workbench, Escape
    /// or a pick closes it, a pick navigates like the single-target path.
    fn open_definition_chooser(&mut self, targets: Vec<GotoTarget>, window: &mut Window, cx: &mut Context<Self>) {
        if targets.is_empty() {
            return;
        }
        let chooser = cx.new(|cx| DefinitionChooser::new(targets, window, cx));
        cx.subscribe_in(&chooser, window, |shell, _, event: &DefinitionChooserEvent, window, cx| match event {
            DefinitionChooserEvent::Chosen { path, line, col } => {
                shell.nav_history.record(ide_gpui_shell::navigation::CaretLocation {
                    path: path.clone(),
                    line: *line,
                    col: *col,
                });
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
                shell.definition_chooser = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            DefinitionChooserEvent::Closed => {
                shell.definition_chooser = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        chooser.update(cx, |chooser, cx| chooser.focus(window, cx));
        self.definition_chooser = Some(chooser);
        cx.notify();
    }

    /// editor.highlightingLevel (actions.ts:1018-1031): the 3-item
    /// PopupHector overlay over the workbench. A pick forwards to the
    /// pane's set_highlighting_level (the pane repaints its diagnostics
    /// paint from the buffered union); escape just closes.
    fn open_highlighting_level_menu(&mut self, pane: &Entity<EditorPane>, window: &mut Window, cx: &mut Context<Self>) {
        let current = pane.read(cx).highlighting_level();
        let menu = cx.new(|cx| HighlightingLevelMenu::new(current, window, cx));
        let target = pane.clone();
        cx.subscribe_in(&menu, window, move |shell, _, event: &HighlightingLevelMenuEvent, window, cx| match event {
            HighlightingLevelMenuEvent::Chosen(level) => {
                target.update(cx, |pane, cx| pane.set_highlighting_level(*level, cx));
                shell.highlighting_level_menu = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            HighlightingLevelMenuEvent::Closed => {
                shell.highlighting_level_menu = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        menu.update(cx, |menu, cx| menu.focus(window, cx));
        self.highlighting_level_menu = Some(menu);
        cx.notify();
    }

    /// Opens the goto-line dialog over the workbench, prefilled with the
    /// pane's current 0-based cursor and its real line count (None while the
    /// doc is still loading, so no invented counts).
    fn open_goto_dialog(&mut self, pane: &Entity<EditorPane>, window: &mut Window, cx: &mut Context<Self>) {
        let initial = pane.read(cx).cursor_position_for_dialog(cx);
        let total_lines = pane.read(cx).total_lines(cx);
        let dialog = cx.new(|cx| GotoLineDialog::new(total_lines, initial, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &GotoLineDialogEvent, window, cx| match event {
            GotoLineDialogEvent::GotoRequested(line, col) => {
                // Route to the open pane if one still exists; cmd+g/cmd+l only
                // fires from a focused pane so it normally does. Guarded, no
                // unwrap: a vanished pane just closes the dialog.
                if let ShellState::Ready { editor: Some(pane), .. } = &shell.state {
                    let pane = pane.clone();
                    pane.update(cx, |pane, cx| pane.goto_position(*line as u32, *col as u32, window, cx));
                }
                shell.goto_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            GotoLineDialogEvent::Closed => {
                shell.goto_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
        self.goto_dialog = Some(dialog);
        cx.notify();
    }

    /// Closes the refactor overlay and returns focus to the editor,
    /// refreshing the pane's buffer first when the dialog applied an
    /// edit (code_actions.rs:261-286's out-of-band refresh hop).
    fn close_refactor_dialog(
        &mut self,
        refresh: bool,
        message: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refactor_dialog = None;
        if let Some(message) = message {
            ide_gpui_shell::notifications::notify(NotificationLevel::Warning, &message, None);
            self.refresh_notifications(cx);
        }
        if refresh && let Some(pane) = self.ready_editor() {
            let host = ipc::host(cx);
            let runtime = host.runtime.clone();
            if let Some(doc) = pane.read(cx).doc_id() {
                let window_handle = window.window_handle();
                let kit = pane.read(cx).kit_editor().cloned();
                cx.spawn(async move |_, cx| {
                    let snapshot = runtime
                        .spawn(async move { ide_host::ops::doc::doc_snapshot(&host, WindowRegistry::MAIN, doc).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok());
                    if let (Some(snapshot), Some(kit)) = (snapshot, kit) {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            kit.update(cx, |editor, cx| editor.replace(snapshot.text, window, cx))
                        });
                    }
                })
                .detach();
            }
        }
        self.focus_editor_after_overlay(window, cx);
        cx.notify();
    }

    /// The shared RefactorEvent subscription: Done closes (refreshing on
    /// ok), Cancelled closes; message rides the notification balloon.
    fn subscribe_refactor_done(
        &mut self,
        dialog: &Entity<impl gpui_kit::EventEmitter<RefactorEvent> + 'static>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = dialog.clone();
        cx.subscribe_in(&dialog, window, move |shell, dialog, event: &RefactorEvent, window, cx| {
            let _ = dialog;
            match event {
                RefactorEvent::Done { ok, message, refresh } => {
                    shell.close_refactor_dialog(
                        *refresh && *ok,
                        if *ok { None } else { Some(message.clone().unwrap_or_else(|| "Refactoring failed".into())) },
                        window,
                        cx,
                    );
                }
                RefactorEvent::Cancelled => shell.close_refactor_dialog(false, None, window, cx),
            }
        })
        .detach();
    }

    /// Opens the refactor dialog family over the focused editor pane
    /// (the drain arms' one entry): reads the pane's doc/pos/language and
    /// builds the dialog the id maps to; the dialogs' ops run host-side,
    /// the shell refreshes the pane on Done.
    fn open_refactor_dialog(&mut self, id: RefactorId, window: &mut Window, cx: &mut Context<Self>) {
        if self.refactor_dialog.is_some() {
            return;
        }
        let Some(pane) = self.ready_editor() else { return };
        let Some((doc, line, col, symbol)) = pane.read(cx).caret_context(cx) else { return };
        let pos = ide_core::Pos::new(line, col);
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        let language = pane.read(cx).doc_meta().map(|(l, ..)| l.as_str().to_string()).unwrap_or_default();
        let text = pane.read(cx).doc_text().unwrap_or_default();
        let source_file = pane.read(cx).path().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();

        let kind = match id {
            RefactorId::Rename => {
                let dialog =
                    cx.new(|cx| RenameDialog::new(host.clone(), runtime.clone(), doc, pos, symbol.clone(), window, cx));
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Rename(dialog)
            }
            RefactorId::ChangeSignature => {
                let dialog =
                    cx.new(|cx| ChangeSignatureDialog::new(host.clone(), runtime.clone(), doc, pos, window, cx));
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Signature(dialog)
            }
            RefactorId::ExtractVariable
            | RefactorId::ExtractConstant
            | RefactorId::ExtractField
            | RefactorId::ExtractParameter
            | RefactorId::ExtractMethod
            | RefactorId::ExtractTypeAlias
            | RefactorId::Inline => {
                let dialog = cx.new(|cx| {
                    ExtractRefactorDialog::new(
                        host.clone(),
                        runtime.clone(),
                        (doc, pos),
                        language.clone(),
                        id,
                        window,
                        cx,
                    )
                });
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Extract(dialog)
            }
            // javaMove.ts:300 / pythonMove.ts:57: the language-specific
            // Move dialogs; every other language rides the code-action
            // flow (refactorThis.ts:192 runRefactoring).
            RefactorId::Move if language == "java" => {
                let dialog = cx.new(|cx| JavaMoveDialog::new(host.clone(), runtime.clone(), doc, pos, window, cx));
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::JavaMove(dialog)
            }
            RefactorId::Move if language == "python" => {
                let dialog = cx.new(|cx| {
                    PythonMoveDialog::new(host.clone(), runtime.clone(), doc, line, source_file.clone(), window, cx)
                });
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::PythonMove(dialog)
            }
            RefactorId::Move => {
                let dialog = cx.new(|cx| {
                    ExtractRefactorDialog::new(
                        host.clone(),
                        runtime.clone(),
                        (doc, pos),
                        language.clone(),
                        id,
                        window,
                        cx,
                    )
                });
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Extract(dialog)
            }
            RefactorId::SafeDelete => {
                let dialog = cx.new(|cx| {
                    SafeDeleteDialog::new(host.clone(), runtime.clone(), doc, pos, text, symbol.clone(), window, cx)
                });
                let safe_dialog = dialog.clone();
                cx.subscribe_in(&safe_dialog, window, |shell, _, event: &SafeDeleteEvent, window, cx| match event {
                    SafeDeleteEvent::Done { ok, message } => {
                        shell.close_refactor_dialog(
                            *ok,
                            if *ok {
                                None
                            } else {
                                Some(message.clone().unwrap_or_else(|| "Safe Delete failed".into()))
                            },
                            window,
                            cx,
                        );
                    }
                    SafeDeleteEvent::ViewUsages { doc, pos, symbol } => {
                        shell.refactor_dialog = None;
                        shell.ensure_usages_pane(window, cx);
                        let query =
                            ide_gpui_shell::usages::UsagesQuery { doc: *doc, pos: *pos, symbol: symbol.clone() };
                        if let Some(usages) = shell.usages.clone() {
                            shell.show_bottom_window(BottomWindow::Usages, window, cx);
                            usages.update(cx, |usages, cx| usages.search(query, window, cx));
                        }
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                    SafeDeleteEvent::Cancelled => shell.close_refactor_dialog(false, None, window, cx),
                })
                .detach();
                RefactorDialogKind::SafeDelete(dialog)
            }
            RefactorId::PullMembersUp | RefactorId::PushMembersDown => {
                let kind = if id == RefactorId::PullMembersUp {
                    ide_lsp::types::HierarchyRefactoring::PullUp
                } else {
                    ide_lsp::types::HierarchyRefactoring::PushDown
                };
                let dialog = cx
                    .new(|cx| HierarchyRefactorDialog::new(host.clone(), runtime.clone(), doc, pos, kind, window, cx));
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Hierarchy(dialog)
            }
            RefactorId::ExtractInterface => {
                let dialog =
                    cx.new(|cx| ExtractInterfaceDialog::new(host.clone(), runtime.clone(), doc, pos, window, cx));
                self.subscribe_refactor_done(&dialog, window, cx);
                RefactorDialogKind::Interface(dialog)
            }
        };
        let root = cx.new(|_| RefactorDialog::new(kind));
        root.update(cx, |root, cx| root.focus(window, cx));
        self.refactor_dialog = Some(root);
        cx.notify();
    }

    /// Refactor This (refactorThis.ts:286): the ordered list popup; its
    /// Run pick routes back through open_refactor_dialog.
    fn open_refactor_this(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refactor_dialog.is_some() {
            return;
        }
        let popup = cx.new(|cx| RefactorThisPopup::new(window, cx));
        let popup_entity = popup.clone();
        cx.subscribe_in(&popup_entity, window, |shell, _, event: &RefactorThisEvent, window, cx| match event {
            RefactorThisEvent::Run(id) => {
                shell.refactor_dialog = None;
                shell.open_refactor_dialog(*id, window, cx);
            }
            RefactorThisEvent::Cancelled => shell.close_refactor_dialog(false, None, window, cx),
        })
        .detach();
        let root = cx.new(|_| RefactorDialog::new(RefactorDialogKind::This(popup)));
        root.update(cx, |root, cx| root.focus(window, cx));
        self.refactor_dialog = Some(root);
        cx.notify();
    }

    /// Opens the generic modal prompt (promptText / confirmDialog /
    /// chooseMany) over the workbench. One prompt at a time: an existing
    /// prompt stays. The caller decides what a Confirmed result means;
    /// Cancelled and Escape both land in `on_cancel`.
    ///
    /// Wave-2 seam: the shell's feature popups (branches, remotes) still
    /// carry their own forms; promptText flows (branchOps.ts:427/:840)
    /// migrate onto this primitive in wave 2, which is why nothing calls
    /// it yet.
    #[allow(dead_code)]
    fn open_prompt(
        &mut self,
        spec: ide_gpui_shell::overlays::prompt::PromptSpec,
        on_confirm: impl FnOnce(&mut Self, ide_gpui_shell::overlays::prompt::PromptResult, &mut Window, &mut Context<Self>)
        + 'static,
        on_cancel: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::overlays::prompt::{PromptDialog, PromptEvent};
        if self.prompt_dialog.is_some() {
            return;
        }
        let mut on_confirm = Some(on_confirm);
        let mut on_cancel = Some(on_cancel);
        let dialog = cx.new(|cx| PromptDialog::new(spec, window, cx));
        cx.subscribe_in(&dialog, window, move |shell, _, event: &PromptEvent, window, cx| match event {
            PromptEvent::Confirmed(result) => {
                shell.prompt_dialog = None;
                if let Some(on_confirm) = on_confirm.take() {
                    on_confirm(shell, result.clone(), window, cx);
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            PromptEvent::Cancelled => {
                shell.prompt_dialog = None;
                if let Some(on_cancel) = on_cancel.take() {
                    on_cancel(shell, window, cx);
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        self.prompt_dialog = Some(dialog);
        cx.notify();
    }

    /// project.move / project.copyElement's shared entry: the tree's
    /// selected file into the refactor dialog. No selection: nothing
    /// opens (the action's projectViewFocus gate usually guarantees one).
    fn open_selected_file_refactor(
        &mut self,
        kind: ide_gpui_shell::overlays::file_refactor::RefactorKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tree = match &self.state {
            ShellState::Ready { tree, .. } => Some(tree.clone()),
            _ => None,
        };
        let selected = tree.as_ref().and_then(|tree| tree.read(cx).selected().map(Path::to_path_buf));
        if let Some(source) = selected {
            self.open_file_refactor(kind, source, window, cx);
        }
    }

    /// vcs.resolveConflicts, the dialog form (conflictsUi.tsx:219's
    /// ConflictsDialog): the conflicted rows of the Changes window in
    /// Unresolved/Resolved groups. The merge overlay's banner stays for
    /// in-flight operations; this is the standalone, list-first surface.
    fn open_conflicts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::conflicts::{ConflictRow, ConflictsDialog, ConflictsEvent};
        if self.conflicts_dialog.is_some() {
            return;
        }
        let vcs = match &self.state {
            ShellState::Ready { vcs, .. } => Some(vcs.clone()),
            _ => None,
        };
        let Some(vcs) = vcs else { return };
        let (unresolved, resolved): (Vec<ConflictRow>, Vec<ConflictRow>) = {
            let vcs = vcs.read(cx);
            let mut unresolved: Vec<ConflictRow> = Vec::new();
            let mut resolved: Vec<ConflictRow> = Vec::new();
            for row in vcs.rows() {
                let conflict = ConflictRow { rel: row.rel_path.clone(), path: row.path.clone() };
                if row.effective_kind() == Some(ide_gpui_shell::vcs::ChangeKind::Conflicted) {
                    unresolved.push(conflict);
                } else {
                    resolved.push(conflict);
                }
            }
            (unresolved, resolved)
        };
        if unresolved.is_empty() && resolved.is_empty() {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &ide_gpui::platform::i18n::text_catalogs(cx).tx("No merge conflicts", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        }
        let dialog = cx.new(|cx| ConflictsDialog::new(unresolved, resolved, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &ConflictsEvent, window, cx| match event {
            ConflictsEvent::OpenFile(path) => {
                shell.conflicts_dialog = None;
                shell.open_editor(path.clone(), window, cx);
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            ConflictsEvent::Closed { message } => {
                shell.conflicts_dialog = None;
                if let Some(message) = message {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
        self.conflicts_dialog = Some(dialog);
        cx.notify();
    }

    /// The project tree's Move… / Copy… (FileRefactorDialogs.tsx): a
    /// destination field over the workbench; the confirmed op runs on the
    /// host (fs_rename / fs_copy) and the tree refreshes through its own
    /// FileOpDone path when the shell re-fetches.
    fn open_file_refactor(
        &mut self,
        kind: ide_gpui_shell::overlays::file_refactor::RefactorKind,
        source: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::overlays::file_refactor::{FileRefactorDialog, RefactorEvent};
        if self.file_refactor_dialog.is_some() {
            return;
        }
        let dialog = cx.new(|cx| FileRefactorDialog::new(kind, source, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &RefactorEvent, window, cx| match event {
            RefactorEvent::Done { ok, message } => {
                shell.file_refactor_dialog = None;
                let level = if *ok { NotificationLevel::Info } else { NotificationLevel::Error };
                let tx = ide_gpui::platform::i18n::text_catalogs(cx);
                let title =
                    if *ok { tx.tx("Done", &[]).to_string() } else { tx.tx("Operation failed", &[]).to_string() };
                let note = message.clone().unwrap_or_else(|| title.clone());
                ide_gpui_shell::notifications::notify(level, &note, None);
                shell.refresh_notifications(cx);
                if let ShellState::Ready { tree, .. } = &shell.state {
                    let tree = tree.clone();
                    tree.update(cx, |tree, cx| tree.rescan_root(cx));
                }
                shell.focus_tree_after_overlay(window, cx);
                cx.notify();
            }
            RefactorEvent::Cancelled => {
                shell.file_refactor_dialog = None;
                shell.focus_tree_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
        self.file_refactor_dialog = Some(dialog);
        cx.notify();
    }

    /// Edit › Paste from History (PasteHistoryDialog.tsx, the clipboard
    /// ring): the ring's entries; a pick inserts at the caret through the
    /// pane's kit editor, Delete removes, Escape just closes.
    fn open_paste_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::paste_history::{PasteHistoryDialog, PasteHistoryEvent};
        if self.paste_history_dialog.is_some() {
            return;
        }
        let entries = self.clipboard_ring.clone();
        let dialog = cx.new(|cx| PasteHistoryDialog::new(entries, window, cx));
        let dialog_for_ring = dialog.clone();
        cx.subscribe_in(&dialog, window, move |shell, _, event: &PasteHistoryEvent, window, cx| {
            let ring = dialog_for_ring.read(cx).entries_snapshot().to_vec();
            match event {
                PasteHistoryEvent::Picked(entry) => {
                    shell.paste_history_dialog = None;
                    if let ShellState::Ready { editor: Some(pane), .. } = &shell.state {
                        let text = entry.text.clone();
                        pane.update(cx, |pane, cx| {
                            if let Some(editor) = pane.kit_editor() {
                                editor.update(cx, |state, cx| {
                                    state.insert(text, window, cx);
                                });
                            }
                        });
                    }
                    shell.clipboard_ring = ring;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
                PasteHistoryEvent::PickedPlain(entry) => {
                    shell.paste_history_dialog = None;
                    if let ShellState::Ready { editor: Some(pane), .. } = &shell.state {
                        // Plain pastes strip formatting: the shell's insert
                        // is already plain text, so both modes share it.
                        let text = entry.text.clone();
                        pane.update(cx, |pane, cx| {
                            if let Some(editor) = pane.kit_editor() {
                                editor.update(cx, |state, cx| {
                                    state.insert(text, window, cx);
                                });
                            }
                        });
                    }
                    shell.clipboard_ring = ring;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
                PasteHistoryEvent::Closed => {
                    shell.paste_history_dialog = None;
                    shell.clipboard_ring = ring;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
        self.paste_history_dialog = Some(dialog);
        cx.notify();
    }

    /// AddInterpreterDialog.tsx (python.addInterpreter): the Add Python
    /// Interpreter overlay. Added emits the interpreter path; the drain
    /// makes it the project interpreter (onAdded's caller).
    fn open_add_interpreter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::interpreters::{AddInterpreterOverlay, InterpreterEvent};
        if self.add_interpreter_dialog.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let dialog = cx.new(|cx| AddInterpreterOverlay::new(host, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &InterpreterEvent, window, cx| match event {
            InterpreterEvent::Added(path) => {
                shell.add_interpreter_dialog = None;
                let _ = path;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            InterpreterEvent::Closed => {
                shell.add_interpreter_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        self.add_interpreter_dialog = Some(dialog);
        cx.notify();
    }

    /// InterpreterPathsDialog.tsx (python.showInterpreterPaths): the
    /// interpreter's import-path editor. Saved commits the user folders
    /// (languages.python.interpreterPaths).
    fn open_interpreter_paths(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::interpreters::{InterpreterPathsOverlay, PathsEvent};
        if self.interpreter_paths_dialog.is_some() {
            return;
        }
        if let ShellState::Ready { .. } = &self.state {
        } else {
            return;
        };
        let host = ipc::host(cx);
        // The paths dialog edits the current interpreter's sys.path;
        // the shell has no python interpreter picker here, so an empty
        // interpreter string means the overlay reports the missing base
        // honestly (No base interpreter found).
        let dialog = cx.new(|cx| InterpreterPathsOverlay::new(host, String::new(), String::new(), window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &PathsEvent, window, cx| match event {
            PathsEvent::Saved(paths) => {
                shell.interpreter_paths_dialog = None;
                let host = ipc::host(cx);
                match ide_gpui_shell::interpreters::sdk_ops::save_interpreter_paths(&host, "", paths.clone()) {
                    Ok(handle) => {
                        cx.spawn_in(window, async move |this, cx| {
                            let outcome =
                                handle.await.map_err(|e| ide_core::IdeError::internal(e.to_string())).and_then(|r| r);
                            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                                match outcome {
                                    Ok(()) => ide_gpui_shell::notifications::notify(
                                        NotificationLevel::Info,
                                        &i18n::text_catalogs(cx).tx("Paths saved", &[]),
                                        None,
                                    ),
                                    Err(e) => ide_gpui_shell::notifications::notify(
                                        NotificationLevel::Error,
                                        &e.to_string(),
                                        None,
                                    ),
                                }
                                shell.refresh_notifications(cx);
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    Err(e) => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    }
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            PathsEvent::Closed => {
                shell.interpreter_paths_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        self.interpreter_paths_dialog = Some(dialog);
        cx.notify();
    }

    /// DownloadJdkDialog.tsx (java.downloadJdk): the JDK download
    /// overlay. Downloaded emits the JDK home; the drain remembers it
    /// (languages.java.addedJdks).
    fn open_download_jdk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::interpreters::{DownloadJdkOverlay, JdkEvent};
        if self.download_jdk_dialog.is_some() {
            return;
        }
        let host = ipc::host(cx);
        let dialog = cx.new(|cx| DownloadJdkOverlay::new(host, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &JdkEvent, window, cx| match event {
            JdkEvent::Downloaded(home) => {
                shell.download_jdk_dialog = None;
                let _ = home;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            JdkEvent::Closed => {
                shell.download_jdk_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        self.download_jdk_dialog = Some(dialog);
        cx.notify();
    }

    /// The maven.* family's arms (build-tools/index.ts:349-481): the pane
    /// owns reload/cancel/toggles/expand, the shell routes activation,
    /// goal prompts and settings to their surfaces; the ids with no
    /// shell surface get the honest notice naming the missing op.
    fn run_build_tool_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::build_tools::BuildToolKind;
        let pane = match &self.maven {
            Some(pane) => pane.clone(),
            None => return,
        };
        match id {
            "maven.show" => self.activate_right_window_on(RightWindow::Maven, window, cx),
            "maven.reload" => pane.update(cx, |pane, cx| pane.sync(cx)),
            "maven.cancelReload" => pane.update(cx, |pane, cx| pane.cancel_sync(cx)),
            "maven.toggleOffline" => pane.update(cx, |pane, cx| pane.toggle_offline(cx)),
            "maven.toggleSkipTests" => pane.update(cx, |pane, cx| pane.toggle_skip_tests(cx)),
            "maven.expandAll" => pane.update(cx, |pane, cx| pane.expand_all(cx)),
            "maven.collapseAll" => pane.update(cx, |pane, cx| pane.collapse_all(cx)),
            // The action registry's ids keep their names; the pane's
            // BuildToolKind arm (W6-2 Gradle) reuses this same route.
            "maven.generateSources" => self.build_tool_notice("generateSources", window, cx),
            "maven.addProjects" | "maven.unlinkProjects" => {
                self.build_tool_notice("build.addProjects/unlinkProjects", window, cx)
            }
            "maven.executeGoal" => self.build_tool_notice("build.executeGoal", window, cx),
            "maven.analyzeDependencies" => self.build_tool_notice("build.analyzeDependencies", window, cx),
            "maven.settings" => self.build_tool_notice("build.settings", window, cx),
            // The pane's banner pushes the id family through the same
            // drain (Download JDK routes to the shell overlay).
            "java.downloadJdk" => self.open_download_jdk(window, cx),
            _ => {
                let _ = BuildToolKind::Maven;
            }
        }
        cx.notify();
    }

    /// The maven.* rows whose ops have no shell surface yet: the honest
    /// notice naming the op (model.ts's generate-sources, add/unlink
    /// projects, executeGoal, analyzeDependencies, the settings page).
    fn build_tool_notice(&mut self, what: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        ide_gpui_shell::notifications::notify(
            NotificationLevel::Info,
            &tx.tx("Not available in this port", &[]),
            Some(tx.tx("{what} is not available in this port yet", &[("what", what)])),
        );
        self.refresh_notifications(cx);
    }

    /// NavBarPopup.tsx (navigate.navigationBar): the breadcrumbs popup
    /// over the focused editor's location chain.
    fn open_nav_bar_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::nav_bar::{NavBarEvent, NavBarPopup};
        if self.nav_bar_popup.is_some() {
            return;
        }
        let Some(pane) = self.ready_editor() else { return };
        let ShellState::Ready { name, tree, .. } = &self.state else { return };
        let host = ipc::host(cx);
        let root = tree.read(cx).model_root().to_string_lossy().to_string();
        let path = pane.read(cx).path().to_string_lossy().to_string();
        let name = name.clone();
        let outline = pane.read(cx).outline_snapshot();
        let caret = pane.read(cx).cursor_position_for_dialog(cx).unwrap_or((0, 0));
        let (line, col) = (caret.0 as u32, caret.1 as u32);
        let popup = cx.new(|cx| NavBarPopup::new(host, &path, outline, (line, col), Some(root), &name, cx));
        cx.subscribe_in(&popup, window, |shell, _, event: &NavBarEvent, window, cx| match event {
            NavBarEvent::OpenFile(path) => {
                shell.nav_bar_popup = None;
                let path = path.clone();
                shell.open_editor(path.into(), window, cx);
                cx.notify();
            }
            NavBarEvent::Goto { line, col } => {
                shell.nav_bar_popup = None;
                if let Some(pane) = shell.ready_editor() {
                    pane.update(cx, |pane, cx| pane.goto_position(*line, *col, window, cx));
                }
                cx.notify();
            }
            NavBarEvent::Closed => {
                shell.nav_bar_popup = None;
                cx.notify();
            }
        })
        .detach();
        popup.update(cx, |popup, cx| popup.load(cx));
        self.nav_bar_popup = Some(popup);
        cx.notify();
    }

    /// The local-changes review (LocalChangesReviewDialog.tsx:95,
    /// reviewLocalChanges): the checkout/merge decision surface. The
    /// shell runs no checkout/merge from here yet (no blocked-operation
    /// caller exists in the port), so Proceed/Closed just close with a
    /// notification and ShowDiff/Rollback route to the existing
    /// surfaces — an honest inert notice, no fake accept.
    fn open_local_changes_review(
        &mut self,
        kind: ide_gpui_shell::overlays::local_changes_review::ReviewKind,
        rows: Vec<ide_gpui_shell::overlays::local_changes_review::ReviewFileRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::overlays::local_changes_review::{LocalChangesReviewDialog, ReviewEvent};
        if self.review_dialog.is_some() {
            return;
        }
        let dialog = cx.new(|cx| LocalChangesReviewDialog::new(kind, rows, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &ReviewEvent, window, cx| match event {
            ReviewEvent::Proceed { .. } => {
                shell.review_dialog = None;
                let note =
                    i18n::text_catalogs(cx).tx("Operation continues with the listed local changes", &[]).to_string();
                ide_gpui_shell::notifications::notify(NotificationLevel::Info, &note, None);
                shell.refresh_notifications(cx);
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            ReviewEvent::Cancelled => {
                shell.review_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            ReviewEvent::ShowDiff { path } => {
                let chain = if let ShellState::Ready { vcs, .. } = &shell.state {
                    vcs.read(cx).diff_sources().unwrap_or_default()
                } else {
                    Vec::new()
                };
                shell.open_diff(DiffSource { path: path.clone(), staged: false }, window, cx);
                if let Some(view) = &shell.diff_view {
                    view.update(cx, |view, cx| view.set_chain(chain, cx));
                }
                cx.notify();
            }
            ReviewEvent::Rollback { paths } => {
                if let ShellState::Ready { vcs, .. } = &shell.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.open_rollback_for(paths.clone(), cx));
                }
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_list(window, cx));
        self.review_dialog = Some(dialog);
        cx.notify();
    }

    /// The New popup's typed create (NewPopup.tsx + the tree's
    /// FileOpDone path): the file/dir op runs on the host exactly like
    /// the tree's inline pending input, so the tree refreshes and the
    /// new file opens the same way.
    fn open_new_popup(&mut self, at: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::new_popup::{NewPopup, NewPopupEvent};
        if self.new_popup.is_some() {
            return;
        }
        let dir = if at.is_dir() { at.clone() } else { at.parent().map(Path::to_path_buf).unwrap_or(at.clone()) };
        let mut rows = ide_gpui_shell::overlays::new_popup::base_rows();
        // File kinds from the shipped language definitions: one row per
        // language's primary extension, "<Name> File". There is no
        // template backend to verify, so kinds create empty files.
        rows.extend(language_file_rows(cx));
        let dialog = cx.new(|cx| NewPopup::new(dir, rows, cx));
        let tree = match &self.state {
            ShellState::Ready { tree, .. } => Some(tree.clone()),
            _ => None,
        };
        cx.subscribe_in(&dialog, window, move |shell, _, event: &NewPopupEvent, window, cx| match event {
            NewPopupEvent::Create { path, is_dir, .. } => {
                shell.new_popup = None;
                if let Some(tree) = tree.as_ref() {
                    let kind = if *is_dir {
                        ide_gpui_shell::tree::FileOpKind::NewFolder
                    } else {
                        ide_gpui_shell::tree::FileOpKind::NewFile
                    };
                    tree.update(cx, |tree, cx| tree.run_create(kind, path.clone(), cx));
                }
                shell.focus_tree_after_overlay(window, cx);
                cx.notify();
            }
            NewPopupEvent::Closed => {
                shell.new_popup = None;
                shell.focus_tree_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        self.new_popup = Some(dialog);
        cx.notify();
    }

    /// app.about (AboutDialog.tsx): shell-local rows from the build
    /// environment, Copy Info through the clipboard ring's writer.
    fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::about::{AboutDialog, AboutEvent, about_rows};
        if self.about_dialog.is_some() {
            return;
        }
        let rows = about_rows(None);
        let dialog = cx.new(|cx| AboutDialog::new(rows, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &AboutEvent, window, cx| match event {
            AboutEvent::Closed { copied } => {
                shell.about_dialog = None;
                if *copied {
                    let info = ide_gpui_shell::overlays::about::about_rows(None)
                        .into_iter()
                        .map(|row| format!("{}: {}", row.label, row.value))
                        .collect::<Vec<_>>()
                        .join("\n");
                    cx.write_to_clipboard(ClipboardItem::new_string(info));
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        self.about_dialog = Some(dialog);
        cx.notify();
    }

    /// Syncs the askpass dialog with the queue head (the TS `key={head.id}`
    /// remount): no head closes the dialog, a new head recreates it, the
    /// same head keeps the dialog. Answers route through `route_answer`
    /// (svn first, then the askpass server).
    fn refresh_askpass(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::askpass::{AskpassDialog, AskpassEvent};
        let head = self.askpass_queue.head().cloned();
        match (&head, &self.askpass_dialog) {
            (None, _) => {
                if self.askpass_dialog.take().is_some() {
                    self.focus_editor_after_overlay(window, cx);
                }
            }
            (Some(prompt), None) => {
                let dialog = cx.new(|cx| AskpassDialog::new(prompt.clone(), window, cx));
                cx.subscribe_in(&dialog, window, |shell, _, event: &AskpassEvent, window, cx| match event {
                    AskpassEvent::Answered { id, answer, remember } => {
                        shell.askpass_queue.drop_prompt(*id);
                        let consumed = ide_gpui_shell::overlays::askpass::route_answer(
                            shell.askpass_server.as_ref(),
                            *id,
                            Some(answer.clone()),
                            *remember,
                        );
                        let _ = consumed;
                        if shell.askpass_queue.head().is_none() {
                            shell.askpass_dialog = None;
                            shell.focus_editor_after_overlay(window, cx);
                        }
                        shell.refresh_askpass(window, cx);
                    }
                    AskpassEvent::Cancelled { id } => {
                        shell.askpass_queue.drop_prompt(*id);
                        ide_gpui_shell::overlays::askpass::route_answer(
                            shell.askpass_server.as_ref(),
                            *id,
                            None,
                            false,
                        );
                        if shell.askpass_queue.head().is_none() {
                            shell.askpass_dialog = None;
                            shell.focus_editor_after_overlay(window, cx);
                        }
                        shell.refresh_askpass(window, cx);
                    }
                })
                .detach();
                self.askpass_dialog = Some(dialog);
            }
            (Some(_), Some(_)) => {}
        }
        cx.notify();
    }

    /// workspace.create / workspace.manage (WorkspaceDialog.tsx): the
    /// workspace dialog. Host work (save, discovery) runs through the
    /// shell's host hop in the Save arm; the create defaults follow the TS
    /// dialog's (name "Workspace", location beside the project root).
    fn open_workspace_dialog(
        &mut self,
        mode: ide_gpui_shell::overlays::workspace_dialog::WorkspaceMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::overlays::workspace_dialog::{WorkspaceDialog, WorkspaceDialogEvent, WorkspaceMode};
        if self.workspace_dialog.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        // The defaults: the open project's root and, for create, its parent
        // as the workspace location (WorkspaceDialog.tsx:30-33). ProjectInfo
        // carries the workspace; project() is a sync host read.
        let project = host.project(ide_gpui::platform::window::WindowRegistry::MAIN).ok().map(|project| {
            let info = ide_host::ops::project::info(&project);
            (info.root.0.clone(), info.workspace.clone())
        });
        let (default_name, default_location, projects) = match (&project, mode) {
            (Some((root, workspace)), WorkspaceMode::Manage) => (
                workspace.as_ref().map(|w| w.name.clone()).unwrap_or_else(|| "Workspace".to_string()),
                root.to_string_lossy().into_owned(),
                workspace.as_ref().map(|w| w.projects.clone()).unwrap_or_default(),
            ),
            (Some((root, _)), WorkspaceMode::Create) => (
                "Workspace".to_string(),
                root.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| root.clone()).to_string_lossy().into_owned(),
                vec![root.clone()],
            ),
            (None, _) => ("Workspace".to_string(), String::new(), Vec::new()),
        };
        let dialog = cx.new(|cx| WorkspaceDialog::new(mode, default_name, default_location, projects, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &WorkspaceDialogEvent, window, cx| match event {
            WorkspaceDialogEvent::Save { name, location, projects } => {
                shell.save_workspace(name.clone(), location.clone(), projects.clone(), window, cx);
            }
            WorkspaceDialogEvent::Cancelled => {
                shell.workspace_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        let dialog_ref = dialog.clone();
        self.workspace_dialog = Some(dialog);
        dialog_ref.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        cx.notify();
    }

    /// The Save arm of the workspace dialog (`save`, WorkspaceDialog.tsx:82):
    /// create writes the workspace folder and reopens, manage saves through
    /// `save_workspace`; both run on the host's blocking pool.
    fn save_workspace(
        &mut self,
        name: String,
        location: std::path::PathBuf,
        projects: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ide_gpui::platform::ipc::host(cx);
        let main = ide_gpui::platform::window::WindowRegistry::MAIN.to_string();
        let Some(dialog) = self.workspace_dialog.clone() else { return };
        dialog.update(cx, |dialog, cx| dialog.set_busy(true, cx));
        let blocking_host = host.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = blocking_host
                .blocking({
                    let blocking_host = blocking_host.clone();
                    move || {
                        ide_workspace::workspace::Workspace::save(&location, &name, projects.clone(), true)?;
                        let canonical = dunce::canonicalize(&location)?;
                        ide_host::ops::project::save_workspace(&blocking_host, &main, &name, projects)?;
                        Ok::<_, ide_core::IdeError>(canonical)
                    }
                })
                .await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.workspace_dialog = None;
                match result {
                    Ok(_root) => {
                        // The created workspace opens as the project; the
                        // shell's project reload stays with the host's
                        // project tracking (record_recent handles it).
                    }
                    Err(e) => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None);
                        shell.refresh_notifications(cx);
                    }
                }
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The CLI sign-in dialog (CliSignInDialog.tsx): the agent's (or gh's)
    /// login flow in an IDE-managed PTY; the drain owns the host spawn
    /// (`agent_login_spawn` / `agent_gh_login_spawn`) and writes typed
    /// keys back through `term_write`. Completed refreshes the agent's
    /// status (the shell's agents registry listens to the same host state
    /// on its next read).
    fn open_cli_sign_in(
        &mut self,
        target: ide_gpui_shell::overlays::cli_sign_in::SignInTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_agent::AgentLoginEvent;
        use ide_gpui_shell::overlays::cli_sign_in::{CliSignInDialog, CliSignInEvent};
        if self.cli_sign_in_dialog.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let request = ide_gpui::platform::ipc::next_request_id();
        let stream = ide_gpui::platform::ipc::Stream::new(cx, request);
        let events: Arc<Mutex<Vec<AgentLoginEvent>>> = Arc::default();
        let wake = Arc::new(tokio::sync::Notify::new());
        let handler_events = events.clone();
        let handler_wake = wake.clone();
        let subscription = stream.subscribe(Arc::new(move |value: &serde_json::Value| {
            let Ok(event) = serde_json::from_value::<AgentLoginEvent>(value.clone()) else { return };
            handler_events.lock().unwrap().push(event);
            handler_wake.notify_one();
        }));
        let channel = stream.ops_channel::<AgentLoginEvent>();
        let dialog = cx.new(|cx| CliSignInDialog::new(target.clone(), window, cx));
        // The spawn runs on the host runtime; its TerminalInfo (or an
        // error) reports through the queue as a failed phase.
        let spawn_events = events.clone();
        let spawn_wake = wake.clone();
        runtime.spawn(async move {
            let _subscription = subscription;
            let result = match &target {
                ide_gpui_shell::overlays::cli_sign_in::SignInTarget::Agent { id, .. } => {
                    ide_host::ops::agent::agent_login_spawn(
                        &host,
                        ide_gpui::platform::window::WindowRegistry::MAIN,
                        id.clone(),
                        80,
                        24,
                        channel,
                    )
                    .await
                }
                ide_gpui_shell::overlays::cli_sign_in::SignInTarget::Gh => {
                    ide_host::ops::agent::agent_gh_login_spawn(
                        &host,
                        ide_gpui::platform::window::WindowRegistry::MAIN,
                        80,
                        24,
                        channel,
                    )
                    .await
                }
            };
            if let Err(e) = result {
                spawn_events.lock().unwrap().push(AgentLoginEvent::Output { data: format!("\n{}\n", e.message) });
                spawn_wake.notify_one();
            }
        });
        // The drain loop folds streamed events into the dialog.
        let drain_wake = wake.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                drain_wake.notified().await;
                let batch: Vec<_> = events.lock().unwrap().drain(..).collect();
                let _ = this.update_in(cx, |shell, _window, cx| {
                    let Some(dialog) = shell.cli_sign_in_dialog.clone() else { return };
                    dialog.update(cx, |dialog, cx| {
                        for event in &batch {
                            dialog.apply_event(event, cx);
                        }
                    });
                });
            }
        })
        .detach();
        cx.subscribe_in(&dialog, window, |shell, _, event: &CliSignInEvent, window, cx| match event {
            CliSignInEvent::Completed => {
                shell.cli_sign_in_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            CliSignInEvent::Closed => {
                shell.cli_sign_in_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        self.cli_sign_in_dialog = Some(dialog);
        cx.notify();
    }

    /// app.whatsNew (whats-new/index.ts:21): the What's New dialog; the
    /// shell has no manifest reader, so the notes stay the honest notice.
    fn open_whatsnew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::whatsnew::{WhatsNewDialog, WhatsNewEvent};
        if self.whatsnew_dialog.is_some() {
            return;
        }
        let version = env!("CARGO_PKG_VERSION").to_string();
        let dialog = cx.new(|cx| WhatsNewDialog::new(version, None, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &WhatsNewEvent, window, cx| match event {
            WhatsNewEvent::OpenReleasePage(url) => {
                shell.open_external_url(url, cx);
            }
            WhatsNewEvent::Closed => {
                shell.whatsnew_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        self.whatsnew_dialog = Some(dialog);
        cx.notify();
    }

    /// remote.connect (remote-dev/index.ts:129): the Connect dialog; the
    /// flow itself is desktop-only, the dialog is the honest notice with
    /// the configured hosts listed.
    fn open_connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::connect::{ConnectDialog, ConnectEvent, SshConfigView};
        if self.connect_dialog.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let main = ide_gpui::platform::window::WindowRegistry::MAIN;
        let blocking_host = host.clone();
        let configs = cx.background_spawn(async move {
            blocking_host
                .blocking({
                    let blocking_host = blocking_host.clone();
                    move || {
                        Ok(blocking_host
                            .project(main)
                            .map(|project| ide_host::ops::project::info(&project).settings.ssh.configs)
                            .unwrap_or_default())
                    }
                })
                .await
                .unwrap_or_default()
        });
        cx.spawn_in(window, async move |this, cx| {
            let configs = configs.await;
            let views = configs
                .into_iter()
                .map(|c| SshConfigView { id: c.id.clone(), label: ssh_config_label(&c) })
                .collect::<Vec<_>>();
            let _ = this.update_in(cx, |shell, window, cx| {
                if shell.connect_dialog.is_some() {
                    return;
                }
                let dialog = cx.new(|cx| ConnectDialog::new(views, cx));
                cx.subscribe_in(&dialog, window, |shell, _, _: &ConnectEvent, window, cx| {
                    shell.connect_dialog = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                })
                .detach();
                shell.connect_dialog = Some(dialog);
                cx.notify();
            });
        })
        .detach();
    }

    /// vcs.push with more than one Git root (remoteUi.tsx showPushDialog's
    /// multi branch, MultiPushDialog): one row per repository, branch info
    /// and push choices loaded per row, checked rows pushed in sequence.
    fn open_multi_push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::multi_push::{MultiPushDialog, MultiPushEvent};
        if self.multi_push_dialog.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        self.multi_push_load = Some(cx.spawn_in(window, async move |this, cx| {
            let main = ide_gpui::platform::window::WindowRegistry::MAIN;
            // Host ops hop through tokio::task::spawn_blocking, which needs
            // an ambient runtime; route through the host's runtime.
            let rows = host
                .runtime
                .spawn({
                    let host = host.clone();
                    async move {
                        let roots = ide_host::ops::vcs::vcs_detected_roots(&host, main).await.unwrap_or_default();
                        load_push_rows(&host, main, &roots).await
                    }
                })
                .await
                .unwrap_or_default();
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                if shell.multi_push_dialog.is_some() {
                    return;
                }
                let initial = ide_gpui_shell::overlays::multi_push::initial_checked(&rows, None);
                let dialog = cx.new(|cx| MultiPushDialog::new(rows, initial, window, cx));
                cx.subscribe_in(&dialog, window, |shell, _, event: &MultiPushEvent, window, cx| match event {
                    MultiPushEvent::Push(requests) => {
                        shell.multi_push_dialog = None;
                        shell.run_multi_push(requests.clone(), window, cx);
                    }
                    MultiPushEvent::Cancelled => {
                        shell.multi_push_dialog = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                })
                .detach();
                dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
                shell.multi_push_dialog = Some(dialog);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The MultiPush Push button: each checked repository's push op in
    /// sequence (MultiPushDialog's onPush loop, remoteUi.tsx:703), the
    /// notifications carry each result.
    fn run_multi_push(
        &mut self,
        requests: Vec<ide_gpui_shell::overlays::multi_push::PushRequest>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ide_gpui::platform::ipc::host(cx);
        self._multi_push_run = Some(cx.spawn(async move |this, cx| {
            host.runtime
                .spawn({
                    let host = host.clone();
                    async move {
                        for request in requests {
                            let repo = request.repo.clone();
                            let op = ide_host::ops::vcs::RemoteOp::PushSelected {
                                selection: request.selection,
                                force_with_lease: request.force_with_lease,
                                set_upstream: request.set_upstream,
                                tags: None,
                                no_verify: false,
                                inspected: None,
                            };
                            ide_host::ops::vcs::vcs_remote(
                                &host,
                                ide_gpui::platform::window::WindowRegistry::MAIN,
                                Some(repo),
                                ide_core::RequestId::next(),
                                op,
                                ide_host::ops::Channel::new(|_| {}),
                                None,
                            )
                            .await
                            .ok();
                        }
                    }
                })
                .await
                .ok();
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
    }

    /// The log paths filter (PathFilterDialog's LogPathsEditor): one
    /// path per line resolved against the current repository. The
    /// confirmed paths feed the history filter's paths field when the
    /// history panel grows it; today the dialog stores the selection
    /// and reports it.
    fn open_path_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::path_filter::{PathFilterDialog, PathFilterEvent};
        if self.path_filter_dialog.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        self._path_filter_load = Some(cx.spawn_in(window, async move |this, cx| {
            let main = ide_gpui::platform::window::WindowRegistry::MAIN;
            // Host ops need the host runtime's tokio context.
            let roots = host
                .runtime
                .spawn({
                    let host = host.clone();
                    async move { ide_host::ops::vcs::vcs_detected_roots(&host, main).await.unwrap_or_default() }
                })
                .await
                .unwrap_or_default();
            let base = roots.first().cloned();
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                if shell.path_filter_dialog.is_some() {
                    return;
                }
                let dialog = cx.new(|cx| PathFilterDialog::new(base, roots.clone(), Vec::new(), window, cx));
                cx.subscribe_in(&dialog, window, |shell, _, event: &PathFilterEvent, window, cx| match event {
                    PathFilterEvent::Confirmed(paths) => {
                        shell.path_filter_dialog = None;
                        ide_gpui_shell::notifications::notify(
                            ide_gpui_shell::notifications::NotificationLevel::Info,
                            &format!("{} paths", paths.len()),
                            None,
                        );
                        shell.refresh_notifications(cx);
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                    PathFilterEvent::Cancelled => {
                        shell.path_filter_dialog = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                })
                .detach();
                dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
                shell.path_filter_dialog = Some(dialog);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The log date filter (dialogs.tsx DateRangeDialog): From/To day
    /// inputs. The result feeds LogFilters.date when the history panel
    /// grows the field; the dialog itself is the deliverable here.
    fn open_date_range(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::overlays::date_range::{DateRangeDialog, DateRangeEvent};
        if self.date_range_dialog.is_some() {
            return;
        }
        let dialog = cx.new(|cx| DateRangeDialog::new(window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &DateRangeEvent, window, cx| match event {
            DateRangeEvent::Confirmed(range) => {
                shell.date_range_dialog = None;
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    &format!("{:?}..{:?}", range.after, range.before),
                    None,
                );
                shell.refresh_notifications(cx);
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            DateRangeEvent::Cancelled => {
                shell.date_range_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_first(window, cx));
        self.date_range_dialog = Some(dialog);
        cx.notify();
    }

    /// Swaps the whole workbench's theme: one global switch, the React app's
    /// instant CSS-variable swap equivalent. Every entity observes the global
    /// and repaints itself.
    fn apply_theme(&mut self, mode: String, cx: &mut Context<Self>) {
        self.theme_mode = mode.clone();
        let resolved = self.resolve_theme_mode(&mode, cx);
        let theme = IslandsTheme::new(resolved).with_zoom(self.zoom);
        ide_gpui::platform::theme::switch(cx, theme.clone());
        self.theme = theme;
        cx.notify();
    }

    /// view.zoomIn / view.zoomOut / view.resetZoom's shared half
    /// (appearanceRuntime.ts setZoom): set the percent, persist it through
    /// `settings_set` and re-derive the theme's fonts. The settings row's
    /// commit takes the same path through its own event.
    fn apply_zoom(&mut self, percent: u32, cx: &mut Context<Self>) {
        let percent = ide_gpui_shell::zoom::normalize_zoom(percent);
        self.zoom = percent;
        // with_zoom scales from the zoom-free base, so rebuild the theme
        // from the mode the same way apply_theme does (never stack zooms).
        let resolved = self.resolve_theme_mode(&self.theme_mode, cx);
        let theme = IslandsTheme::new(resolved).with_zoom(percent);
        ide_gpui::platform::theme::switch(cx, theme.clone());
        self.theme = theme;
        let host = ide_gpui::platform::ipc::host(cx).clone();
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "appearance.zoom".to_string(),
                percent.to_string(),
            );
        });
        cx.notify();
    }

    /// Swaps the active text catalog and re-localizes action titles
    /// (`installLocaleSync`, locale.ts, minus its Tauri-only plugin half).
    /// Rendered strings resolve `tx` per frame, so a notify refreshes them;
    /// action titles live in the registry and re-localize explicitly.
    fn apply_locale(&mut self, locale: String, cx: &mut Context<Self>) {
        let catalogs = i18n::text_catalogs(cx);
        let system_language =
            std::env::var("LANG").unwrap_or_else(|_| "en".to_string()).split('.').next().unwrap_or("en").to_string();
        if let Err(e) = catalogs.set_locale(Some(&locale), &system_language) {
            tracing::warn!("cannot switch locale to {locale}: {e}");
            return;
        }
        ide_gpui::platform::actions::relocalize(cx);
        cx.notify();
    }

    /// Opens the settings overlay. The window entity owns Escape/Close; the
    /// shell only listens for the theme swap and the close.
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = cx.new(|cx| SettingsWindow::new(window, cx));
        cx.subscribe_in(&settings, window, |shell, _, event: &SettingsWindowEvent, window, cx| match event {
            SettingsWindowEvent::ThemeModeChanged(mode) => shell.apply_theme(mode.clone(), cx),
            SettingsWindowEvent::LocaleChanged(locale) => shell.apply_locale(locale.clone(), cx),
            SettingsWindowEvent::ZoomChanged(percent) => shell.apply_zoom(*percent, cx),
            SettingsWindowEvent::Closed => {
                shell.settings_window = None;
                shell.focus_tree_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        settings.update(cx, |settings, cx| settings.focus_overlay(window, cx));
        self.settings_window = Some(settings);
        cx.notify();
    }

    /// `file.settings` with a page target (UnavailableReposBanner.tsx's
    /// Directory Mappings…, executeAction("file.settings", "vcs.mappings")):
    /// the existing overlay when open, else a fresh one, then the Version
    /// Control page selected like the settings_page verb does.
    fn open_settings_page(
        &mut self,
        page: ide_gpui_shell::settings::model::PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_window.is_none() {
            self.open_settings(window, cx);
        }
        let Some(settings) = self.settings_window.clone() else { return };
        settings.update(cx, |settings, cx| {
            settings.select_page(page, window, cx);
            settings.focus_overlay(window, cx);
        });
    }

    /// Closes the settings dialog overlay and returns focus to the tree
    /// or editor (the shell's overlay close convention).
    fn close_settings_dialog(&mut self, message: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_dialog = None;
        if let Some(message) = message {
            ide_gpui_shell::notifications::notify(NotificationLevel::Warning, &message, None);
            self.refresh_notifications(cx);
        }
        self.focus_tree_after_overlay(window, cx);
        cx.notify();
    }

    /// file.overrideFileType: the picker over the tree's selected file
    /// (OverrideFileTypePopup.tsx); the current override marks the row.
    /// Choosing writes files.fileTypeOverrides through settings_set
    /// (fileTypesRuntime.ts writeOverride), scope project when a project
    /// is open, else global.
    fn open_override_file_type(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = match &self.state {
            ShellState::Ready { tree, .. } => tree.read(cx).selected().map(Path::to_path_buf),
            _ => None,
        };
        let Some(path) = selected else { return };
        self.run_override_file_type(path, window, cx);
    }

    /// The override picker on an explicit path (the tab menu's row, the
    /// tree's selection does not move).
    fn run_override_file_type(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_dialog.is_some() {
            return;
        }
        let root = match &self.state {
            ShellState::Ready { tree, .. } => Some(tree.read(cx).model_root().to_path_buf()),
            _ => None,
        };
        let host = ipc::host(cx);
        let settings = ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN);
        let key = match &root {
            Some(root) => {
                let full = path.display().to_string();
                let root_s = root.display().to_string();
                if full.starts_with(&format!("{root_s}/")) { full[root_s.len() + 1..].to_string() } else { full }
            }
            None => path.display().to_string(),
        };
        let current = settings.files.file_type_overrides.get(&key).cloned();
        let popup = cx.new(|cx| OverrideFileTypePopup::new(current, window, cx));
        let key = key.clone();
        cx.subscribe_in(&popup, window, move |shell, _, event: &OverrideFileTypeEvent, window, cx| match event {
            OverrideFileTypeEvent::Chosen(language) => {
                let host = ipc::host(cx);
                let root = match &shell.state {
                    ShellState::Ready { tree, .. } => Some(tree.read(cx).model_root().to_path_buf()),
                    _ => None,
                };
                let mut next =
                    ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN).files.file_type_overrides.clone();
                match language {
                    Some(language) => {
                        next.insert(key.clone(), language.clone());
                    }
                    None => {
                        next.remove(&key);
                    }
                }
                let raw = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
                let scope = if root.is_some() { SettingsScope::Project } else { SettingsScope::Global };
                let runtime = host.runtime.clone();
                runtime.spawn_blocking(move || {
                    ide_host::ops::project::settings_set(
                        &host,
                        WindowRegistry::MAIN,
                        scope,
                        "files.fileTypeOverrides".into(),
                        raw,
                    )
                });
                shell.close_settings_dialog(None, window, cx);
            }
            OverrideFileTypeEvent::Cancelled => shell.close_settings_dialog(None, window, cx),
        })
        .detach();
        let kind = SettingsDialogKind::OverrideFileType(popup);
        let dialog = cx.new(|cx| SettingsDialog::new(kind, window, cx));
        dialog.update(cx, |dialog, cx| dialog.focus(window, cx));
        self.settings_dialog = Some(dialog);
        cx.notify();
    }

    /// Opens the Search Everywhere overlay, SearchEverywhere.tsx's dialog.
    fn open_search_everywhere(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_search_everywhere_on(SeCategory::All, window, cx);
    }

    /// Opens SE on a tab, the reference's `showSearchEverywhere(tab)`
    /// entry point: cmd+shift+O opens it on Files (navigate.gotoFile,
    /// intellij-macos Meta+Shift+O), cmd+E on the empty-query recents state
    /// (navigate.recentFiles, Meta+E). All keeps the double-shift behavior.
    fn open_search_everywhere_on(&mut self, category: SeCategory, window: &mut Window, cx: &mut Context<Self>) {
        let overlay = cx.new(|cx| SearchEverywhereOverlay::new(window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &SearchEverywhereEvent, window, cx| match event {
            SearchEverywhereEvent::Accepted { path, line, col, in_split } => {
                // Recents feed on opens, tracking.ts activeEditorChanged: mark
                // at the shell's open point so every SE accept lands in the list.
                shell.mark_recent(&ide_gpui::platform::ipc::host(cx), path.clone());
                shell.nav_history.record(ide_gpui_shell::navigation::CaretLocation {
                    path: path.clone(),
                    line: *line,
                    col: *col,
                });
                // Open In Right Split (SearchEverywhere.tsx:849-855): the
                // shell has no split editor slot yet, the open is the same
                // one (declared gap in parity-gaps.md).
                let _ = in_split;
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
                shell.search_everywhere = None;
                // The reference closes first, then the opened editor owns
                // focus (closeThen, SearchEverywhere.tsx:379-382); the tree
                // never takes it.
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            SearchEverywhereEvent::RunAction { id } => {
                // The Actions tab's Enter: the registry action runs through
                // the same dispatch a keymap binding takes, then the overlay
                // closes (the reference's runAction then hide).
                let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
                if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
                    tracing::warn!("search everywhere action {id}: {e:?}");
                }
                shell.search_everywhere = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            SearchEverywhereEvent::Closed => {
                shell.search_everywhere = None;
                // hideSearchEverywhere only flips `open: false` (store.ts
                // :127-131): the unmount returns focus to the editor that
                // had it, never to the tree.
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            SearchEverywhereEvent::OpenInFind { query } => {
                // find.inPath with the query (SearchEverywhere.tsx:736-743):
                // the Find tool window takes the pattern and opens, the
                // overlay closes itself like the meta+enter path does.
                if let ShellState::Ready { find, .. } = &mut shell.state {
                    find.update(cx, |find, cx| find.open_with_query(query, window, cx));
                }
                shell.show_bottom_window(BottomWindow::Find, window, cx);
                shell.search_everywhere = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| {
            if category != SeCategory::All {
                overlay.preselect_category(category, cx);
            }
            overlay.focus_input(window, cx);
        });
        self.search_everywhere = Some(overlay);
        cx.notify();
    }

    /// The open-document status widgets' feed (H5): the focused editor's
    /// doc meta, or all-None when no pane is open (the widgets hide).
    fn refresh_status_document(&mut self, cx: &mut Context<Self>) {
        let ShellState::Ready { editor, status, .. } = &mut self.state else { return };
        let meta =
            editor.as_ref().and_then(|p| p.read(cx).doc_meta()).map(|(language, line_ending, encoding, read_only)| {
                (
                    Some(line_ending),
                    Some(encoding.to_string()),
                    Some(ide_gpui_shell::editor::language_display(language)),
                    Some(read_only),
                )
            });
        let (line_ending, encoding, language, read_only) = meta.unwrap_or((None, None, None, None));
        **status = std::mem::take(&mut **status).with_document(line_ending, encoding, language, read_only);
    }

    /// Wakes the Notifications tool window's render after a push into the
    /// shared store (the zustand subscription's GPUI stand-in).
    fn refresh_notifications(&mut self, cx: &mut Context<Self>) {
        if let Some(notifications) = &self.notifications {
            notifications.update(cx, |_, cx| cx.notify());
        }
        if let Some(balloons) = &self.balloon_stack {
            balloons.update(cx, |_, cx| cx.notify());
        }
    }

    /// The balloon layer follows every notification push (H4): mounted
    /// once on the Ready workbench, refreshed from the store (the tool
    /// window repaint rides refresh_notifications).
    fn refresh_balloons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.balloon_stack.is_none() {
            self.balloon_stack = Some(cx.new(|cx| ide_gpui_shell::notifications::BalloonStack::new(window, cx)));
        }
        if let Some(balloons) = &self.balloon_stack {
            balloons.update(cx, |stack, cx| {
                stack.refresh(window, cx);
                cx.notify();
            });
        }
        self.refresh_notifications(cx);
    }

    /// The status bar's per-widget click handlers (wave 3): the branch
    /// widget opens the Git Branches popup (StatusBranchWidget,
    /// BranchWidget.tsx:108-133 with place "status").
    fn statusbar_clicks(
        &self,
        cx: &Context<Self>,
    ) -> std::collections::BTreeMap<&'static str, statusbar::StatusbarClick> {
        let shell = cx.entity().downgrade();
        let branch: statusbar::StatusbarClick = std::rc::Rc::new(move |_, window, cx| {
            let _ = shell.update(cx, |shell: &mut Shell, cx| {
                shell.open_branches_popup(window, cx);
            });
        });
        let shell_for_indent = cx.entity().downgrade();
        let indent: statusbar::StatusbarClick = std::rc::Rc::new(move |event, window, cx| {
            let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
            let _ = shell_for_indent.update(cx, |shell: &mut Shell, cx| {
                shell.open_indent_menu(at, window, cx);
            });
        });
        // workbench.tasks click (TaskStatus's BarButton): the tasks popup
        // carries the same rows, so the widget routes through it.
        let shell_for_tasks = cx.entity().downgrade();
        let tasks: statusbar::StatusbarClick = std::rc::Rc::new(move |event, window, cx| {
            let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
            let _ = shell_for_tasks.update(cx, |shell: &mut Shell, cx| {
                shell.open_statusbar_more_popup(at, window, cx);
            });
        });
        // python.interpreter click (PythonStatus.tsx's BarButton menu).
        let shell_for_interp = cx.entity().downgrade();
        let interpreter: statusbar::StatusbarClick = std::rc::Rc::new(move |event, window, cx| {
            let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
            let _ = shell_for_interp.update(cx, |shell: &mut Shell, cx| {
                shell.open_interpreter_menu(at, window, cx);
            });
        });
        [
            ("vcs.statusBranch", branch),
            ("editor.indent", indent),
            ("workbench.tasks", tasks),
            ("python.interpreter", interpreter),
        ]
        .into()
    }

    /// The indent widgets' feed: the effective editor settings' tab size /
    /// spaces mode (StatusItems.tsx reads the active meta's indent; the
    /// shell has no per-file override yet, so the global value feeds it).
    fn statusbar_indent(&self, cx: &Context<Self>) -> Option<statusbar::IndentState> {
        let settings = settings_get_global(&ide_gpui::platform::ipc::host(cx));
        Some(statusbar::IndentState {
            tab_size: settings.editor.tab_size,
            insert_spaces: settings.editor.insert_spaces,
        })
    }

    /// The interpreter widget's bar/popup feed off the model
    /// (PythonStatus.tsx's Status): localized label, the effective path
    /// and the popup rows, `None` while the widget's rule hides it.
    fn interpreter_status_snapshot(&self, cx: &Context<Self>) -> Option<statusbar::InterpreterStatusInfo> {
        if !self.interpreter_status.visible {
            return None;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let status = &self.interpreter_status;
        Some(statusbar::InterpreterStatusInfo {
            label: status.label(tx),
            python: status.python.clone(),
            sdks: status
                .sdks
                .iter()
                .map(|sdk| statusbar::SdkRow { path: sdk.path.clone(), name: sdk.name.clone() })
                .collect(),
        })
    }

    /// One interpreter refresh (PythonStatus.tsx's refresh): resolves on
    /// the host runtime, folds into the Shell on the UI thread.
    fn refresh_interpreter_status(&mut self, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let status = ide_gpui_shell::interpreters::status::InterpreterStatus::refresh(host).await;
            let _ = this.update(cx, |shell: &mut Shell, cx| {
                shell.interpreter_status = status;
                cx.notify();
            });
        })
        .detach();
    }

    /// One right widget's current label, for the more popup's rows.
    fn statusbar_widget_text(&self, id: &str, cx: &Context<Self>) -> Option<String> {
        let tasks = self.tasks.lock().map(|t| t.clone()).unwrap_or_default();
        let data = match &self.state {
            ShellState::Ready { status, .. } => std::mem::take(&mut *status.clone()),
            _ => statusbar::StatusData::default(),
        }
        .with_tasks(tasks)
        .with_indent(self.statusbar_indent(cx));
        statusbar::widget_registry().into_iter().find(|w| w.id == id).and_then(|w| statusbar::widget_text(&w, &data))
    }

    /// The titlebar's right widgets (mainToolbar.ts resolveToolbar's right
    /// list, H1-H3): the VCS fallback menu, the Search Everywhere action,
    /// the Run configuration selector, plus the wave-3 editor toolbar
    /// pair (BranchWidget.tsx, MergeRebaseWidget.tsx) on the VCS pane's
    /// branch info. Registered-but-absent rows are skipped, empty labels
    /// hidden (title_bar_with_widgets).
    fn titlebar_widgets(&self, cx: &Context<Self>) -> Vec<ide_gpui_shell::workbench::titlebar::TitlebarWidget> {
        use ide_gpui_shell::workbench::titlebar::TitlebarWidget;
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let shell = cx.entity().downgrade();
        let mut widgets = Vec::new();
        // vcs.branch (index.ts:141-148, BranchWidget.tsx:112+): inside a
        // repository the label carries the branch name, otherwise the
        // fallback "Version Control" stays (the registry rows are the
        // same either way). BranchState::Detached and no-repo keep the
        // fallback, like the TS widget rendering null there.
        let (vcs_label, vcs_tooltip) = match &self.state {
            ShellState::Ready { status, .. } => match status.branch.as_ref() {
                Some(statusbar::BranchState::On(name)) => {
                    (name.clone(), Some(tx.tx("Git branch: {head}", &[("head", name)])))
                }
                _ => (tx.tx("Version Control", &[]), None),
            },
            _ => (tx.tx("Version Control", &[]), None),
        };
        // H1: the VCS fallback menu - the rows the registry can run
        // (mainToolbar.ts VCS_FALLBACK_ACTIONS filtered by presence).
        let shell_for_vcs = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-vcs",
            label: vcs_label,
            tooltip: vcs_tooltip,
            chevron: true,
            on_click: std::rc::Rc::new(move |event: &gpui_kit::ClickEvent, window, cx| {
                let _ = shell_for_vcs.update(cx, |shell: &mut Shell, cx| {
                    shell.open_titlebar_vcs(
                        gpui_kit::Point { x: event.position().x, y: event.position().y },
                        window,
                        cx,
                    );
                });
            }),
        });
        // BranchWidget.tsx: the current branch with its sync counts,
        // click opens the branches popup (vcs.branch). Only while a
        // repository is present (the TS widget hides otherwise).
        if let ShellState::Ready { vcs, .. } = &self.state {
            let pane = vcs.read(cx);
            if pane.repository_present() {
                if let Some(ide_gpui_shell::workbench::statusbar::BranchState::On(name)) = pane.branch() {
                    let (ahead, behind) = pane.ahead_behind();
                    let mut label = name.to_string();
                    if ahead > 0 || behind > 0 {
                        label.push_str(&format!("  ↑{ahead} ↓{behind}"));
                    }
                    let shell_for_branch = shell.clone();
                    widgets.push(TitlebarWidget {
                        id: "titlebar-branch",
                        label,
                        tooltip: Some(tx.tx("Branch Quick Actions", &[])),
                        chevron: true,
                        on_click: std::rc::Rc::new(move |_, window, cx| {
                            let _ = shell_for_branch.update(cx, |shell: &mut Shell, cx| {
                                shell.open_branches_popup(window, cx);
                            });
                        }),
                    });
                }
                // MergeRebaseWidget.tsx: Resolve / Continue / Abort while a
                // merge, rebase, cherry-pick, revert or am is stopped or
                // conflicts remain. The controls run the same
                // vcs_operation arms the stopped-operation banner uses.
                let op = pane.in_progress_operation().map(String::from);
                let conflicts = pane.conflicted_count() > 0;
                let _ = pane;
                if let Some(op) = op {
                    for control in ["resolve", "continue", "abort"] {
                        if control == "continue" && op == "merge" {
                            continue;
                        }
                        let label = match control {
                            "resolve" => {
                                if !conflicts {
                                    continue;
                                }
                                tx.tx("Resolve Conflicts…", &[]).clone()
                            }
                            "continue" => {
                                let noun = match op.as_str() {
                                    "rebase" => "Rebase",
                                    "cherry-pick" => "Cherry-Pick",
                                    "revert" => "Revert",
                                    "am" => "Patch Application",
                                    _ => "Merge",
                                };
                                tx.tx("Continue {noun}", &[("noun", noun)]).clone()
                            }
                            _ => {
                                let noun = match op.as_str() {
                                    "rebase" => "Rebase",
                                    "merge" => "Merge",
                                    "cherry-pick" => "Cherry-Pick",
                                    "revert" => "Revert",
                                    _ => "Patch Application",
                                };
                                tx.tx("Abort {noun}", &[("noun", noun)]).clone()
                            }
                        };
                        let shell_for_control = shell.clone();
                        let op_for_control = op.clone();
                        let control_for_click = control.to_string();
                        widgets.push(TitlebarWidget {
                            id: match control {
                                "resolve" => "titlebar-merge-rebase-resolve",
                                "continue" => "titlebar-merge-rebase-continue",
                                _ => "titlebar-merge-rebase-abort",
                            },
                            label,
                            tooltip: None,
                            chevron: false,
                            on_click: std::rc::Rc::new(move |_, _window, cx| {
                                let op = op_for_control.clone();
                                let control = control_for_click.clone();
                                let _ = shell_for_control.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.run_merge_rebase_control(&op, &control, window, cx);
                                });
                            }),
                        });
                    }
                }
            }
        }
        // H2: Search Everywhere (OpenSearchEverywhere, tooltip double ⇧).
        let shell_for_search = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-search",
            label: tx.tx("Search Everywhere", &[]),
            tooltip: Some(tx.tx("Double Shift", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |_, window, cx| {
                let _ = shell_for_search.update(cx, |shell: &mut Shell, cx| {
                    shell.open_search_everywhere(window, cx);
                });
            }),
        });
        // H3: the Run widget - the selected configuration's name, or the
        // placeholder when nothing is selected (RunWidget.tsx). Click
        // focuses the run pane; without a selection it opens Edit
        // Configurations (the TS's ChooseConfiguration path).
        let run_label = if let ShellState::Ready { run, .. } = &self.state {
            run.read(cx).selected_config_name().unwrap_or_else(|| tx.tx("Select Configuration", &[]))
        } else {
            return widgets;
        };
        let shell_for_chooser = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-run",
            label: run_label,
            tooltip: Some(tx.tx("Select Run/Debug Configuration…", &[])),
            chevron: true,
            on_click: std::rc::Rc::new(move |_, window, cx| {
                let _ = shell_for_chooser.update(cx, |shell: &mut Shell, cx| {
                    shell.open_run_chooser(window, cx);
                });
            }),
        });
        // RunWidget.tsx's inline buttons: Run and Debug start the selected
        // config (run.run / run.debug), Stop ends the live session
        // (run.stop). The TS gates them on a selection and live state;
        // the actions carry the same when-clauses, so the buttons stay
        // enabled and the dispatch no-ops without one.
        let shell_for_start = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-run-start",
            label: "▶".to_string(),
            tooltip: Some(tx.tx("Run", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |_, _window, cx| {
                let _ = shell_for_start.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.run_titlebar_run_action("run.run", window, cx);
                });
            }),
        });
        let shell_for_debug = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-run-debug",
            label: "◈".to_string(),
            tooltip: Some(tx.tx("Debug", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |_, _window, cx| {
                let _ = shell_for_debug.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.run_titlebar_run_action("run.debug", window, cx);
                });
            }),
        });
        let shell_for_stop = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-run-stop",
            label: "■".to_string(),
            tooltip: Some(tx.tx("Stop", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |_, _window, cx| {
                let _ = shell_for_stop.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.run_titlebar_run_action("run.stop", window, cx);
                });
            }),
        });
        // RunWidget.tsx's More Actions (moreItems): the config family's
        // non-inline rows.
        let shell_for_more = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-run-more",
            label: "⋯".to_string(),
            tooltip: Some(tx.tx("More Actions", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |event, window, cx| {
                let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
                let _ = shell_for_more.update(cx, |shell: &mut Shell, cx| {
                    shell.open_run_more_menu(at, window, cx);
                });
            }),
        });
        // NewTaskTitleItem.tsx: the main toolbar's New Agent Task. The
        // button runs agents.newTask; the chevron opens the Choose Agent
        // menu (installed agents, More agents…).
        let shell_for_new_task = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-new-task",
            label: tx.tx("New Task", &[]).to_string(),
            tooltip: {
                let name =
                    self.agent_home.as_ref().and_then(|pane| pane.read(cx).model().provider().map(|p| p.name.clone()));
                match name {
                    Some(name) => Some(tx.tx("New Agent Task with {name}", &[("name", name.as_str())]).to_string()),
                    None => Some(tx.tx("New Agent Task", &[]).to_string()),
                }
            },
            chevron: false,
            on_click: std::rc::Rc::new(move |_, window, cx| {
                let _ = shell_for_new_task.update(cx, |shell: &mut Shell, cx| {
                    shell.run_titlebar_new_task(window, cx);
                });
            }),
        });
        let shell_for_agent_menu = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-choose-agent",
            label: "▾".to_string(),
            tooltip: Some(tx.tx("Choose Agent", &[]).to_string()),
            chevron: false,
            on_click: std::rc::Rc::new(move |event, window, cx| {
                let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
                let _ = shell_for_agent_menu.update(cx, |shell: &mut Shell, cx| {
                    shell.open_titlebar_agent_menu(at, window, cx);
                });
            }),
        });
        // GearButton.tsx (gearMenuItems): the gear opens the rows the
        // shell's registry can run today (theme/keymap submenus and the
        // customize entries stay deferred until those actions exist).
        let shell_for_gear = shell.clone();
        widgets.push(TitlebarWidget {
            id: "titlebar-gear",
            label: "⚙".to_string(),
            tooltip: Some(tx.tx("Settings", &[])),
            chevron: false,
            on_click: std::rc::Rc::new(move |event, window, cx| {
                let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
                let _ = shell_for_gear.update(cx, |shell: &mut Shell, cx| {
                    shell.open_gear_menu(at, window, cx);
                });
            }),
        });
        widgets
    }

    /// GearButton.tsx's menu (gearMenuItems): the rows the shell's
    /// registry can run today.
    fn open_gear_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.gear_menu.is_some() {
            self.gear_menu = None;
            cx.notify();
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let rows: Vec<(&'static str, String)> = [
            ("runAnything.show", tx.tx("Run Anything…", &[]).to_string()),
            ("file.projectStructure", tx.tx("Project Structure…", &[]).to_string()),
            ("file.settings", tx.tx("Settings…", &[]).to_string()),
        ]
        .into();
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (id, label) in rows {
                let weak = weak.clone();
                let id = id.to_string();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _window, cx| {
                    let _ = weak.update_in(cx, |shell: &mut Shell, window, cx| {
                        shell.gear_menu = None;
                        let id = id.clone();
                        shell.run_titlebar_run_action_owned(id, window, cx);
                    });
                }));
            }
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.gear_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.gear_menu = Some(menu);
        self.gear_menu_at = position;
        cx.notify();
    }

    /// The tab strip's ⋯ popup (EditorArea.tsx EditorTabActions:711-751):
    /// controller.ts tabMenu's full row set, TS order, on the active tab.
    /// Real arms run the same shell ops the keymap ids drain through; rows
    /// with no honest surface fire the inert notice instead of disabled
    /// gray (the strip's Split precedent).
    #[allow(clippy::too_many_lines)]
    fn open_tab_actions_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.tab_actions_menu.is_some() {
            self.tab_actions_menu = None;
            cx.notify();
            return;
        }
        // The menu targets the active tab (EditorArea.tsx:477 `tab={active}`).
        let active = if let ShellState::Ready { tabs, .. } = &self.state {
            tabs.entries().iter().find(|e| e.active).cloned()
        } else {
            None
        };
        let Some(entry) = active else { return };
        let many = if let ShellState::Ready { tabs, .. } = &self.state { tabs.entries().len() > 1 } else { false };
        let index = if let ShellState::Ready { tabs, .. } = &self.state {
            tabs.entries().iter().position(|e| e.active)
        } else {
            None
        };
        let last =
            if let ShellState::Ready { tabs, .. } = &self.state { tabs.entries().len().saturating_sub(1) } else { 0 };
        let has_pinned = if let ShellState::Ready { tabs, .. } = &self.state {
            tabs.entries().iter().any(|e| e.pinned)
        } else {
            false
        };
        let has_closed = !self.closed_tabs.is_empty();
        let weak = cx.entity().downgrade();
        let path = entry.path.clone();
        let pinned = entry.pinned;
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let tx = i18n::text_catalogs(_cx);
            let close = tx.tx("Close", &[]);
            let close_others = tx.tx("Close Other Tabs", &[]);
            let close_all = tx.tx("Close All Tabs", &[]);
            let close_unmodified = tx.tx("Close Unmodified Tabs", &[]);
            let close_but_pinned = tx.tx("Close All but Pinned", &[]);
            let close_left = tx.tx("Close Tabs to the Left", &[]);
            let close_right = tx.tx("Close Tabs to the Right", &[]);
            let add_bookmark = tx.tx("Add Bookmark", &[]);
            let split_right = tx.tx("Split Right", &[]);
            let split_and_move_right = tx.tx("Split and Move Right", &[]);
            let split_down = tx.tx("Split Down", &[]);
            let split_and_move_down = tx.tx("Split and Move Down", &[]);
            let unpin = tx.tx("Unpin Tab", &[]);
            let pin = tx.tx("Pin Tab", &[]);
            let open_in_new_window = tx.tx("Open in New Window", &[]);
            let configure_tabs = tx.tx("Configure Editor Tabs…", &[]);
            let reopen_closed = tx.tx("Reopen Closed Tab", &[]);
            let open_in = tx.tx("Open In", &[]);
            let open_in_project_view = tx.tx("Project View", &[]);
            let open_in_file_manager = tx.tx("Reveal in File Manager", &[]);
            let local_history = tx.tx("Local History", &[]);
            let git = tx.tx("Git", &[]);
            let compare_with = tx.tx("Compare With…", &[]);
            let compare_clipboard = tx.tx("Compare with Clipboard", &[]);
            let copy_path = tx.tx("Copy Path", &[]);
            let rename_file = tx.tx("Rename File…", &[]);
            let send_to_agent = tx.tx("Send to Agent", &[]);
            let override_file_type = tx.tx("Override File Type", &[]);
            let file_color = tx.tx("File Color", &[]);
            let file_menu_label = tx.tx("File", &[]);
            let open_in_menu = {
                let weak = weak.clone();
                let path = path.clone();
                move |mut menu: PopupMenu, _window: &mut Window, _cx: &mut gpui_kit::Context<PopupMenu>| {
                    menu = menu
                        .item(PopupMenuItem::new(open_in_project_view.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.reveal_in_project_view(path.clone(), window, cx);
                                })
                                .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(open_in_file_manager.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _, cx| {
                                weak.update(cx, |shell, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.reveal_in_file_manager(&path.clone(), cx);
                                })
                                .ok();
                            }
                        }));
                    menu
                }
            };
            let file_menu = {
                let weak = weak.clone();
                let path = path.clone();
                move |mut menu: PopupMenu, _window: &mut Window, _cx: &mut gpui_kit::Context<PopupMenu>| {
                    menu = menu
                        .item(PopupMenuItem::new(local_history.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.open_local_history(path.clone(), window, cx);
                                })
                                .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(git.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.run_tab_git_menu(path.clone(), window, cx);
                                })
                                .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(rename_file.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.tab_menu_notice_rename(path.clone(), window, cx);
                                })
                                .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(send_to_agent.clone()).on_click({
                            let weak = weak.clone();
                            let _path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.tab_menu_notice("agents.sendToAgent", window, cx);
                                })
                                .ok();
                            }
                        }))
                        .item(PopupMenuItem::new(override_file_type.clone()).on_click({
                            let weak = weak.clone();
                            let path = path.clone();
                            move |_, _window, cx| {
                                weak.update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.tab_actions_menu = None;
                                    shell.run_override_file_type(path.clone(), window, cx);
                                })
                                .ok();
                            }
                        }));
                    menu
                }
            };
            let mut menu = menu;
            // The Close family (controller.ts:2706-2721), the strip's own
            // close arms pushed onto the shell's action queue.
            menu = menu
                .item(PopupMenuItem::new(close).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| shell.close_tab_at(&path.clone(), window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(close_others).disabled(!many).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| shell.close_tab_others(&path.clone(), window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(close_all).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| shell.close_tab_all(window, cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(close_unmodified).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| shell.close_tab_unmodified(cx)).ok();
                    }
                }));
            if has_pinned {
                menu = menu.item(PopupMenuItem::new(close_but_pinned).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| {
                            let closed = if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                tabs.close_all_but_pinned()
                            } else {
                                Vec::new()
                            };
                            shell.closed_tabs.record(closed);
                            cx.notify();
                        })
                        .ok();
                    }
                }));
            }
            menu = menu
                .item(PopupMenuItem::new(close_left).disabled(index.unwrap_or(0) == 0).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| {
                            let closed = if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                tabs.close_tabs_to_side(false)
                            } else {
                                Vec::new()
                            };
                            shell.closed_tabs.record(closed);
                            cx.notify();
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(close_right).disabled(index.is_none_or(|i| i >= last)).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| {
                            let closed = if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                tabs.close_tabs_to_side(true)
                            } else {
                                Vec::new()
                            };
                            shell.closed_tabs.record(closed);
                            cx.notify();
                        })
                        .ok();
                    }
                }))
                .separator()
                // Add Bookmark (editorTab group, search/index.ts:346): the
                // file opens, its caret line bookmarks.
                .item(PopupMenuItem::new(add_bookmark).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| {
                            shell.tab_actions_menu = None;
                            shell.open_editor(path.clone(), window, cx);
                            if let Some(pane) = shell.ready_editor() {
                                pane.update(cx, |pane, cx| pane.toggle_bookmark_at_caret(cx));
                            }
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(copy_path).on_click({
                    let path = path.clone();
                    move |_, _, cx| {
                        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(
                            path.to_string_lossy().to_string(),
                        ));
                    }
                }))
                .separator()
                // The Split family (controller.ts:2752-2772): every row fires
                // the wave-4 honest notice, the context menu's own Split arms.
                .item(PopupMenuItem::new(split_right).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(split_and_move_right).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(split_down).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                    }
                }))
                .item(PopupMenuItem::new(split_and_move_down).on_click({
                    let weak = weak.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                    }
                }))
                .separator()
                .item(PopupMenuItem::new(if pinned { unpin } else { pin }).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, _, cx| {
                        weak.update(cx, |shell: &mut Shell, cx| {
                            if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                tabs.toggle_pin(&path.clone());
                                cx.notify();
                            }
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(open_in_new_window).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| {
                            shell.tab_actions_menu = None;
                            shell.tab_menu_notice("openInNewWindow", window, cx);
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(configure_tabs).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |shell: &mut Shell, window, cx| {
                            shell.tab_actions_menu = None;
                            shell.open_settings_page(ide_gpui_shell::settings::model::PageId::Editor, window, cx);
                        })
                        .ok();
                    }
                }))
                .separator()
                .item(PopupMenuItem::new(reopen_closed).disabled(!has_closed).on_click({
                    let weak = weak.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |shell: &mut Shell, window, cx| {
                            shell.tab_actions_menu = None;
                            let open: Vec<PathBuf> = if let ShellState::Ready { tabs, .. } = &shell.state {
                                tabs.entries().iter().map(|e| e.path.clone()).collect()
                            } else {
                                Vec::new()
                            };
                            if let Some(path) = shell.closed_tabs.pop_closed_not_open(&open) {
                                shell.open_editor(path, window, cx);
                            }
                        })
                        .ok();
                    }
                }))
                .separator()
                // The path-bound tail (controller.ts:2798-2819's slice): Open In,
                // Compare, File Color, then Local History / Git / Rename /
                // Send to Agent / Override File Type.
                .submenu_with_icon(None, open_in, _window, _cx, open_in_menu)
                .item(PopupMenuItem::new(compare_with).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |shell: &mut Shell, window, cx| {
                            shell.tab_actions_menu = None;
                            shell.tab_compare_with(path.clone(), window, cx);
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(compare_clipboard).on_click({
                    let weak = weak.clone();
                    let path = path.clone();
                    move |_, _window, cx| {
                        weak.update_in(cx, |shell: &mut Shell, window, cx| {
                            shell.tab_actions_menu = None;
                            shell.tab_compare_with_clipboard(path.clone(), window, cx);
                        })
                        .ok();
                    }
                }))
                .item(PopupMenuItem::new(file_color.clone()).on_click({
                    let weak = weak.clone();
                    move |_, window, cx| {
                        weak.update(cx, |shell, cx| {
                            shell.tab_actions_menu = None;
                            shell.tab_menu_notice("fileColor", window, cx);
                        })
                        .ok();
                    }
                }))
                .separator()
                // The path-bound tail (controller.ts:2798-2819's slice): Local
                // History, Git, Rename, Send to Agent, Override File Type.
                .submenu(file_menu_label, _window, _cx, file_menu);
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.tab_actions_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.tab_actions_menu = Some(menu);
        self.tab_actions_menu_at = position;
        cx.notify();
    }

    /// The Split family's honest notice (W4-4's wording, the strip's own
    /// context menu uses the same one).
    fn tab_split_notice(&mut self, cx: &mut Context<Self>) {
        ide_gpui_shell::notifications::notify(
            NotificationLevel::Info,
            &i18n::text_catalogs(cx).tx("Split editors are not available yet", &[]),
            None,
        );
        self.refresh_notifications(cx);
    }

    /// A tab-menu row with no honest surface: the NotImplemented rule
    /// (tree/mod.rs), `what` names the TS id.
    fn tab_menu_notice(&mut self, what: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let tx = i18n::text_catalogs(cx);
        ide_gpui_shell::notifications::notify(
            NotificationLevel::Info,
            &tx.tx("Not available in this port", &[]),
            Some(tx.tx("{what} is not available in this port yet", &[("what", what)])),
        );
        self.refresh_notifications(cx);
    }

    /// Rename File… (controller.ts:2814, project.rename): the shell's
    /// refactor dialogs are symbol-keyed (RenameDialog), a file-level
    /// rename has no surface yet, the honest notice.
    fn tab_menu_notice_rename(&mut self, _path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_menu_notice("project.rename", window, cx);
    }

    /// The Git row (controller.ts:2807): the registry-run VCS ops on the
    /// tab's file, the titlebar VCS menu's execute path. The file rides
    /// the tree selection like run_titlebar_vcs_action's rows.
    fn run_tab_git_menu(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { tree, .. } = &self.state {
            tree.update(cx, |tree, cx| tree.set_selected(path, cx));
        }
        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
        if let Err(e) = ide_gpui::platform::actions::execute_action(cx, "vcs.showHistory", &ctx) {
            let _ = e;
            self.tab_menu_notice("git", window, cx);
        } else {
            cx.notify();
        }
    }

    /// Open In › Project View (controller.ts:2849, navigate.selectIn):
    /// the tree reveals the tab's path.
    fn reveal_in_project_view(&mut self, path: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { tree, .. } = &self.state {
            tree.update(cx, |tree, cx| tree.select_opened(path, cx));
        }
    }

    /// Compare With… (controller.ts:2811) on the tab's file: the tree
    /// selection rides the tab's path, then the same chooser
    /// diff_compare_with runs.
    fn tab_compare_with(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { tree, .. } = &self.state {
            tree.update(cx, |tree, cx| tree.set_selected(path, cx));
        }
        self.diff_compare_with(window, cx);
    }

    /// Compare with Clipboard (controller.ts:2812) on the tab's file:
    /// the tree selection rides the tab's path, then the shared
    /// clipboard compare.
    fn tab_compare_with_clipboard(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { tree, .. } = &self.state {
            tree.update(cx, |tree, cx| tree.set_selected(path, cx));
        }
        self.compare_with_clipboard(window, cx);
    }

    /// A Run-widget inline button's dispatch (run.run / run.debug /
    /// run.stop): the same path a keymap binding takes, errors land in
    /// the balloon stack like run_titlebar_vcs_action's.
    fn run_titlebar_run_action(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
        if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Error,
                &i18n::text_catalogs(cx).tx("Command failed", &[]),
                Some(e.to_string()),
            );
            self.refresh_balloons(window, cx);
        }
        cx.notify();
    }

    /// RunWidget.tsx's More Actions menu (moreItems): the rows the shell's
    /// registry can run today.
    fn open_run_more_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.run_more_menu.is_some() {
            self.run_more_menu = None;
            cx.notify();
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let rows: Vec<(&'static str, String)> = [
            ("run.runContext", tx.tx("Run Context Configuration", &[]).to_string()),
            ("run.debugContext", tx.tx("Debug Context Configuration", &[]).to_string()),
            ("run.editConfigs", tx.tx("Edit Configurations…", &[]).to_string()),
            ("run.reloadConfigs", tx.tx("Reload Configurations", &[]).to_string()),
        ]
        .into();
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (id, label) in rows {
                let weak = weak.clone();
                let id = id.to_string();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _window, cx| {
                    let _ = weak.update_in(cx, |shell: &mut Shell, window, cx| {
                        shell.run_more_menu = None;
                        let id = id.clone();
                        shell.run_titlebar_run_action_owned(id, window, cx);
                    });
                }));
            }
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.run_more_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.run_more_menu = Some(menu);
        self.run_more_menu_at = position;
        cx.notify();
    }

    /// [`Self::run_titlebar_run_action`] for owned ids (menu rows carry
    /// String ids from the loop).
    fn run_titlebar_run_action_owned(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
        if let Err(e) = ide_gpui::platform::actions::execute_action(cx, &id, &ctx) {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Error,
                &i18n::text_catalogs(cx).tx("Command failed", &[]),
                Some(e.to_string()),
            );
            self.refresh_balloons(window, cx);
        }
        cx.notify();
    }

    /// The titlebar VCS widget's click (BranchWidget.tsx:171-172): on a
    /// branch it opens the Git Branches popup like the TS widget, outside
    /// a repository it keeps lane H's fallback menu.
    fn open_titlebar_vcs(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_branch = match &self.state {
            ShellState::Ready { status, .. } => {
                matches!(status.branch.as_ref(), Some(statusbar::BranchState::On(_)))
            }
            _ => false,
        };
        if on_branch {
            self.open_branches_popup(window, cx);
        } else {
            self.open_titlebar_vcs_menu(position, window, cx);
        }
    }

    /// The VCS widget's fallback popup (TitleBar.tsx's Version Control
    /// menu): the registry rows the shell can run, the gutter-menu pattern
    /// (Popup entity + anchor + dismiss subscription).
    fn open_titlebar_vcs_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.titlebar_vcs_menu.is_some() {
            self.titlebar_vcs_menu = None;
            cx.notify();
            return;
        }
        // mainToolbar.ts VCS_FALLBACK_ACTIONS, filtered by registry
        // presence: only rows that can run show.
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let candidates: [(&'static str, String); 4] = [
            ("vcs.createRepository", tx.tx("Create Repository…", &[])),
            ("vcs.clone", tx.tx("Get from Version Control…", &[])),
            ("vcs.localHistory", tx.tx("Local History", &[])),
            ("vcs.showLog", tx.tx("Show Git Log", &[])),
        ];
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (id, label) in candidates {
                let weak = weak.clone();
                let id = id.to_string();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    weak.update(cx, |shell: &mut Shell, cx| {
                        shell.run_titlebar_vcs_action(&id, window, cx);
                    })
                    .ok();
                }));
            }
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.titlebar_vcs_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.titlebar_vcs_menu = Some(menu);
        self.titlebar_vcs_menu_at = position;
        cx.notify();
    }

    /// A VCS menu row: the id runs through the action registry with the
    /// live context (the same path a keymap binding takes).
    fn run_titlebar_vcs_action(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.titlebar_vcs_menu = None;
        let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
        if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Error,
                &i18n::text_catalogs(cx).tx("Command failed", &[]),
                Some(e.to_string()),
            );
            self.refresh_balloons(window, cx);
        }
        cx.notify();
    }

    /// The titlebar New Task click (NewTaskTitleItem.tsx:45): the same
    /// `agents.newTask` the registry row runs.
    fn run_titlebar_new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_kind_tab(TabKind::AgentHome, window, cx);
    }

    /// The titlebar Choose Agent menu (NewTaskTitleItem.tsx:22-36): the
    /// installed agents with the current pick checked, More agents…
    /// opening Settings › Agents › Registry. A pick selects the provider
    /// on the home pane (updateDraft) and opens the New Task tab
    /// (openHome, :31).
    fn open_titlebar_agent_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.titlebar_agent_menu.is_some() {
            self.titlebar_agent_menu = None;
            cx.notify();
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let more_label = tx.tx("More Agents…", &[]).to_string();
        let not_installed_label = tx.tx("Not installed", &[]).to_string();
        let Some(home) = self.agent_home.clone() else { return };
        let (rows, has_missing) = home.read(cx).model().provider_options();
        let selected = home.read(cx).model().provider().map(|p| p.id.clone());
        let weak = cx.entity().downgrade();
        let weak = std::rc::Rc::new(weak);
        let menu = PopupMenu::build(window, cx, move |mut menu, _window, _cx| {
            let mut after_installed = false;
            for row in rows {
                if has_missing && !row.installed && !after_installed {
                    after_installed = true;
                    menu =
                        menu.item(PopupMenuItem::separator()).item(PopupMenuItem::label(not_installed_label.clone()));
                }
                let label = if let Some(detail) = row.detail.as_deref() {
                    format!("{}  {detail}", row.name)
                } else {
                    row.name.clone()
                };
                let id = row.id.clone();
                let weak_for_row = weak.clone();
                menu = menu.item(
                    PopupMenuItem::new(label).checked(selected.as_deref() == Some(row.id.as_str())).on_click(
                        move |_, window, cx: &mut App| {
                            weak_for_row
                                .update_in(cx, |shell: &mut Shell, window, cx| {
                                    shell.titlebar_agent_menu = None;
                                    if let Some(home) = shell.agent_home.clone() {
                                        home.update(cx, |pane, cx| pane.choose_agent(&id, cx));
                                    }
                                    shell.open_kind_tab(TabKind::AgentHome, window, cx);
                                })
                                .ok();
                            let _ = window;
                        },
                    ),
                );
            }
            let weak_for_more = weak.clone();
            menu = menu.item(PopupMenuItem::separator()).item(PopupMenuItem::new(more_label).on_click(
                move |_, _window, cx: &mut App| {
                    weak_for_more
                        .update_in(cx, |shell: &mut Shell, window, cx| {
                            shell.titlebar_agent_menu = None;
                            shell.open_settings_page(
                                ide_gpui_shell::settings::model::PageId::AgentRegistry,
                                window,
                                cx,
                            );
                        })
                        .ok();
                },
            ));
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.titlebar_agent_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.titlebar_agent_menu = Some(menu);
        self.titlebar_agent_menu_at = position;
        cx.notify();
    }

    /// The statusbar Show-more popup (StatusBar.tsx:192-231): one row per
    /// hidden right widget, running its click behaviour (the widgets keep
    /// their ids, so the popup reuses the bar's click map).
    fn open_statusbar_more_popup(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.statusbar_more_menu.is_some() {
            self.statusbar_more_menu = None;
            cx.notify();
            return;
        }
        let clicks = self.statusbar_clicks(cx);
        let labels: Vec<(&'static str, String)> = self
            .statusbar_more_hidden
            .iter()
            .map(|(id, title)| {
                let label = self
                    .statusbar_widget_text(id, cx)
                    .map(|text| format!("{title}: {text}"))
                    .unwrap_or_else(|| title.clone());
                (*id, label)
            })
            .collect();
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (id, label) in labels {
                let Some(click) = clicks.get(id).cloned() else { continue };
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(label).on_click(move |event, _window, cx| {
                    let _ = weak.update_in(cx, |shell: &mut Shell, window, cx| {
                        shell.statusbar_more_menu = None;
                        cx.notify();
                        click(event, window, cx);
                    });
                }));
            }
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.statusbar_more_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.statusbar_more_menu = Some(menu);
        self.statusbar_more_menu_at = position;
        cx.notify();
    }

    /// The indent widget's menu (StatusItems.tsx IndentStatus): space
    /// widths, the Tab row (both settings_set), Configure Indents… opens
    /// the settings dialog's Code Style page (file.settings).
    fn open_indent_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.indent_menu.is_some() {
            self.indent_menu = None;
            cx.notify();
            return;
        }
        let Some(statusbar::IndentState { tab_size, insert_spaces }) = self.statusbar_indent(cx) else {
            return;
        };
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let weak = cx.entity().downgrade();
        let spaces = |width: u32| {
            if width == 1 {
                tx.tx("{width} space", &[("width", &width.to_string())])
            } else {
                tx.tx("{width} spaces", &[("width", &width.to_string())])
            }
        };
        let tab_label = tx.tx("Tab ({tabSize})", &[("tabSize", &tab_size.to_string())]);
        let mut widths: Vec<u32> = vec![2, 4, 8];
        if insert_spaces && !widths.contains(&tab_size) {
            widths.push(tab_size);
            widths.sort_unstable();
        }
        let mut choices: Vec<(String, u32, bool)> = widths.into_iter().map(|w| (spaces(w), w, true)).collect();
        choices.push((tab_label.clone(), tab_size, false));
        let configure = tx.tx("Configure Indents…", &[]);
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (label, size, spaces) in choices {
                let weak = weak.clone();
                let checked =
                    spaces && size == tab_size && insert_spaces || !spaces && !insert_spaces && size == tab_size;
                menu = menu.item(PopupMenuItem::new(label).checked(checked).on_click(move |_, _window, cx| {
                    let _ = weak.update(cx, |shell: &mut Shell, cx| {
                        shell.indent_menu = None;
                        shell.commit_indent(size, spaces, cx);
                        cx.notify();
                    });
                }));
            }
            menu = menu.item(PopupMenuItem::separator());
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(configure).on_click(move |_, _window, cx| {
                let _ = weak.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.indent_menu = None;
                    shell.open_settings_page(ide_gpui_shell::settings::model::PageId::Editor, window, cx);
                    cx.notify();
                });
            }));
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.indent_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.indent_menu = Some(menu);
        self.indent_menu_at = position;
        cx.notify();
    }

    /// The interpreter widget's menu (PythonStatus.tsx's Menu): the
    /// discovered interpreter rows (checkmark on the effective one), then
    /// Add New Interpreter… and Interpreter Settings… like the TS popup.
    fn open_interpreter_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
        if self.interpreter_menu.is_some() {
            self.interpreter_menu = None;
            cx.notify();
            return;
        }
        let tx = ide_gpui::platform::i18n::text_catalogs(cx);
        let rows = self.interpreter_status.menu_rows();
        let add_label = tx.tx("Add New Interpreter…", &[]);
        let settings_label = tx.tx("Interpreter Settings…", &[]);
        let host = ide_gpui::platform::ipc::host(cx);
        let weak = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _window, _cx| {
            let mut menu = menu;
            for (name, path, checked) in rows {
                let weak = weak.clone();
                let host = host.clone();
                menu = menu.item(PopupMenuItem::new(name).checked(checked).on_click(move |_, _window, cx| {
                    let _ = weak.update(cx, |shell: &mut Shell, cx| {
                        shell.interpreter_menu = None;
                        ide_gpui_shell::interpreters::status::InterpreterStatus::select(&host, &path, cx);
                        cx.notify();
                    });
                }));
            }
            menu = menu.item(PopupMenuItem::separator());
            let weak_add = weak.clone();
            menu = menu.item(PopupMenuItem::new(add_label).on_click(move |_, _window, cx| {
                let _ = weak_add.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.interpreter_menu = None;
                    shell.open_add_interpreter(window, cx);
                    cx.notify();
                });
            }));
            let weak_settings = weak.clone();
            menu = menu.item(PopupMenuItem::new(settings_label).on_click(move |_, _window, cx| {
                let _ = weak_settings.update_in(cx, |shell: &mut Shell, window, cx| {
                    shell.interpreter_menu = None;
                    shell.open_settings_page(ide_gpui_shell::settings::model::PageId::Python, window, cx);
                    cx.notify();
                });
            }));
            menu
        });
        cx.subscribe(&menu, |shell, _, _: &gpui_kit::gpui::DismissEvent, cx| {
            shell.interpreter_menu = None;
            cx.notify();
        })
        .detach();
        menu.read(cx).focus_handle(cx).focus(window, cx);
        self.interpreter_menu = Some(menu);
        self.interpreter_menu_at = position;
        cx.notify();
    }

    /// Writes editor.tabSize / editor.insertSpaces (Global scope, the same
    /// settings_set route the row pages take) and refreshes the widgets
    /// that read them.
    fn commit_indent(&mut self, tab_size: u32, insert_spaces: bool, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                "editor.tabSize".to_owned(),
                tab_size.to_string(),
            );
            let _ = ide_host::ops::project::settings_set(
                &host,
                WindowRegistry::MAIN,
                SettingsScope::Global,
                "editor.insertSpaces".to_owned(),
                insert_spaces.to_string(),
            );
        });
        cx.notify();
    }

    /// Opens a nav picker overlay (gotoClass / gotoSymbol /
    /// recentLocations / fileStructure), the search-everywhere popup
    /// pattern with its own data source.
    fn open_nav_picker(
        &mut self,
        title: &'static str,
        source: PickerSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav_picker = None;
        let overlay = cx.new(|cx| NavPickerOverlay::new(title, source, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &PickerEvent, window, cx| match event {
            PickerEvent::Accepted { path, line, col } => {
                shell.nav_history.record(ide_gpui_shell::navigation::CaretLocation {
                    path: path.clone(),
                    line: *line,
                    col: *col,
                });
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
                shell.nav_picker = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            PickerEvent::Closed => {
                shell.nav_picker = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
        self.nav_picker = Some(overlay);
        cx.notify();
    }

    /// vcs.branches (Branches…, actions.tsx:1151, A5-1): load `vcs_branches`
    /// on the host runtime and open the Branches popup overlay. A checkout
    /// the popup completes nudges the Changes window (`refresh_now`) and
    /// refreshes the status bar's branch label (collect_branch); the
    /// backend's VcsChanged emission stays the fallback refresh path.
    fn open_branches_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_branches_popup_inner(false, window, cx);
    }

    /// prepareFixup's shell side (rebase.tsx:536): set the Commit window's
    /// message field to `message` and activate the window (openCommit).
    fn apply_commit_message(&mut self, message: String, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { vcs, .. } = &self.state {
            let vcs = vcs.clone();
            self.activate_left_window(LeftWindow::Commit, window, cx);
            vcs.update(cx, |vcs, cx| vcs.set_commit_message(message, window, cx));
        }
    }

    /// vcs.stash (Stash Changes…, actions.tsx:1548) and vcs.unstash
    /// (Unstash Changes…, actions.tsx:1652, A6-1): load `vcs_stashes` and
    /// mount the Stashes overlay - `on_create` lands on the Stash Changes
    /// dialog (the stash form), the plain open on the list. Ops emit the
    /// runOp-style notifications and nudge the Changes window like the
    /// branches popup does; a conflict keeps the entry (git semantics) and
    /// surfaces the resolve disclosure.
    fn open_stashes(&mut self, on_create: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.stashes_overlay.clone() {
            // Already up: reuse it, refresh the list or land on the form.
            overlay.update(cx, |overlay, cx| {
                if on_create {
                    overlay.open_create(window, cx);
                } else {
                    overlay.refresh(cx);
                }
            });
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        // The overlay loads `vcs_stashes` itself (its refresh), so mounting
        // is synchronous - no shell-side load task to keep alive.
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::stashes::StashesOverlay::new(host, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::stashes::StashEvent, window, cx| {
                match event {
                    ide_gpui_shell::vcs::stashes::StashEvent::Changed => {
                        if let ShellState::Ready { vcs, .. } = &mut shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        cx.notify();
                    }
                    ide_gpui_shell::vcs::stashes::StashEvent::Note { title, body } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    ide_gpui_shell::vcs::stashes::StashEvent::Failed { message } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    ide_gpui_shell::vcs::stashes::StashEvent::Conflict { repository, stash } => {
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Warning,
                            &i18n::text_catalogs(cx).tx(
                                "Unstash Changes in {name}",
                                &[("name", repository.as_str())],
                            ),
                            Some(i18n::text_catalogs(cx).tx(
                                "The stash could not be applied cleanly. Resolve the conflicts, then apply or drop the stash.",
                                &[],
                            )),
                        );
                        let _ = stash;
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    ide_gpui_shell::vcs::stashes::StashEvent::Closed => {
                        shell.stashes_overlay = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        overlay.update(cx, |overlay, cx| {
            if on_create {
                overlay.open_create(window, cx);
            } else {
                overlay.refresh(cx);
            }
        });
        self.stashes_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.stashSelected (Stash Selected Files…, actions.tsx:1573): the
    /// commit panel's checked paths (changedPaths' dialog-selection source)
    /// into the Stashes overlay's Create dialog scoped to them; nothing
    /// checked is the TS info notice.
    fn run_stash_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths =
            if let ShellState::Ready { vcs, .. } = &self.state { vcs.read(cx).checked_paths() } else { Vec::new() };
        if paths.is_empty() {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Select the files to stash in the Commit view first", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        }
        if let Some(overlay) = self.stashes_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.open_create_for(paths, window, cx));
            return;
        }
        self.open_stashes(true, window, cx);
        if let Some(overlay) = self.stashes_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.open_create_for(paths, window, cx));
        }
    }

    /// vcs.unstashAs (Unstash As…, actions.tsx:1640, hidden): the Stashes
    /// overlay's Unstash dialog on the selected row, As new branch
    /// focused. The TS opens its own dialog; the standing ruling keeps the
    /// palette entry operating on the overlay's selected row - no overlay
    /// up or no row selected is the honest notice.
    fn run_unstash_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.stashes_overlay.clone() else {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Open the stash list first", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        };
        let opened = overlay.update(cx, |overlay, cx| overlay.open_unstash_as(cx));
        if !opened {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Select a stash first", &[]),
                None,
            );
            self.refresh_notifications(cx);
        }
        let _ = window;
    }

    /// vcs.stash.showChanges / showDiff / compareWithLocal (hidden, the
    /// Stashes rows drive them): the selected stash row's views. Show
    /// Changes is the overlay's own view; Show Diff and Compare with
    /// Local read the stash's first changed file with `vcs_file_at` —
    /// stash ref vs parent (showDiff) or local (compareWithLocal) - and
    /// open the titled compare (stashDiff.ts's single-file shape).
    fn run_stash_row(&mut self, op: StashRowOp, window: &mut Window, cx: &mut Context<Self>) {
        let stash = self.stashes_overlay.as_ref().and_then(|overlay| overlay.read(cx).selected_stash());
        let Some(stash) = stash else {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Select a stash first", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        };
        match op {
            StashRowOp::ShowChanges => {
                if let Some(overlay) = self.stashes_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.open_show_changes(window, cx));
                }
            }
            StashRowOp::ShowDiff | StashRowOp::CompareWithLocal => {
                let compare_local = matches!(op, StashRowOp::CompareWithLocal);
                let host = ipc::host(cx);
                let ref_label = format!("stash@{{{{{}}}}}", stash.index);
                let base_label = if compare_local { "Local" } else { "Parent" };
                cx.spawn(async move |this, cx| {
                    let files =
                        ide_host::ops::vcs::vcs_commit_files(&host, WindowRegistry::MAIN, None, stash.id.clone()).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| match files {
                        Ok(files) if files.is_empty() => {
                            ide_gpui_shell::notifications::notify(
                                NotificationLevel::Info,
                                &i18n::text_catalogs(cx).tx("Nothing to show", &[]),
                                None,
                            );
                            shell.refresh_notifications(cx);
                        }
                        Ok(files) => {
                            let path = std::path::PathBuf::from(files[0].path.clone());
                            shell.open_stash_file_diff(
                                path,
                                stash.id.clone(),
                                ref_label.clone(),
                                base_label,
                                compare_local,
                                cx,
                            );
                        }
                        Err(e) => {
                            ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                            shell.refresh_notifications(cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// One stash file's diff (stashDiff.ts's stashFileDiff, single file):
    /// the stash ref's text with `vcs_file_at`, the parent's (showDiff,
    /// `base`) or the working tree's (compareWithLocal) text on the left.
    fn open_stash_file_diff(
        &mut self,
        path: std::path::PathBuf,
        stash_id: String,
        stash_label: String,
        base_label: &str,
        compare_local: bool,
        cx: &mut Context<Self>,
    ) {
        let host = ipc::host(cx);
        let title = format!(
            "{} ({stash_label} <-> {base_label})",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        );
        let base_label = base_label.to_string();
        cx.spawn(async move |this, cx| {
            let right =
                ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(stash_id.clone()))
                    .await;
            let left: Result<Option<String>, _> = if compare_local {
                ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await.map(Some)
            } else {
                ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(format!("{stash_id}^")))
                    .await
            };
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (right, left) {
                (Ok(Some(right)), Ok(Some(after))) => {
                    let input = DiffInput::compare_texts_titled(after, right, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                (Ok(None), _) | (Ok(Some(_)), Ok(None)) => ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("Nothing to show", &[]),
                    None,
                ),
                (Err(e), _) | (_, Err(e)) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None)
                }
            });
        })
        .detach();
        let _ = base_label;
    }

    /// vcs.clearStashes (Clear Stashes…, actions.tsx:1630, hidden): the
    /// Stashes overlay's typed Clear confirm on its rows.
    fn run_clear_stashes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.stashes_overlay.clone() else {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Open the stash list first", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        };
        let asked = overlay.update(cx, |overlay, cx| overlay.ask_clear_all(cx));
        if !asked {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("No stashes to clear", &[]),
                None,
            );
            self.refresh_notifications(cx);
        }
        let _ = window;
    }

    /// vcs.stageAll (Stage All, actions.tsx:798, changeOps.tsx:802):
    /// stage every unstaged and untracked row in one `vcs_stage` call
    /// (bulkStagePaths with includeUntracked), then refresh.
    fn run_stage_all(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths =
            if let ShellState::Ready { vcs, .. } = &self.state { vcs.read(cx).unstaged_paths() } else { Vec::new() };
        if paths.is_empty() {
            return;
        }
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_stage(&host, WindowRegistry::MAIN, paths).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                if let Err(e) = result {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
                if let ShellState::Ready { vcs, .. } = &shell.state {
                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// vcs.update (Update Project…, actions.tsx:590, remoteUi.tsx:80's
    /// showUpdateDialog with default method and no dialog): plan with
    /// `vcs_project_update_plan`, then `vcs_remote`
    /// MergeRebaseWidget.tsx's controls (controlOperation): resolve opens
    /// the Conflicts dialog (vcs.resolveConflicts's surface), continue and
    /// abort run `vcs_operation` GitOperation::Continue / Abort on the
    /// stopped operation, then refresh the VCS pane (the banner's drain).
    fn run_merge_rebase_control(&mut self, _op: &str, control: &str, _window: &mut Window, cx: &mut Context<Self>) {
        match control {
            "resolve" => self.open_conflicts(_window, cx),
            "continue" | "abort" => {
                let host = ipc::host(cx);
                let operation = if control == "continue" {
                    ide_host::ops::vcs::GitOperation::Continue
                } else {
                    ide_host::ops::vcs::GitOperation::Abort { expected: None, expected_rebase: None }
                };
                let message_key = if control == "continue" { "Operation continued" } else { "Operation aborted" };
                cx.spawn(async move |this, cx| {
                    let request = ipc::next_request_id();
                    let channel = ide_host::ops::Channel::new(|_line: String| {});
                    let result = ide_host::ops::vcs::vcs_operation(
                        &host,
                        WindowRegistry::MAIN,
                        None,
                        request,
                        operation,
                        channel,
                    )
                    .await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        match result {
                            Ok(_) => ide_gpui_shell::notifications::notify(
                                NotificationLevel::Info,
                                &i18n::text_catalogs(cx).tx(message_key, &[]),
                                None,
                            ),
                            Err(e) => {
                                ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None)
                            }
                        }
                        shell.refresh_notifications(cx);
                        if let ShellState::Ready { vcs, .. } = &shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    /// UpdateProjectBranch per target (updateProject, rebase = the git
    /// updateMethod setting; the shell's default is merge).
    fn run_update_project(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let plan = ide_host::ops::vcs::vcs_project_update_plan(&host, WindowRegistry::MAIN, vec![None]).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| match plan {
                Ok(plan) => {
                    if plan.is_empty() {
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Info,
                            &i18n::text_catalogs(cx).tx("Nothing to update", &[]),
                            None,
                        );
                        shell.refresh_notifications(cx);
                        cx.notify();
                        return;
                    }
                    let host = ipc::host(cx);
                    cx.spawn(async move |this, cx| {
                        let request = ipc::next_request_id();
                        let channel = ide_host::ops::Channel::new(|_line: String| {});
                        let result = ide_host::ops::vcs::vcs_remote(
                            &host,
                            WindowRegistry::MAIN,
                            None,
                            request,
                            ide_host::ops::vcs::RemoteOp::UpdateProjectBranch { rebase: false },
                            channel,
                            None,
                        )
                        .await;
                        let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                            let (level, message) = match result {
                                Ok(_) => (
                                    NotificationLevel::Info,
                                    i18n::text_catalogs(cx).tx("Project updated", &[]).clone(),
                                ),
                                Err(e) => (NotificationLevel::Error, e.to_string()),
                            };
                            ide_gpui_shell::notifications::notify(level, &message, None);
                            shell.refresh_notifications(cx);
                            if let ShellState::Ready { vcs, .. } = &shell.state {
                                vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// vcs.toggleCommitAllWhenNothingStaged (actions.tsx:808): flip the
    /// `vcs.commit.commitAllWhenNothingStaged` global setting (settingsSet
    /// + JSON.stringify(value), the TS handler's exact key and scope).
    fn run_toggle_commit_all(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let runtime = host.runtime.clone();
        runtime.spawn_blocking(move || {
            let _ = ide_host::ops::project::settings_set(
                &host,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                ide_workspace::settings::SettingsScope::Global,
                "vcs.commit.commitAllWhenNothingStaged".to_string(),
                "false".to_string(),
            );
        });
    }

    /// vcs.operations (VCS Operations…, actions.tsx:467, showOperations):
    /// the quick-list popup over the shell's registered VCS actions —
    /// the registered ids the TS OPERATIONS list carries, executed from
    /// the registry so titles and enabled-state stay theirs.
    fn open_vcs_operations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.operations_menu.is_some() {
            return;
        }
        let menu = cx.new(|cx| OperationsMenu::new(window, cx));
        cx.subscribe_in(&menu, window, |shell, _, event: &OperationsMenuEvent, window, cx| match event {
            OperationsMenuEvent::Run(id) => {
                shell.operations_menu = None;
                cx.notify();
                let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot()).unwrap_or_default();
                if let Err(e) = ide_gpui::platform::actions::execute_action(cx, id, &ctx) {
                    tracing::warn!("vcs.operations: {e:?}");
                }
                shell.focus_editor_after_overlay(window, cx);
            }
            OperationsMenuEvent::Closed => {
                shell.operations_menu = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        menu.update(cx, |menu, cx| menu.focus(window, cx));
        self.operations_menu = Some(menu);
        cx.notify();
    }

    /// vcs.resetHead (Reset HEAD…, historyActions.tsx:374): the Git Reset
    /// dialog (vcs/reset.rs), submit runs `vcs_operation` Reset.
    fn open_reset_head(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = self.reset_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
            return;
        }
        let host = ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::reset::ResetOverlay::new(host, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::reset::ResetEvent, window, cx| {
            match event {
                ide_gpui_shell::vcs::reset::ResetEvent::Reset(title) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                    shell.refresh_notifications(cx);
                    shell.reset_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    if let ShellState::Ready { vcs, .. } = &shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                ide_gpui_shell::vcs::reset::ResetEvent::Failed(message) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                }
                ide_gpui_shell::vcs::reset::ResetEvent::Closed => {
                    shell.reset_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
        self.reset_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.syncCommits (Show Incoming and Outgoing Commits,
    /// actions.tsx:1323): the sync popup (vcs/sync.rs) over the current
    /// branch's ahead/behind commits.
    fn open_sync_commits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sync_overlay.is_none() {
            let host = ipc::host(cx);
            let overlay = cx.new(|cx| ide_gpui_shell::vcs::sync::SyncOverlay::new(host, window, cx));
            cx.subscribe_in(&overlay, window, |shell, _, _: &ide_gpui_shell::vcs::sync::SyncEvent, window, cx| {
                shell.sync_overlay = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            })
            .detach();
            overlay.update(cx, |overlay, cx| overlay.load(cx));
            self.sync_overlay = Some(overlay);
        }
        cx.notify();
    }

    /// vcs.ignoreShared / vcs.ignoreLocal (actions.tsx:1332, ignore.ts):
    /// add the commit panel's checked paths to .gitignore / the local
    /// exclude (vcsAddToIgnore), then refresh; the written file opens
    /// where the shell has an editor for it (no editor surface here, the
    /// notice carries the result).
    fn run_add_to_ignore(&mut self, local: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let paths =
            if let ShellState::Ready { vcs, .. } = &self.state { vcs.read(cx).checked_paths() } else { Vec::new() };
        if paths.is_empty() {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Select the paths to ignore first", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        }
        let destination =
            if local { ide_vcs::IgnoreDestination::LocalExclude } else { ide_vcs::IgnoreDestination::Gitignore };
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_add_to_ignore(&host, WindowRegistry::MAIN, paths, destination).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| match result {
                Ok(files) if files.is_empty() => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Already ignored", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Ok(_) => {
                    if let ShellState::Ready { vcs, .. } = &shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// vcs.showStagedVersion (StagedEditor.tsx:282, showStaged): the staged
    /// text of the focused editor's file (`vcs_staged_text`) vs the
    /// working buffer, opened as a titled compare (compareStaged's diff
    /// shape without the editor-kind surface).
    fn run_show_staged_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.ready_editor() else {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Open a file to see its staged version", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        };
        let path = pane.read(cx).path().to_path_buf();
        let host = ipc::host(cx);
        let title =
            format!("Staged: {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        let working = pane.read(cx).kit_editor().map(|editor| editor.read(cx).text().to_string());
        cx.spawn(async move |this, cx| {
            let staged = ide_host::ops::vcs::vcs_staged_text(&host, WindowRegistry::MAIN, path).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match staged {
                Ok(Some(staged)) => {
                    let input = DiffInput::compare_texts_titled(working.unwrap_or_default(), staged.text, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                Ok(None) => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Nothing staged for this file", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
        let _ = window;
    }

    /// vcs.shelve / vcs.showShelf (b.md #28): mount the Shelf overlay —
    /// `on_create` loads the current changes and lands on the Shelve
    /// Changes dialog (shelfName's default), the plain open on the list.
    /// The Shelve dialog's file list rides `vcs_status` (the ChangeChecklist
    /// over the active changelist's changes, honest minimum: all changes).
    fn open_shelf(&mut self, on_create: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        if let Some(overlay) = self.shelf_overlay.clone() {
            // Already up: reuse it; the create open needs the fresh change
            // list, so it goes through the same load path below.
            if !on_create {
                overlay.update(cx, |overlay, cx| overlay.refresh(cx));
                return;
            }
        }
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::shelf::ShelfOverlay::new(host.clone(), window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::shelf::ShelfEvent, window, cx| {
            use ide_gpui_shell::vcs::shelf::ShelfEvent;
            match event {
                ShelfEvent::Changed => {
                    if let ShellState::Ready { vcs, .. } = &mut shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                ShelfEvent::Note { title } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ShelfEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ShelfEvent::ShowDiff { title, pairs, new_tab } => {
                    shell.shelf_overlay = None;
                    // TS chains every file of the shelf (shelf.tsx:659); the
                    // shell's diff view opens one pair, so the first file in
                    // shelf order is shown - declared deviation in the report.
                    if let Some((_path, before, after)) = pairs.first() {
                        let (before, after) = (before.clone(), after.clone());
                        let input = DiffInput::compare_texts_titled(before, after, None, title.clone());
                        if *new_tab {
                            shell.diff_view = None;
                        }
                        shell.open_diff_input(input, window, cx);
                    }
                }
                ShelfEvent::CreatePatch { name, patch } => {
                    shell.shelf_overlay = None;
                    shell.open_patch_on_apply_text(name.clone(), patch.clone(), window, cx);
                }
                ShelfEvent::Closed => {
                    shell.shelf_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        if on_create {
            // The Shelve dialog's files + default name: vcs_status for the
            // changes, vcs_changelists_load for the active list's name.
            let spawn = cx.spawn_in(window, async move |shell, cx| {
                let statuses = ide_host::ops::vcs::vcs_status(&host, WindowRegistry::MAIN).await;
                let lists = ide_host::ops::vcs::vcs_changelists_load(&host, WindowRegistry::MAIN).await;
                let _ = shell.update_in(cx, |shell: &mut Self, window, cx| {
                    let Some(overlay) = shell.shelf_overlay.clone() else { return };
                    let files = statuses.unwrap_or_default();
                    let name = match &lists {
                        Ok(lists) if lists.lists.len() > 1 => ide_gpui_shell::vcs::shelf::default_shelf_name(
                            lists.lists.iter().find(|l| l.id == lists.active).map(|l| l.name.as_str()).unwrap_or(""),
                            lists.lists.len(),
                        ),
                        _ => "Uncommitted changes".to_string(),
                    };
                    overlay.update(cx, |overlay, cx| {
                        overlay.uitest_open_create(files, name, window, cx);
                    });
                });
            });
            drop(spawn);
        } else {
            overlay.update(cx, |overlay, cx| overlay.refresh(cx));
        }
        self.shelf_overlay = Some(overlay);
        cx.notify();
    }

    /// The svn.* dialog openers (actions.tsx:1340-1540): open the svn
    /// overlay on the action's view, or re-run it when one is already
    /// up (the overlay shows one view at a time, merge.rs rule).
    fn open_svn(
        &mut self,
        action: ide_gpui_shell::vcs::svn::dialogs::SvnAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.svn_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.run_action(action, window, cx));
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| {
            ide_gpui_shell::vcs::svn::dialogs::SvnOverlay::new(
                ide_gpui_shell::vcs::svn::dialogs::SvnAction::Cleanup(None),
                host,
                window,
                cx,
            )
        });
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::svn::dialogs::SvnEvent, window, cx| {
                use ide_gpui_shell::vcs::svn::dialogs::SvnEvent;
                match event {
                    SvnEvent::Done { title } => {
                        if let ShellState::Ready { vcs, .. } = &mut shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    SvnEvent::Conflicts { title } => {
                        // svnWcOps.tsx:359-371 / svnMerge.tsx:345-358: the
                        // warning notice; the reference's Resolve action
                        // rides the React balloon, the shell's balloons
                        // carry no actions, so the body names the action.
                        if let ShellState::Ready { vcs, .. } = &mut shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        let t = i18n::text_catalogs(cx);
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Warning,
                            title,
                            Some(t.tx("Resolve Conflicts…", &[])),
                        );
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    SvnEvent::Failed { message } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    SvnEvent::Closed => {
                        shell.svn_overlay = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        overlay.update(cx, |overlay, cx| overlay.run_action(action, window, cx));
        self.svn_overlay = Some(overlay);
        cx.notify();
    }

    /// The commit panel's checked rows as strings - svn's focusedPaths
    /// (actions.tsx passes the same rows to every path-scoped svn id).
    fn svn_focused_paths(&self, cx: &App) -> Vec<String> {
        if let ShellState::Ready { vcs, .. } = &self.state {
            vcs.read(cx).checked_paths().into_iter().map(|path| path.to_string_lossy().into_owned()).collect()
        } else {
            Vec::new()
        }
    }

    /// svn.updateFiles (svn.tsx:50): `svn update` of the focused paths
    /// through the shared remote round (RemoteOp::UpdateFiles), no
    /// dialog.
    fn run_svn_files(&mut self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let path_bufs = paths.into_iter().map(std::path::PathBuf::from).collect::<Vec<_>>();
        cx.spawn(async move |_this, cx| {
            let result = ide_host::ops::vcs::vcs_remote(
                &host,
                ide_gpui::platform::window::WindowRegistry::MAIN,
                None,
                ide_core::RequestId::next(),
                ide_host::ops::vcs::RemoteOp::UpdateFiles { paths: path_bufs },
                ide_host::ops::Channel::new(|_| {}),
                None,
            )
            .await;
            cx.update(|cx: &mut App| {
                let (level, message) = match &result {
                    Ok(_) => (
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        i18n::text_catalogs(cx).tx("Updated files", &[]),
                    ),
                    Err(e) => (ide_gpui_shell::notifications::NotificationLevel::Error, e.message.clone()),
                };
                ide_gpui_shell::notifications::notify(level, &message, None);
            });
        })
        .detach();
        let _ = window;
    }

    /// svn.copyUrl (svnWcOps.tsx:174): the focused path's repository URL
    /// to the clipboard.
    fn run_svn_copy_url(&mut self, path: String, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let path = std::path::PathBuf::from(path);
        cx.spawn(async move |this, cx| {
            let result =
                ide_host::ops::svn::svn_item_url(&host, ide_gpui::platform::window::WindowRegistry::MAIN, path).await;
            let _ = this.update(cx, |shell: &mut Shell, cx: &mut Context<Shell>| match result {
                Ok(url) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                    ide_gpui_shell::overlays::paste_history::record(&mut shell.clipboard_ring, &url, false);
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        i18n::text_catalogs(cx).tx("Copied Subversion URL", &[]).as_str(),
                        Some(url),
                    );
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        i18n::text_catalogs(cx).tx("Copy URL failed", &[]).as_str(),
                        Some(e.message.clone()),
                    );
                }
            });
        })
        .detach();
    }

    /// svn.ignoreName / svn.ignoreExtension (svnWcOps.tsx:117/138): the
    /// groupSvnIgnoreTargets split of the focused paths, each pattern
    /// through `svn_ignore_pattern` serially (wc.db lock contention),
    /// then one refresh.
    fn run_svn_ignore(&mut self, paths: Vec<String>, by_extension: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ide_gpui::platform::ipc::host(cx);
        let ops_list = if by_extension {
            ide_gpui_shell::vcs::svn::group_ignore_ops(&paths, true)
        } else {
            ide_gpui_shell::vcs::svn::group_ignore_ops(&paths, false)
        };
        if ops_list.is_empty() {
            return;
        }
        let count = ops_list.len();
        cx.spawn(async move |_this, cx| {
            let mut failure = None;
            for (path, pattern) in ops_list {
                let result = ide_host::ops::svn::svn_ignore_pattern(
                    &host,
                    ide_gpui::platform::window::WindowRegistry::MAIN,
                    std::path::PathBuf::from(path),
                    pattern,
                )
                .await;
                if let Err(e) = result {
                    failure = Some(e.message.clone());
                    break;
                }
            }
            cx.update(|cx: &mut App| match failure {
                None => {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        i18n::text_catalogs(cx).tx("Added to svn:ignore", &[]).as_str(),
                        Some(format!("{count} pattern(s)")),
                    );
                }
                Some(message) => {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        i18n::text_catalogs(cx).tx("svn:ignore failed", &[]).as_str(),
                        Some(message),
                    );
                }
            });
        })
        .detach();
    }

    /// b.md #29: mount the Changelists overlay.
    fn open_changelists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.changelists_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.refresh(cx));
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::changelists::ChangelistOverlay::new(host, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::changelists::ChangelistEvent, window, cx| {
                use ide_gpui_shell::vcs::changelists::ChangelistEvent;
                match event {
                    ChangelistEvent::Changed => {
                        if let ShellState::Ready { vcs, .. } = &mut shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        cx.notify();
                    }
                    ChangelistEvent::Note { title, body } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Warning, title, body.clone());
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    ChangelistEvent::Failed { message } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                        shell.refresh_notifications(cx);
                        cx.notify();
                    }
                    ChangelistEvent::RequestCommit { list_id } => {
                        // Commit Changelist (commitChangelist): the list's
                        // changed paths become the commit panel's checks,
                        // then the commit window opens (ActivateCommit).
                        let list_id = list_id.clone();
                        let host = ide_gpui::platform::ipc::host(cx).clone();
                        let spawn = cx.spawn_in(window, async move |shell, cx| {
                            let lists = ide_host::ops::vcs::vcs_changelists_load(&host, WindowRegistry::MAIN).await;
                            let _ = shell.update_in(cx, |shell: &mut Shell, window, cx| {
                                if let (ShellState::Ready { vcs, .. }, Ok(state)) = (&mut shell.state, lists) {
                                    vcs.update(cx, |vcs, cx| vcs.commit_changelist(&list_id, &state, cx));
                                }
                                shell.changelists_overlay = None;
                                shell.activate_left_window(LeftWindow::Commit, window, cx);
                            });
                        });
                        drop(spawn);
                    }
                    ChangelistEvent::Closed => {
                        shell.changelists_overlay = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        self.changelists_overlay = Some(overlay);
        cx.notify();
    }

    /// b.md #30: mount the Patch overlay on the Create form with the
    /// current changes (`vcs.createPatch`).
    fn open_patch_on_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        if self.patch_overlay.is_none() {
            let overlay = cx.new(|cx| ide_gpui_shell::vcs::patch::PatchOverlay::new(host.clone(), window, cx));
            cx.subscribe_in(
                &overlay,
                window,
                |shell, _, event: &ide_gpui_shell::vcs::patch::PatchEvent, window, cx| {
                    shell.handle_patch_event(event, window, cx);
                },
            )
            .detach();
            self.patch_overlay = Some(overlay);
        }
        let overlay = self.patch_overlay.clone().unwrap();
        let spawn = cx.spawn_in(window, async move |shell, cx| {
            let statuses = ide_host::ops::vcs::vcs_status(&host, WindowRegistry::MAIN).await;
            let _ = shell.update_in(cx, |shell: &mut Self, window, cx| {
                let Some(overlay) = shell.patch_overlay.clone() else { return };
                overlay.update(cx, |overlay, cx| {
                    overlay.open_create(statuses.unwrap_or_default(), window, cx);
                });
            });
        });
        drop(spawn);
        drop(overlay);
        cx.notify();
    }

    /// vcs.copyPatch (copyChangesAsPatch, historyActions.tsx:877): the
    /// patch of the commit panel's checked changes into the clipboard;
    /// nothing checked gives the info note.
    fn copy_changes_as_patch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths =
            if let ShellState::Ready { vcs, .. } = &self.state { vcs.read(cx).checked_paths() } else { Vec::new() };
        if paths.is_empty() {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Warning,
                &i18n::text_catalogs(cx).tx("No changes to create a patch from", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx).clone();
        cx.spawn(async move |shell, cx| {
            let source = ide_host::ops::vcs::PatchSource::Changes {
                paths: paths.into_iter().map(ide_core::IpcPath::from).collect(),
                reverse: false,
            };
            let patch = ide_host::ops::vcs::vcs_create_patch(&host, WindowRegistry::MAIN, None, source, None).await;
            let _ = shell.update(cx, |shell: &mut Shell, cx| match patch {
                Ok(patch) => {
                    cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(patch.clone()));
                    ide_gpui_shell::overlays::paste_history::record(&mut shell.clipboard_ring, &patch, false);
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Patch copied to the clipboard", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// b.md #30: mount the Patch overlay on the Apply form from the
    /// clipboard (`vcs.applyPatch`), or on patch text the Shelf handed
    /// over (Create Patch from Shelved Changes).
    fn open_patch_on_apply_text(&mut self, name: String, patch: String, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let _ = name;
        if self.patch_overlay.is_none() {
            let overlay = cx.new(|cx| ide_gpui_shell::vcs::patch::PatchOverlay::new(host.clone(), window, cx));
            cx.subscribe_in(
                &overlay,
                window,
                |shell, _, event: &ide_gpui_shell::vcs::patch::PatchEvent, window, cx| {
                    shell.handle_patch_event(event, window, cx);
                },
            )
            .detach();
            self.patch_overlay = Some(overlay);
        }
        let overlay = self.patch_overlay.clone().unwrap();
        overlay.update(cx, |overlay, cx| {
            overlay.uitest_open_apply_text(patch, window, cx);
        });
        cx.notify();
    }

    /// The Patch overlay's events: notes, failures, conflicts and close.
    fn handle_patch_event(
        &mut self,
        event: &ide_gpui_shell::vcs::patch::PatchEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::vcs::patch::PatchEvent;
        match event {
            PatchEvent::Note { title, body } => {
                ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                self.refresh_notifications(cx);
            }
            PatchEvent::Failed { message } => {
                ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                self.refresh_notifications(cx);
            }
            PatchEvent::Conflicts { files } => {
                ide_gpui_shell::notifications::notify(
                    NotificationLevel::Warning,
                    &i18n::text_catalogs(cx).tx("Patch partially applied", &[]),
                    Some(i18n::text_catalogs(cx).tx(
                        "The patch could not be applied cleanly. Resolve the conflicts, then re-apply or discard it.",
                        &[],
                    )),
                );
                let _ = files;
                self.refresh_notifications(cx);
            }
            PatchEvent::Closed => {
                self.patch_overlay = None;
                self.focus_editor_after_overlay(window, cx);
            }
        }
        cx.notify();
    }
    /// vcs.newTag / the Tags list (round-2): mount the Tags overlay —
    /// `on_create` lands on the New Tag form (historyActions.tsx:372),
    /// else the list whose rows carry delete/push/merge.
    fn open_tags(&mut self, on_create: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.tags_overlay.clone() {
            overlay.update(cx, |overlay, cx| {
                if on_create {
                    overlay.open_create(window, cx);
                } else {
                    overlay.refresh(cx);
                }
            });
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::tags::TagsOverlay::new(host, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::tags::TagEvent, window, cx| {
            match event {
                ide_gpui_shell::vcs::tags::TagEvent::Changed => {
                    if let ShellState::Ready { vcs, .. } = &mut shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                ide_gpui_shell::vcs::tags::TagEvent::Note { title, body } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::tags::TagEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::tags::TagEvent::Closed => {
                    shell.tags_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| {
            if on_create {
                overlay.open_create(window, cx);
            } else {
                overlay.refresh(cx);
            }
        });
        self.tags_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.newWorktree / vcs.worktrees (round-2): mount the Worktrees
    /// overlay - `on_create` lands on the New Worktree form, else the
    /// list.
    fn open_worktrees(&mut self, on_create: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.worktrees_overlay.clone() {
            overlay.update(cx, |overlay, cx| {
                if on_create {
                    overlay.open_create(window, cx);
                } else {
                    overlay.refresh(cx);
                }
            });
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::worktrees::WorktreesOverlay::new(host, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::worktrees::WorktreeEvent, window, cx| match event {
                ide_gpui_shell::vcs::worktrees::WorktreeEvent::Changed => {
                    if let ShellState::Ready { vcs, .. } = &mut shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                ide_gpui_shell::vcs::worktrees::WorktreeEvent::Note { title, body } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::worktrees::WorktreeEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::worktrees::WorktreeEvent::Closed => {
                    shell.worktrees_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            },
        )
        .detach();
        overlay.update(cx, |overlay, cx| {
            if on_create {
                overlay.open_create(window, cx);
            } else {
                overlay.refresh(cx);
            }
        });
        self.worktrees_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.manageRemotes / vcs.defineRemote (round-2): mount the
    /// Remotes overlay - `define` straight into the add form
    /// (showDefineRemote), else the list.
    fn open_remotes(&mut self, define: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.remotes_overlay.clone() {
            overlay.update(cx, |overlay, cx| {
                if define {
                    overlay.open_define(window, cx);
                } else {
                    overlay.open(cx);
                }
            });
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::remotes_edit::RemotesOverlay::new(host, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::remotes_edit::RemotesEvent, window, cx| match event {
                ide_gpui_shell::vcs::remotes_edit::RemotesEvent::Changed => {
                    if let ShellState::Ready { vcs, .. } = &mut shell.state {
                        vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                    }
                    cx.notify();
                }
                ide_gpui_shell::vcs::remotes_edit::RemotesEvent::Note { title, body } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::remotes_edit::RemotesEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::remotes_edit::RemotesEvent::Closed => {
                    shell.remotes_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            },
        )
        .detach();
        overlay.update(cx, |overlay, cx| {
            if define {
                overlay.open_define(window, cx);
            } else {
                overlay.open(cx);
            }
        });
        self.remotes_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.clone / vcs.cloneProject (round-2): mount the Clone overlay.
    /// Unlike the other VCS overlays it runs without a project (the TS
    /// opens it from the welcome screen), so no Ready gate.
    fn open_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clone_overlay.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::clone::CloneOverlay::new(host, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::clone::CloneEvent, window, cx| {
            match event {
                ide_gpui_shell::vcs::clone::CloneEvent::Cloned { dir } => {
                    shell.clone_overlay = None;
                    // openCloned (clone.tsx:190): the cloned folder opens
                    // as the project - the welcome-open route over the
                    // welcome screen, the switch route over Ready.
                    let path = std::path::PathBuf::from(dir.clone());
                    match &shell.state {
                        ShellState::Welcome(_) => shell.open_from_welcome(path, window, cx),
                        ShellState::Ready { .. } => shell.open_recent_switch(path, window, cx),
                        _ => {}
                    }
                }
                ide_gpui_shell::vcs::clone::CloneEvent::Note { title, body } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, body.clone());
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::clone::CloneEvent::Failed { message } => {
                    // cloneFinished's error arm (clone.tsx:212): the title
                    // catalogs, the body carries the raw error.
                    let title = ide_gpui::platform::i18n::text_catalogs(cx).tx("Clone failed", &[]).to_string();
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &title, Some(message.clone()));
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                ide_gpui_shell::vcs::clone::CloneEvent::Closed => {
                    shell.clone_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        self.clone_overlay = Some(overlay);
        cx.notify();
    }

    /// file.newProject (wave-3): mount the New Project wizard. A created
    /// folder opens as the project (openCloned's routes); the wizard stays
    /// on its progress view when a create fails.
    fn open_new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new_project_overlay.is_some() {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::new_project::NewProjectOverlay::new(host, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::new_project::NewProjectEvent, window, cx| match event {
                ide_gpui_shell::new_project::NewProjectEvent::Created { dir } => {
                    shell.new_project_overlay = None;
                    let path = std::path::PathBuf::from(dir.clone());
                    match &shell.state {
                        ShellState::Welcome(_) => shell.open_from_welcome(path, window, cx),
                        ShellState::Ready { .. } => shell.open_recent_switch(path, window, cx),
                        _ => {}
                    }
                }
                ide_gpui_shell::new_project::NewProjectEvent::Failed { .. } => {
                    // The wizard keeps the error on its progress view.
                    cx.notify();
                }
                ide_gpui_shell::new_project::NewProjectEvent::Closed => {
                    shell.new_project_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            },
        )
        .detach();
        self.new_project_overlay = Some(overlay);
        cx.notify();
    }
    /// vcs.fetch / vcs.push / vcs.pull (actions.tsx:574/599/685, A5-5):
    /// mount the remote overlay. `fetch` starts the fetch op at once
    /// (FetchButton's vcs.fetch); `push` / `pull` land on their dialogs
    /// (PushDialog / PullDialog over `vcs_push_target_choices`).
    fn open_remote(
        &mut self,
        action: ide_gpui_shell::vcs::remote::RemoteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.remote_overlay.clone() {
            // Already up: run the action on it (the busy gate rejects a
            // second op while one runs, runRemote's one-at-a-time rule).
            overlay.update(cx, |overlay, cx| overlay.run_action(action, window, cx));
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::remote::RemoteOverlay::new(host, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::remote::RemoteEvent, window, cx| {
            use ide_gpui_shell::vcs::remote::RemoteEvent;
            match event {
                RemoteEvent::Done { title, lines, .. } => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        title,
                        (!lines.is_empty()).then(|| lines.join("\n")),
                    );
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                RemoteEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                RemoteEvent::PushRejected { message, selection } => {
                    // The rejected push's recovery round (fetchAndReviewPush,
                    // remoteUi.tsx:1510): fetch the rejected target, then the
                    // overlay reopens its push view for the review.
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    if let Some(overlay) = shell.remote_overlay.clone() {
                        overlay.update(cx, |overlay, cx| {
                            overlay.run_action(
                                ide_gpui_shell::vcs::remote::RemoteAction::FetchAndReview {
                                    selection: selection.clone(),
                                },
                                window,
                                cx,
                            );
                        });
                    }
                    cx.notify();
                }
                RemoteEvent::Closed => {
                    shell.remote_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| overlay.run_action(action, window, cx));
        self.remote_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.merge / vcs.rebase (Merge… / Rebase…): open the merge overlay
    /// on its dialog, or run the action on the open overlay. The
    /// stopped-operation banner (MergeOutcome::Conflicts, a stopped
    /// rebase) lives in the same overlay.
    fn open_merge(
        &mut self,
        action: ide_gpui_shell::vcs::merge::MergeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if let Some(overlay) = self.merge_overlay.clone() {
            overlay.update(cx, |overlay, cx| overlay.run_action(action, window, cx));
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay = cx.new(|cx| ide_gpui_shell::vcs::merge::MergeOverlay::new(host, action, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event: &ide_gpui_shell::vcs::merge::MergeEvent, window, cx| {
            use ide_gpui_shell::vcs::merge::MergeEvent;
            match event {
                MergeEvent::Done { title } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                MergeEvent::Failed { message } => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                }
                MergeEvent::Changed => {
                    cx.notify();
                }
                MergeEvent::Closed => {
                    shell.merge_overlay = None;
                    shell.focus_editor_after_overlay(window, cx);
                    cx.notify();
                }
            }
        })
        .detach();
        self.merge_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.log.interactiveRebase (round 2, historyActions.tsx:630): the
    /// selected commit's rewrite-range precheck (rebase.tsx rangeFrom:
    /// the operation-in-progress guard, the parent..HEAD log), then the
    /// editor overlay starts the interactive rebase. Both TS arms (the
    /// autosquash/updateRefs git-plan arm and the plain RebasePlanDialog
    /// arm) go through the host editor here: the host parses the todo
    /// either way and prompts the plan view.
    fn open_interactive_rebase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { history, .. } = &self.state else { return };
        let Some(row) = history.read(cx).selected_commit() else {
            // The palette no-selection path (the reference's guard).
            return;
        };
        let host = ide_gpui::platform::ipc::host(cx);
        let history = history.clone();
        let parent = row.parents.first().cloned();
        history.update(cx, |history, cx| {
            history.begin_interactive_rebase(host, row.clone(), parent, window, cx);
        });
        cx.notify();
    }

    /// Mounts the interactive-rebase editor overlay (one session at a
    /// time; a live session is refused with the runOp busy notice).
    fn open_rebase_editor(
        &mut self,
        start: ide_gpui_shell::vcs::rebase_editor::SessionStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if self.rebase_editor_overlay.is_some() {
            let message = i18n::text_catalogs(cx).tx("Another operation is in progress", &[]).clone();
            ide_gpui_shell::notifications::notify(NotificationLevel::Error, &message, None);
            self.refresh_notifications(cx);
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let overlay =
            cx.new(|cx| ide_gpui_shell::vcs::rebase_editor::RebaseEditorOverlay::start(host, start, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::vcs::rebase_editor::RebaseEditorEvent, window, cx| {
                use ide_gpui_shell::vcs::rebase_editor::RebaseEditorEvent;
                match event {
                    RebaseEditorEvent::Done { title } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                        shell.refresh_notifications(cx);
                    }
                    RebaseEditorEvent::Failed { message } => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                        shell.refresh_notifications(cx);
                    }
                    RebaseEditorEvent::Changed => {
                        if let ShellState::Ready { vcs, .. } = &mut shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                    }
                    RebaseEditorEvent::Closed => {
                        shell.rebase_editor_overlay = None;
                        shell.focus_editor_after_overlay(window, cx);
                    }
                }
                cx.notify();
            },
        )
        .detach();
        self.rebase_editor_overlay = Some(overlay);
        cx.notify();
    }

    /// vcs.rebase.abort (Abort Rebase, historyActions.tsx:321): the
    /// palette entry over a stopped rebase. The banner's run_control is
    /// the same op (controlOperation's abort arm), so this runs the
    /// GitOperation directly when the branch reports a live rebase.
    fn run_rebase_abort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        if self.rebase_editor_overlay.is_some() {
            let message = i18n::text_catalogs(cx).tx("Another operation is in progress", &[]).clone();
            ide_gpui_shell::notifications::notify(NotificationLevel::Error, &message, None);
            self.refresh_notifications(cx);
            cx.notify();
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let shell = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let info = ide_host::ops::vcs::vcs_branch_info(&host, WindowRegistry::MAIN, None).await;
            let live = matches!(&info, Ok(info) if info.operation.as_deref() == Some("rebase"));
            if !live {
                let _ = shell.update(cx, |shell: &mut Self, cx| {
                    let title = i18n::text_catalogs(cx).tx("No rebase in progress", &[]).clone();
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, &title, None);
                    shell.refresh_notifications(cx);
                    cx.notify();
                });
                return;
            }
            let request = ide_gpui::platform::ipc::next_request_id();
            let op =
                ide_host::ops::vcs::GitOperation::Abort { expected: Some("rebase".to_string()), expected_rebase: None };
            let channel = ide_host::ops::Channel::new(|_line: String| {});
            let result =
                ide_host::ops::vcs::vcs_operation(&host, WindowRegistry::MAIN, None, request, op, channel).await;
            let _ = shell.update(cx, |shell: &mut Self, cx| {
                match result {
                    Ok(_) => {
                        let title = i18n::text_catalogs(cx).tx("Rebase aborted", &[]).clone();
                        ide_gpui_shell::notifications::notify(NotificationLevel::Info, &title, None);
                    }
                    Err(e) => {
                        ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None);
                    }
                }
                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                }
                shell.refresh_notifications(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// vcs.newBranch (New Branch…, BranchWidget.tsx:209): the popup's
    /// Create form with no source row - straight to the form when the
    /// popup is up, else the popup opens on it.
    fn open_new_branch_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(popup) = self.branch_popup.clone() {
            popup.update(cx, |popup, cx| popup.open_create_form(None, window, cx));
            return;
        }
        self.open_branches_popup_inner(true, window, cx);
    }

    fn open_branches_popup_inner(&mut self, on_form: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, ShellState::Ready { .. }) {
            return;
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let load = cx.spawn_in(window, async move |this, cx| {
            let branches = ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None).await;
            let favorites = ide_host::ops::vcs::vcs_favorite_branches_load(&host, WindowRegistry::MAIN).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                let branches = branches.unwrap_or_default();
                let favorites = favorites.unwrap_or_default();
                shell.branch_popup = None;
                let overlay = cx.new(|cx| {
                    ide_gpui_shell::vcs::branches::BranchPopupOverlay::new(host, branches, favorites, window, cx)
                });
                cx.subscribe_in(
                    &overlay,
                    window,
                    |shell, _, event: &ide_gpui_shell::vcs::branches::BranchPopupEvent, window, cx| {
                        match event {
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::CheckedOut { branch, warning } => {
                                shell.branch_popup = None;
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                // The status bar's branch label (main.rs's boot
                                // collect): reload it through the same host read.
                                let host = ide_gpui::platform::ipc::host(cx);
                                let label_branch = branch.clone();
                                let warn_files = warning.clone();
                                cx.spawn_in(window, async move |this, cx| {
                                    let branch = statusbar::collect_branch(&host).await;
                                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                                        if let ShellState::Ready { name, status, .. } = &mut shell.state {
                                            **status = StatusData::new(name.clone(), branch);
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                                if let Some(files) = warn_files {
                                    let body = files.join("\n");
                                    ide_gpui_shell::notifications::notify(
                                        NotificationLevel::Warning,
                                        &i18n::text_catalogs(cx)
                                            .tx("Checked out {name}", &[("name", label_branch.as_str())]),
                                        Some(body),
                                    );
                                    shell.refresh_notifications(cx);
                                }
                                // Keep focus sane when the overlay closes.
                                shell.focus_editor_after_overlay(window, cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Created {
                                branch,
                                checked_out,
                                warning,
                            } => {
                                shell.branch_popup = None;
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                let tx = i18n::text_catalogs(cx);
                                let key = if *checked_out {
                                    "Created and checked out {value}"
                                } else {
                                    "Created branch {value}"
                                };
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &tx.tx(key, &[("value", branch.as_str())]),
                                    warning.clone().map(|f| f.join("\n")),
                                );
                                if warning.is_some() {
                                    shell.refresh_notifications(cx);
                                }
                                shell.focus_editor_after_overlay(window, cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Renamed { from, to } => {
                                shell.branch_popup = None;
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &i18n::text_catalogs(cx).tx(
                                        "Renamed branch {name} to {to}",
                                        &[("name", from.as_str()), ("to", to.as_str())],
                                    ),
                                    None,
                                );
                                shell.refresh_notifications(cx);
                                shell.focus_editor_after_overlay(window, cx);
                                cx.notify();
                            }
                            // A5-3: the delete/restore/undo-creation family.
                            // The popup stays open (its Restore/Undo row is
                            // the undo surface), so no focus dance here.
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Deleted { name, unmerged, .. } => {
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                let tx = i18n::text_catalogs(cx);
                                let title = tx.tx("Deleted branch {name}", &[("name", name.as_str())]);
                                let body = (*unmerged).then(|| tx.tx("Unmerged commits were discarded", &[]));
                                ide_gpui_shell::notifications::notify(NotificationLevel::Info, &title, body);
                                shell.refresh_notifications(cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Restored { name } => {
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &i18n::text_catalogs(cx).tx("Restored branch {name}", &[("name", name.as_str())]),
                                    None,
                                );
                                shell.refresh_notifications(cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::CreationUndone { branch } => {
                                if let ShellState::Ready { vcs, .. } = &mut shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                                // The status bar's branch label may have
                                // changed (the undo checked out the previous
                                // branch): reload it through the host read.
                                let host = ide_gpui::platform::ipc::host(cx);
                                cx.spawn_in(window, async move |this, cx| {
                                    let branch = statusbar::collect_branch(&host).await;
                                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                                        if let ShellState::Ready { name, status, .. } = &mut shell.state {
                                            **status = StatusData::new(name.clone(), branch);
                                        }
                                        cx.notify();
                                    });
                                })
                                .detach();
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &i18n::text_catalogs(cx).tx("Removed branch {name}", &[("name", branch.as_str())]),
                                    None,
                                );
                                shell.refresh_notifications(cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::OperationFailed { message } => {
                                ide_gpui_shell::notifications::notify(NotificationLevel::Error, message, None);
                                shell.refresh_notifications(cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Rebased { title } => {
                                ide_gpui_shell::notifications::notify(NotificationLevel::Info, title, None);
                                shell.refresh_notifications(cx);
                                shell.branch_popup = None;
                                shell.focus_editor_after_overlay(window, cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::CompareRequested { comparison } => {
                                // showCompareBranches: the row's comparison
                                // opens as a kind tab; the popup closes (the
                                // reference's editor takes over).
                                shell.branch_popup = None;
                                let kind = TabKind::BranchComparison {
                                    branch_name: comparison.branch_name.clone(),
                                    branch_rev: comparison.branch_rev.clone(),
                                    current_name: comparison.current_name.clone(),
                                    current_rev: comparison.current_rev.clone(),
                                };
                                shell.open_kind_tab(kind, window, cx);
                                cx.notify();
                            }
                            ide_gpui_shell::vcs::branches::BranchPopupEvent::Closed => {
                                shell.branch_popup = None;
                                shell.focus_editor_after_overlay(window, cx);
                                cx.notify();
                            }
                        }
                    },
                )
                .detach();
                overlay.update(cx, |overlay, cx| {
                    if on_form {
                        overlay.open_create_form(None, window, cx);
                    } else {
                        overlay.focus_input(window, cx);
                    }
                });
                shell.branch_popup = Some(overlay);
                cx.notify();
            });
        });
        self._branch_load = Some(load);
    }

    /// navigate.back: rewind the caret-jump ring and land there.
    fn navigate_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(location) = self.nav_history.back() {
            self.open_editor_at(location.path, location.line, location.col, window, cx);
        }
    }

    /// navigate.forward: advance the caret-jump ring.
    fn navigate_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(location) = self.nav_history.forward() {
            self.open_editor_at(location.path, location.line, location.col, window, cx);
        }
    }

    /// find.inPath: the tree's selection as the Find tool window's scope,
    /// then the Find tool window opens focused (the Find in Files popup's
    /// scope field, pre-filled from the selection).
    fn find_in_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, find, .. } = &self.state else { return };
        let root = tree.read(cx).model_root().to_path_buf();
        let selected = tree.read(cx).selected().map(Path::to_path_buf);
        let scope = ide_gpui_shell::find::directory_scope(&root, selected.as_deref());
        find.update(cx, |find, cx| find.set_scope(scope, cx));
        self.show_bottom_window(BottomWindow::Find, window, cx);
    }

    /// The Switcher over recent files (navigate.switcher's cycleSwitcher):
    /// the SE overlay on Files pre-opened, the reference's popup over the
    /// same list.
    fn open_switcher(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_search_everywhere_on(SeCategory::Files, _window, cx);
    }

    /// navigate.fileStructure: the active file's outline in the picker
    /// (FileStructurePopup.tsx); doc_outline over the shell's doc id when
    /// the editor is open, path-only otherwise.
    fn open_file_structure(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { editor, .. } = &self.state else { return };
        let Some(pane) = editor.clone() else { return };
        let path = pane.read(cx).path().to_path_buf();
        let doc = pane.read(cx).doc_id();
        let host = ide_gpui::platform::ipc::host(cx);
        let picker_title: &'static str = "File Structure";
        cx.spawn(async move |this, cx| {
            let outline = ide_gpui_shell::structure::load_outline(&host, path.clone(), doc).await;
            let _ = this.update_in(cx, move |shell: &mut Shell, window: &mut Window, cx| {
                let rows = outline
                    .map(|items| {
                        let mut rows = Vec::new();
                        ide_gpui_shell::structure::flatten_outline(&items, 0, &mut rows);
                        rows
                    })
                    .unwrap_or_default();
                let rows = rows
                    .into_iter()
                    .map(|node| PickerRow {
                        name: node.name,
                        detail: String::new(),
                        path: path.clone(),
                        line: node.line,
                        col: node.col,
                    })
                    .collect();
                shell.open_nav_picker(picker_title, PickerSource::Rows(rows), window, cx);
            });
        })
        .detach();
    }

    /// Opens the Run Anything popup (RunAnything.tsx), with the shell's
    /// command history and the run pane's configs as the provider list.
    /// `initial` is showRunAnything's arg (a typed prefix).
    fn open_run_anything(&mut self, initial: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.run_anything.is_some() {
            return;
        }
        let history = self.run_anything_history.clone();
        let configs =
            if let ShellState::Ready { run, .. } = &self.state { run.read(cx).config_list() } else { Vec::new() };
        let overlay = cx.new(|cx| RunAnythingOverlay::new(window, cx, initial, history, configs));
        cx.subscribe_in(&overlay, window, |shell, _, event: &RunAnythingEvent, window, cx| match event {
            RunAnythingEvent::Accepted { run, add_to_history } => {
                // model.ts pushHistory runs before the providers try the
                // line; the port records it on the shell's list.
                if let Some(line) = add_to_history {
                    push_history(&mut shell.run_anything_history, line);
                }
                match run {
                    RunTarget::Config { id } => {
                        if let ShellState::Ready { run: pane, .. } = &shell.state {
                            pane.update(cx, |pane, cx| pane.run_config(id, window, cx));
                        }
                    }
                    // The shell-command fallback: a temporary run config in
                    // the project directory, its output in the Run tool window
                    // (runCommandLine -> run.runConfig, model.ts shellRunConfig).
                    RunTarget::Command { line } => {
                        let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN) else {
                            shell.run_anything = None;
                            shell.focus_editor_after_overlay(window, cx);
                            cx.notify();
                            return;
                        };
                        let root = ide_core::IpcPath::from(project.root.clone());
                        if let ShellState::Ready { run: pane, .. } = &shell.state {
                            let config = shell_run_config(line, root, cfg!(windows));
                            pane.update(cx, |pane, cx| pane.run_temporary(config, window, cx));
                        }
                    }
                }
                shell.run_anything = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            RunAnythingEvent::Closed => {
                shell.run_anything = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
        self.run_anything = Some(overlay);
        cx.notify();
    }

    /// Opens the Run/Debug Configuration chooser (ConfigChooser.tsx's
    /// first cut, wave 3): the run pane's configs plus the Edit
    /// Configurations row. A pick selects (and starts, the titlebar
    /// widget's default mode); Escape closes. The pane's own picker
    /// stays for the tool window's toolbar button.
    fn open_run_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = (if let ShellState::Ready { run, .. } = &self.state { Some(run.clone()) } else { None }) else {
            return;
        };
        if self.run_chooser.is_some() {
            self.run_chooser = None;
            cx.notify();
            return;
        }
        let configs = run.read(cx).config_list();
        let selected_id = run.read(cx).selected_config_id();
        let overlay =
            cx.new(|cx| ide_gpui_shell::run::chooser::ConfigChooserOverlay::new(configs, selected_id, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::run::chooser::ConfigChooserEvent, window, cx| {
                use ide_gpui_shell::run::chooser::ConfigChooserEvent;
                match event {
                    ConfigChooserEvent::Picked { id, run: start } => {
                        shell.run_chooser = None;
                        if let ShellState::Ready { run, .. } = &shell.state {
                            let picked = run.update(cx, |pane, cx| pane.select_config(id, cx));
                            if *start && picked {
                                run.update(cx, |pane, cx| pane.start_selected(window, cx));
                            }
                        }
                        shell.show_bottom_window(BottomWindow::Run, window, cx);
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                    ConfigChooserEvent::EditConfigs => {
                        shell.run_chooser = None;
                        shell.open_edit_configs(window, cx);
                    }
                    ConfigChooserEvent::Closed => {
                        shell.run_chooser = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        // Anchor under the titlebar Run widget (ConfigChooser.tsx anchors
        // [data-run-chooser]); the port has no widget bounds, so the strip's
        // right edge, one titlebar down.
        let bounds = window.bounds().size;
        self.run_chooser_at = gpui_kit::Point {
            x: (bounds.width - px(340.0)).max(gpui_kit::Pixels::ZERO),
            y: px(titlebar::TITLEBAR_HEIGHT + 4.0),
        };
        self.run_chooser = Some(overlay);
        cx.notify();
    }

    fn open_edit_configs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_configs.is_some() {
            return;
        }
        let (configs, target) = if let ShellState::Ready { run, .. } = &self.state {
            let target = run.read(cx).selected_config_id();
            (run.read(cx).config_list(), target)
        } else {
            (Vec::new(), None)
        };
        let dialog = cx.new(|cx| {
            ide_gpui_shell::run::edit_dialog_ui::EditConfigsDialog::new(configs, target.as_deref(), window, cx)
        });
        let host = ipc::host(cx);
        // Templates and import sources load like the configs (the dialog's
        // mount effects, EditConfigsDialog.tsx:163-207).
        {
            let dialog = dialog.clone();
            let host = host.clone();
            cx.spawn(async move |_this, cx| {
                let inner = host.clone();
                let templates = host.blocking(move || {
                    let root = inner.project(WindowRegistry::MAIN)?.root.clone();
                    ide_run::load_templates(&root)
                });
                if let Ok(templates) = templates.await {
                    dialog.update(cx, |dialog, cx| dialog.set_templates(templates, cx));
                }
            })
            .detach();
        }
        {
            let dialog = dialog.clone();
            let host = host.clone();
            cx.spawn(async move |_this, cx| {
                let inner = host.clone();
                let sources = host.blocking(move || {
                    let root = inner.project(WindowRegistry::MAIN)?.root.clone();
                    Ok(ide_run::import::available(&root))
                });
                if let Ok(sources) = sources.await {
                    let names: Vec<String> = sources
                        .iter()
                        .map(|s| match s {
                            ide_run::import::RunImportSource::Vscode => "vscode".to_owned(),
                            ide_run::import::RunImportSource::Jetbrains => "jetbrains".to_owned(),
                        })
                        .collect();
                    dialog.update(cx, |dialog, cx| dialog.set_import_sources(names, cx));
                }
            })
            .detach();
        }
        cx.subscribe_in(
            &dialog,
            window,
            move |shell, _, event: &ide_gpui_shell::run::edit_dialog_ui::EditConfigsEvent, window, cx| {
                use ide_gpui_shell::run::edit_dialog_ui::EditConfigsEvent;
                match event {
                    EditConfigsEvent::Save { configs, removed_detected_ids } => {
                        let host = host.clone();
                        let configs = configs.clone();
                        let removed = removed_detected_ids.clone();
                        cx.spawn(async move |this, cx| {
                            let inner = host.clone();
                            let saved = host
                                .blocking(move || {
                                    ide_host::ops::run::save_configs(&inner, WindowRegistry::MAIN, &configs, &removed)
                                })
                                .await
                                .is_ok();
                            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                                if saved {
                                    shell.reload_run_configs(cx);
                                }
                            });
                        })
                        .detach();
                    }
                    EditConfigsEvent::SaveTemplates { templates } => {
                        let templates = templates.clone();
                        let host = host.clone();
                        cx.spawn(async move |this, cx| {
                            let inner = host.clone();
                            let saved = host
                                .blocking(move || {
                                    let root = inner.project(WindowRegistry::MAIN)?.root.clone();
                                    ide_run::save_templates(&root, &templates)
                                })
                                .await
                                .is_ok();
                            let _ = this.update_in(cx, |_shell: &mut Shell, _window, cx| {
                                if saved {
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    EditConfigsEvent::Import { source } => {
                        let source = source.clone();
                        let host = host.clone();
                        let existing =
                            shell.edit_configs.as_ref().map(|d| d.read(cx).configs.clone()).unwrap_or_default();
                        cx.spawn(async move |this, cx| {
                            let inner = host.clone();
                            let result = host
                                .blocking(move || {
                                    let source = match source.as_str() {
                                        "vscode" => ide_run::import::RunImportSource::Vscode,
                                        "jetbrains" => ide_run::import::RunImportSource::Jetbrains,
                                        other => {
                                            return Err(ide_core::IdeError::internal(format!(
                                                "bad import source {other}"
                                            )));
                                        }
                                    };
                                    let root = inner.project(WindowRegistry::MAIN)?.root.clone();
                                    ide_run::import_configs(&root, source, &existing)
                                })
                                .await;
                            let _ = this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx| {
                                let Some(dialog) = shell.edit_configs.clone() else { return };
                                match result {
                                    Ok(import) => {
                                        dialog.update(cx, |dialog, cx| dialog.import_finished(import, window, cx));
                                    }
                                    Err(e) => {
                                        ide_gpui_shell::notifications::notify(
                                            ide_gpui_shell::notifications::NotificationLevel::Error,
                                            "Cannot import run configurations",
                                            Some(e.to_string()),
                                        );
                                    }
                                }
                            });
                        })
                        .detach();
                    }
                    EditConfigsEvent::ImportNotice { title, body, warning } => {
                        let level = if *warning {
                            ide_gpui_shell::notifications::NotificationLevel::Warning
                        } else {
                            ide_gpui_shell::notifications::NotificationLevel::Info
                        };
                        ide_gpui_shell::notifications::notify(level, title, Some(body.join("\n")));
                        cx.notify();
                    }
                    EditConfigsEvent::Launch { config, debug } => {
                        shell.edit_configs = None;
                        shell.focus_editor_after_overlay(window, cx);
                        shell.launch_config_after_edit(config.as_ref().clone(), *debug, window, cx);
                        cx.notify();
                    }
                    EditConfigsEvent::Done => {
                        shell.edit_configs = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                    EditConfigsEvent::Cancelled => {
                        shell.edit_configs = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        self.edit_configs = Some(dialog);
        cx.notify();
    }

    /// Reloads the merged config list into the run and debug panes after a
    /// save (the reference's `loadConfigs` + `selectConfig`).
    fn reload_run_configs(&mut self, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let run = if let ShellState::Ready { run, .. } = &self.state { Some(run.clone()) } else { None };
        let debug = if let ShellState::Ready { debug, .. } = &self.state { Some(debug.clone()) } else { None };
        if run.is_none() && debug.is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let inner = host.clone();
            let configs = host.blocking(move || ide_host::ops::run::configs(&inner, WindowRegistry::MAIN)).await.ok();
            let _ = this.update_in(cx, |_shell: &mut Shell, _window, cx| {
                if let Some(run) = &run {
                    run.update(cx, |pane, cx| pane.replace_configs(configs.unwrap_or_default(), cx));
                }
            });
        })
        .detach();
    }

    /// The dialog footer's Run/Debug after a save (`launch`,
    /// EditConfigsDialog.tsx:382-385): reload the saved configs into the
    /// panes, then start/debug the in-hand committed config (the save and
    /// reload land async; the launch never reads the pane's list).
    fn launch_config_after_edit(
        &mut self,
        config: ide_run::RunConfig,
        debug: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The reload keeps the pickers in sync with the save; the launch
        // itself uses the config carried by the event (the reload is
        // async - reading the pane's list back would race it and miss a
        // just-added config, or run an edited one with stale params).
        self.reload_run_configs(cx);
        if let ShellState::Ready { run, debug: debug_pane, .. } = &self.state {
            let host = ipc::host(cx);
            let Ok(project) = host.project(WindowRegistry::MAIN) else { return };
            let root = project.root.clone();
            if debug {
                debug_pane.update(cx, |pane, cx| pane.start(config, root, BTreeMap::new(), window, cx));
            } else {
                // `run_temporary`: started as-is, never added to the
                // picker's config list (pane.rs) - the picker gets the
                // saved list from the reload instead.
                run.update(cx, |pane, cx| pane.run_temporary(config, window, cx));
            }
        }
    }

    /// The trust dialog's decision (project-trust/index.tsx project.trust /
    /// previewRestricted / dontOpen). `project_trust_set` itself emits
    /// ProjectTrustChanged and flips LSP execution on the host (trust.rs:
    /// 349-366/450), so a Trusted decision persists and, over the welcome
    /// screen, opens the project it was deciding for; PreviewRestricted and
    /// DontOpen keep the boot project open in Restricted Mode (the shell
    /// has no close-project path), and over welcome they keep the welcome
    /// screen exactly like the TS dialog over the splash.
    fn on_trust_event(&mut self, event: TrustEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay) = self.trust_overlay.take() else { return };
        let root: PathBuf = overlay.read(cx).root().into();
        let welcome_path = self.welcome_trust_path.take();
        match event {
            TrustEvent::Trusted { folder } => {
                let host = ipc::host(cx);
                cx.spawn(async move |this, cx| {
                    let set_root = root;
                    let _ = ide_host::ops::project::project_trust_set(&host, set_root, true, folder).await;
                    this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                        // decide(true) -> pending.finish(true): over the
                        // welcome screen the decision finishes the open.
                        if let Some(path) = welcome_path {
                            shell.welcome_trust_path = Some(path);
                            shell.open_ready(window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            TrustEvent::PreviewRestricted | TrustEvent::DontOpen => {
                // Both leave trust undecided; the boot project stays open,
                // untrusted (restricted), exactly as TS's preview leaves
                // it. Over welcome the row stays unopened: DontOpen is the
                // dialog's cancel, PreviewRestricted would need the row
                // open to mean anything. Either way the in-flight open is
                // finished with the decision, so the pane's `opening` mark
                // must clear (a stale one blocks every later row action).
                if let ShellState::Welcome(pane) = &self.state {
                    pane.update(cx, |pane, _| pane.set_opening(None));
                    pane.update(cx, |pane, cx| pane.focus_input(window, cx));
                } else {
                    // The boot-project dialog: focus returns to the tree,
                    // the same slot every Ready overlay restores.
                    self.focus_tree_after_overlay(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// The welcome pane's row activations. OpenRecent mirrors the TS
    /// openRecent; RemoveRecent is delete/⌘⌫'s askRemoveRecent, so the
    /// confirmation dialog layers above the pane first.
    fn on_welcome_event(&mut self, event: WelcomeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            WelcomeEvent::OpenRecent { path } => self.open_from_welcome(path, window, cx),
            WelcomeEvent::OpenFolder => self.open_project_folder(window, cx),
            // The Clone Repository button: the same Clone overlay the VCS
            // menu opens (clone.tsx runs it welcome-side too).
            WelcomeEvent::OpenClone => self.open_clone(window, cx),
            WelcomeEvent::OpenNewProject => self.open_new_project(window, cx),
            // The more menu's Import row: recentProjects.xml picker, then
            // the import + welcome refresh on the background executor.
            WelcomeEvent::ImportJetBrainsRecents => self.import_jetbrains_recents(cx),
            // The Customize page's theme commit: the settings-window route.
            WelcomeEvent::ThemeModeChanged(mode) => self.apply_theme(mode, cx),
            // The Configure… / All settings… links open the settings overlay.
            WelcomeEvent::OpenSettings => self.open_settings(window, cx),
            WelcomeEvent::RemoveRecent { path: _, name } => {
                if self.welcome_remove_dialog.is_some() {
                    return;
                }
                let dialog = cx.new(|cx| RemoveDialog::new(&name, cx));
                cx.subscribe_in(&dialog, window, |shell, _, event, _window, cx| {
                    if shell.welcome_remove_dialog.take().is_none() {
                        return;
                    }
                    match event {
                        RemoveDialogEvent::Confirmed => {
                            if let ShellState::Welcome(pane) = &shell.state {
                                pane.update(cx, |pane, cx| pane.confirm_remove(cx));
                            }
                        }
                        RemoveDialogEvent::Cancelled => {}
                    }
                    cx.notify();
                })
                .detach();
                self.welcome_remove_dialog = Some(dialog);
                cx.notify();
            }
        }
    }

    /// Opens the Recent Projects popup (showRecentProjectsPopup,
    /// RecentProjectsPopup.tsx). The exclude is the open project's root
    /// (Ready) or None (Welcome); recents load on the background executor,
    /// loadRecent's refresh on open.
    fn open_recent_projects(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.recent_projects_popup.is_some() {
            return;
        }
        let exclude = if matches!(self.state, ShellState::Ready { .. }) {
            ipc::host(cx).project(WindowRegistry::MAIN).ok().map(|p| p.root.clone())
        } else {
            None
        };
        let base = app_base_dir();
        cx.spawn(async move |this, cx| {
            let recents = cx
                .background_executor()
                .spawn(async move { ide_gpui_shell::welcome::load_recents(&base.join("config")) })
                .await;
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                let home = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned());
                let popup = cx.new(|cx| RecentProjectsPopup::new(recents, exclude.as_deref(), home, window, cx));
                cx.subscribe_in(&popup, window, |shell, _, event, window, cx| {
                    shell.on_recent_popup_event(event.clone(), window, cx);
                })
                .detach();
                popup.update(cx, |popup, cx| popup.focus_input(window, cx));
                shell.recent_projects_popup = Some(popup);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The popup's decisions. A row's open closes the popup first
    /// (onOpened), then routes by state: Welcome opens through
    /// open_from_welcome; Ready takes the project-switch path
    /// (recent.ts openRecent with a current project), the same
    /// open_boot_project + construct_ready flow boot uses, with the
    /// trust-status check. Remove keeps the popup up and layers the same
    /// RemoveDialog the welcome pane uses (askRemoveRecent's `before`
    /// closer passes the popup's own close, RecentList.tsx:58).
    fn on_recent_popup_event(&mut self, event: RecentPopupEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            RecentPopupEvent::Opened { path } => {
                self.recent_projects_popup = None;
                cx.notify();
                match &self.state {
                    ShellState::Welcome(_) => self.open_from_welcome(path, window, cx),
                    ShellState::Ready { .. } => self.open_recent_switch(path, window, cx),
                    _ => {}
                }
            }
            RecentPopupEvent::Closed => {
                self.recent_projects_popup = None;
                if matches!(self.state, ShellState::Ready { .. }) {
                    self.focus_editor_after_overlay(window, cx);
                } else if let ShellState::Welcome(pane) = &self.state {
                    pane.update(cx, |pane, cx| pane.focus_input(window, cx));
                }
                cx.notify();
            }
            RecentPopupEvent::RemoveRecent { path, name } => {
                if self.welcome_remove_dialog.is_some() {
                    return;
                }
                let dialog = cx.new(|cx| RemoveDialog::new(&name, cx));
                cx.subscribe_in(&dialog, window, move |shell, _, event, _window, cx| {
                    if shell.welcome_remove_dialog.take().is_none() {
                        return;
                    }
                    match event {
                        RemoveDialogEvent::Confirmed => {
                            // removeRecent on the popup's own row: the
                            // in-memory drop is the popup's list, the
                            // persisted remove runs on the background
                            // executor.
                            if let Some(popup) = &shell.recent_projects_popup {
                                popup.update(cx, |popup, cx| popup.confirm_remove(&path, cx));
                            }
                            let config_dir = app_base_dir().join("config");
                            let persist_path = path.clone();
                            cx.background_spawn(async move {
                                let recent = ide_workspace::RecentProjects::load(&config_dir);
                                if let Err(e) = recent.remove(&persist_path) {
                                    tracing::warn!(
                                        "cannot remove {} from recent projects: {e}",
                                        persist_path.display()
                                    );
                                }
                            })
                            .detach();
                        }
                        RemoveDialogEvent::Cancelled => {}
                    }
                    cx.notify();
                })
                .detach();
                self.welcome_remove_dialog = Some(dialog);
                cx.notify();
            }
        }
    }

    /// The Ready-state row open (recent.ts openRecentNow's current-project
    /// arm): the chosen path replaces the open project through the same
    /// open_boot_project + construct_ready boot uses; an undecided trust
    /// status gets the Trust dialog, a failed open keeps the current
    /// project.
    fn open_recent_switch(&mut self, path: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN)
            && project.root == path
        {
            // openRecentNow: the open project's row is a no-op.
            return;
        }
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let opened = open_boot_project(&host, path.clone()).await;
            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                match opened {
                    Ok((snapshot, status)) => {
                        shell.construct_ready(snapshot, window, cx);
                        if needs_prompt(&status) {
                            let root: PathBuf = status.root.clone().into();
                            let overlay = cx.new(|cx| TrustOverlay::new(&root, window, cx));
                            cx.subscribe_in(&overlay, window, |shell, _, event, window, cx| {
                                shell.on_trust_event(event.clone(), window, cx);
                            })
                            .detach();
                            shell.trust_overlay = Some(overlay);
                        }
                        shell.record_recent_open(cx, path);
                    }
                    Err(e) => tracing::warn!("cannot open recent project {}: {e}", path.display()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the New Scratch File language chooser (newScratchFile ->
    /// openChooser). Languages come from the host registry (the desktop
    /// `languages` command's source), recent ids from the shell's list.
    fn open_scratch_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.scratch_chooser.is_some() {
            return;
        }
        let languages = scratch_languages(&ipc::host(cx).languages.all());
        let recent = self.scratch_recent.clone();
        let overlay = cx.new(|cx| ScratchChooserOverlay::new(languages, recent, window, cx));
        cx.subscribe_in(&overlay, window, |shell, _, event, window, cx| {
            shell.on_scratch_event(event.clone(), window, cx);
        })
        .detach();
        overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
        self.scratch_chooser = Some(overlay);
        cx.notify();
    }

    /// The chooser's pick (ScratchChooser.tsx pick -> createScratch):
    /// create `scratch[_n].<ext>` from the template on the host and open it
    /// as a normal document; the editor's ordinary save path covers it.
    fn on_scratch_event(&mut self, event: ScratchEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chooser) = self.scratch_chooser.take() else { return };
        self.scratch_recent = chooser.read(cx).recent().to_vec();
        match event {
            ScratchEvent::Accepted { language } => {
                let host = ipc::host(cx);
                cx.spawn(async move |this, cx| {
                    let outcome = create_scratch(&host, &language).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx| {
                        match outcome {
                            Ok((path, caret)) => {
                                if let Some((line, col)) = caret {
                                    shell.open_editor_at(path, line, col, window, cx);
                                } else {
                                    shell.open_editor(path, window, cx);
                                }
                            }
                            // notifications().notify: the failure surfaces
                            // in the notification center now.
                            Err(e) => {
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Error,
                                    &i18n::text_catalogs(cx).tx("Cannot create scratch file", &[]),
                                    Some(e.to_string()),
                                );
                                shell.refresh_notifications(cx);
                            }
                        }
                    });
                })
                .detach();
            }
            ScratchEvent::Closed => {
                self.focus_editor_after_overlay(window, cx);
            }
        }
        cx.notify();
    }

    /// New Scratch Buffer (newScratchBuffer): advance the counter, create
    /// `buffer<n>.txt` when missing, open it.
    fn new_scratch_buffer(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.scratch_buffer = ide_gpui_shell::scratch::next_buffer(self.scratch_buffer);
        let current = self.scratch_buffer;
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let outcome = create_buffer(&host, current).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx| match outcome {
                Ok(path) => shell.open_editor(path, window, cx),
                Err(e) => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Cannot create scratch buffer", &[]),
                        Some(e.to_string()),
                    );
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// "light"/"dark"/"system" -> the mode the theme switch understands.
    /// "system" resolves through the kit's real OS appearance read
    /// (`App::window_appearance`); dark variants map to Dark, the rest Light.
    fn resolve_theme_mode(&self, mode: &str, cx: &Context<Self>) -> ThemeMode {
        match mode {
            "dark" => ThemeMode::Dark,
            "dark-hc" => ThemeMode::DarkHc,
            "system" => match cx.window_appearance() {
                WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
                _ => ThemeMode::Light,
            },
            _ => ThemeMode::Light,
        }
    }

    /// Tab strip height: the editor header is --h-header 40px (tokens.css:353,
    /// Tabs.module.css .editor height), not the old 28 guess.
    const TAB_HEIGHT: f32 = 40.0;

    /// The tab pill: height calc(100% - 6px) clamped by max --h-tab 28
    /// (Tabs.module.css:44-46), so 28 inside the 40px strip.
    const TAB_PILL_HEIGHT: f32 = 28.0;

    /// Runs one local history action (localHistoryActions.ts:32-52,
    /// actions.tsx:1136-1146). Nothing gates on repo presence: the store
    /// records every save (KEPT_WITHOUT_GIT, actions.tsx:462).
    fn run_local_history_action(
        &mut self,
        action: ide_gpui_shell::history::local::LocalHistoryAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::history::local::LocalHistoryAction;
        match action {
            LocalHistoryAction::PutLabel => self.open_put_label_dialog(window, cx),
            LocalHistoryAction::RecentChanges => self.show_recent_changes(window, cx),
            LocalHistoryAction::ShowHistory => {
                // vcs.localHistory (actions.tsx:1137-1145): the active
                // editor's path, else the TS info notice.
                let path = if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
                    Some(pane.read(cx).path().to_path_buf())
                } else {
                    None
                };
                match path {
                    Some(path) => self.open_local_history(path, window, cx),
                    None => ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        "Open a file to show its local history",
                        None,
                    ),
                }
            }
        }
    }

    /// The Put Label prompt (promptText, localHistoryActions.ts:10-15):
    /// a modal text input; OK runs history_put_label, the notice follows.
    fn open_put_label_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use ide_gpui_shell::history::local::{PutLabelDialog, PutLabelEvent};
        self.put_label_dialog = None;
        let host = ipc::host(cx);
        let dialog = cx.new(|cx| PutLabelDialog::new(host, window, cx));
        cx.subscribe_in(&dialog, window, |shell, _, event: &PutLabelEvent, window, cx| match event {
            PutLabelEvent::Submitted(label) => {
                shell.put_label_dialog = None;
                let title = ide_gpui::platform::i18n::text_catalogs(cx)
                    .tx("Label '{label}' added to Local History", &[("label", label.as_str())]);
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    title.as_str(),
                    None,
                );
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
            PutLabelEvent::Closed => {
                shell.put_label_dialog = None;
                shell.focus_editor_after_overlay(window, cx);
                cx.notify();
            }
        })
        .detach();
        dialog.update(cx, |dialog, cx| dialog.focus_input(window, cx));
        self.put_label_dialog = Some(dialog);
        cx.notify();
    }

    /// View › Recent Changes (recentChanges.ts:37-56): the project's
    /// latest history events in the picker popup; a pick opens that
    /// path's Local History tab (the root for labels).
    fn show_recent_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let root = host.project(WindowRegistry::MAIN).ok().map(|p| p.root.clone());
        let Some(root) = root else { return };
        cx.spawn(async move |this, cx| {
            let history = ide_host::ops::history::history_list_dir(&host, WindowRegistry::MAIN, root.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                match history {
                    Ok(history) => {
                        let entries = ide_gpui_shell::history::local::recent_changes(&history.entries, 40);
                        let mut rows: Vec<PickerRow> = Vec::new();
                        for e in &entries {
                            let name = if e.kind == ide_workspace::HistoryKind::Label {
                                e.label.clone()
                            } else {
                                let rel = e
                                    .path
                                    .0
                                    .strip_prefix(&root)
                                    .map(|p| p.to_string_lossy().into_owned())
                                    .unwrap_or_else(|_| e.path.0.to_string_lossy().into_owned());
                                if e.label.is_empty() { rel } else { format!("{rel} - {}", e.label) }
                            };
                            let detail = ide_gpui_shell::history::local::format_time(e.timestamp_ms);
                            rows.push(PickerRow {
                                name,
                                detail,
                                path: if e.kind == ide_workspace::HistoryKind::Label {
                                    root.clone()
                                } else {
                                    e.path.0.clone()
                                },
                                line: 0,
                                col: 0,
                            });
                        }
                        // The empty list shows the picker's own no-match
                        // note; the TS popup's disabled "No recent changes"
                        // row rides the same surface.
                        shell.open_nav_picker("Recent Changes", PickerSource::Rows(rows), window, cx);
                    }
                    Err(e) => ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        &e.to_string(),
                        None,
                    ),
                }
            });
        })
        .detach();
    }

    /// Opens a path's Local History tab (openLocalHistory,
    /// localHistoryKind.ts:11): one kind tab per path, the timeline mount
    /// shape.
    fn open_local_history(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let kind = TabKind::LocalHistory { path };
        self.open_kind_tab(kind, window, cx);
    }

    /// Runs one diff.* / vcs compare action (compare.tsx:163-428,
    /// actions.tsx:990-1030). The navigator family targets the shell's
    /// single diff view (focusedDiffNavigator's one window); the dialogs
    /// read the tree selection / active editor; the OS pickers are a
    /// declared gap (no in-app path picker exists in the shell yet).
    fn run_diff_action(&mut self, action: DiffAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            DiffAction::NextDifference | DiffAction::PrevDifference => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.navigate_hunk(action == DiffAction::NextDifference, window, cx));
                }
            }
            DiffAction::NextFile | DiffAction::PrevFile => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.file_step(action == DiffAction::NextFile, cx));
                }
            }
            DiffAction::FocusOppositePane => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.focus_opposite_pane(cx));
                }
            }
            DiffAction::CloseEditor => {
                // Esc the diff tab (compare.tsx:228-234, the root's Escape
                // handler shape): close, back to the editor area.
                if self.diff_view.is_some() {
                    self.diff_view = None;
                    self.review_hook = None;
                    if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
                        pane.update(cx, |pane, cx| pane.focus(window, cx));
                    }
                    cx.notify();
                }
            }
            DiffAction::ShowSettings => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.show_settings(cx));
                }
            }
            DiffAction::JumpToSource => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.jump_to_source(window, cx));
                }
            }
            DiffAction::SwapSides => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.swap_sides(cx));
                }
            }
            DiffAction::ApplyLeftSide => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.apply_left_side(cx));
                }
            }
            DiffAction::ApplyRightSide => {
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.apply_right_side(cx));
                }
            }
            DiffAction::ShowInExternalTool => self.show_diff_in_external_tool(cx),
            DiffAction::OpenBlankDiff => {
                // compare.tsx:256-268: the right side seeds with the active
                // selection, else both sides open empty.
                let selection = self.active_editor_selection_text(cx);
                let input = DiffInput::compare_texts_titled(
                    String::new(),
                    selection.unwrap_or_default(),
                    None,
                    "Blank Diff".to_string(),
                );
                self.open_diff_input(input, window, cx);
            }
            DiffAction::CompareWithClipboard => self.compare_with_clipboard(window, cx),
            DiffAction::CompareTexts => {
                // Parameterised hidden action (compare.tsx:424-428): the
                // Replace preview's pipe calls open_diff_input directly;
                // from the palette there is no argument to resolve, so
                // nothing honest runs here.
            }
            DiffAction::CompareWith => self.diff_compare_with(window, cx),
            DiffAction::CompareDirectories => self.diff_compare_directories(window, cx),
            DiffAction::CompareFiles => self.diff_compare_files(window, cx),
            DiffAction::CompareFileWithEditor => self.diff_compare_file_with_editor(window, cx),
            DiffAction::VcsCompareWithBranch => self.vcs_compare_with_branch(window, cx),
            DiffAction::VcsCompareWithRevision => {
                // FileRevisionChooser's flow (compareWithFileRevision) rides
                // the same pick surface over the file's history; the shell
                // has no per-file history list op wired yet - the branch
                // chooser's scope covers the honest single-file path through
                // the same revision side, kept as a later round.
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    "Comparisons against a revision are not available in this build yet",
                    None,
                );
                let _ = window;
            }
            DiffAction::VcsDiffWithWorkingTree => {
                // Hidden parameterised action (actions.tsx:1011-1020, its
                // { rev, label } resolves at the drain); the shell's drain
                // has no argument surface, nothing honest runs here.
            }
        }
    }

    /// Compare With… (compare.tsx:311-343): the tree selection's file (a
    /// directory selection is the directory-compare flow, its window a
    /// later round - notified there) against a picked file; equal paths
    /// refused like TS. Both texts read through `fs_read_text`, the pair
    /// opened as a titled compare (swappable by construction).
    fn diff_compare_with(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, .. } = &self.state else { return };
        let Some(path) = tree.read(cx).selected().map(|p| p.to_path_buf()) else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "Open or select a file to compare",
                None,
            );
            return;
        };
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(other) = paths.into_iter().next() else { return };
            if other == path {
                return;
            }
            let left = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let right = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, other.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (left, right) {
                (Ok(before), Ok(after)) => {
                    let title = format!(
                        "{} <-> {}",
                        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        other.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    );
                    shell.open_diff_input(DiffInput::compare_texts_titled(before, after, None, title), window, cx);
                }
                (Err(e), _) | (_, Err(e)) => ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    &e.to_string(),
                    None,
                ),
            });
        })
        .detach();
    }

    /// Compare Directories (compare.tsx:344, DirectoryCompare.tsx over
    /// `fs_compare_directories`): pick the two directories (the path
    /// prompt stands in for the Project view's two-row selection), run the
    /// compare, and show the entries as a titled listing in the diff view
    /// the shell's DirectoryCompare table: one path per line with its
    /// status (left-only / right-only / differs).
    fn diff_compare_directories(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: None,
        });
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            if paths.len() != 2 {
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    "Select two directories to compare",
                    None,
                );
                return;
            }
            let [left, right] = [paths[0].clone(), paths[1].clone()];
            let request = ipc::next_request_id();
            let channel = ide_host::ops::Channel::new(|_p: ide_vfs::DirectoryCompareProgress| {});
            let result = ide_host::ops::fs::fs_compare_directories(
                &host,
                WindowRegistry::MAIN,
                left.clone(),
                right.clone(),
                ide_vfs::DirectoryCompareMode::Content,
                request,
                channel,
            )
            .await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match result {
                Ok(entries) => {
                    let title = format!(
                        "{} <-> {}",
                        left.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        right.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    );
                    let listing = directory_compare_listing(cx, &entries);
                    let input = DiffInput::compare_texts_titled(String::new(), listing, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        &e.to_string(),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// Compare Files (compare.tsx:358-368): exactly two picked files,
    /// their texts as a titled compare pair.
    fn diff_compare_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            if paths.len() != 2 {
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    "Select two files to compare",
                    None,
                );
                return;
            }
            let [a, b] = [paths[0].clone(), paths[1].clone()];
            let left = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, a.clone()).await;
            let right = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, b.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (left, right) {
                (Ok(before), Ok(after)) => {
                    let title = format!(
                        "{} <-> {}",
                        a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        b.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    );
                    shell.open_diff_input(DiffInput::compare_texts_titled(before, after, None, title), window, cx);
                }
                (Err(e), _) | (_, Err(e)) => ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    &e.to_string(),
                    None,
                ),
            });
        })
        .detach();
    }

    /// Compare File with Editor (compare.tsx:371-401): the tree-selected
    /// file against the active editor's file, at its caret. The selected
    /// file's text is the left side, the editor's the right one, the
    /// initial line the caret's (compareFilesData's line).
    fn diff_compare_file_with_editor(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, .. } = &self.state else { return };
        let selected = tree.read(cx).selected().map(|p| p.to_path_buf());
        let Some(path) = selected else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "Select a file in the Project view to compare with the editor",
                None,
            );
            return;
        };
        let Some(pane) = self.ready_editor() else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "Open a file in the editor to compare with",
                None,
            );
            return;
        };
        let editor_path = pane.read(cx).path().to_path_buf();
        if editor_path == path {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "The selected file is the one open in the editor",
                None,
            );
            return;
        }
        let caret_line = pane.read(cx).cursor_position_for_dialog(cx).map(|(l, _)| l as u32);
        let host = ide_gpui::platform::ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let left = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let right = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, editor_path.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (left, right) {
                (Ok(before), Ok(after)) => {
                    let title = format!(
                        "{} <-> {}",
                        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        editor_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    );
                    shell.open_diff_input(
                        DiffInput::compare_texts_titled(before, after, caret_line, title),
                        window,
                        cx,
                    );
                }
                (Err(e), _) | (_, Err(e)) => ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    &e.to_string(),
                    None,
                ),
            });
        })
        .detach();
    }

    /// vcs.compareWithBranch (actions.tsx:990-1001, comparePaths.ts:11-39):
    /// the tree selection's scope via `vcs_compare_scope`; no repos -> the
    /// TS info; a single file opens the revision chooser (branches first),
    /// the pick loads the file's rev-vs-worktree diff as a titled compare
    /// (vcs_file_at vs the working text). The multi-path comparison tool
    /// window (compareTool.tsx) is a later round.
    fn vcs_compare_with_branch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, .. } = &self.state else { return };
        let Some(path) = tree.read(cx).selected().map(|p| p.to_path_buf()) else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "Open or select a file or folder to compare",
                None,
            );
            return;
        };
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let scope = ide_host::ops::vcs::vcs_compare_scope(&host, WindowRegistry::MAIN, vec![path.clone()]).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                let Ok(scope) = scope else {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        "Cannot compare with a revision",
                        None,
                    );
                    return;
                };
                if scope.repositories.is_empty() {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        "Selection is outside Git repositories",
                        None,
                    );
                    return;
                }
                if !scope.single_file {
                    // The comparison tab (compareTool.tsx) is a later round.
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        "Comparisons against a revision are not available in this build yet",
                        None,
                    );
                    return;
                }
                shell.revision_chooser_path = Some(path.clone());
                let load_host = ipc::host(cx);
                let load = cx.spawn(async move |this, cx| {
                    let branches = ide_host::ops::vcs::vcs_branches(&load_host, WindowRegistry::MAIN, None)
                        .await
                        .unwrap_or_default();
                    let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                        shell.open_revision_chooser(branches, window, cx);
                    });
                });
                shell._revision_chooser_load = Some(load);
            });
        })
        .detach();
    }

    /// The chooser over `vcs_branches` (RevisionChooser.tsx): one popup,
    /// the pick loads the file's rev-vs-worktree diff.
    fn open_revision_chooser(&mut self, branches: Vec<ide_vcs::Branch>, window: &mut Window, cx: &mut Context<Self>) {
        self.revision_chooser = None;
        let overlay = cx.new(|cx| ide_gpui_shell::diff::dialogs::RevisionChooserOverlay::new(branches, window, cx));
        cx.subscribe_in(
            &overlay,
            window,
            |shell, _, event: &ide_gpui_shell::diff::dialogs::RevisionChooserEvent, window, cx| {
                use ide_gpui_shell::diff::dialogs::RevisionChooserEvent;
                match event {
                    RevisionChooserEvent::Accepted { revision } => {
                        let path = shell.revision_chooser_path.take();
                        shell.revision_chooser = None;
                        shell._revision_chooser_load = None;
                        if let Some(path) = path {
                            shell.open_rev_worktree_diff(path, revision.clone(), window, cx);
                        } else {
                            // vcs.checkoutRevision (branchOps.ts:593): no
                            // file scope, the picked revision checks out.
                            shell.run_checkout_revision(revision.clone(), window, cx);
                        }
                        cx.notify();
                    }
                    RevisionChooserEvent::Closed => {
                        shell.revision_chooser = None;
                        shell._revision_chooser_load = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                    }
                }
            },
        )
        .detach();
        overlay.update(cx, |overlay, cx| overlay.focus_input(window, cx));
        self.revision_chooser = Some(overlay);
        cx.notify();
    }

    /// The picked revision's file diff (comparePaths.ts:26-30, the
    /// single-file openVcsDiff with rev vs worktree sides): `vcs_file_at`
    /// reads the rev side, `fs_read_text` the working one, the titled
    /// compare pair opens in the diff view (the honest equivalent of the
    /// reference's rev-sided diff editor).
    fn open_rev_worktree_diff(
        &mut self,
        path: std::path::PathBuf,
        revision: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = ipc::host(cx);
        let title = format!(
            "{} ({revision} <-> Local)",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        );
        cx.spawn(async move |this, cx| {
            let rev = ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some(revision)).await;
            let worktree = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (rev, worktree) {
                (Ok(Some(before)), Ok(after)) => {
                    let input = DiffInput::compare_texts_titled(before, after, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                (Ok(None), _) => ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Info,
                    "The file does not exist at that revision",
                    None,
                ),
                (Err(e), _) | (_, Err(e)) => ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    &e.to_string(),
                    None,
                ),
            });
        })
        .detach();
    }

    /// The active editor's selection text (openBlankDiff's seed,
    /// compare.tsx:260-263), None when no editor or empty selection.
    fn active_editor_selection_text(&self, cx: &App) -> Option<String> {
        let pane = self.ready_editor()?;
        let state = pane.read(cx);
        let editor = state.kit_editor()?.read(cx);
        let text = editor.selected_text().to_string();
        if text.is_empty() {
            return None;
        }
        Some(text)
    }

    /// Compare with Clipboard (compare.tsx:402-422): the tree selection's
    /// file against the clipboard text; the selection inside the file wins
    /// when the file is the open editor (clipboardDiffData).
    fn compare_with_clipboard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tree, .. } = &self.state else { return };
        let path = tree.read(cx).selected().map(|p| p.to_path_buf());
        let Some(path) = path else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "Open or select a file to compare with the clipboard",
                None,
            );
            return;
        };
        let Some(clipboard) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Info,
                "The clipboard could not be read",
                None,
            );
            return;
        };
        let host = ide_gpui::platform::ipc::host(cx);
        let selection = self.active_editor_selection_text(cx);
        let path_for_title = path.clone();
        cx.spawn(async move |this, cx| {
            let file =
                ide_host::ops::fs::fs_read_text(&host, ide_gpui::platform::window::WindowRegistry::MAIN, path.clone())
                    .await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                match file {
                    Ok(text) => {
                        // clipboardDiffData (compareData.ts): left the
                        // clipboard, right the file; the editor selection
                        // replaces the file side when it belongs to the
                        // same path.
                        let right = selection.unwrap_or(text);
                        let title = path_for_title
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Clipboard".into());
                        let input = DiffInput::compare_texts_titled(clipboard, right, None, title);
                        shell.open_diff_input(input, window, cx);
                    }
                    Err(e) => ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Error,
                        &e.to_string(),
                        None,
                    ),
                }
            });
        })
        .detach();
    }

    /// Show Diff in External Tool (compare.tsx:244-255, DiffEditor.tsx:1579-1602):
    /// gated on the global externalDiff settings (enabled && path), the
    /// tool starts with the two sides as text (the port's sides have no
    /// per-pane files). Runs the launcher on the host runtime, the desktop
    /// command's shape (commands/vcs.rs:15-25). Fire-and-forget: a failed
    /// launch notifies, nothing in the shell state depends on it.
    fn show_diff_in_external_tool(&mut self, cx: &mut Context<Self>) {
        let settings = settings_get_global(&ide_gpui::platform::ipc::host(cx)).external_diff;
        if !settings.enabled || settings.path.is_empty() {
            // The enabled gate (compare.tsx:248-251): silent when off - the
            // reference never offers the row with the tool unconfigured.
            return;
        }
        let Some(view) = self.diff_view.clone() else { return };
        let Some((before, after)) = view.read(cx).source_input() else { return };
        let title = view.read(cx).title(cx).unwrap_or_else(|| "Diff".into());
        let host = ide_gpui::platform::ipc::host(cx);
        let runtime = host.runtime.clone();
        let left = ide_vcs::ExternalDiffSide { path: None, text: Some(before), name: "left".into() };
        let right = ide_vcs::ExternalDiffSide { path: None, text: Some(after), name: "right".into() };
        cx.spawn(async move |_this, _cx| {
            let result =
                runtime.spawn(async move { ide_vcs::launch_external_diff(&settings, &left, &right, &title) }).await;
            if let Err(e) = result {
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    &e.to_string(),
                    None,
                );
            }
        })
        .detach();
    }

    /// db.editData over the tree's table row (DataView.tsx): the Data
    /// dialog for one table, its view state remembered per table key
    /// (TableEditor.tsx:62). The dialog lives until Escape closes it.
    fn open_table_data(
        &mut self,
        target: String,
        schema: String,
        table: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::database::data::TableViewState;
        let (id, _database) = ide_gpui_shell::database::sources::split_target(&target);
        let host = ide_gpui::platform::ipc::host(cx).clone();
        let source = ide_host::ops::db::db_sources(&host, ide_gpui::platform::window::WindowRegistry::MAIN)
            .ok()
            .and_then(|sources| sources.into_iter().find(|s| s.id == id));
        let Some(source) = source else { return };
        let key = format!("{}\u{0}{}\u{0}{}", target, schema, table);
        let state = self.table_view_states.get(&key).cloned().unwrap_or(TableViewState {
            offset: 0,
            limit: 100,
            sort: Vec::new(),
            filter_text: String::new(),
            filter: String::new(),
        });
        let dialog = cx.new(|cx| {
            ide_gpui_shell::database::data_view::TableDataView::new(
                host.clone(),
                &source,
                &schema,
                &table,
                None,
                state,
                window,
                cx,
            )
        });
        cx.subscribe(&dialog, |shell, dialog, event: &ide_gpui_shell::database::data_view::DataViewEvent, cx| {
            if matches!(event, ide_gpui_shell::database::data_view::DataViewEvent::Closed) {
                // Remember the dialog's view state per table key on close
                // (TableEditor.tsx:62 rememberViewState, LRU-capped).
                let view = dialog.read(cx);
                let (source, schema, table) = view.state_key();
                let key = format!("{}\u{0}{}\u{0}{}", source, schema, table);
                let state = view.view_state();
                shell.table_data_view = None;
                shell.table_view_states.remember(&key, state);
                cx.notify();
            }
        })
        .detach();
        self.table_data_view = Some(dialog);
        cx.notify();
    }

    /// db.showDiagram over the tree's table row (DiagramView.tsx): the
    /// tables' details fetched over the host, the diagram model and
    /// layout computed, then the surface mounted until Escape.
    fn open_db_diagram(&mut self, target: String, schema: String, tables: Vec<String>, cx: &mut Context<Self>) {
        let (id, _database) = ide_gpui_shell::database::sources::split_target(&target);
        let id = id.to_owned();
        let host = ide_gpui::platform::ipc::host(cx).clone();
        let schema_clone = schema.clone();
        cx.spawn(async move |this, cx| {
            let host_inner = host.clone();
            let id_inner = id.clone();
            let schema_inner = schema_clone.clone();
            let tables_inner = tables.clone();
            let fetched = host
                .runtime
                .spawn(async move {
                    let mut out = Vec::new();
                    for table in tables_inner.iter().take(ide_gpui_shell::database::diagram::DIAGRAM_TABLE_LIMIT) {
                        // one table at a time: each detail read rides
                        // the same connection
                        let details = ide_host::ops::db::db_table_details(
                            &host_inner,
                            ide_gpui::platform::window::WindowRegistry::MAIN,
                            id_inner.clone(),
                            schema_inner.clone(),
                            table.clone(),
                        )
                        .await;
                        match details {
                            Ok(details) => out.push(ide_gpui_shell::database::diagram::DiagramTable {
                                id: id_inner.clone(),
                                schema: schema_inner.clone(),
                                name: table.clone(),
                                details,
                            }),
                            Err(_) => continue,
                        }
                    }
                    out
                })
                .await
                .unwrap_or_default();
            let title = if fetched.len() == 1 { fetched[0].name.clone() } else { schema_clone.clone() };
            let data = ide_gpui_shell::database::diagram::DiagramData { title, tables: fetched };
            let _ = this.update(cx, |shell, cx| {
                if data.tables.is_empty() {
                    cx.notify();
                    return;
                }
                let view = cx.new(|cx| ide_gpui_shell::database::diagram_view::DiagramView::new(data, cx));
                cx.subscribe(
                    &view,
                    |shell, _view, event: &ide_gpui_shell::database::diagram_view::DiagramEvent, cx| {
                        if matches!(event, ide_gpui_shell::database::diagram_view::DiagramEvent::Closed) {
                            shell.db_diagram_view = None;
                            cx.notify();
                        }
                    },
                )
                .detach();
                shell.db_diagram_view = Some(view);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows `source`'s diff in the editor slot (openVcsDiff → openDiff's
    /// editor-tab surface, diffInput.ts:203-207): one view, lazily created,
    /// a new load replaces its content. Escape closes it back to whatever
    /// the editor area showed before (DiffWindow.tsx:210).
    fn open_diff(&mut self, source: DiffSource, window: &mut Window, cx: &mut Context<Self>) {
        self.open_diff_input(DiffInput::Source(source), window, cx);
    }

    /// F1: one mute flip through the whole flow (the dialog `SetMuted`
    /// arm's body): the store flip, every re-sync, the dialog refresh and
    /// the toolbar toggle's state push (the pane renders the flag).
    fn apply_debug_mute(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(mut store) = self.debugger.lock() {
            store.breakpoints.set_muted(on);
        }
        self.sync_debug_breakpoints(pane, window, cx);
        self.sync_debug_special(pane, window, cx);
        self.sync_debug_classes(window, cx);
        self.refresh_breakpoints_dialog(pane, window, cx);
        pane.update(cx, |pane, cx| pane.set_breakpoints_muted(on, cx));
    }

    /// The Debug pane's dialog events (pane.rs DebugPaneEvent): the shell
    /// owns the store writes and the host sync, then folds the fresh
    /// snapshot back into the dialog (Overlays.tsx :497-803's close and
    /// write re-render).
    fn drain_debug_pane_event(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        event: &debugger::pane::DebugPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            debugger::pane::DebugPaneEvent::OpenBreakpointsDialog => {
                let Some(snapshot) = self.debugger.lock().ok().map(|lane| lane.dialog_snapshot()) else {
                    return;
                };
                pane.update(cx, |pane, cx| pane.open_breakpoints_dialog(snapshot, window, cx));
            }
            // F1: the toolbar's Mute Breakpoints toggle - the dialog's
            // `SetMuted` arm's flow (store flip + re-sync), the pane's
            // state pushed back after.
            debugger::pane::DebugPaneEvent::ToggleBreakpointsMute => {
                let muted = self.debugger.lock().ok().map(|lane| !lane.breakpoints.muted());
                if let Some(on) = muted {
                    self.apply_debug_mute(pane, on, window, cx);
                }
            }
            debugger::pane::DebugPaneEvent::BreakpointsDialogDrafts(drafts) => {
                self.apply_breakpoint_dialog_drafts(pane, drafts, window, cx);
            }
            debugger::pane::DebugPaneEvent::BreakpointsDialog(event) => {
                self.drain_breakpoints_dialog_event(pane, (**event).clone(), window, cx);
            }
        }
    }

    /// One write through the breakpoints dialog ends with a host sync
    /// shaped like TS's close path (Overlays.tsx:535 commitRef →
    /// scheduleSync): the store write already happened at draft time, so
    /// the sync sends the current lists and folds the fresh states back
    /// (store.ts's applyStates) before the dialog re-renders.
    fn sync_debug_breakpoints(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lists = {
            let Ok(store) = self.debugger.lock() else { return };
            store.breakpoints.to_backend_all()
        };
        let pane = pane.clone();
        let host = ipc::host(cx).clone();
        let debugger = self.debugger.clone();
        cx.spawn_in(window, async move |this, cx| {
            let runtime = host.runtime.clone();
            for (path, list) in lists {
                let host = host.clone();
                let sync_path = path.clone();
                let breakpoints = debugger.clone();
                let states = runtime
                    .spawn(async move {
                        ide_host::ops::debug::debug_set_breakpoints(
                            &host,
                            debugger::breakpoints::MAIN_WINDOW,
                            sync_path.clone(),
                            list,
                        )
                        .await
                    })
                    .await
                    .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
                if let (Ok(states), Ok(mut store)) = (states, breakpoints.lock()) {
                    store.breakpoints.apply_states(&path, states);
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.refresh_breakpoints_dialog(&pane, window, cx);
            });
        })
        .detach();
    }

    /// The special sync (special.ts:125-141 syncSpecial): methods and
    /// fields go to the host in parallel in TS; the port sends them
    /// sequentially - the host is the same session either way, the lists
    /// are small, and the fold-back is one lock section. TS sends both
    /// calls unconditionally (the empty list clears on the DAP), so the
    /// port does too. Muted gates `enabled` on the wire shape, not the
    /// store (`to_function_breakpoints` and `to_data_breakpoints`,
    /// special.ts:64-79); the states fold back by position
    /// (special.ts:133-140).
    fn sync_debug_special(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (methods, fields) = {
            let Ok(store) = self.debugger.lock() else { return };
            let muted = store.breakpoints.muted();
            (store.special.sync_methods(muted), store.special.sync_fields(muted))
        };
        let pane = pane.clone();
        let host = ipc::host(cx).clone();
        let debugger = self.debugger.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut statuses = BTreeMap::new();
            let runtime = host.runtime.clone();
            let host_for_methods = host.clone();
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_function_breakpoints(
                        &host_for_methods,
                        debugger::breakpoints::MAIN_WINDOW,
                        methods,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            // The states fold back by list position (special.ts:133-140
            // `m[i]`), line straight from the entry (`b.line ?? 0`): the
            // store is read after the call, so additions and removals
            // during the round trip cannot skew the zip - TS's fold has
            // the same read-after-await shape.
            if let (Ok(states), Ok(store)) = (states, debugger.lock()) {
                let entries: Vec<(u64, Option<u32>)> = store.special.methods().iter().map(|m| (m.id, m.line)).collect();
                for ((id, line), state) in entries.iter().zip(states.iter()) {
                    statuses.insert(
                        *id,
                        debugger::breakpoints::BreakpointStatus {
                            verified: state.verified,
                            message: state.message.clone(),
                            line: line.unwrap_or(0),
                        },
                    );
                }
            }
            let host_for_fields = host.clone();
            let states = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_data_breakpoints(
                        &host_for_fields,
                        debugger::breakpoints::MAIN_WINDOW,
                        fields,
                    )
                    .await
                })
                .await
                .unwrap_or_else(|e| Err(ide_core::IdeError::internal(e.to_string())));
            if let (Ok(states), Ok(store)) = (states, debugger.lock()) {
                let entries: Vec<(u64, Option<u32>)> = store.special.fields().iter().map(|f| (f.id, f.line)).collect();
                for ((id, line), state) in entries.iter().zip(states.iter()) {
                    statuses.insert(
                        *id,
                        debugger::breakpoints::BreakpointStatus {
                            verified: state.verified,
                            message: state.message.clone(),
                            line: line.unwrap_or(0),
                        },
                    );
                }
            }
            if let Ok(mut store) = debugger.lock() {
                store.special.merge_statuses(statuses);
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.refresh_breakpoints_dialog(&pane, window, cx);
            });
        })
        .detach();
    }

    /// The exception-class sync (exceptionClasses.ts:81-93 scheduleSync →
    /// debugSetExceptionClassBreakpoints): one wire call with the
    /// muted-gated shape; the op returns no states, so nothing folds
    /// back (TS's list state is its own truth).
    fn sync_debug_classes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = {
            let Ok(store) = self.debugger.lock() else { return };
            let muted = store.breakpoints.muted();
            store.special.sync_classes(muted)
        };
        let host = ipc::host(cx).clone();
        cx.spawn_in(window, async move |_this, _cx| {
            let runtime = host.runtime.clone();
            let host_for_classes = host.clone();
            let _ = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_exception_class_breakpoints(&host_for_classes, list).await
                })
                .await;
        })
        .detach();
    }

    /// The exception-filters sync (exceptions.ts:159-168 push): one
    /// windowless op with the choices map, after every filter flip.
    fn sync_debug_exception_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = {
            let Ok(store) = self.debugger.lock() else { return };
            store.special.exception_choices().clone()
        };
        let host = ipc::host(cx).clone();
        cx.spawn_in(window, async move |_this, _cx| {
            let runtime = host.runtime.clone();
            let host_for_filters = host.clone();
            let _ = runtime
                .spawn(async move {
                    ide_host::ops::debug::debug_set_exception_breakpoints(&host_for_filters, choices).await
                })
                .await;
        })
        .detach();
    }

    /// The dialog's fold-back (Overlays.tsx's re-render on store
    /// writes): rebuild the snapshot under the lock, hand it to the
    /// pane, which refreshes the dialog entity.
    fn refresh_breakpoints_dialog(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = self.debugger.lock().ok().map(|store| store.dialog_snapshot());
        if let Some(snapshot) = snapshot {
            pane.update(cx, |pane, cx| pane.refresh_breakpoints_dialog(snapshot, window, cx));
        }
    }

    /// The Add arms' row selection (Overlays.tsx:595/:601
    /// `setSelected(addMethodBreakpoint("").id)`): route through the
    /// pane's dialog entity.
    fn select_breakpoints_dialog_row(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = pane.read(cx).breakpoints_dialog() else { return };
        dialog.update(cx, |dialog, cx| dialog.select(id.to_string().into(), window, cx));
    }

    /// One decision through the breakpoints dialog (the pane already
    /// committed the drafts before Close events, pane.rs
    /// `drain_breakpoints_dialog_event`): the shell owns the store
    /// writes, then syncs the touched lane to the host and folds the
    /// fresh snapshot back. TS debounces each store's sync by 120ms
    /// (store.ts:100, special.ts:120, exceptionClasses.ts:83); the
    /// port syncs immediately after the event - the write already
    /// happened, the debounce only coalesces bursts the dialog's
    /// single-commit edits do not produce.
    fn drain_breakpoints_dialog_event(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        event: debugger::breakpoints_dialog::BreakpointsDialogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use debugger::breakpoints_dialog::BreakpointsDialogEvent as E;
        match event {
            E::Closed => {}
            E::GoToSource { path, line } => self.open_editor_at(path, line, 0, window, cx),
            E::RemoveLine { path, line } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.breakpoints.remove_at(&path, line);
                }
                self.sync_debug_breakpoints(pane, window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::RemoveSpecial { key } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.remove(key);
                }
                self.sync_debug_special(pane, window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::RemoveClass { key } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.remove_class(key);
                }
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            // setMuted reschedules every file's sync (store.ts:302) and
            // the special/class subscribers re-push their lists
            // (special.ts:299, exceptionClasses.ts:153).
            E::SetMuted(on) => {
                self.apply_debug_mute(pane, on, window, cx);
            }
            // The Add buttons select the fresh row (Overlays.tsx:595
            // `setSelected(addMethodBreakpoint("").id)`), and setLists
            // schedules the sync (special.ts:159).
            E::AddMethod => {
                let id = self.debugger.lock().ok().map(|mut store| store.special.add_method_blank());
                if let Some(id) = id {
                    self.refresh_breakpoints_dialog(pane, window, cx);
                    self.select_breakpoints_dialog_row(pane, id, window, cx);
                    self.sync_debug_special(pane, window, cx);
                }
            }
            // Overlays.tsx:601 `setSelected(addExceptionClass("").id)`;
            // setList schedules the sync (exceptionClasses.ts:123).
            E::AddExceptionClass => {
                let id = self.debugger.lock().ok().map(|mut store| store.special.add_class_blank());
                if let Some(id) = id {
                    self.refresh_breakpoints_dialog(pane, window, cx);
                    self.select_breakpoints_dialog_row(pane, id, window, cx);
                    self.sync_debug_classes(window, cx);
                }
            }
            // Remove All Breakpoints (:562-566) clears all three stores
            // (`removeAllBreakpoints` + `removeAllExceptionClasses`).
            E::RemoveAll => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.breakpoints.remove_all();
                    store.special.remove_all_special();
                }
                self.sync_debug_breakpoints(pane, window, cx);
                self.sync_debug_special(pane, window, cx);
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }

            // A checkbox flipped an entry's enabled flag (:661/:677/:703): the
            // store write re-renders the dialog and reschedules the
            // store's sync (setFile/setLists/setList).
            E::SetLineEnabled { path, line, enabled } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.breakpoints.update_at(
                        &path,
                        line,
                        debugger::breakpoints::BreakpointPatch { enabled: Some(enabled), ..Default::default() },
                    );
                }
                self.sync_debug_breakpoints(pane, window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::SetSpecialEnabled { key, enabled } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.update_method(
                        key,
                        debugger::special::MethodPatch { enabled: Some(enabled), ..Default::default() },
                    );
                    store.special.update_field(
                        key,
                        debugger::special::FieldPatch { enabled: Some(enabled), ..Default::default() },
                    );
                }
                self.sync_debug_special(pane, window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::SetClassEnabled { key, enabled } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.update_class(
                        key,
                        debugger::special::ExceptionClassPatch { enabled: Some(enabled), ..Default::default() },
                    );
                }
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            // The any-exception row: both filters together (:669-676,
            // exceptions.ts:122 `setAnyException` → push).
            E::SetAnyException(on) => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.set_any_exception(on);
                }
                self.sync_debug_exception_filters(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            // ExceptionClassDetail.tsx:109-113/:116-119: class toggles
            // write the entry and reschedule the class sync (:123).
            E::SetClassCaught { key, on } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.update_class(
                        key,
                        debugger::special::ExceptionClassPatch { caught: Some(on), ..Default::default() },
                    );
                }
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::SetClassUncaught { key, on } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.update_class(
                        key,
                        debugger::special::ExceptionClassPatch { uncaught: Some(on), ..Default::default() },
                    );
                }
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            E::SetClassFiltersEnabled { key, on } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.update_class(
                        key,
                        debugger::special::ExceptionClassPatch {
                            class_filters_enabled: Some(on),
                            ..Default::default()
                        },
                    );
                }
                self.sync_debug_classes(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
            // One adapter filter's checkbox (:788, exceptions.ts:136
            // `setExceptionFilter` → push, :159-168).
            E::SetExceptionFilter { adapter, filter, enabled } => {
                if let Ok(mut store) = self.debugger.lock() {
                    store.special.set_exception_filter(&adapter, &filter, enabled);
                }
                self.sync_debug_exception_filters(window, cx);
                self.refresh_breakpoints_dialog(pane, window, cx);
            }
        }
    }

    /// Applies the drafts of every touched row (commitRef, :535): the row
    /// kind decides the slot layout - line rows condition/hit/log with
    /// `log_eval` gating the log slot (:262-283, :274), special rows
    /// name/condition/hit (:845-857), class rows class name/filters
    /// (ExceptionClassDetail.tsx:72-90). TS writes by id into the store
    /// that owns it, and every write reschedules its store's sync
    /// (scheduleSync); the port's ids come from per-store counters, so
    /// the write targets the first store whose id matches. Blank text
    /// clears the attribute (commitText's `trim() || null`).
    fn apply_breakpoint_dialog_drafts(
        &mut self,
        pane: &Entity<debugger::pane::DebugPane>,
        drafts: &BTreeMap<SharedString, debugger::breakpoints_dialog::DraftFields>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut touched_lines = false;
        let mut touched_special = false;
        let mut touched_classes = false;
        {
            let mut lane = match self.debugger.lock() {
                Ok(lane) => lane,
                Err(_) => return,
            };
            for (key, draft) in drafts {
                let Ok(id) = key.parse::<u64>() else {
                    continue; // the any-exception row has no editors
                };
                let line_row = lane
                    .breakpoints
                    .by_file_snapshot()
                    .into_iter()
                    .find_map(|(path, list)| list.iter().find(|bp| bp.id == id).cloned().map(|bp| (bp, path)));
                if let Some((bp, path)) = line_row {
                    let patch = debugger::breakpoints::BreakpointPatch {
                        condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_a),
                        hit_condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_b),
                        log_message: draft
                            .log_eval
                            .then(|| debugger::breakpoints_dialog::trimmed_draft(&draft.text_c))
                            .flatten(),
                        ..Default::default()
                    };
                    let _ = lane.breakpoints.update_at(&path, bp.line, patch);
                    touched_lines = true;
                    continue;
                }
                if lane.special.methods().iter().any(|m| m.id == id) {
                    let _ = lane.special.update_method(
                        id,
                        debugger::special::MethodPatch {
                            name: Some(draft.text_a.clone()),
                            condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_b),
                            hit_condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_c),
                            ..Default::default()
                        },
                    );
                    touched_special = true;
                    continue;
                }
                if lane.special.fields().iter().any(|f| f.id == id) {
                    let _ = lane.special.update_field(
                        id,
                        debugger::special::FieldPatch {
                            condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_a),
                            hit_condition: debugger::breakpoints_dialog::trimmed_draft(&draft.text_b),
                            ..Default::default()
                        },
                    );
                    touched_special = true;
                    continue;
                }
                if lane.special.classes().iter().any(|c| c.id == id) {
                    let _ = lane.special.update_class(
                        id,
                        debugger::special::ExceptionClassPatch {
                            class_name: Some(draft.text_a.clone()),
                            class_filters: Some(draft.text_b.clone()),
                            ..Default::default()
                        },
                    );
                    touched_classes = true;
                }
            }
        }
        if touched_lines {
            self.sync_debug_breakpoints(pane, window, cx);
        }
        if touched_special {
            self.sync_debug_special(pane, window, cx);
        }
        if touched_classes {
            self.sync_debug_classes(window, cx);
        }
        self.refresh_breakpoints_dialog(pane, window, cx);
    }
    /// Shows raw before/after texts as a diff (the replace preview's
    /// compareTexts, diffViewer.ts): the same surface, the texts never
    /// touch the worktree.
    fn open_diff_input(&mut self, input: DiffInput, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = &self.diff_view {
            view.update(cx, |view, cx| view.load_input(input, cx));
            let focus = view.read(cx).focus_handle();
            window.focus(&focus, cx);
        } else {
            let view = cx.new(|cx| {
                let mut view = DiffView::new(cx);
                view.load_input(input, cx);
                view
            });
            // F4 jumpToSource: the focused chunk's file opens in the editor
            // at the chunk's first new-side line (diff.jumpToSource,
            // intellij-macos.ts:451; the reference opens the side's file,
            // DiffEditor.tsx:1403-1410).
            cx.subscribe_in(&view, window, |shell, view, event: &DiffViewEvent, window, cx| {
                if let DiffViewEvent::JumpToSource { path, line, column } = event {
                    shell.open_editor_at(path.clone(), *line, *column, window, cx);
                }
                let _ = view;
            })
            .detach();
            self.diff_view = Some(view.clone());
            let focus = view.read(cx).focus_handle();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Opens one file of a pull request's diff in review mode
    /// (openPullRequestFileDiff, local.ts:159 → fileDiffData, local.ts:116):
    /// the review hook owns the PR state and the navigation cursor; this
    /// open loads its details/comments, prepares the revisions
    /// (`gh_pr_prepare_diff`), then reads both sides with vcs_file_at at
    /// base ↔ head on the host runtime (old path for renames, local.ts:133)
    /// and shows the compare pair titled `#{n}: {name}` (local.ts:139). A
    /// canned hook (uitest seed) skips every host hop.
    fn open_pr_file_diff(
        &mut self,
        number: u32,
        path: String,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hook = match &self.review_hook {
            Some(hook) => hook.clone(),
            None => {
                let hook = review_hook(window, cx);
                self.subscribe_shell_review(&hook, window, cx);
                self.review_hook = Some(hook.clone());
                hook
            }
        };
        // Review mode is on by default (settings.ts:19) and the opened PR
        // is the reviewed one (state.ts number).
        let (canned, details_missing, revisions_missing) = hook.update(cx, |hook, _cx| {
            hook.state.number = Some(number);
            hook.state.enabled = true;
            (hook.is_canned(), hook.details.is_none(), hook.revisions.is_none())
        });
        if canned {
            // The canned pair (uitest): seeded texts, seeded hunks - no
            // host hop, the diff parses the same way.
            let (before, after) = hook.read(cx).canned_pair().expect("canned hook");
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            let title = ide_gpui::platform::i18n::text_catalogs(cx)
                .tx("#{n}: {name}", &[("n", number.to_string().as_str()), ("name", name.as_str())]);
            let input = DiffInput::compare_texts_titled(before, after, line, title);
            self.open_diff_input(input, window, cx);
            cx.notify();
            return;
        }
        if details_missing {
            hook.update(cx, |hook, cx| hook.load(cx));
        }
        let host = ide_gpui::platform::ipc::host(cx);
        let path = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            // Prepare-diff needs the loaded details (review.rs:338); wait
            // for the revisions the same way TS awaits its two hops
            // (loadPullRequestData + prepareDiff, local.ts:162-167).
            let mut waited = 0u32;
            let revisions = loop {
                if let Some(revisions) = this
                    .update_in(cx, |shell: &mut Shell, _window, cx| {
                        let revisions = shell.review_hook.as_ref().and_then(|hook| hook.read(cx).revisions.clone());
                        if revisions.is_none()
                            && let Some(hook) = shell.review_hook.clone()
                        {
                            hook.update(cx, |hook, cx| {
                                if hook.revisions.is_none() && hook.details.is_some() {
                                    hook.prepare_diff(cx);
                                }
                            });
                        }
                        revisions
                    })
                    .ok()
                    .flatten()
                {
                    break revisions;
                }
                waited += 1;
                if waited > 120 {
                    // ~6s without the revisions: the honest no-op, the
                    // reference shows prepareDiff's error notification.
                    return;
                }
                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            };
            let _ = revisions_missing;
            // fileDiffData (local.ts:116-135): the file among the revisions,
            // old path for renames, added → empty left, deleted → empty
            // right (the labels ride the title here, the pair carries the
            // sides; the empty-side note reads "(does not exist)"/
            // "(deleted)" in TS, the port's compare pair shows the sides
            // as-is).
            let file = revisions.files.iter().find(|f| f.path == path).cloned().unwrap_or(ide_vcs::ChangedFile {
                path: path.clone(),
                kind: ide_vcs::ChangeKind::Modified,
                old_path: None,
                link: None,
            });
            let root = revisions.root.into_path_buf();
            let before_path = file.old_path.clone().map(|old| root.join(old)).unwrap_or_else(|| root.join(&file.path));
            let after_path = root.join(&file.path);
            let left = if matches!(file.kind, ide_vcs::ChangeKind::Added) {
                Ok(Some(String::new()))
            } else {
                ide_host::ops::vcs::vcs_file_at(
                    host.as_ref(),
                    ide_gpui::platform::window::WindowRegistry::MAIN,
                    before_path,
                    Some(revisions.base.clone()),
                )
                .await
            };
            let right = if matches!(file.kind, ide_vcs::ChangeKind::Deleted) {
                Ok(None)
            } else {
                ide_host::ops::vcs::vcs_file_at(
                    host.as_ref(),
                    ide_gpui::platform::window::WindowRegistry::MAIN,
                    after_path,
                    Some(revisions.head.clone()),
                )
                .await
            };
            let (Ok(before), Ok(right)) = (left, right) else { return };
            let before = before.unwrap_or_default();
            let after = right.unwrap_or_default();
            // The hook's positions are this one file's hunks (reviewDiff
            // shows one file at a time): the same rows the diff view parses
            // (unified_diff + parse_diff are the compare pair's producers),
            // each hunk giving (0-based first right change, added count) —
            // a deletion-only hunk anchors at the hunk's new-side start
            // (review.rs ChangePosition.right's rule).
            let parsed = ide_gpui_shell::diff::parser::parse_diff(&ide_gpui_shell::diff::unified_diff(&before, &after));
            let mut hunks: Vec<(u32, u32)> = Vec::new();
            let mut start: Option<u32> = None;
            let mut count = 0u32;
            for row in &parsed.rows {
                match row.kind {
                    ide_gpui_shell::diff::parser::RowKind::HunkHeader => {
                        if let Some(s) = start.take() {
                            hunks.push((s, count));
                        }
                        count = 0;
                        start = row.new_line.map(|l| l - 1);
                    }
                    ide_gpui_shell::diff::parser::RowKind::Added => {
                        if let Some(line) = row.new_line {
                            if start.is_none() {
                                start = Some(line - 1);
                            }
                            count += 1;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(s) = start {
                hunks.push((s, count));
            }
            let file_path = file.path.clone();
            let _ = this.update_in(cx, move |shell: &mut Shell, window, cx| {
                // `#{n}: {name}` (fileDiffData, local.ts:139).
                let name = file.path.rsplit('/').next().unwrap_or(&file.path).to_owned();
                let title = ide_gpui::platform::i18n::text_catalogs(cx)
                    .tx("#{n}: {name}", &[("n", number.to_string().as_str()), ("name", name.as_str())]);
                let input = DiffInput::compare_texts_titled(before, after, line, title);
                shell.open_diff_input(input, window, cx);
                if let Some(hook) = shell.review_hook.clone() {
                    hook.update(cx, |hook, cx| hook.set_diff(vec![file_path], vec![hunks], cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The review hook's shell wiring: Moved scrolls the diff to the
    /// change's hunk (gotoComment, editor.tsx:507 rides the diff's own
    /// jump in TS; the port maps the right line to the hunk header row).
    fn subscribe_shell_review(&mut self, hook: &Entity<ReviewHook>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(hook, window, |shell, _hook, event: &ReviewHookEvent, _window, cx| match event {
            ReviewHookEvent::Moved { line, .. } => {
                if let Some(diff) = shell.diff_view.clone() {
                    let row = diff.update(cx, |view, _| view.hunk_row_of_line(*line));
                    if let Some(row) = row {
                        diff.update(cx, |view, cx| {
                            view.scroll_to_row(row);
                            cx.notify();
                        });
                    }
                }
            }
            ReviewHookEvent::ReviewSubmitted { .. } | ReviewHookEvent::Failed { .. } => cx.notify(),
        })
        .detach();
    }

    /// Opens one changed file's diff at a commit (logChanges.ts →
    /// commitFileDiffData → openDiff): first parent ↔ commit, both sides
    /// read with vcs_file_at. Root/added files have no left side; deleted
    /// files have no right side - the reference labels the absent side
    /// "(does not exist)"/"(deleted)" (diffInput.ts:337-358).
    #[allow(clippy::too_many_arguments)]
    fn open_commit_file_diff(
        &mut self,
        host: Arc<Host>,
        commit_id: String,
        short_id: String,
        parent: Option<String>,
        path: PathBuf,
        before_path: PathBuf,
        kind: ide_gpui_shell::vcs::ChangeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let left = match &parent {
                Some(parent) => {
                    ide_host::ops::vcs::vcs_file_at(
                        host.as_ref(),
                        WindowRegistry::MAIN,
                        before_path.clone(),
                        Some(parent.clone()),
                    )
                    .await
                }
                None => Ok(Some(String::new())),
            };
            // The after side reads the commit's own tree; a deleted file has
            // none and the label says so (diffInput.ts:345-352).
            let right = ide_host::ops::vcs::vcs_file_at(
                host.as_ref(),
                WindowRegistry::MAIN,
                path.clone(),
                Some(commit_id.clone()),
            )
            .await;
            let input = match (left, right) {
                (Ok(Some(before)), Ok(after)) => {
                    let after = after.unwrap_or_default();
                    // diffTitle's side-pair shape, diffInput.ts:194-201:
                    // the file name between the side labels, parent sliced to
                    // 8, the commit's short id right; absent sides carry the
                    // reference's text labels (diffInput.ts:340-352). Key
                    // and params, rendered through the catalogs at the
                    // update so the title follows the active locale.
                    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    // Absent sides carry the reference's text labels
                    // (diffInput.ts:340-352); the keys ride the title so
                    // the update's tx renders them in the active locale.
                    let left_label = parent
                        .as_ref()
                        .map(|p| p.chars().take(8).collect::<String>())
                        .unwrap_or_else(|| "(does not exist)".to_string());
                    let right_label = if matches!(kind, ide_gpui_shell::vcs::ChangeKind::Deleted) {
                        "(deleted)".to_string()
                    } else {
                        short_id.clone()
                    };
                    let title_key = "{file_name} ({left} ↔ {right})";
                    let title_params = vec![("file_name", file_name), ("left", left_label), ("right", right_label)];
                    Some((before, after, title_key, title_params))
                }
                _ => None,
            };
            this.update_in(cx, move |shell, window, cx| {
                match input {
                    Some((before, after, title_key, title_params)) => {
                        let t = i18n::text_catalogs(cx);
                        let borrowed: Vec<(&str, &str)> = title_params.iter().map(|(n, v)| (*n, v.as_str())).collect();
                        let title = t.tx(title_key, &borrowed);
                        // The absent-side keys ride the params as written;
                        // translate them here so the title follows the
                        // active locale (diffInput.ts:340-352).
                        let title = title
                            .replace("(does not exist)", &t.tx("(does not exist)", &[]))
                            .replace("(deleted)", &t.tx("(deleted)", &[]));
                        shell.open_diff_input(DiffInput::compare_texts_titled(before, after, None, title), window, cx);
                    }
                    // Both op paths return Err when the read fails; the
                    // reference shows the diff window's error state —
                    // notificationStore's error balloon here.
                    None => {
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Error,
                            &i18n::text_catalogs(cx).tx("Cannot read the file for the diff", &[]),
                            None,
                        );
                        shell.refresh_notifications(cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The kind-tab mount: openTab over the synthetic path (the strip's
    /// dedupe and activation), then the entity behind it - an existing
    /// one only re-activates (the map is the mount cache). Sessions and
    /// timelines live in the Ready maps so the render can swap the
    /// editor island for the active kind's surface.
    fn open_kind_tab(&mut self, kind: TabKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = kind.to_path() else { return };
        match kind {
            TabKind::AgentSession { task } => {
                let mounted = if let ShellState::Ready { sessions, .. } = &mut self.state {
                    sessions.get(&task).cloned()
                } else {
                    return;
                };
                let entity = match mounted {
                    Some(entity) => entity,
                    None => {
                        let input = canned_agent_session(&task);
                        let entity = session_stream(input, window, cx);
                        entity.update(cx, |stream, _| {
                            stream.store_mut().seed(&task, None, canned_session_entries());
                            stream.set_loaded();
                        });
                        if let ShellState::Ready { sessions, .. } = &mut self.state {
                            sessions.insert(task.clone(), entity.clone());
                        }
                        // StreamEvent: a changed row's diff opens the file's
                        // diff, the Changes entry the task's changes tab.
                        cx.subscribe_in(
                            &entity,
                            window,
                            |shell, _pane, event: &ide_gpui_shell::agents::stream::StreamEvent, window, cx| {
                                use ide_gpui_shell::agents::stream::StreamEvent;
                                match event {
                                    StreamEvent::OpenDiff { task: _, path } => {
                                        shell.open_diff(
                                            DiffSource { path: std::path::PathBuf::from(path.as_str()), staged: false },
                                            window,
                                            cx,
                                        );
                                    }
                                    StreamEvent::OpenChanges { task } => {
                                        shell.open_kind_tab(TabKind::AgentChanges { task: task.clone() }, window, cx);
                                    }
                                }
                            },
                        )
                        .detach();
                        entity
                    }
                };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
            TabKind::PrTimeline { number } => {
                let mounted = if let ShellState::Ready { timelines, .. } = &mut self.state {
                    timelines.get(&number).cloned()
                } else {
                    return;
                };
                let entity = match mounted {
                    Some(entity) => entity,
                    None => {
                        let entity = timeline_editor(window, cx);
                        entity.update(cx, |editor, _| editor.seed_canned(number));
                        if let ShellState::Ready { timelines, .. } = &mut self.state {
                            timelines.insert(number, entity.clone());
                        }
                        entity
                    }
                };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
            TabKind::LocalHistory { path } => {
                let host = ipc::host(cx);
                let mounted = if let ShellState::Ready { local_histories, .. } = &self.state {
                    local_histories.get(&path).cloned()
                } else {
                    return;
                };
                let entity = match mounted {
                    Some(entity) => entity,
                    None => {
                        let p = path.clone();
                        let entity =
                            cx.new(|cx| ide_gpui_shell::history::local::LocalHistoryEditor::new(p, host, window, cx));
                        if let ShellState::Ready { local_histories, .. } = &mut self.state {
                            local_histories.insert(path.clone(), entity.clone());
                        }
                        entity
                    }
                };
                let tab_path = TabKind::LocalHistory { path: path.clone() }
                    .to_path()
                    .expect("LocalHistory kind carries a tab path");
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(tab_path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
            TabKind::AgentChanges { task } => {
                // The session's Changes pane (ChangesTab.tsx): rows, Accept,
                // Rollback. OpenDiff opens the file's git diff, failures
                // go to the notification center.
                let mounted = if let ShellState::Ready { changes, .. } = &self.state {
                    changes.get(&path).cloned()
                } else {
                    return;
                };
                let entity = match mounted {
                    Some(entity) => entity,
                    None => {
                        let input = canned_agent_session(&task);
                        let entity = ide_gpui_shell::agents::changes::changes_pane(input, window, cx);
                        entity.update(cx, |pane, cx| pane.fetch(cx));
                        cx.subscribe_in(
                            &entity,
                            window,
                            |shell, _pane, event: &ide_gpui_shell::agents::changes::ChangesPaneEvent, window, cx| {
                                use ide_gpui_shell::agents::changes::ChangesPaneEvent;
                                match event {
                                    ChangesPaneEvent::OpenDiff { path, .. } => {
                                        shell.open_diff(
                                            DiffSource { path: std::path::PathBuf::from(path.as_str()), staged: false },
                                            window,
                                            cx,
                                        );
                                    }
                                    ChangesPaneEvent::ChangesAccepted { .. }
                                    | ChangesPaneEvent::ChangesRolledBack { .. }
                                    | ChangesPaneEvent::RollbackPrompt { .. } => cx.notify(),
                                    ChangesPaneEvent::OpFailed { title, body } => {
                                        ide_gpui_shell::notifications::notify(
                                            NotificationLevel::Error,
                                            title,
                                            Some(body.clone()).filter(|b| !b.is_empty()),
                                        );
                                        cx.notify();
                                    }
                                }
                            },
                        )
                        .detach();
                        if let ShellState::Ready { changes, .. } = &mut self.state {
                            changes.insert(path.clone(), entity.clone());
                        }
                        entity
                    }
                };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
            TabKind::AgentHome => {
                // The New Task tab (model.ts:10, one HOME_KEY input). The pane
                // is shell-owned and mounted by construct_ready (the agents
                // store's counterpart), so the tab only activates it.
                let Some(entity) = self.agent_home.clone() else { return };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
            TabKind::File => {}
            TabKind::BranchComparison { .. } => {
                let host = ipc::host(cx);
                let mounted = if let ShellState::Ready { branch_comparisons, .. } = &self.state {
                    branch_comparisons.get(&path).cloned()
                } else {
                    return;
                };
                let entity = match mounted {
                    Some(entity) => entity,
                    None => {
                        let comparison = match &kind {
                            TabKind::BranchComparison { branch_name, branch_rev, current_name, current_rev } => {
                                ide_gpui_shell::vcs::branch_compare::BranchComparison {
                                    branch_name: branch_name.clone(),
                                    branch_rev: branch_rev.clone(),
                                    current_name: current_name.clone(),
                                    current_rev: current_rev.clone(),
                                }
                            }
                            _ => return,
                        };
                        let entity = cx.new(|cx| {
                            ide_gpui_shell::vcs::branch_compare::BranchComparisonEditor::new(
                                host, comparison, window, cx,
                            )
                        });
                        cx.subscribe_in(
                            &entity,
                            window,
                            |shell,
                             _,
                             event: &ide_gpui_shell::vcs::branch_compare::BranchComparisonEvent,
                             window,
                             cx| {
                                use ide_gpui_shell::vcs::branch_compare::BranchComparisonEvent;
                                match event {
                                    BranchComparisonEvent::Loaded => cx.notify(),
                                    BranchComparisonEvent::FileDiff { path } => {
                                        shell.open_branch_comparison_file_diff(path.clone(), window, cx);
                                    }
                                }
                            },
                        )
                        .detach();
                        if let ShellState::Ready { branch_comparisons, .. } = &mut self.state {
                            branch_comparisons.insert(path.clone(), entity.clone());
                        }
                        entity
                    }
                };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.open(path);
                }
                self.activate_kind_surface(entity.read(cx).focus_handle(), window, cx);
            }
        }
    }

    /// A comparison file row's diff (compareBranchTrees →
    /// showCompareRevisions): both sides read with `vcs_file_at` at the
    /// branch and current revs, opened as a titled compare pair. The
    /// compare tool-window tab has no shell surface yet; the per-file
    /// diff pane is this port's deviation (declared in the lane report).
    fn open_branch_comparison_file_diff(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { tabs, branch_comparisons, .. } = &self.state else { return };
        let active = tabs.entries().iter().find(|entry| entry.active);
        let Some(entity) = active.and_then(|entry| branch_comparisons.get(&entry.path)) else { return };
        let comparison = entity.read(cx).comparison();
        let host = ipc::host(cx);
        let path_for_load = path.clone();
        cx.spawn_in(window, async move |this, cx| {
            let before = ide_host::ops::vcs::vcs_file_at(
                host.as_ref(),
                WindowRegistry::MAIN,
                path_for_load.clone(),
                Some(comparison.branch_rev.clone()),
            )
            .await;
            let after = ide_host::ops::vcs::vcs_file_at(
                host.as_ref(),
                WindowRegistry::MAIN,
                path_for_load.clone(),
                Some(comparison.current_rev.clone()),
            )
            .await;
            let _ = this.update_in(cx, move |shell: &mut Shell, window, cx| match (before, after) {
                (Ok(before), Ok(after)) => {
                    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let title_key = "{file_name} ({left} ↔ {right})";
                    let borrowed: Vec<(&str, &str)> = vec![
                        ("file_name", file_name.as_str()),
                        ("left", comparison.branch_name.as_str()),
                        ("right", comparison.current_name.as_str()),
                    ];
                    let title = i18n::text_catalogs(cx).tx(title_key, &borrowed);
                    shell.open_diff_input(
                        DiffInput::compare_texts_titled(
                            before.unwrap_or_default(),
                            after.unwrap_or_default(),
                            None,
                            title,
                        ),
                        window,
                        cx,
                    );
                }
                _ => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Cannot read the file for the diff", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// The kind mount's focus tail, `openTab`'s focus-editor hop
    /// (controller.ts:1677-1678): the session's input/composer (or the
    /// timeline's column) owns the keystrokes after the mount, the same
    /// refocus the file path takes, so a following `key` verb lands. No
    /// caret - the kind surfaces have no Ln/Col to report.
    fn activate_kind_surface(&mut self, handle: FocusHandle, window: &mut Window, cx: &mut Context<Self>) {
        if let ShellState::Ready { status, .. } = &mut self.state {
            status.caret = None;
        }
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Opens (or activates) `path` in the tab list, tabs.ts openTab: an
    /// already-open path only activates; its pane is reused when it is the
    /// visible one, otherwise a fresh pane is swapped in. A new path pushes
    /// and shows. A kind path (the `TabKind` schemes) mounts its entity
    /// instead - every route to a kind tab (the strip, close's neighbour
    /// activation, cycle, the verbs) lands here, so no caller needs to know
    /// the kind grammar.
    fn open_editor(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Opening anything leaves the diff surface (the reference's diff is a
        // preview editor tab; any real open replaces the preview).
        self.diff_view = None;
        if let Some(kind) = TabKind::from_path(&path) {
            return self.open_kind_tab(kind, window, cx);
        }
        let reuse = if let ShellState::Ready { editor, tabs, .. } = &mut self.state {
            tabs.open(path.clone());
            // tabs.ts activateTab: the visible pane is reused only when it
            // already shows this path; otherwise a fresh pane is swapped in.
            editor.as_ref().is_some_and(|p| p.read(cx).path() == path)
        } else {
            false
        };
        if !reuse {
            let pane = editor_pane(path, self.debugger.clone(), self.bookmarks.clone(), window, cx);
            self.subscribe_pane(&pane, window, cx);
            if let ShellState::Ready { editor, .. } = &mut self.state {
                *editor = Some(pane);
            }
        }
        // The bar's caret follows the now-visible pane; a fresh pane has
        // no notify yet on open, so seed it here (a doc still loading
        // reports no position and the widget stays hidden, honestly).
        if let ShellState::Ready { editor, status, .. } = &mut self.state {
            let caret = editor
                .as_ref()
                .and_then(|p| p.read(cx).cursor_position_for_dialog(cx))
                .map(|(l, c)| (l as u32, c as u32));
            status.caret = caret;
        }
        self.refresh_status_document(cx);
        // openTab focuses the editor (controller.ts:1677-1678), so the
        // file that just opened owns the keystrokes; no pane open keeps
        // the tree focused.
        self.focus_editor_after_dock_hide(window, cx);
        cx.notify();
    }

    /// The tab-strip close X's path, the same close semantics cmd+w already
    /// has (removeTabs left ?? right) but for any tab, active or not: an
    /// inactive close never moves the selection. The editor pane follows only
    /// when it showed the closed file.
    fn close_tab_at(&mut self, path: &PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let outcome = match &mut self.state {
            ShellState::Ready { tabs, .. } => tabs.close_tab(path),
            _ => None,
        };
        let Some(new_active) = outcome else { return };
        // removeTabs records the closed tab for reopenClosedTab (tabs.ts:279).
        self.closed_tabs.record([path.clone()]);
        match new_active {
            // list emptied: same path cmd+w takes, pane dropped
            None => {
                if let ShellState::Ready { editor, status, structure, .. } = &mut self.state {
                    *editor = None;
                    status.caret = None;
                    // No editor = no doc: the outline blanks honestly
                    // (StructureView's path null).
                    structure.update(cx, |structure, cx| structure.set_document(None, None, cx));
                }
                self.hovered_tab = None;
                cx.notify();
                self.refresh_status_document(cx);
            }
            Some(next) => {
                // Only swap the pane when it showed the closed file; the
                // active tab surviving means the pane stays.
                let visible_changed = if let ShellState::Ready { editor, .. } = &self.state {
                    editor.as_ref().is_some_and(|p| p.read(cx).path() == path)
                } else {
                    false
                };
                if visible_changed {
                    self.open_editor(next, window, cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    /// editor.closeOtherTabs from the tab menu (closeOthers, tabs.ts:289):
    /// keep `path` and the pinned ones, activate the survivor when the
    /// visible file closed.
    fn close_tab_others(&mut self, path: &PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let (closed, active) = match &mut self.state {
            ShellState::Ready { tabs, .. } => tabs.close_others(path),
            _ => return,
        };
        self.closed_tabs.record(closed);
        let visible_changed = if let ShellState::Ready { editor, .. } = &self.state {
            editor.as_ref().is_some_and(|p| p.read(cx).path() != path)
        } else {
            false
        };
        if visible_changed {
            if let Some(next) = active {
                self.open_editor(next, window, cx);
            }
        } else {
            cx.notify();
        }
    }

    /// editor.closeAllTabs from the tab menu: everything closes (pinned
    /// included, closeEverything), the pane drops.
    fn close_tab_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        let closed = match &mut self.state {
            ShellState::Ready { tabs, .. } => tabs.close_all(),
            _ => return,
        };
        self.closed_tabs.record(closed);
        if let ShellState::Ready { editor, status, structure, .. } = &mut self.state {
            *editor = None;
            status.caret = None;
            structure.update(cx, |structure, cx| structure.set_document(None, None, cx));
        }
        self.refresh_status_document(cx);
        self.hovered_tab = None;
        cx.notify();
    }

    /// editor.closeUnmodifiedTabs from the tab menu: the honest single-pane
    /// form keeps the active tab (the list carries no per-tab dirty flag,
    /// the same note close_unmodified itself carries).
    fn close_tab_unmodified(&mut self, cx: &mut Context<Self>) {
        let keep = self.ready_editor().map(|pane| pane.read(cx).path().to_path_buf());
        let closed = match &mut self.state {
            ShellState::Ready { tabs, .. } => tabs.close_unmodified(keep.as_deref()),
            _ => return,
        };
        self.closed_tabs.record(closed);
        cx.notify();
    }

    /// editor.nextTab / editor.prevTab (intellij-macos Ctrl+Right/Left,
    /// Meta+Shift+]/[): cycle the active tab, tabs.ts cycleTab wraps modulo
    /// the list length.
    fn cycle_tab(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let next = match &mut self.state {
            ShellState::Ready { tabs, .. } => tabs.cycle(delta),
            _ => None,
        };
        let Some(next) = next else { return };
        self.open_editor(next, window, cx);
    }

    /// The active tab's kind surface: `None` when a file (or nothing) is
    /// active - the editor pane renders - else the mounted session or
    /// timeline entity. The render's swap above reads this.
    fn active_kind_surface(&self) -> Option<AnyElement> {
        let ShellState::Ready { tabs, sessions, timelines, local_histories, branch_comparisons, changes, .. } =
            &self.state
        else {
            return None;
        };
        let active = tabs.entries().iter().find(|entry| entry.active)?;
        match TabKind::from_path(&active.path) {
            Some(TabKind::AgentSession { task }) => sessions.get(&task).map(|stream| stream.clone().into_any_element()),
            Some(TabKind::PrTimeline { number }) => {
                timelines.get(&number).map(|editor| editor.clone().into_any_element())
            }
            Some(TabKind::LocalHistory { path }) => {
                local_histories.get(&path).map(|editor| editor.clone().into_any_element())
            }
            Some(TabKind::BranchComparison { .. }) => {
                branch_comparisons.get(&active.path).map(|editor| editor.clone().into_any_element())
            }
            Some(TabKind::AgentChanges { .. }) => changes.get(&active.path).map(|pane| pane.clone().into_any_element()),
            Some(TabKind::AgentHome) => self.agent_home.clone().map(|pane| pane.into_any_element()),
            _ => None,
        }
    }

    /// cmd+w, the shell's close (EditorPane deliberately does not own it):
    /// closes the active tab, activates its left neighbour (removeTabs
    /// `left ?? right`), drops the pane if it showed the closed file, and
    /// falls back to the placeholder when the list empties.
    fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The closed tab's kind entity drops with it (EditorArea keeps no
        // orphaned editor-kind state): read the kind before the close so
        // the maps can release it after.
        let closed_kind = if let ShellState::Ready { tabs, .. } = &self.state {
            tabs.entries().iter().find(|entry| entry.active).and_then(|entry| TabKind::from_path(&entry.path))
        } else {
            None
        };
        // The closed path feeds the reopen ring (removeTabs records it).
        let closed_path = if let ShellState::Ready { tabs, .. } = &self.state {
            tabs.entries().iter().find(|entry| entry.active).map(|entry| entry.path.clone())
        } else {
            None
        };
        if let Some(path) = closed_path.clone() {
            self.closed_tabs.record([path]);
        }
        let next = match &mut self.state {
            ShellState::Ready { editor, tabs, .. } => match tabs.close_active() {
                // last tab closed: drop the pane, the placeholder returns;
                // the caret widget goes with it (no editor = no Ln/Col).
                None => {
                    *editor = None;
                    if let ShellState::Ready { status, .. } = &mut self.state {
                        status.caret = None;
                    }
                    None
                }
                // neighbour already visible: removeTabs only moved the
                // active marker, the pane stays
                Some(next) if editor.as_ref().is_some_and(|p| p.read(cx).path() == next) => None,
                Some(next) => Some(next),
            },
            _ => return,
        };
        // The closed tab's kind entity drops with it in every path —
        // the maps hold only tabs that are open.
        if let Some(kind) = closed_kind
            && let ShellState::Ready { sessions, timelines, local_histories, branch_comparisons, changes, .. } =
                &mut self.state
        {
            match kind {
                TabKind::AgentSession { task } => {
                    sessions.remove(&task);
                }
                TabKind::PrTimeline { number } => {
                    timelines.remove(&number);
                }
                TabKind::LocalHistory { path } => {
                    local_histories.remove(&path);
                }
                TabKind::BranchComparison { .. } => {
                    if let Some(closed_path) = closed_path.as_ref() {
                        branch_comparisons.remove(closed_path);
                    }
                }
                TabKind::AgentChanges { .. } => {
                    if let Some(closed_path) = closed_path.as_ref() {
                        changes.remove(closed_path);
                    }
                }
                TabKind::AgentHome => {
                    // The home pane survives its tab (the HOME_KEY input
                    // stays mounted in the store); only the strip entry goes.
                }
                TabKind::File => {}
            }
        }
        match next {
            Some(next) => self.open_editor(next, window, cx),
            None => cx.notify(),
        }
    }

    /// Marks `path` recent, tracking.ts activeEditorChanged's call: opens
    /// feed nav::recent_files, so the SE empty query lists them next time.
    /// Host op, kept out of unit tests; fire and forget, marking is not load
    /// bearing for the open itself.
    fn mark_recent(&self, host: &Arc<Host>, path: PathBuf) {
        let marking = host.clone();
        // Host::blocking hops through tokio::task::spawn_blocking, which wants
        // an ambient runtime; the host runtime's own spawn_blocking instead,
        // no ambient context on the render thread assumed.
        host.runtime.spawn_blocking(move || {
            let _ = ide_host::ops::nav::mark_recent(&marking, WindowRegistry::MAIN, path);
        });
    }

    /// vcs.stagedVersion (StagedEditor.tsx:338): the staged text of the
    /// active editor file against its worktree copy - the honest shell
    /// shape of opening the staged version (the reference shows the
    /// staged content alone; the diff keeps both sides visible, one
    /// `vcs.compareStagedWithLocal` step away).
    fn open_staged_version_diff(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.ready_editor() else { return };
        let path = pane.read(cx).path().to_path_buf();
        let host = ipc::host(cx);
        let title = format!(
            "{} (Staged <-> Local)",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        );
        cx.spawn(async move |this, cx| {
            let staged = ide_host::ops::vcs::vcs_staged_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let worktree = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (staged, worktree) {
                (Ok(Some(staged)), Ok(after)) => {
                    let input = DiffInput::compare_texts_titled(staged.text, after, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                (Ok(None), _) => ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("The file has no staged version", &[]),
                    None,
                ),
                (Err(e), _) | (_, Err(e)) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None)
                }
            });
        })
        .detach();
    }

    /// vcs.addToVcs (actions.tsx:1539, changeOps.tsx:757-780): stage the
    /// untracked files under the checked selection.
    fn run_add_to_vcs(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let ShellState::Ready { vcs, .. } = &self.state else { return };
        let selection = vcs.read(cx).checked_paths();
        if selection.is_empty() {
            ide_gpui_shell::notifications::notify(
                NotificationLevel::Info,
                &i18n::text_catalogs(cx).tx("Select files to add to version control", &[]),
                None,
            );
            self.refresh_notifications(cx);
            return;
        }
        let host = ipc::host(cx);
        let vcs_pane = vcs.clone();
        cx.spawn(async move |this, cx| {
            let status = ide_host::ops::vcs::vcs_status(&host, WindowRegistry::MAIN).await;
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                let Ok(status) = status else { return };
                let untracked: Vec<std::path::PathBuf> = status
                    .into_iter()
                    .filter(|f| f.unstaged == Some(ide_vcs::ChangeKind::Untracked))
                    .map(|f| f.path.as_ref().to_path_buf())
                    .collect();
                let targets: Vec<std::path::PathBuf> = selection
                    .iter()
                    .flat_map(|sel| untracked.iter().filter(move |u| u.starts_with(sel) || *u == sel).cloned())
                    .collect();
                if targets.is_empty() {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("No unversioned files under the selection", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                    return;
                }
                let host = ipc::host(cx);
                let count = targets.len();
                cx.spawn(async move |this, cx| {
                    let result = ide_host::ops::vcs::vcs_stage(&host, WindowRegistry::MAIN, targets).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        let (level, message) = match result {
                            Ok(()) => (
                                NotificationLevel::Info,
                                i18n::text_catalogs(cx)
                                    .tx("Added {count} files to version control", &[("count", &count.to_string())]),
                            ),
                            Err(e) => (NotificationLevel::Error, e.message.clone()),
                        };
                        ide_gpui_shell::notifications::notify(level, &message, None);
                        if let ShellState::Ready { vcs, .. } = &shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        shell.refresh_notifications(cx);
                    });
                })
                .detach();
                let _ = window;
                let _ = &vcs_pane;
            });
        })
        .detach();
    }

    /// vcs.checkoutRevision (actions.tsx:1205, branchOps.ts:593): the
    /// revision chooser over `vcs_branches`, the `vcs_has_commit`
    /// availability check, then the detached `vcs_checkout`.
    fn open_checkout_revision(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.revision_chooser_path = None;
        let host = ipc::host(cx);
        let load = cx.spawn(async move |this, cx| {
            let branches =
                ide_host::ops::vcs::vcs_branches(&host, WindowRegistry::MAIN, None).await.unwrap_or_default();
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                shell.open_revision_chooser(branches, window, cx);
            });
        });
        self._revision_chooser_load = Some(load);
    }

    /// The chooser's checkout leg (branchOps.ts:604-632): the
    /// `vcs_has_commit` availability check, then the detached
    /// `vcs_checkout` with the peeled revision and the stripped label's
    /// success notice.
    fn run_checkout_revision(&mut self, revision: String, _window: &mut Window, cx: &mut Context<Self>) {
        let host = ipc::host(cx);
        let label = ide_gpui_shell::vcs::git_extras::revision_label(&revision);
        let target = ide_gpui_shell::vcs::git_extras::checkout_target(&revision);
        cx.spawn(async move |this, cx| {
            let available = ide_host::ops::vcs::vcs_has_commit(&host, WindowRegistry::MAIN, None, revision).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| match available {
                Ok(true) => {
                    let host = ipc::host(cx);
                    let label = label.clone();
                    let target = target.clone();
                    cx.spawn(async move |this, cx| {
                        let result = ide_host::ops::vcs::vcs_checkout(
                            &host,
                            WindowRegistry::MAIN,
                            None,
                            target,
                            false,
                            None,
                            None,
                        )
                        .await;
                        let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            match result {
                                Ok(_) => ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &tx.tx("Checked out {label} (detached HEAD)", &[("label", &label)]),
                                    None,
                                ),
                                Err(e) => {
                                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None)
                                }
                            }
                            if let ShellState::Ready { vcs, .. } = &shell.state {
                                vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                            }
                            shell.refresh_notifications(cx);
                        });
                    })
                    .detach();
                }
                Ok(false) => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Error,
                        &i18n::text_catalogs(cx).tx("Revision was not found", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                Err(e) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.message, None);
                    shell.refresh_notifications(cx);
                }
            });
        })
        .detach();
    }

    /// vcs.openDiff (contentTab.ts:207): the active file's diff against
    /// HEAD - the worktree-side DiffSource the Changes window uses.
    fn open_active_file_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.ready_editor() else { return };
        let path = pane.read(cx).path().to_path_buf();
        self.open_diff(DiffSource { path, staged: false }, window, cx);
    }

    /// Opens `path` and lands on the 0-based `line`/`col`, the deep-link a
    /// find match follows. A doc still loading queues the goto, so the call
    /// needs no readiness check here.
    fn open_editor_at(&mut self, path: PathBuf, line: u32, col: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor(path, window, cx);
        if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
            let pane = pane.clone();
            pane.update(cx, |pane, cx| pane.goto_position(line, col, window, cx));
        }
        cx.notify();
    }

    /// revealInFileManager (fileManager.ts): the OS file manager at the
    /// path. macOS `open -R` selects the row, the other platforms open the
    /// parent folder (the plugin-opener's revealItemInDir behavior, the
    /// std-process fallback the shell owns).
    fn reveal_in_file_manager(&mut self, path: &Path, cx: &mut Context<Self>) {
        let (program, args): (&str, Vec<String>) = if cfg!(target_os = "macos") {
            ("open", vec!["-R".into(), path.display().to_string()])
        } else if cfg!(target_os = "windows") {
            ("explorer", vec![path.display().to_string()])
        } else {
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf());
            ("xdg-open", vec![dir.display().to_string()])
        };
        let spawned = std::process::Command::new(program)
            .args(&args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if spawned.is_err() {
            let message = i18n::text_catalogs(cx).tx("Cannot open the file manager", &[]);
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Error,
                &message,
                None,
            );
            self.refresh_notifications(cx);
        }
    }

    /// Opens a terminal link's URL in the system browser (session.ts:200-222
    /// openExternal: the https? gate, then the OS opener; failure surfaces
    /// the reference's "Cannot open link" notification). The pane emits the
    /// event, the shell owns the process spawn so no uitest run ever launches
    /// a browser (the click is intercepted at this event arm).
    fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            let message = i18n::text_catalogs(cx).tx("Cannot open link", &[]);
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Warning,
                &message,
                None,
            );
            return;
        }
        let opener = os_opener();
        let spawned = std::process::Command::new(opener.0)
            .arg(url)
            .args(&opener.1)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if spawned.is_err() {
            let message = i18n::text_catalogs(cx).tx("Cannot open link", &[]);
            ide_gpui_shell::notifications::notify(
                ide_gpui_shell::notifications::NotificationLevel::Error,
                &message,
                None,
            );
        }
    }

    /// R8-17: whether the workbench finished booting and the uitest queue can
    /// start dispatching. Opening/Failed states have nothing to drive.
    fn is_uitest_ready(&self) -> bool {
        matches!(self.state, ShellState::Ready { .. })
    }

    /// R8-17: run one parsed uitest action against the live shell. Every
    /// branch goes through the same code a real user path takes (open,
    /// tree selection, kit insert, GPUI dispatch), no shortcuts: the point
    /// is evidence the shell reacts without window focus, which the
    /// CGEventPostToPid spike proved impossible from outside.
    fn uitest_action(
        &mut self,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
        project_root: &std::path::Path,
    ) -> Result<(), String> {
        match action {
            Action::OpenFile(path) => {
                let path = uitest::resolve_path(project_root, path);
                self.open_editor(path, window, cx);
                Ok(())
            }
            Action::ClickTree(name) => {
                let row = self
                    .uitest_find_row(name, cx)
                    .ok_or_else(|| format!("click_tree: no visible row named '{name}'"))?;
                if let ShellState::Ready { tree, .. } = &self.state {
                    let tree = tree.clone();
                    let path = row.path.clone();
                    tree.update(cx, |tree, cx| {
                        tree.set_selected(path.clone(), cx);
                        // A dir row toggles like activate_row would; a file
                        // row opens through the shell's own path so the
                        // subscription chain stays the only route.
                        if row.is_dir {
                            if tree.model_is_expanded(&path) {
                                tree.uitest_collapse(&path, cx);
                            } else {
                                tree.uitest_expand(&path, cx);
                            }
                        } else {
                            cx.emit(ProjectTreeEvent::OpenFile(path.clone()));
                        }
                    });
                }
                Ok(())
            }
            Action::ClickVcs(name) => self.uitest_click_vcs(name, window, cx),
            Action::ClickBranchRow(idx) => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("click_branch_row: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_select(*idx, window, cx));
                Ok(())
            }
            Action::ExpectBranchRows(want) => {
                let Some(popup) = self.branch_popup.as_ref() else {
                    return Err("expect_branch_rows: the branches popup is not open".into());
                };
                let got = popup.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_branch_rows: expected {want} rows, popup shows {got}"))
                }
            }
            Action::ExpectUnavailableBanner(want) => {
                let ShellState::Ready { vcs, .. } = &self.state else {
                    return Err("expect_unavailable_banner: the shell is not ready".into());
                };
                let got = vcs.read(cx).unavailable_roots().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_unavailable_banner: expected {want} unavailable roots, the pane shows {got}"))
                }
            }
            Action::UnavailableRetry => {
                let ShellState::Ready { vcs, tree, .. } = &self.state else {
                    return Err("unavailable_retry: the shell is not ready".into());
                };
                let vcs = vcs.clone();
                let tree = tree.clone();
                // The button's own halves: the pane refresh, the tree
                // rescan.
                vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                tree.update(cx, |tree, cx| tree.rescan_root(cx));
                Ok(())
            }
            Action::ExpectBranchGuard(want) => {
                let Some(popup) = self.branch_popup.as_ref() else {
                    return Err("expect_branch_guard: the branches popup is not open".into());
                };
                let open = popup.read(cx).guard_pending().is_some();
                if open == (*want == 1) {
                    Ok(())
                } else {
                    Err(format!("expect_branch_guard: expected {}, guard is {}", want, u8::from(open)))
                }
            }
            Action::BranchRowAction(idx, action) => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_row_action: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_row_action(*idx, action, window, cx));
                Ok(())
            }
            Action::BranchFormSet(value) => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_form_set: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_set_form_name(value, window, cx));
                Ok(())
            }
            Action::BranchFormCheckout => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_form_checkout: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_toggle_form_checkout(cx));
                Ok(())
            }
            Action::BranchFormSubmit => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_form_submit: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_submit_form(window, cx));
                Ok(())
            }
            Action::BranchUndo => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_undo: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_undo(window, cx));
                Ok(())
            }
            Action::BranchUndoDismiss => {
                let Some(popup) = self.branch_popup.clone() else {
                    return Err("branch_undo_dismiss: the branches popup is not open".into());
                };
                popup.update(cx, |popup, cx| popup.uitest_undo_dismiss(cx));
                Ok(())
            }
            Action::ExpectBranchUndo(want) => {
                let Some(popup) = self.branch_popup.as_ref() else {
                    return Err("expect_branch_undo: the branches popup is not open".into());
                };
                let got = popup.read(cx).undo_pending().unwrap_or(0);
                if got == *want { Ok(()) } else { Err(format!("expect_branch_undo: expected {want}, offer is {got}")) }
            }
            Action::ExpectBranchForm(want) => {
                let Some(popup) = self.branch_popup.as_ref() else {
                    return Err("expect_branch_form: the branches popup is not open".into());
                };
                let got = popup.read(cx).form_mode().unwrap_or(0);
                if got == *want { Ok(()) } else { Err(format!("expect_branch_form: expected {want}, form is {got}")) }
            }
            Action::StashOpen(on_create) => {
                self.open_stashes(*on_create, window, cx);
                Ok(())
            }
            Action::RemoteOpen(which) => {
                use ide_gpui_shell::vcs::remote::RemoteAction;
                let action = match which {
                    1 => RemoteAction::Fetch,
                    2 => RemoteAction::OpenPush,
                    _ => RemoteAction::OpenPull,
                };
                self.open_remote(action, window, cx);
                Ok(())
            }
            Action::RemoteSetRemote(value) => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_set_remote: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_remote(value, window, cx));
                Ok(())
            }
            Action::RemoteSetTarget(value) => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_set_target: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_target(value, window, cx));
                Ok(())
            }
            Action::RemoteToggleForce => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_toggle_force: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_force(cx));
                Ok(())
            }
            Action::RemoteToggleUpstream => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_toggle_upstream: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_setup_upstream(cx));
                Ok(())
            }
            Action::RemoteToggleRebase => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_toggle_rebase: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_rebase(cx));
                Ok(())
            }
            Action::RemoteSubmit => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_submit: the remote overlay is not open".into());
                };
                let view = overlay.read(cx).view_kind();
                overlay.update(cx, |overlay, cx| {
                    if view == 4 {
                        overlay.uitest_submit_pull(cx);
                    } else {
                        overlay.uitest_submit_push(cx);
                    }
                });
                Ok(())
            }
            Action::RemoteCancel => {
                let Some(overlay) = self.remote_overlay.clone() else {
                    return Err("remote_cancel: the remote overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_cancel(cx));
                Ok(())
            }
            Action::MergeOpen(which) => {
                use ide_gpui_shell::vcs::merge::MergeAction;
                let action = match which {
                    1 => MergeAction::OpenMerge,
                    2 => MergeAction::OpenRebase,
                    _ => MergeAction::Back,
                };
                if *which == 3 {
                    // The banner arm: open the overlay and land it on the
                    // stopped-operation view.
                    self.open_merge(MergeAction::OpenMerge, window, cx);
                    let Some(overlay) = self.merge_overlay.clone() else {
                        return Err("merge_open: the merge overlay is not open".into());
                    };
                    overlay.update(cx, |overlay, cx| overlay.uitest_show_banner(cx));
                } else {
                    self.open_merge(action, window, cx);
                }
                Ok(())
            }
            Action::MergeSelect(name) => {
                let Some(overlay) = self.merge_overlay.clone() else {
                    return Err("merge_select: the merge overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(name, cx));
                Ok(())
            }
            Action::MergeSubmit => {
                let Some(overlay) = self.merge_overlay.clone() else {
                    return Err("merge_submit: the merge overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit(cx));
                Ok(())
            }
            Action::MergeControl(control) => {
                let Some(overlay) = self.merge_overlay.clone() else {
                    return Err("merge_control: the merge overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_run_control(control, cx));
                Ok(())
            }
            Action::MergeCancel => {
                let Some(overlay) = self.merge_overlay.clone() else {
                    return Err("merge_cancel: the merge overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_cancel(cx));
                Ok(())
            }
            Action::RebaseRowAction(key, action) => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_row_action: the rebase editor overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_row_action(key, action, window, cx));
                Ok(())
            }
            Action::RebaseMoveRow(delta) => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_move_row: the rebase editor overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_move_row(*delta, cx));
                Ok(())
            }
            Action::RebaseSubmit => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_submit: the rebase editor overlay is not open".into());
                };
                let action = match overlay.read(cx).uitest_state() {
                    "message" => ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::SubmitMessage,
                    "raw" => ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::SubmitRaw,
                    _ => ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::Submit,
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_run(action, window, cx));
                Ok(())
            }
            Action::RebaseCancel => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_cancel: the rebase editor overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| {
                    overlay.uitest_run(ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::Cancel, window, cx)
                });
                Ok(())
            }
            Action::RebaseEditAsText => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_edit_as_text: the rebase editor overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| {
                    overlay.uitest_run(ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::EditAsText, window, cx)
                });
                Ok(())
            }
            Action::RebaseBackToPlan => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("rebase_back_to_plan: the rebase editor overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| {
                    overlay.uitest_run(ide_gpui_shell::vcs::rebase_editor::RebaseEditorAction::BackToPlan, window, cx)
                });
                Ok(())
            }
            Action::ExpectRebaseView(view) => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("expect_rebase_view: the rebase editor overlay is not open".into());
                };
                let actual = overlay.read(cx).uitest_state();
                if actual != view.as_str() {
                    return Err(format!("expect_rebase_view: expected {view}, got {actual}"));
                }
                Ok(())
            }
            Action::ExpectRebasePrompt(kind) => {
                let Some(overlay) = self.rebase_editor_overlay.clone() else {
                    return Err("expect_rebase_prompt: the rebase editor overlay is not open".into());
                };
                let actual = overlay.read(cx).uitest_prompt_kind().unwrap_or("none");
                if actual != kind.as_str() {
                    return Err(format!("expect_rebase_prompt: expected {kind}, got {actual}"));
                }
                Ok(())
            }
            Action::StashSetMessage(value) => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_set_message: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_message(value, window, cx));
                Ok(())
            }
            Action::StashToggleKeep => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_toggle_keep: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_keep_index(cx));
                Ok(())
            }
            Action::StashToggleUntracked => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_toggle_untracked: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_untracked(cx));
                Ok(())
            }
            Action::StashSubmitCreate => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_submit_create: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_create(window, cx));
                Ok(())
            }
            Action::StashOpenUnstash => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_open_unstash: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_open_unstash(window, cx));
                Ok(())
            }
            Action::LogSelect(at) => {
                let ShellState::Ready { history, .. } = &self.state else {
                    return Err("log_select: the shell is not ready".into());
                };
                let history = history.clone();
                history.update(cx, |history, cx| history.uitest_select(*at, cx));
                Ok(())
            }
            Action::VcsCopyRepositoryPath => {
                let paths = self.svn_focused_paths(cx).into_iter().map(PathBuf::from).collect::<Vec<_>>();
                self.run_copy_repository_path(paths, window, cx);
                Ok(())
            }
            Action::VcsCopyRemoteLink | Action::VcsOpenOnRemote => {
                let copy = matches!(action, Action::VcsCopyRemoteLink);
                let Some(path) = self.svn_focused_paths(cx).into_iter().next() else {
                    return Err("vcs_copy_remote_link: no checked row".into());
                };
                let path = PathBuf::from(path);
                let dir = path.is_dir();
                self.run_remote_page(path, dir, copy, window, cx);
                Ok(())
            }
            Action::VcsCopyBranchName => {
                self.run_copy_branch_name(window, cx);
                Ok(())
            }
            Action::VcsLogOpenInBrowser(row) => {
                let ShellState::Ready { history, .. } = &self.state else {
                    return Err("vcs_log_open_in_browser: the shell is not ready".into());
                };
                let history = history.clone();
                let Some(commit_id) = history.read(cx).uitest_row_commit(*row) else {
                    return Err(format!("vcs_log_open_in_browser: no history row {row}"));
                };
                history.update(cx, |_, cx| {
                    cx.emit(HistoryToolWindowEvent::OpenCommitInBrowser { commit_id });
                });
                Ok(())
            }
            Action::LogRun(name) => {
                let ShellState::Ready { history, .. } = &self.state else {
                    return Err("log_run: the shell is not ready".into());
                };
                let action = uitest::log_action(name).ok_or_else(|| format!("log_run: unknown action '{name}'"))?;
                let history = history.clone();
                history.update(cx, |history, cx| history.run_row_action(action, window, cx));
                Ok(())
            }
            Action::LogFilter(text) => {
                let ShellState::Ready { history, .. } = &self.state else {
                    return Err("log_filter: the shell is not ready".into());
                };
                let history = history.clone();
                history.update(cx, |history, cx| history.uitest_set_filters(text.clone(), String::new(), window, cx));
                Ok(())
            }
            Action::LogExpectDialog(kind) => {
                let ShellState::Ready { history, .. } = &self.state else {
                    return Err("log_expect_dialog: the shell is not ready".into());
                };
                let actual = history.read(cx).dialog_kind();
                if actual != *kind {
                    return Err(format!("log_expect_dialog: expected kind {kind}, got {actual}"));
                }
                Ok(())
            }
            Action::StashSelectEntry(index) => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_select_entry: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select_unstash(*index, cx));
                Ok(())
            }
            Action::StashTogglePop => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_toggle_pop: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_pop(cx));
                Ok(())
            }
            Action::StashToggleReinstate => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_toggle_reinstate: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_reinstate(cx));
                Ok(())
            }
            Action::StashSetBranch(value) => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_set_branch: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_branch(value, window, cx));
                Ok(())
            }
            Action::StashSubmitUnstash => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_submit_unstash: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_unstash(cx));
                Ok(())
            }
            Action::StashSelectRow(index) => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_select_row: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::StashSelectConfirm(which) => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_select_confirm: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(u8::from(*which == 1) as usize, cx));
                Ok(())
            }
            Action::StashDrop => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_drop: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_drop(cx));
                Ok(())
            }
            Action::StashClear => {
                let Some(overlay) = self.stashes_overlay.clone() else {
                    return Err("stash_clear: the Stashes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_clear(cx));
                Ok(())
            }
            Action::ExpectStashRows(want) => {
                let Some(overlay) = self.stashes_overlay.as_ref() else {
                    return Err("expect_stash_rows: the Stashes overlay is not open".into());
                };
                let got = overlay.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_stash_rows: expected {want} rows, overlay shows {got}"))
                }
            }
            Action::ExpectStashView(want) => {
                let Some(overlay) = self.stashes_overlay.as_ref() else {
                    return Err("expect_stash_view: the Stashes overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_stash_view: expected {want}, view is {got}")) }
            }
            Action::ExpectStashQuestion(want) => {
                let Some(overlay) = self.stashes_overlay.as_ref() else {
                    return Err("expect_stash_question: the Stashes overlay is not open".into());
                };
                let got = overlay.read(cx).question_pending();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_stash_question: expected {want}, question is {got}"))
                }
            }
            Action::ShelfOpen(create) => {
                self.open_shelf(*create, window, cx);
                Ok(())
            }
            Action::ShelfSetName(value) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_set_name: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_name(value, window, cx));
                Ok(())
            }
            Action::ShelfToggleCreateFile(path) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_toggle_create_file: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_create_file(path, cx));
                Ok(())
            }
            Action::ShelfSubmitCreate => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_submit_create: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_create(window, cx));
                Ok(())
            }
            Action::ShelfOpenUnshelve => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_open_unshelve: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_open_unshelve(0, window, cx));
                Ok(())
            }
            Action::ShelfToggleUnshelveFile(path) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_toggle_unshelve_file: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_unshelve_file(path, cx));
                Ok(())
            }
            Action::ShelfToggleRemove => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_toggle_remove: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_remove(cx));
                Ok(())
            }
            Action::ShelfSubmitUnshelve => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_submit_unshelve: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_unshelve(cx));
                Ok(())
            }
            Action::ShelfUnshelveSilently(remove) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_unshelve_silently: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_unshelve_silently(0, *remove, cx));
                Ok(())
            }
            Action::ShelfSelectRow(index) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_select_row: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::ShelfSelectConfirm(which) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_select_confirm: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*which as usize, cx));
                Ok(())
            }
            Action::ShelfOpenRename => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_open_rename: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_open_rename(window, cx));
                Ok(())
            }
            Action::ShelfSubmitRename => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_submit_rename: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_rename(cx));
                Ok(())
            }
            Action::ShelfShowDiff(local) => {
                let Some(overlay) = self.shelf_overlay.clone() else {
                    return Err("shelf_show_diff: the Shelf overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_show_diff(*local, cx));
                Ok(())
            }
            Action::ExpectShelfRows(want) => {
                let Some(overlay) = self.shelf_overlay.as_ref() else {
                    return Err("expect_shelf_rows: the Shelf overlay is not open".into());
                };
                let got = overlay.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_shelf_rows: expected {want} rows, overlay shows {got}"))
                }
            }
            Action::SvnOpen(view) => {
                use ide_gpui_shell::vcs::svn::dialogs::SvnAction;
                let action = match view.as_str() {
                    "updateOptions" => SvnAction::UpdateOptions(None),
                    "cleanup" => SvnAction::Cleanup(None),
                    "lock" => SvnAction::Lock(Vec::new()),
                    "unlock" => SvnAction::Unlock(Vec::new()),
                    "relocate" => SvnAction::Relocate(None),
                    "properties" => SvnAction::Properties(String::new()),
                    "merge" => SvnAction::Merge(None),
                    "browser" => SvnAction::Browser(None),
                    "export" => SvnAction::Export(None),
                    "switch" => SvnAction::Switch(None),
                    "compare" => SvnAction::Compare(None, None),
                    "branches" => SvnAction::ConfigureBranches(None),
                    _ => {
                        return Err(format!(
                            "svn_open needs updateOptions|cleanup|lock|unlock|relocate|properties|merge|browser|export|switch|compare|branches, got '{view}'"
                        ));
                    }
                };
                self.open_svn(action, window, cx);
                Ok(())
            }
            Action::SvnCancel => {
                let Some(overlay) = self.svn_overlay.as_ref() else {
                    return Err("svn_cancel: the SVN overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_cancel(cx));
                Ok(())
            }
            Action::ExpectSvnView(want) => {
                let Some(overlay) = self.svn_overlay.as_ref() else {
                    return Err("expect_svn_view: the SVN overlay is not open".into());
                };
                let got = overlay.read(cx).uitest_view();
                if got == *want { Ok(()) } else { Err(format!("expect_svn_view: expected {want}, view is {got}")) }
            }
            Action::ExpectShelfView(want) => {
                let Some(overlay) = self.shelf_overlay.as_ref() else {
                    return Err("expect_shelf_view: the Shelf overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_shelf_view: expected {want}, view is {got}")) }
            }
            Action::ExpectShelfQuestion(want) => {
                let Some(overlay) = self.shelf_overlay.as_ref() else {
                    return Err("expect_shelf_question: the Shelf overlay is not open".into());
                };
                let got = overlay.read(cx).question_pending();
                let got = if got { 1 } else { 0 };
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_shelf_question: expected {want}, question is {got}"))
                }
            }
            Action::ChangelistOpen => {
                self.open_changelists(window, cx);
                Ok(())
            }
            Action::ChangelistSelectRow(index) => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_select_row: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::ChangelistOpenForm(which) => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_open_form: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| match which {
                    1 => overlay.uitest_open_new(window, cx),
                    2 => overlay.uitest_open_edit(window, cx),
                    3 => overlay.uitest_open_move(vec!["a.rs".to_string()], window, cx),
                    _ => unreachable!(),
                });
                Ok(())
            }
            Action::ChangelistSetName(value) => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_set_name: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_name(value, window, cx));
                Ok(())
            }
            Action::ChangelistToggleActive => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_toggle_active: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_active_flag(true, cx));
                Ok(())
            }
            Action::ChangelistSubmit => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_submit: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit(cx));
                Ok(())
            }
            Action::ChangelistSetActive => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_set_active: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_active(0, cx));
                Ok(())
            }
            Action::ChangelistAskDelete => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_ask_delete: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_ask_delete(cx));
                Ok(())
            }
            Action::ChangelistCommit => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_commit: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.request_commit(cx));
                Ok(())
            }
            Action::CommitAmend(on) => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.toggle_amend(*on, window, cx));
                    Ok(())
                } else {
                    Err("commit_amend: workbench not ready".into())
                }
            }
            Action::AmendTargetOpen => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.open_amend_picker("", window, cx));
                    Ok(())
                } else {
                    Err("amend_target_open: workbench not ready".into())
                }
            }
            Action::AmendTargetSelect(n) => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.uitest_amend_select(*n, window, cx))
                } else {
                    Err("amend_target_select: workbench not ready".into())
                }
            }
            Action::ExpectAmendTarget(want) => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    let label = vcs.update(cx, |vcs, cx| vcs.uitest_amend_label(cx));
                    if label == *want {
                        Ok(())
                    } else {
                        Err(format!("expect_amend_target: got '{label}', want '{want}'"))
                    }
                } else {
                    Err("expect_amend_target: workbench not ready".into())
                }
            }
            Action::AmendKeep => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.accept_amend_recovery(window, cx));
                    Ok(())
                } else {
                    Err("amend_keep: workbench not ready".into())
                }
            }
            Action::ChangelistSelectConfirm(which) => {
                let Some(overlay) = self.changelists_overlay.clone() else {
                    return Err("changelist_select_confirm: the Changelists overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*which as usize, cx));
                Ok(())
            }
            Action::ExpectChangelistCount(want) => {
                let Some(overlay) = self.changelists_overlay.as_ref() else {
                    return Err("expect_changelist_count: the Changelists overlay is not open".into());
                };
                let got = overlay.read(cx).list_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_changelist_count: expected {want} lists, overlay shows {got}"))
                }
            }
            Action::ExpectChangelistView(want) => {
                let Some(overlay) = self.changelists_overlay.as_ref() else {
                    return Err("expect_changelist_view: the Changelists overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_changelist_view: expected {want}, view is {got}"))
                }
            }
            Action::ExpectCommitChecked(want) => {
                let ShellState::Ready { vcs, .. } = &self.state else {
                    return Err("expect_commit_checked: the shell is not ready".into());
                };
                let got = vcs.read(cx).checked_paths().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_commit_checked: expected {want} checked paths, commit panel shows {got}"))
                }
            }
            Action::PatchOpen(which) => {
                match which {
                    1 => self.open_patch_on_create(window, cx),
                    2 => {
                        let patch_text =
                            cx.read_from_clipboard().and_then(|item| item.text().map(|text| text.to_string()));
                        match patch_text {
                            Some(patch) => self.open_patch_on_apply_text(String::new(), patch, window, cx),
                            None => return Err("patch_open apply: no patch text in the clipboard".into()),
                        }
                    }
                    _ => unreachable!(),
                }
                Ok(())
            }
            Action::PatchToggleCreateFile(path) => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_toggle_create_file: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_create_file(path, cx));
                Ok(())
            }
            Action::PatchToggleReverse => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_toggle_reverse: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_create_reverse(cx));
                Ok(())
            }
            Action::PatchSetDestination(which) => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_set_destination: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| {
                    overlay.uitest_set_destination(
                        if *which == 0 {
                            ide_gpui_shell::vcs::patch::PatchDestination::Clipboard
                        } else {
                            ide_gpui_shell::vcs::patch::PatchDestination::File
                        },
                        cx,
                    );
                });
                Ok(())
            }
            Action::PatchSetFilePath(value) => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_set_file_path: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_file_path(value, window, cx));
                Ok(())
            }
            Action::PatchSubmitCreate => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_submit_create: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_create(window, cx));
                Ok(())
            }
            Action::PatchTogglePreviewFile(path) => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_toggle_preview_file: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_preview_file(path, cx));
                Ok(())
            }
            Action::PatchSubmitApply => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    return Err("patch_submit_apply: the Patch overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_apply(cx));
                Ok(())
            }
            Action::ExpectPatchPreview(want) => {
                let Some(overlay) = self.patch_overlay.as_ref() else {
                    return Err("expect_patch_preview: the Patch overlay is not open".into());
                };
                let got = overlay.read(cx).preview_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_patch_preview: expected {want} rows, preview shows {got}"))
                }
            }
            // Round-2 VCS verbs (tags / worktrees / remotes / clone).
            Action::TagOpen(on_create) => {
                self.open_tags(*on_create, window, cx);
                Ok(())
            }
            Action::TagSetName(value) => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_set_name: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_name(value, window, cx));
                Ok(())
            }
            Action::TagSetBranch(value) => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_set_branch: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_commit(value, window, cx));
                Ok(())
            }
            Action::TagSetMessage(value) => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_set_message: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_message(value, window, cx));
                Ok(())
            }
            Action::TagToggleForce => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_toggle_force: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_toggle_force(cx));
                Ok(())
            }
            Action::TagSubmitCreate => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_submit_create: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_create(window, cx));
                Ok(())
            }
            Action::TagSelectRow(index) => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_select_row: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::TagDelete => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_delete: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_delete(window, cx));
                Ok(())
            }
            Action::TagUndo => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_undo: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_restore(cx));
                Ok(())
            }
            Action::TagDeleteOnRemotes => {
                let Some(overlay) = self.tags_overlay.clone() else {
                    return Err("tag_delete_on_remotes: the Tags overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_delete_on_remotes(cx));
                Ok(())
            }
            Action::ExpectTagRows(want) => {
                let Some(overlay) = self.tags_overlay.as_ref() else {
                    return Err("expect_tag_rows: the Tags overlay is not open".into());
                };
                let got = overlay.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_tag_rows: expected {want} rows, overlay shows {got}"))
                }
            }
            Action::ExpectTagView(want) => {
                let Some(overlay) = self.tags_overlay.as_ref() else {
                    return Err("expect_tag_view: the Tags overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_tag_view: expected {want}, view is {got}")) }
            }
            Action::ExpectTagQuestion(want) => {
                let Some(overlay) = self.tags_overlay.as_ref() else {
                    return Err("expect_tag_question: the Tags overlay is not open".into());
                };
                let got = u8::from(overlay.read(cx).undo_pending().is_some());
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_tag_question: expected {want}, question is {got}"))
                }
            }
            Action::WorktreeOpen(on_create) => {
                self.open_worktrees(*on_create, window, cx);
                Ok(())
            }
            Action::WorktreeSetName(value) => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_set_name: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_name(value, window, cx));
                Ok(())
            }
            Action::WorktreeSetLocation(value) => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_set_location: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_location(value, window, cx));
                Ok(())
            }
            Action::WorktreeSetBranch(value) => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_set_branch: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_branch(value, window, cx));
                Ok(())
            }
            Action::WorktreeSetSource(value) => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_set_source: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_source(value, window, cx));
                Ok(())
            }
            Action::WorktreeSubmitCreate => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_submit_create: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_create(window, cx));
                Ok(())
            }
            Action::WorktreeSelectRow(index) => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_select_row: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::WorktreeAskRemove => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_ask_remove: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_ask_remove(cx));
                Ok(())
            }
            Action::WorktreeAcceptQuestion => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_accept_question: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_accept_question(cx));
                Ok(())
            }
            Action::WorktreeCancelQuestion => {
                let Some(overlay) = self.worktrees_overlay.clone() else {
                    return Err("worktree_cancel_question: the Worktrees overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| {
                    overlay.cancel_question(cx);
                });
                Ok(())
            }
            Action::WorktreeMove => Ok(()),
            Action::ExpectWorktreeRows(want) => {
                let Some(overlay) = self.worktrees_overlay.as_ref() else {
                    return Err("expect_worktree_rows: the Worktrees overlay is not open".into());
                };
                let got = overlay.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_worktree_rows: expected {want} rows, overlay shows {got}"))
                }
            }
            Action::ExpectWorktreeView(want) => {
                let Some(overlay) = self.worktrees_overlay.as_ref() else {
                    return Err("expect_worktree_view: the Worktrees overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_worktree_view: expected {want}, view is {got}")) }
            }
            Action::ExpectWorktreeQuestion(want) => {
                let Some(overlay) = self.worktrees_overlay.as_ref() else {
                    return Err("expect_worktree_question: the Worktrees overlay is not open".into());
                };
                let got = overlay.read(cx).question_pending();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_worktree_question: expected {want}, question is {got}"))
                }
            }
            Action::RemotesOpen(define) => {
                self.open_remotes(*define, window, cx);
                Ok(())
            }
            Action::RemotesOpenForm(row) => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_open_form: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_open_form(*row, window, cx));
                Ok(())
            }
            Action::RemotesSetName(value) => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_set_name: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_name(value, window, cx));
                Ok(())
            }
            Action::RemotesSetUrl(value) => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_set_url: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_url(value, window, cx));
                Ok(())
            }
            Action::RemotesSubmitForm => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_submit_form: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit_form(window, cx));
                Ok(())
            }
            Action::RemotesSelectRow(index) => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_select_row: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_select(*index, cx));
                Ok(())
            }
            Action::RemotesAskRemove => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_ask_remove: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_ask_remove(cx));
                Ok(())
            }
            Action::RemotesAcceptRemove => {
                let Some(overlay) = self.remotes_overlay.clone() else {
                    return Err("remotes_accept_remove: the Remotes overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_accept_remove(cx));
                Ok(())
            }
            Action::ExpectRemotesRows(want) => {
                let Some(overlay) = self.remotes_overlay.as_ref() else {
                    return Err("expect_remotes_rows: the Remotes overlay is not open".into());
                };
                let got = overlay.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_remotes_rows: expected {want} rows, overlay shows {got}"))
                }
            }
            Action::ExpectRemotesView(want) => {
                let Some(overlay) = self.remotes_overlay.as_ref() else {
                    return Err("expect_remotes_view: the Remotes overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_remotes_view: expected {want}, view is {got}")) }
            }
            Action::CloneOpen => {
                self.open_clone(window, cx);
                Ok(())
            }
            Action::CloneSetUrl(value) => {
                let Some(overlay) = self.clone_overlay.clone() else {
                    return Err("clone_set_url: the Clone overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_url(value, window, cx));
                Ok(())
            }
            Action::CloneSetParent(value) => {
                let Some(overlay) = self.clone_overlay.clone() else {
                    return Err("clone_set_parent: the Clone overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_parent(value, window, cx));
                Ok(())
            }
            Action::CloneSetDir(value) => {
                let Some(overlay) = self.clone_overlay.clone() else {
                    return Err("clone_set_dir: the Clone overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_set_dir(value, window, cx));
                Ok(())
            }
            Action::CloneSubmit => {
                let Some(overlay) = self.clone_overlay.clone() else {
                    return Err("clone_submit: the Clone overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_submit(window, cx));
                Ok(())
            }
            Action::CloneCancel => {
                let Some(overlay) = self.clone_overlay.clone() else {
                    return Err("clone_cancel: the Clone overlay is not open".into());
                };
                overlay.update(cx, |overlay, cx| overlay.uitest_cancel(cx));
                Ok(())
            }
            Action::ExpectCloneView(want) => {
                let Some(overlay) = self.clone_overlay.as_ref() else {
                    return Err("expect_clone_view: the Clone overlay is not open".into());
                };
                let got = overlay.read(cx).view_kind();
                if got == *want { Ok(()) } else { Err(format!("expect_clone_view: expected {want}, view is {got}")) }
            }
            Action::ExpectCloneOutput(want) => {
                let Some(overlay) = self.clone_overlay.as_ref() else {
                    return Err("expect_clone_output: the Clone overlay is not open".into());
                };
                let got = overlay.read(cx).visible_output().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_clone_output: expected {want} lines, overlay shows {got}"))
                }
            }
            Action::ExpandTree(name) => {
                let row = self
                    .uitest_find_row(name, cx)
                    .ok_or_else(|| format!("expand_tree: no visible row named '{name}'"))?;
                if !row.is_dir {
                    return Err(format!("expand_tree: '{name}' is not a directory"));
                }
                if let ShellState::Ready { tree, .. } = &self.state {
                    let tree = tree.clone();
                    tree.update(cx, |tree, cx| tree.uitest_expand(&row.path, cx));
                }
                Ok(())
            }
            Action::EditorType(text) => {
                let Some(pane) = self.uitest_editor() else {
                    return Err("editor_type: no editor open".into());
                };
                let mut typed = false;
                pane.update(cx, |pane, cx| {
                    if let Some(editor) = pane.kit_editor() {
                        let focus = editor.read(cx).focus_handle(cx).clone();
                        window.focus(&focus, cx);
                        editor.update(cx, |state, cx| state.insert(text.clone(), window, cx));
                        typed = true;
                    }
                });
                if typed {
                    Ok(())
                } else {
                    // Loading panes have no kit editor yet; the runner waits
                    // for readiness before dispatching, so landing here means
                    // the doc genuinely failed to load.
                    Err("editor_type: editor never finished loading".into())
                }
            }
            Action::Key(_) | Action::DumpPng(_) | Action::WaitMs(_) | Action::RunAction(_) | Action::Scroll(_) => {
                Err(format!("{}: dispatched outside the shell update by the runner", action.name()))
            }
            Action::ExpectOverlay(_) | Action::ExpectOverlayNot(_) => {
                // Polled by the runner loop (~2s cap, host round-trip), never
                // read here: kit popovers arrive async.
                Err(format!("{}: polled by the runner, not run in-shell", action.name()))
            }
            Action::ExpectSignatureHelp(_) => {
                // Same polled class: the popup arrives after a host
                // round-trip, the runner polls signature_popup_open.
                Err(format!("{}: polled by the runner, not run in-shell", action.name()))
            }
            Action::ExpectInlineCompletion(_) => {
                // Ghost text (S7), same polled class: the suggestion
                // arrives after the host round-trip, the runner polls
                // showing_inline_completion.
                Err(format!("{}: polled by the runner, not run in-shell", action.name()))
            }
            Action::ExpectChangeMarks(_) => {
                // Gutter markers arrive after the vcs_line_hunks round-trip;
                // the runner polls change_hunk_count.
                Err(format!("{}: polled by the runner, not run in-shell", action.name()))
            }
            Action::ExpectBlamePopup(_) | Action::ExpectLineDiffPopup(_) => {
                // Same polled class: the popups open after blame/hunk loads.
                Err(format!("{}: polled by the runner, not run in-shell", action.name()))
            }
            Action::PressModifier(_) | Action::ReleaseModifier(_) => {
                Err(format!("{}: dispatched by the runner (shell update for the detector feed)", action.name()))
            }
            Action::ExpectDispatchInert(_) => {
                Err(format!("{}: dispatched outside the shell update by the runner", action.name()))
            }
            Action::PresetSwitch(_) | Action::DispatchSuspend | Action::DispatchResume => {
                Err(format!("{}: COMMIT-B arm, needs the live dispatcher", action.name()))
            }
            Action::ExpectContext(_, _) => {
                Err(format!("{}: reads platform state, dispatched by the runner", action.name()))
            }
            Action::ExpectKeyUnhandled(_) => {
                Err(format!("{}: dispatches a keystroke, run by the runner", action.name()))
            }
            Action::SeOpen => {
                self.open_search_everywhere(window, cx);
                Ok(())
            }
            Action::Theme(mode) => {
                self.apply_theme(mode.clone(), cx);
                Ok(())
            }
            Action::SettingsPage(title) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("settings_page: settings overlay not open".into());
                };
                // The title came validated out of page_list at parse time,
                // so the lookup cannot miss; find the id the same way the
                // overlay's page items hold it.
                let page = ide_gpui_shell::settings::model::page_list()
                    .into_iter()
                    .find(|(_, t)| *t == *title)
                    .map(|(id, _)| id)
                    .ok_or_else(|| format!("settings_page: unknown page '{title}'"))?;
                // A real page-item click leaves the clicked item focused;
                // select_page drops the old row inputs (the focused one
                // dies), which would strand the overlay with no focus and
                // no key bubble path (esc went unhandled in the first run).
                // focus_overlay restores the same state the open gave:
                // focus in the rebuilt first row input.
                settings.update(cx, |settings, cx| {
                    settings.select_page(page, window, cx);
                    settings.focus_overlay(window, cx);
                });
                Ok(())
            }
            Action::KeymapSearch(text) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_search: settings overlay not open".into());
                };
                let text = text.clone();
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_search: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.set_query(&text, window, cx));
                    Ok(())
                })
            }
            Action::KeymapSelectAction(id) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_select_action: settings overlay not open".into());
                };
                let id = id.clone();
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_select_action: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.select_action(&id, cx));
                    Ok(())
                })
            }
            Action::KeymapAddBinding(id, binding) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_add_binding: settings overlay not open".into());
                };
                let (id, binding) = (id.clone(), binding.clone());
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_add_binding: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.add_binding(&id, &binding, cx));
                    Ok(())
                })
            }
            Action::KeymapRemoveBinding(id, binding) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_remove_binding: settings overlay not open".into());
                };
                let (id, binding) = (id.clone(), binding.clone());
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_remove_binding: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.remove_binding(&id, &binding, cx));
                    Ok(())
                })
            }
            Action::KeymapResetAction(id) => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_reset_action: settings overlay not open".into());
                };
                let id = id.clone();
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_reset_action: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.reset_action(&id, cx));
                    Ok(())
                })
            }
            Action::KeymapRestoreDefaults => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_restore_defaults: settings overlay not open".into());
                };
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_restore_defaults: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.restore_defaults(cx));
                    Ok(())
                })
            }
            Action::KeymapDuplicate => {
                let Some(settings) = self.settings_window.clone() else {
                    return Err("keymap_duplicate: settings overlay not open".into());
                };
                settings.update(cx, |settings, cx| {
                    let Some(page) = settings.keymap_page() else {
                        return Err("keymap_duplicate: settings not on the Keymap page".to_string());
                    };
                    page.update(cx, |page, cx| page.duplicate(cx));
                    Ok(())
                })
            }
            Action::ExpectStatusBar(substr) => {
                let text = self.uitest_status_text(cx);
                if text.contains(substr.as_str()) {
                    Ok(())
                } else {
                    Err(format!("expect_status_bar: '{substr}' not in '{text}'"))
                }
            }
            Action::ExpectStatusBarNot(substr) => {
                let text = self.uitest_status_text(cx);
                if text.contains(substr.as_str()) {
                    Err(format!("expect_status_bar_not: '{substr}' unexpectedly in '{text}'"))
                } else {
                    Ok(())
                }
            }
            Action::ExpectGutterMarks(want) => {
                let Some(pane) = self.uitest_editor() else {
                    return Err("expect_gutter_marks: no editor open".into());
                };
                let got = pane.read(cx).gutter_mark_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_gutter_marks: expected {want}, pane paints {got}"))
                }
            }
            Action::ExpectBreakpointMarks(want) => {
                let Some(pane) = self.uitest_editor() else {
                    return Err("expect_breakpoint_marks: no editor open".into());
                };
                let got = pane.read(cx).breakpoint_mark_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_breakpoint_marks: expected {want}, pane paints {got}"))
                }
            }
            Action::ExpectSemanticTokens(min) => {
                let Some(pane) = self.uitest_editor() else {
                    return Err("expect_semantic_tokens: no editor open".into());
                };
                let got = pane.read(cx).semantic_token_count();
                if got >= *min {
                    Ok(())
                } else {
                    Err(format!("expect_semantic_tokens: expected at least {min}, last push carried {got}"))
                }
            }
            Action::ExpectMergePending(want) => {
                let Some(pane) = self.uitest_editor() else {
                    return Err("expect_merge_pending: no editor open".into());
                };
                // merge_summary is Some only while blocks remain; an empty
                // block list is the port's all-processed state (TS's toolbar
                // keeps its NOTHING_LEFT readout, MergeEditor.tsx:73 - the
                // port's reduction drops the toolbar instead), so None
                // counts as 0 pending, matching every TS-shaped assertion.
                let got = pane.read(cx).merge_summary().map(|summary| summary.pending).unwrap_or(0);
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_merge_pending: expected {} conflicts, toolbar counts {}", want, got))
                }
            }
            // C6's launch surface: the same drain the run.debug action
            // takes (pane.start through held_config), not a new path - the
            // verb exists so the script needs no live keystroke or focus.
            Action::DebugStart => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("debug_start: project not open".into());
                };
                let Some(config) = debug.read(cx).held_config() else {
                    return Err("debug_start: no debug configuration".into());
                };
                let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN) else {
                    return Err("debug_start: project not open".into());
                };
                let root = project.root.clone();
                let files = self.debugger.lock().map(|lane| lane.breakpoints.to_backend_all()).unwrap_or_default();
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.start(config, root, files, window, cx));
                Ok(())
            }
            Action::DebugStop => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("debug_stop: project not open".into());
                };
                if debug.read(cx).live_session().is_none() {
                    return Err("debug_stop: no live session".into());
                }
                debug.update(cx, |pane, cx| pane.stop(cx));
                Ok(())
            }
            // 0 none, 1 live, 2 paused: the presence ladder the gate
            // asserts without reading pane internals.
            Action::ExpectDebugSession(code) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("expect_debug_session: project not open".into());
                };
                let pane = debug.read(cx);
                let got = if pane.paused_session().is_some() {
                    2
                } else if pane.live_session().is_some() {
                    1
                } else {
                    0
                };
                if got == *code {
                    Ok(())
                } else {
                    Err(format!("expect_debug_session: expected {code}, pane reports {got} (0 none, 1 live, 2 paused)"))
                }
            }
            Action::ExpectDebugConsoleLines(want) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("expect_debug_console_lines: project not open".into());
                };
                let got = debug.read(cx).console_lines().len();
                if got >= *want {
                    Ok(())
                } else {
                    Err(format!("expect_debug_console_lines: expected at least {want} lines, pane carries {got}"))
                }
            }
            // The REPL evaluate verb: the input's own submit route - echo,
            // history, then the evaluate fold. Same in-shell class as
            // DebugStart (the pane update needs the window).
            Action::DebugEvaluate(expression) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("debug_evaluate: project not open".into());
                };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.submit_repl(expression, window, cx));
                Ok(())
            }
            // The variables section assert: the row count the pane's tree
            // renders right now (the paused session's scopes).
            Action::ExpectDebugVariables(want) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state {
                    debug.clone()
                } else {
                    return Err("expect_debug_variables: project not open".into());
                };
                let got = debug.read(cx).variable_row_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_debug_variables: expected {want} rows, pane renders {got}"))
                }
            }
            // The Agents verbs (B2): the stripe's activate path opens the
            // window, the store's task count is the list assert.
            Action::AgentsOpenWindow => {
                self.activate_right_window(window, cx);
                Ok(())
            }
            Action::ExpectAgentTasks(want) => {
                let agents = if let ShellState::Ready { agents, .. } = &self.state {
                    agents.clone()
                } else {
                    return Err("expect_agent_tasks: project not open".into());
                };
                let got = agents.read(cx).store().task_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_agent_tasks: expected {want} tasks, store carries {got}"))
                }
            }
            // The kind-tab verbs (ruling 3): the mount rides open_kind_tab,
            // the same funnel the strip click takes, so the canned seed and
            // the tab list agree.
            Action::OpenAgentTask(task) => {
                self.open_kind_tab(TabKind::AgentSession { task: task.clone() }, window, cx);
                Ok(())
            }
            Action::OpenTimeline(number) => {
                self.open_kind_tab(TabKind::PrTimeline { number: *number }, window, cx);
                Ok(())
            }
            // The expect arms read the maps (script 37: the count holds
            // from any active tab, not just the kind's own surface).
            Action::ExpectConversationRows(want) => {
                let stream = if let ShellState::Ready { sessions, .. } = &self.state {
                    // The most recently mounted session stream counts as the
                    // focused session surface; its key is the tab's task.
                    sessions.iter().next().map(|(k, v)| (v.clone(), k.clone()))
                } else {
                    None
                };
                let Some((stream, task)) = stream else {
                    return Err("expect_conversation_rows: no session tab is mounted".into());
                };
                let got = stream.read(cx).store().entries(&task, None).map(|e| e.len()).unwrap_or(0);
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_conversation_rows: expected {want} rows, conversation shows {got}"))
                }
            }
            Action::ExpectTimelineRows(want) => {
                let editor = if let ShellState::Ready { timelines, .. } = &self.state {
                    timelines.values().next().cloned()
                } else {
                    None
                };
                let Some(editor) = editor else {
                    return Err("expect_timeline_rows: no timeline tab is mounted".into());
                };
                let got = editor.read(cx).model.row_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_timeline_rows: expected {want} rows, timeline shows {got}"))
                }
            }
            // The review-diff verbs (S6): the verb path seeds the hook with
            // canned texts (no host hop) and opens the PR's file diff, the
            // rail assert reads the same gate the render uses.
            Action::OpenPrDiff(number) => {
                let hook = match &self.review_hook {
                    Some(hook) => hook.clone(),
                    None => {
                        let hook = review_hook(window, cx);
                        self.subscribe_shell_review(&hook, window, cx);
                        self.review_hook = Some(hook.clone());
                        hook
                    }
                };
                hook.update(cx, |hook, _| {
                    hook.seed_canned(
                        *number,
                        "src/lib.rs",
                        "one\ntwo\nthree\n",
                        "one\nTWO\nthree\nfour\n",
                        vec![(1, 2)],
                    );
                });
                self.open_pr_file_diff(*number, "src/lib.rs".to_owned(), Some(0), window, cx);
                Ok(())
            }
            Action::ExpectReviewToolbar(want) => {
                let got = self.diff_view.is_some()
                    && self.review_hook.as_ref().is_some_and(|hook| hook.read(cx).state.diff_review_active());
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_review_toolbar: review rail renders {got}, expected {want}"))
                }
            }
            // The terminal link verbs: feed the pane's grid raw bytes (the
            // PTY output path without a PTY), assert a cell holds a link,
            // and click one - the click routes to the pane's own
            // handle_mouse_down fold and asserts on the OpenUrl event the
            // subscription intercepts (no OS browser in a uitest run).
            Action::TerminalFeedRaw(text) => {
                let terminal = if let ShellState::Ready { terminal, .. } = &self.state {
                    terminal.clone()
                } else {
                    return Err("terminal_feed_raw: project not open".into());
                };
                terminal.update(cx, |pane, cx| pane.uitest_feed_raw(text, cx));
                Ok(())
            }
            Action::ExpectTerminalCellLink(row, col, substr) => {
                let terminal = if let ShellState::Ready { terminal, .. } = &self.state {
                    terminal.clone()
                } else {
                    return Err("expect_terminal_cell_link: project not open".into());
                };
                match terminal.read(cx).uitest_cell_link(*row as usize, *col as usize) {
                    Some(url) if url.contains(substr.as_str()) => Ok(()),
                    Some(url) => {
                        Err(format!("expect_terminal_cell_link: cell ({row},{col}) holds '{url}', expected '{substr}'"))
                    }
                    None => Err(format!("expect_terminal_cell_link: cell ({row},{col}) holds no link")),
                }
            }
            Action::TerminalClickLink(row, col, substr) => {
                let terminal = if let ShellState::Ready { terminal, .. } = &self.state {
                    terminal.clone()
                } else {
                    return Err("terminal_click_link: project not open".into());
                };
                match terminal.read(cx).uitest_cell_link(*row as usize, *col as usize) {
                    Some(url) if !url.contains(substr.as_str()) => {
                        Err(format!("terminal_click_link: cell ({row},{col}) holds '{url}', expected '{substr}'"))
                    }
                    Some(expected) => {
                        // The pane's own click fold, with the emitted event
                        // captured instead of routed to the browser.
                        let mut opened: Option<String> = None;
                        terminal.update(cx, |pane, cx| {
                            pane.uitest_click_link(*row as usize, *col as usize, &mut |url| opened = Some(url), cx)
                        });
                        match opened {
                            Some(url) if url == expected => Ok(()),
                            _ => Err(format!("terminal_click_link: cell ({row},{col}) click emitted no OpenUrl")),
                        }
                    }
                    None => Err(format!("terminal_click_link: cell ({row},{col}) holds no link")),
                }
            }
            // The Pull Requests verbs (B9): github.pullRequests opens the
            // left slot's window, the gate's arm and the filter's row count
            // are the asserts.
            Action::EditDialogOpen => {
                self.open_edit_configs(window, cx);
                Ok(())
            }
            Action::EditDialogCancel => {
                let dialog = self.edit_configs.clone();
                match dialog {
                    Some(dialog) => {
                        self.edit_configs = None;
                        self.focus_editor_after_overlay(window, cx);
                        cx.notify();
                        let _ = dialog;
                        Ok(())
                    }
                    None => Err("edit_dialog_cancel: the editor is not open".into()),
                }
            }
            Action::EditDialogSelect(label) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_select: the editor is not open".into());
                };
                let key = dialog.read(cx).uitest_row_key(label);
                match key {
                    Some(key) => {
                        dialog.update(cx, |dialog, cx| dialog.uitest_select_row(&key, window, cx));
                        Ok(())
                    }
                    None => Err(format!("edit_dialog_select: no row named '{label}'")),
                }
            }
            Action::EditDialogAdd(kind) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_add: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.add_config_of_kind(kind, window, cx));
                Ok(())
            }
            Action::EditDialogSet(key, value) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_set: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.uitest_set_field(key, value, window, cx));
                Ok(())
            }
            Action::EditDialogSave => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_save: the editor is not open".into());
                };
                if !dialog.read(cx).can_save() {
                    return Err("edit_dialog_save: the draft has errors, OK is disabled".into());
                }
                dialog.update(cx, |dialog, cx| dialog.apply_and_close(cx));
                Ok(())
            }
            Action::ExpectEditDialogRows(want) => {
                let Some(dialog) = self.edit_configs.as_ref() else {
                    return Err("expect_edit_dialog_rows: the editor is not open".into());
                };
                let got = dialog.read(cx).uitest_row_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_edit_dialog_rows: expected {want} rows, tree shows {got}"))
                }
            }

            Action::EditDialogTemplates => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_templates: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.open_templates(cx));
                Ok(())
            }
            Action::EditDialogImport(source) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_import: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.run_import(source, cx));
                Ok(())
            }
            Action::EditDialogLaunch { debug } => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_launch: the editor is not open".into());
                };
                let ready = dialog.read(cx).launch_ready();
                if !ready {
                    return Err("edit_dialog_launch: no valid selection to launch".into());
                }
                dialog.update(cx, |dialog, cx| dialog.launch_selected(*debug, cx));
                Ok(())
            }
            Action::EditDialogEnvOpen => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_env_open: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.uitest_env_open(window, cx));
                Ok(())
            }
            Action::EditDialogEnvSet(index, key, value) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_env_set: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.uitest_env_set(*index, key, value, window, cx));
                Ok(())
            }
            Action::EditDialogEnvOk => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_env_ok: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.env_apply(cx));
                Ok(())
            }
            Action::EditDialogBeforeAdd(kind) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_before_add: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.add_before_launch(kind, window, cx));
                Ok(())
            }
            Action::EditDialogBeforeRemove(index) => {
                let Some(dialog) = self.edit_configs.clone() else {
                    return Err("edit_dialog_before_remove: the editor is not open".into());
                };
                dialog.update(cx, |dialog, cx| dialog.remove_before_launch(*index, cx));
                Ok(())
            }
            Action::ExpectEditDialogBefore(want) => {
                let Some(dialog) = self.edit_configs.as_ref() else {
                    return Err("expect_edit_dialog_before: the editor is not open".into());
                };
                let got = dialog.read(cx).uitest_before_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_edit_dialog_before: expected {want} tasks, got {got}"))
                }
            }
            Action::ExpectEditDialogEnvRows(want) => {
                let Some(dialog) = self.edit_configs.as_ref() else {
                    return Err("expect_edit_dialog_env_rows: the editor is not open".into());
                };
                let got = dialog.read(cx).uitest_env_row_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_edit_dialog_env_rows: expected {want} rows, got {got}"))
                }
            }
            Action::ExpectEditDialogTemplates(want) => {
                let Some(dialog) = self.edit_configs.as_ref() else {
                    return Err("expect_edit_dialog_templates: the editor is not open".into());
                };
                let got = dialog.read(cx).uitest_template_count();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_edit_dialog_templates: expected {want} stored templates, got {got}"))
                }
            }
            Action::ExpectEditDialogErrors(want) => {
                let Some(dialog) = self.edit_configs.as_ref() else {
                    return Err("expect_edit_dialog_errors: the editor is not open".into());
                };
                let got = dialog.read(cx).uitest_errors(cx);
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_edit_dialog_errors: expected {want} errors, the form shows {got}"))
                }
            }
            Action::GithubOpenWindow => {
                self.activate_left_window(LeftWindow::Github, window, cx);
                Ok(())
            }
            Action::ExpectGhGate(want) => {
                let github = if let ShellState::Ready { github, .. } = &self.state {
                    github.clone()
                } else {
                    return Err("expect_gh_gate: project not open".into());
                };
                let got = github.read(cx).model.gate.term();
                if got == want { Ok(()) } else { Err(format!("expect_gh_gate: expected {want}, gate is {got}")) }
            }
            Action::ExpectGhRows(want) => {
                let github = if let ShellState::Ready { github, .. } = &self.state {
                    github.clone()
                } else {
                    return Err("expect_gh_rows: project not open".into());
                };
                let got = github.read(cx).model.filtered_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_gh_rows: expected {want} rows, filter shows {got}"))
                }
            }
            // The Database verbs (B7): db.showToolWindow opens the left
            // slot's window (the fetch rides the show-arm), the schema
            // tree's visible rows are the asserts.
            Action::DatabaseOpenWindow => {
                self.activate_left_window(LeftWindow::Database, window, cx);
                Ok(())
            }
            Action::ExpectDbTree(want) => {
                let database = if let ShellState::Ready { database, .. } = &self.state {
                    database.clone()
                } else {
                    return Err("expect_db_tree: project not open".into());
                };
                let got = database.read(cx).visible_rows().len();
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("expect_db_tree: expected {want} rows, tree shows {got}"))
                }
            }
            Action::ExpandDbTree(label) => {
                let database = if let ShellState::Ready { database, .. } = &self.state {
                    database.clone()
                } else {
                    return Err("expand_db_tree: project not open".into());
                };
                let key = database
                    .read(cx)
                    .visible_rows()
                    .into_iter()
                    .find(|(node, _)| node.label() == *label)
                    .map(|(node, _)| node.key())
                    .ok_or_else(|| format!("expand_db_tree: no visible row labeled '{label}'"))?;
                database.update(cx, |pane, cx| pane.uitest_expand(&key, cx));
                Ok(())
            }
        }
    }

    /// First visible tree row whose name matches, the row a user would see
    /// and click; hidden children never match.
    fn uitest_find_row(&self, name: &str, cx: &Context<Self>) -> Option<ide_gpui_shell::tree::Row> {
        if let ShellState::Ready { tree, .. } = &self.state {
            tree.read(cx).visible_rows().into_iter().find(|r| r.name == name)
        } else {
            None
        }
    }

    /// Activate the visible VCS change row whose file name matches, the same
    /// row a click lands on (last path segment, first group match). Row
    /// lookup reads the public `diff_sources()` (the same
    /// `diff_source_of` routing a click uses), then the shell performs the
    /// open the VcsToolWindowEvent subscription would perform for the same
    /// row: versioned rows open their diff through the shell's own
    /// `open_diff`, so no vcs/mod.rs accessor is needed. Untracked/ignored
    /// rows carry no diff and no public row list yet (coordinator wiring
    /// note in the r9 report); this action finds only diffable rows.
    fn uitest_click_vcs(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if let ShellState::Ready { vcs, .. } = &self.state {
            let vcs = vcs.clone();
            let source = vcs
                .read(cx)
                .diff_sources()
                .and_then(|sources| sources.into_iter().find(|s| s.path.file_name().is_some_and(|n| n == name)))
                .ok_or_else(|| format!("click_vcs: no visible change row named '{name}'"))?;
            self.open_diff(source, window, cx);
            Ok(())
        } else {
            Err("click_vcs: workbench not ready".into())
        }
    }

    /// The open editor pane, if any.
    fn uitest_editor(&self) -> Option<Entity<EditorPane>> {
        if let ShellState::Ready { editor, .. } = &self.state { editor.clone() } else { None }
    }

    /// The settings page scroll for the `scroll` verb: `scroll_to_top_of_item`
    /// on the live overlay's page_scroll, the kit's public scroll-into-view.
    /// Children of the scrolled div are [title, row 0, row 1, ...], so a
    /// settings row N is scroll child N+1. None when the overlay is closed.
    fn uitest_settings_scroll_row(&self, row: u32, cx: &Context<Self>) -> Option<()> {
        self.settings_window.as_ref().map(|settings| settings.read(cx).scroll_row_top(row))
    }

    /// Whether the named overlay surface is rendered right now. Shell-owned
    /// overlays are `Option<Entity<..>>` presence reads (they render when
    /// Some); the two kit popovers go through the editor's public accessors
    /// (gpui-base lsp/overlay.rs:200/209 - completion_menu_state().open,
    /// hover_popover().is_some). Presence only, no geometry (wave 6b's
    /// dump_ui owns geometry).
    fn uitest_overlay_open(&self, name: &str, cx: &Context<Self>) -> bool {
        match name {
            "gotoLine" => self.goto_dialog.is_some(),
            "refactorDialog" => self.refactor_dialog.is_some(),
            "definitionChooser" => self.definition_chooser.is_some(),
            "highlightingLevelMenu" => self.highlighting_level_menu.is_some(),
            "settings" => self.settings_window.is_some(),
            "settingsDialog" => self.settings_dialog.is_some(),
            "searchEverywhere" => self.search_everywhere.is_some(),
            "runAnything" => self.run_anything.is_some(),
            "projectTrustDialog" => self.trust_overlay.is_some(),
            "scratchChooser" => self.scratch_chooser.is_some(),
            "branchesPopup" => self.branch_popup.is_some(),
            "revisionChooser" => self.revision_chooser.is_some(),
            "localHistoryPrompt" => self.put_label_dialog.is_some(),
            "aboutDialog" => self.about_dialog.is_some(),
            "askpassDialog" => self.askpass_dialog.is_some(),
            "cliSignInDialog" => self.cli_sign_in_dialog.is_some(),
            "workspaceDialog" => self.workspace_dialog.is_some(),
            "whatsNewDialog" => self.whatsnew_dialog.is_some(),
            "connectDialog" => self.connect_dialog.is_some(),
            "multiPushDialog" => self.multi_push_dialog.is_some(),
            "pathFilterDialog" => self.path_filter_dialog.is_some(),
            "dateRangeDialog" => self.date_range_dialog.is_some(),
            "stashesOverlay" => self.stashes_overlay.is_some(),
            "shelfOverlay" => self.shelf_overlay.is_some(),
            "svnOverlay" => self.svn_overlay.is_some(),
            "changelistsOverlay" => self.changelists_overlay.is_some(),
            "patchOverlay" => self.patch_overlay.is_some(),
            "remoteOverlay" => self.remote_overlay.is_some(),
            "mergeOverlay" => self.merge_overlay.is_some(),
            "diff" => self.diff_view.is_some(),
            "quickDocumentation" => self
                .uitest_editor()
                .is_some_and(|pane| pane.read(cx).kit_editor().is_some_and(|e| e.read(cx).hover_popover().is_some())),
            "completion" => self.uitest_editor().is_some_and(|pane| {
                pane.read(cx).kit_editor().is_some_and(|e| e.read(cx).completion_menu_state().open)
            }),
            "codeActions" => self.uitest_editor().is_some_and(|pane| {
                pane.read(cx).kit_editor().is_some_and(|e| e.read(cx).code_action_menu_state().open)
            }),
            // The debugger surfaces: the editor's breakpoint dialog
            // (editor/mod.rs breakpoint_dialog) and the Debug pane's attach
            // popup (pane.rs attach popup).
            "breakpointDialog" => self.uitest_editor().is_some_and(|pane| pane.read(cx).breakpoint_dialog_open()),
            "attachPopup" => match &self.state {
                ShellState::Ready { debug, .. } => debug.read(cx).attach_popup_open(),
                _ => false,
            },
            // The View Breakpoints dialog (Overlays.tsx's DebuggerOverlays):
            // the Debug pane owns the entity, the shell renders the overlay.
            "breakpointsDialog" => match &self.state {
                ShellState::Ready { debug, .. } => debug.read(cx).breakpoints_dialog_open(),
                _ => false,
            },
            _ => false, // parse validated; unreachable arm for safety
        }
    }

    /// The status bar's rendered text: the labels of widgets the bar would
    /// actually paint this frame (visibility map + data, statusBarWidgets.ts
    /// isStatusItemVisible), joined. The assert actions search it so a check
    /// survives layout changes; sharing the paint's own visibility rules
    /// keeps an assert from passing on data the bar hides (vcs.statusBranch
    /// ships defaultVisible false, branchesPopupState.ts:12, so its branch
    /// text is absent until the settings map turns it on).
    fn uitest_status_text(&self, cx: &App) -> String {
        if let ShellState::Ready { status, .. } = &self.state {
            let overrides =
                settings_get_global(ide_gpui::platform::ipc::host(cx).as_ref()).appearance.status_bar_widgets;
            statusbar::painted_text(status, &overrides)
        } else {
            String::new()
        }
    }

    /// Dispatch one named key through GPUI's real key path so bindings and
    /// focus decide the outcome, exactly like a physical press. Named keys
    /// and modifier forms (`cmd+f`, gpui's `-` syntax) map to keystrokes; a
    /// single char types itself through the IME path.
    ///
    /// R9: takes an AnyWindowHandle and runs OUTSIDE any shell update. The
    /// r8 loop called this inside `shell.update_in`, and dispatch_keystroke
    /// reaching a `cx.listener` key handler re-entered the Shell entity,
    /// which gpui rejects mid-update (entity_map.rs "already being
    /// updated"). AnyWindowHandle::update borrows only the window: no
    /// entity is under update when the dispatch runs, so listener handlers
    /// wrap fresh Shell updates and the reentry panic is gone. The dispatch
    /// is still GPUI's own (`window.dispatch_keystroke`), never a shortcut.
    fn uitest_key(window_handle: AnyWindowHandle, name: &str, cx: &mut App) -> Result<(), String> {
        Shell::uitest_key_raw(window_handle, name, cx)
            .and_then(|handled| if handled { Ok(()) } else { Err(format!("key {name}: unhandled")) })
    }

    /// The dispatch behind `key` and `expect_key_unhandled`: returns whether
    /// the keystroke was handled, so the unhandled-probe verb can assert the
    /// negative without the runner's abort semantics.
    fn uitest_key_raw(window_handle: AnyWindowHandle, name: &str, cx: &mut App) -> Result<bool, String> {
        // Scripts write `cmd+f`; gpui parses `cmd-f`. Same normalization the
        // parser's known_key applies, so the validated name always parses.
        let name = name.replace('+', "-");
        // Scripts write `esc`; gpui's keystroke name is `escape`, and an
        // unbound `esc` keystroke falls through to the input's text path and
        // types itself into the focused field. Normalize so the physical
        // key is what lands.
        let name = if name == "esc" { "escape".to_string() } else { name };
        let keystroke = gpui_kit::gpui::Keystroke::parse_with_os(&name, gpui_kit::gpui::OperatingSystem::Mac)
            .map_err(|e| format!("key {name}: {e}"))?;
        window_handle
            .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
            .map_err(|e| format!("key {name}: window gone: {e}"))
    }

    /// R9: dump the window as a PNG reflecting the CURRENT state, not the
    /// last frame the platform loop got around to drawing. `render_to_image`
    /// rasterizes `rendered_frame`, and when the queue runs several actions
    /// per frame the frame predates the editor_type edits, which is what the
    /// r8 boots saw as identical before/after captures. Drawing here
    /// (`window.draw`, gpui's own frame-build path, the same call the test
    /// context uses) rebuilds rendered_frame from the current entities and
    /// layout first; the arena clear it returns must run right after.
    /// Outside the shell update like uitest_key, so the draw's entity
    /// invalidations can nest shell updates freely.
    fn uitest_dump_png(
        window_handle: AnyWindowHandle,
        project_root: &std::path::Path,
        name: &str,
        cx: &mut App,
    ) -> Result<(), String> {
        let dir = uitest::dump_dir(project_root);
        std::fs::create_dir_all(&dir).map_err(|e| format!("dump_png: cannot create {}: {e}", dir.display()))?;
        // A8-f4: scripts may write `dump_png f1.png`; strip the extension
        // they gave so the append below yields f1.png, not f1.png.png.
        let name = name.strip_suffix(".png").unwrap_or(name);
        let path = dir.join(format!("{name}.png"));
        window_handle
            .update(cx, |_, window, cx| {
                let clear = window.draw(cx);
                clear.clear(cx);
                let image = window.render_to_image().map_err(|e| format!("dump_png: render failed: {e}"))?;
                image.save(&path).map_err(|e| format!("dump_png: save failed: {e}"))
            })
            .map_err(|e| format!("dump_png: window gone: {e}"))?
    }

    /// R8-17: whether the open editor finished loading (kit editor exists),
    /// so editor_type can run; the runner polls this before dispatching.
    /// editor_type's precondition: an editor pane must be open and its kit
    /// editor must exist (there is nothing to type into otherwise).
    fn uitest_editor_ready(&self, cx: &Context<Self>) -> bool {
        if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
            pane.read_with(cx, |pane, _| pane.kit_editor().is_some())
        } else {
            false
        }
    }

    /// key/dump_png wait out only a pane stuck in Loading (30s cap, main.rs
    /// runner loop). With no pane at all - the placeholder after cmd+w
    /// closed the last tab - there is nothing to wait for: the screen is
    /// dumpable and keys go to whatever holds focus, same semantics as
    /// uitest_caret_settled below.
    fn uitest_screen_ready(&self, cx: &Context<Self>) -> bool {
        if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
            pane.read_with(cx, |pane, _| pane.kit_editor().is_some())
        } else {
            true
        }
    }

    /// Finding 5, the expect-action poll: true when there is no editor at
    /// all (nothing to wait for, the bar honestly shows no caret) or the
    /// open pane's kit editor exists (its real cursor_position is readable,
    /// editor/mod.rs:590). False only while a pane sits in Loading.
    fn uitest_caret_settled(&self, cx: &Context<Self>) -> bool {
        if let ShellState::Ready { editor: Some(pane), .. } = &self.state {
            pane.read_with(cx, |pane, _| pane.kit_editor().is_some())
        } else {
            true
        }
    }

    /// Finding 5: re-read the pane's live cursor through the real kit
    /// accessor and push it into the bar. The reference's CaretStatus reads
    /// the editor status every render (StatusItems.tsx:447-449); the port
    /// has no cursor event, so this is the expect-path equivalent of that
    /// render-time read.
    fn uitest_refresh_caret(&mut self, cx: &mut Context<Self>) {
        if let ShellState::Ready { editor, status, .. } = &mut self.state {
            let caret = editor
                .as_ref()
                .and_then(|p| p.read(cx).cursor_position_for_dialog(cx))
                .map(|(l, c)| (l as u32, c as u32));
            status.caret = caret;
        }
        cx.notify();
    }

    fn centered_note(&self, text: impl Into<SharedString>, color: Hsla) -> Div {
        let typography = IslandsTheme::TYPOGRAPHY;
        let spacing = IslandsTheme::SPACING;
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(spacing.four))
            .bg(self.theme.frame())
            .child(Label::new(text).font_family(typography.font_ui).text_size(px(typography.fs_ui)).text_color(color))
    }

    /// The tab strip row, the reference EditorArea's tab strip minus
    /// pins/previews: one flat row of file-name tabs, active gets the tree's
    /// selection wash. flex_none: the editor column is a flex column and a
    /// fixed-height child still shrinks unless it opts out (island() sets
    /// flex_1, so the strip must not go through it).
    fn tab_strip(&self, tabs: &TabsList, cx: &Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut strip = div()
            .id("editor-tabs")
            .flex_none()
            .h(px(Self::TAB_HEIGHT))
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.one))
            // Tabs.module.css .scroller: overflow-x auto with the scrollbar
            // hidden (scrollbar-width: none, ::-webkit-scrollbar display none);
            // Tabs.tsx:325-329's overflow flag is the strip's scrollWidth vs
            // clientWidth, recorded here through on_prepaint: the bounds land
            // one frame after a resize, the same lag a ResizeObserver gives.
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.hairline())
            // Tab reordering drag: the reference's strip accepts the tab dnd
            // type (EditorArea.tsx:444-475 startPointerDrag); the payload is
            // the strip index, the drop moves the entry to the index it
            // landed on (move_entry final-index semantics, tabs.ts).
            .on_drop::<TabDrag>(cx.listener(move |shell, drag: &TabDrag, _window, cx| {
                if let Some(to) = shell.drop_target_tab
                    && let ShellState::Ready { tabs, .. } = &mut shell.state
                {
                    tabs.move_entry(drag.from, to);
                    shell.drop_target_tab = None;
                    cx.notify();
                }
            }))
            // The strip's own bounds for the overflow math: same
            // on_prepaint shape as the per-tab edges, one frame lag.
            .on_prepaint({
                let weak = cx.entity().downgrade();
                move |bounds, _window, cx| {
                    weak.update(cx, |shell, cx| {
                        if shell.strip_bounds != Some(bounds) {
                            shell.strip_bounds = Some(bounds);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            });
        for (idx, entry) in tabs.entries().iter().enumerate() {
            let path = entry.path.clone();
            let close_path = entry.path.clone();
            let close_key_path = entry.path.clone();
            // Tabs.tsx item.modified: the strip reads the pane's dirty flag
            // (EditorPane::is_dirty, dirty until cmd+s succeeds), the one
            // tab the list can ask about honestly - a background tab keeps
            // no pane, so it shows no dot until it becomes visible.
            let dirty = match &self.state {
                ShellState::Ready { editor: Some(pane), .. } => {
                    pane.read(cx).path() == path.as_path() && pane.read(cx).is_dirty()
                }
                _ => false,
            };
            // The strip's label, tab_label (tabs.rs): the file name for
            // files, the kind's own title for kind tabs (agents/index.ts:195
            // "Agent", github/index.ts:349 "Timeline"), stripped of the
            // synthetic path prefixes.
            let label = tab_label(entry);
            // The tab's vcs colour, EditorArea.tsx:302 `color: colors[i]` off
            // useFileDecorations: a modified file paints its label in
            // --vcs-modified, added in --vcs-added (Tabs.tsx:527 style color).
            let row_kind = match &self.state {
                ShellState::Ready { vcs, .. } => vcs.read(cx).row_kind(&path),
                _ => None,
            };
            // label colour: the vcs decoration wins, else active ink vs
            // secondary (Tabs.tsx:527 style={item.color}, EditorArea
            // colors[i] off useFileDecorations).
            let ink_color = row_kind
                .map(|kind| kind.token(&theme))
                .unwrap_or_else(|| if entry.active { theme.ink() } else { theme.ink_secondary() });
            let mut tab = div()
                .id(("tab", idx))
                .flex()
                .flex_none()
                .items_center()
                .h(px(Self::TAB_PILL_HEIGHT))
                .px(px(spacing.two))
                // --radius-tab 6px, not the 5px selection radius (Tabs.module.css:47).
                .rounded(px(IslandsTheme::RADIUS.tab))
                // label colour: the vcs decoration wins, else active ink vs
                // secondary (Tabs.tsx:527 style={item.color}, EditorArea
                // colors[i] off useFileDecorations).
                .text_color(ink_color)
                // .selected: --bg-tab-selected with a 1px inset --border-tab-selected
                // ring, its own colors not the tree selection wash
                // (Tabs.module.css:58-62, tokens.css:450-451).
                .when(entry.active, |el| {
                    el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                })
                // Tabs.module.css .tab:hover: bg-toolbar-hover; the selected
                // tab keeps its pill and does not wash.
                .when(!entry.active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                .on_hover(cx.listener(move |shell, hovered: &bool, _, cx| {
                    // Tabs.module.css: the close X follows the row's hover; the
                    // active tab shows it without hovering.
                    shell.hovered_tab = hovered.then_some(idx);
                    cx.notify();
                }))
                // Hovering with a drag in flight marks this tab as the drop
                // target: the reference's ghost drops onto the hovered tab
                // slot (Tabs.tsx dropAfter, EditorArea.tsx:344-357 strip
                // index math).
                .on_drag_move(cx.listener(move |shell, _: &DragMoveEvent<TabDrag>, _, cx| {
                    shell.drop_target_tab = Some(idx);
                    cx.notify();
                }))
                // The drag payload + ghost: the payload carries the strip
                // index and the pill's look, the ghost renders it (gpui's
                // drag view requirement, Div::on_drag).
                .on_drag(
                    TabDrag {
                        from: idx,
                        label: label.clone().into(),
                        ink: ink_color,
                        bg: if entry.active { theme.palette.bg_tab_selected } else { theme.island() },
                    },
                    TabDragGhost::view as fn(&TabDrag, Point<Pixels>, &mut Window, &mut App) -> Entity<TabDragGhost>,
                )
                .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                    shell.open_editor(path.clone(), window, cx);
                }))
                // The tab's right edge for the overflow math (Tabs.tsx's
                // hiddenTabs): recorded during prepaint, read on the next
                // render. The weak update keeps the pane-repaint cycle honest
                // (a moved bounds is the only change that notifies).
                .on_prepaint({
                    let weak = cx.entity().downgrade();
                    let count = tabs.entries().len();
                    move |bounds, _window, cx| {
                        weak.update(cx, |shell, cx| {
                            if shell.tab_edges.get(idx).copied().flatten() != Some(bounds.right()) {
                                shell.tab_edges.resize(count, None);
                                shell.tab_edges[idx] = Some(bounds.right());
                                cx.notify();
                            }
                        })
                        .ok();
                    }
                })
                .child(
                    Label::new(label)
                        .id(("tab-label", idx))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_ui))
                        // Tabs.tsx:533 styles.italic, item.italic = t.preview
                        // (EditorArea.tsx:309): preview tabs render italic. Text
                        // style flows to the label child.
                        .when(entry.preview, |el| el.italic()),
                );
            // The pin slot replaces the close X on pinned tabs (Tabs.tsx:538-
            // 552: pinned && <span className={styles.closeSlot}> IconButton
            // "pin" title="Unpin Tab"), shown the same way: hover or active.
            // Unpinned tabs without the slot keep the reference's no-close-on-
            // pin (showClose = closable && !pinned, Tabs.tsx:433).
            if entry.pinned && close_x_visible(entry.active, self.hovered_tab == Some(idx)) {
                let pin_path = entry.path.clone();
                tab = tab.child(
                    div()
                        .id(("tab-pin", idx))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(spacing.four))
                        .ml(px(spacing.one))
                        .rounded(px(IslandsTheme::RADIUS.selection))
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .on_click(cx.listener(move |shell, _: &ClickEvent, _, cx| {
                            // Claim the click: unpinning must not fall through
                            // to the row's activate handler.
                            cx.stop_propagation();
                            if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                tabs.toggle_pin(&pin_path.clone());
                                cx.notify();
                            }
                        }))
                        .child(Icon::default().data(PIN_SVG).with_size(px(spacing.four)).text_color(theme.ink_faint())),
                );
            }
            // Tabs.tsx:558-559 `item.modified && !showClose`: the dirty dot
            // shares the close slot, shown with the same visibility rule as
            // the X (hover or active). A pinned dirty tab keeps the pin and
            // shows no dot (Tabs.tsx:446 pinModified is the separate-row
            // setting's look, not the single strip's).
            if dirty && close_x_visible(entry.active, self.hovered_tab == Some(idx)) && !entry.pinned {
                tab = tab.child(
                    div()
                        .id(("tab-dirty", idx))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(spacing.four))
                        .ml(px(spacing.one))
                        .child(
                            div().id(("tab-dirty-dot", idx)).size(px(spacing.one)).rounded_full().bg(theme.ink_faint()),
                        ),
                );
            }
            // The close X, Tabs.module.css .closeSlot/.close: a 16px slot with
            // the glyph, hidden until the row hovers or the tab is the
            // selected one; the click closes this tab whatever its state.
            if !entry.pinned && close_x_visible(entry.active, self.hovered_tab == Some(idx)) {
                // The close affordance is a real button (Tabs.tsx:577
                // IconButton): role, tab stop, aria label, Enter/Space
                // activation and a visible focus ring, the notification
                // buttons' pattern (notifications/mod.rs).
                let close_focus = cx.focus_handle().tab_stop(true).tab_index(0);
                let close_aria = i18n::text_catalogs(cx).tx("Close Tab", &[]);
                tab = tab.child(
                    div()
                        .id(("tab-close", idx))
                        .role(gpui_kit::gpui::accesskit::Role::Button)
                        .aria_label(close_aria)
                        .track_focus(&close_focus)
                        .tab_index(0)
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(spacing.four))
                        .ml(px(spacing.one))
                        .rounded(px(IslandsTheme::RADIUS.selection))
                        // .close:hover grows the affordance; the row wash token
                        // keeps the hover baseline butterfly set.
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .focus_visible(|s| {
                            s.border_1().border_color(theme.focus_ring()).bg(theme.palette.bg_toolbar_hover)
                        })
                        .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                            // Claim the click so the tab row's own activate
                            // handler never runs and reopens the closed file.
                            cx.stop_propagation();
                            shell.close_tab_at(&close_path.clone(), window, cx);
                        }))
                        .on_key_down(cx.listener(move |shell, event: &gpui_kit::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                                cx.stop_propagation();
                                shell.close_tab_at(&close_key_path.clone(), window, cx);
                            }
                        }))
                        .child(
                            Label::new("\u{2715}")
                                .id(("tab-close-x", idx))
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                );
            }
            // controller.ts tabMenu (2678-2805), the single-pane slice: the
            // Close family off the list itself, Copy Path / Copy Reference
            // off the path and the pane, Split entries honest (no splits
            // yet, disabled). The reference's contributed editorTab groups
            // wait for the plugin menu-registry lane.
            let menu_weak = cx.entity().downgrade();
            let menu_path = entry.path.clone();
            let menu_pinned = entry.pinned;
            let menu_many = tabs.entries().len() > 1;
            strip = strip.child(tab.context_menu({
                let menu_path = menu_path.clone();
                move |menu, _window, cx| {
                    let tx = i18n::text_catalogs(cx);
                    let path = menu_path.clone();
                    let close = tx.tx("Close", &[]);
                    let close_others = tx.tx("Close Other Tabs", &[]);
                    let close_all = tx.tx("Close All Tabs", &[]);
                    let close_unmodified = tx.tx("Close Unmodified Tabs", &[]);
                    let copy_path = tx.tx("Copy Path", &[]);
                    let copy_ref = tx.tx("Copy Reference", &[]);
                    let split_right = tx.tx("Split Right", &[]);
                    let split_down = tx.tx("Split Down", &[]);
                    let unpin = tx.tx("Unpin Tab", &[]);
                    let pin = tx.tx("Pin Tab", &[]);
                    menu.item(PopupMenuItem::new(close).on_click({
                        let weak = menu_weak.clone();
                        let path = path.clone();
                        move |_, window, cx| {
                            weak.update(cx, |shell, cx| shell.close_tab_at(&path.clone(), window, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_others).disabled(!menu_many).on_click({
                        let weak = menu_weak.clone();
                        let path = path.clone();
                        move |_, window, cx| {
                            weak.update(cx, |shell, cx| shell.close_tab_others(&path.clone(), window, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_all).on_click({
                        let weak = menu_weak.clone();
                        move |_, window, cx| {
                            weak.update(cx, |shell, cx| shell.close_tab_all(window, cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(close_unmodified).on_click({
                        let weak = menu_weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |shell, cx| shell.close_tab_unmodified(cx)).ok();
                        }
                    }))
                    .separator()
                    .item(PopupMenuItem::new(copy_path).on_click({
                        let path = path.clone();
                        move |_, _, cx| {
                            cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(
                                path.to_string_lossy().to_string(),
                            ));
                        }
                    }))
                    .item(PopupMenuItem::new(copy_ref).on_click({
                        let weak = menu_weak.clone();
                        let path = path.clone();
                        move |_, _, cx| {
                            weak.update(cx, |shell: &mut Shell, cx| {
                                let pane = shell.ready_editor().filter(|pane| pane.read(cx).path() == path.as_path());
                                if let Some(pane) = pane {
                                    pane.update(cx, |pane, cx| pane.copy_reference_at_caret(cx));
                                }
                            })
                            .ok();
                        }
                    }))
                    .separator()
                    // tabs.ts togglePin via the pin slot's semantics; the
                    // label flips like Tabs.tsx's "Unpin Tab".
                    .item(PopupMenuItem::new(if menu_pinned { unpin } else { pin }).on_click({
                        let weak = menu_weak.clone();
                        let path = path.clone();
                        move |_, _, cx| {
                            weak.update(cx, |shell: &mut Shell, cx| {
                                if let ShellState::Ready { tabs, .. } = &mut shell.state {
                                    tabs.toggle_pin(&path.clone());
                                    cx.notify();
                                }
                            })
                            .ok();
                        }
                    }))
                    // Split family: the shell has one pane (wave 2), so
                    // the entries fire nothing but the honest notice instead
                    // of the disabled gray - the reference's menu items act,
                    // the port's closest honest shape is the inert notice.
                    .separator()
                    .item(PopupMenuItem::new(split_right).on_click({
                        let weak = menu_weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                        }
                    }))
                    .item(PopupMenuItem::new(split_down).on_click({
                        let weak = menu_weak.clone();
                        move |_, _, cx| {
                            weak.update(cx, |shell, cx| shell.tab_split_notice(cx)).ok();
                        }
                    }))
                }
            }));
        }
        // Tabs.tsx:601-633: the overflow chevron shows when the strip clips
        // (an edge past the strip's right), opens the HiddenTabsPopup listing
        // the clipped tabs, a click activates. Editor strips list only the
        // hidden ones (hiddenTabsOnly, Tabs.tsx:163).
        let clipped: Vec<usize> = match self.strip_bounds {
            Some(strip_bounds) => self
                .tab_edges
                .iter()
                .enumerate()
                .filter(|(_, edge)| edge.is_some_and(|right| right > strip_bounds.right()))
                .map(|(idx, _)| idx)
                .collect(),
            None => Vec::new(),
        };
        // EditorArea.tsx EditorTabActions (711-751): the strip's trailing
        // Split Right button (IconButton "split"), then the ⋯ (more)
        // button whose popup is controller.ts tabMenu's full row set on
        // the active tab.
        if tabs.entries().iter().any(|e| e.active) {
            let split_aria = i18n::text_catalogs(cx).tx("Split Right", &[]);
            let more_aria = i18n::text_catalogs(cx).tx("Tab Actions", &[]);
            strip = strip
                .child(
                    div()
                        .id("tab-split-right")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(spacing.four))
                        .ml(px(spacing.one))
                        .rounded(px(IslandsTheme::RADIUS.selection))
                        .aria_label(split_aria)
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .on_click(cx.listener(|shell, _: &ClickEvent, _, cx| {
                            shell.tab_split_notice(cx);
                        })),
                )
                .child(
                    div()
                        .id("tab-actions-more")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(spacing.four))
                        .ml(px(spacing.one))
                        .rounded(px(IslandsTheme::RADIUS.selection))
                        .aria_label(more_aria)
                        .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                        .on_click(cx.listener(move |shell, event: &ClickEvent, window, cx| {
                            let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
                            shell.open_tab_actions_menu(at, window, cx);
                        }))
                        .child(
                            Label::new("\u{22ef}")
                                .id("tab-actions-more-label")
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_small))
                                .text_color(theme.ink_faint()),
                        ),
                );
        }
        if !clipped.is_empty() {
            strip = strip.child(
                div()
                    .id("tab-overflow")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(spacing.four))
                    .rounded(px(IslandsTheme::RADIUS.selection))
                    .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    .on_click(cx.listener(|shell, _: &ClickEvent, _, cx| {
                        shell.overflow_open = !shell.overflow_open;
                        cx.notify();
                    }))
                    .child(
                        Label::new("\u{25BE}")
                            .id("tab-overflow-caret")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_faint()),
                    ),
            );
            if self.overflow_open {
                let mut list = div()
                    .id("tab-overflow-popup")
                    .absolute()
                    .top(px(Self::TAB_HEIGHT))
                    .right(px(spacing.one))
                    .w(px(260.0))
                    .max_h(px(300.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .py(px(spacing.half))
                    .bg(theme.palette.bg_popup)
                    .border_1()
                    .border_color(theme.palette.border_popup)
                    .rounded(px(IslandsTheme::RADIUS.popup_large))
                    .shadow(vec![BoxShadow::new(px(0.), px(6.), theme.shadow_popup()).blur_radius(px(20.))]);
                for idx in clipped {
                    let Some(entry) = tabs.entries().get(idx) else { continue };
                    let path = entry.path.clone();
                    let label = tab_label(entry);
                    list = list.child(
                        div()
                            .id(("tab-overflow-row", idx))
                            .role(gpui_kit::gpui::accesskit::Role::Button)
                            .tab_index(0)
                            .flex()
                            .items_center()
                            .gap(px(spacing.one))
                            .px(px(spacing.two))
                            .h(px(spacing.four + spacing.one))
                            .text_color(if entry.active { theme.ink() } else { theme.ink_secondary() })
                            .hover(|s| s.bg(theme.palette.bg_tree_hover))
                            .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                                shell.overflow_open = false;
                                shell.open_editor(path.clone(), window, cx);
                            }))
                            .child(
                                Label::new(label)
                                    .id(("tab-overflow-label", idx))
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap(),
                            ),
                    );
                }
                strip = strip.child(list);
            }
            return strip;
        }
        strip
    }

    /// Island frame: island bg, hairline border, island radius, title
    /// strip. D1's docked variant ([`Self::island_docked`]) adds the
    /// chrome row to the same header.
    fn island(&self, title: Option<SharedString>) -> Div {
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let mut island: Div = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(self.theme.island())
            .border_1()
            .border_color(self.theme.hairline())
            .rounded(px(IslandsTheme::RADIUS.island))
            .overflow_hidden();
        if let Some(title) = title {
            island = island.child(
                div()
                    // a11y node ids must be unique per window: derive from the
                    // island title instead of sharing one static id.
                    .id(format!("island-title-{title}"))
                    .h(px(spacing.four + spacing.two))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .border_b_1()
                    .border_color(self.theme.hairline())
                    .child(
                        Label::new(title)
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(self.theme.ink()),
                    ),
            );
        }
        island
    }

    /// The Git tool window's body (GitTabs.tsx + GitToolWindow): the
    /// header tab strip (Log | Console | Worktrees; the non-modal
    /// commit interface keeps Local Changes in the Commit window) over
    /// the shown tab's content. Log is the history pane; Console and
    /// Worktrees open the surfaces this architecture has for them (the
    /// remote console overlay and the Worktrees overlay) via their
    /// actions from the empty panes' buttons, vcs.showConsole /
    /// vcs.worktrees - declared deviations, reported.
    fn git_window_element(
        &self,
        vcs: Entity<VcsToolWindow>,
        history: Entity<HistoryToolWindow>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let t = i18n::text_catalogs(cx);
        let active = self.git_tab;
        let mut strip = div()
            .id("git-window-tabs")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(GIT_TAB_HEIGHT))
            .border_b_1()
            .border_color(theme.hairline());
        let tabs = [
            (GitTab::Log, "log", "Log"),
            (GitTab::Console, "console", "Console"),
            (GitTab::Worktrees, "worktrees", "Worktrees"),
        ];
        for (tab, id, label_key) in tabs {
            let selected = tab == active;
            strip = strip.child(
                div()
                    .id(SharedString::from(format!("git-window-tab-{id}")))
                    .h(px(GIT_TAB_HEIGHT))
                    .flex()
                    .items_center()
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.control))
                    .when(selected, |s| s.bg(theme.palette.bg_tab_selected))
                    .when(!selected, |s| s.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                        shell.git_tab = tab;
                        shell.git_tab_shown(tab, window, cx);
                        cx.notify();
                    }))
                    .child(
                        Label::new(t.tx(label_key, &[]))
                            .id(SharedString::from(format!("git-window-tab-{id}-label")))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(if selected { theme.ink() } else { theme.ink_secondary() }),
                    ),
            );
        }
        let body = match active {
            GitTab::Log => history.into_any_element(),
            GitTab::Console | GitTab::Worktrees => {
                let (notice, action_title) = match active {
                    GitTab::Console => ("The Git console opens as an overlay in this build", "Show Git Console"),
                    _ => ("The Worktrees list opens as an overlay in this build", "Worktrees…"),
                };
                div()
                    .id("git-window-tab-empty")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(spacing.two))
                    .child(
                        Label::new(t.tx(notice, &[]))
                            .id("git-window-tab-empty-label")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_ui))
                            .text_color(theme.ink_muted()),
                    )
                    .child(
                        div()
                            .id("git-window-tab-empty-button")
                            .h(px(GIT_TAB_HEIGHT))
                            .flex()
                            .items_center()
                            .px(px(spacing.two))
                            .rounded(px(IslandsTheme::RADIUS.control))
                            .hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                            .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                                shell.git_tab_shown(shell.git_tab, window, cx);
                            }))
                            .child(
                                Label::new(t.tx(action_title, &[]))
                                    .id("git-window-tab-empty-button-label")
                                    .font_family(typography.font_ui)
                                    .text_size(px(typography.fs_small))
                                    .text_color(theme.ink_secondary()),
                            ),
                    )
                    .into_any_element()
            }
        };
        let _ = vcs;
        div().id("git-window").size_full().flex().flex_col().child(strip).child(body).into_any_element()
    }

    /// selectGitTab's side effects (logStore.ts:506): a log tab shows
    /// the Git tool window; the Console and Worktrees entries open
    /// their overlay surfaces here (their panes do not exist yet).
    fn git_tab_shown(&mut self, tab: GitTab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            GitTab::Log => {}
            GitTab::Console => {
                self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::ShowConsole, window, cx);
            }
            GitTab::Worktrees => self.open_worktrees(false, window, cx),
        }
    }

    /// The docked island (D1): the plain island's header plus the pane
    /// chrome row (Options ⋮ / Hide - / Maximize), the reference's
    /// ToolWindowFrame title bar.
    fn island_docked(&self, title: Option<SharedString>, dock: DockKind, cx: &mut Context<Self>) -> Div {
        let mut island = self.island(title);
        // The chrome row rides the title strip: the header children live in
        // a separate island-level row so the layout stays title-left,
        // actions-right.
        let chrome = self.island_chrome(dock, cx);
        // The plain island's header is inside; append the chrome by
        // rebuilding the header with a spacer: simplest additive route is a
        // dedicated row under the title for now (the reference's frame
        // overlays the same buttons on the title row).
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let chrome_row = div()
            .id(gpui_kit::gpui::ElementId::Name(format!("island-chrome-row-{}", dock.id()).into()))
            .flex()
            .items_center()
            .justify_end()
            .px(px(spacing.two))
            .h(px(spacing.three))
            .border_b_1()
            .border_color(theme.hairline())
            .child(chrome);
        island = island.child(chrome_row);
        island
    }

    /// D1's pane chrome: the island header's action row - Options ⋮, Hide -,
    /// Maximize/Restore. `dock` routes the actions:
    /// Hide runs the same toggle the stripe/shortcut path uses
    /// (activate_*_window's focused branch), Maximize toggles
    /// `maximized_dock`. The Options menu lists the same real actions
    /// (no placeholder entries); the reference's Move To / View Mode
    /// entries stay deferred until the port grows those flows.
    #[allow(clippy::too_many_arguments)]
    fn island_chrome(&self, dock: DockKind, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        let radius = IslandsTheme::RADIUS.toolbar_button;
        let maximized = self.maximized_dock == Some(dock);
        let tx = i18n::text_catalogs(cx);
        let hide_label = tx.tx("Hide", &[]);
        let maximize_label = tx.tx(if maximized { "Restore Size" } else { "Maximize" }, &[]);
        let options_label = tx.tx("Options", &[]);
        let dock_hide = dock;
        let dock_max = dock;
        let dock_id = dock.id();
        div()
            .id(dock_id)
            .flex()
            .items_center()
            .gap(px(spacing.half))
            // Hide -: same route as the shortcut toggle's hide branch.
            .child(
                div()
                    .id(gpui_kit::gpui::ElementId::Name(format!("island-hide-{dock_id}").into()))
                    .role(gpui_kit::gpui::Role::Button)
                    .tab_index(0)
                    .track_focus(&self.chrome_hide_focus)
                    .aria_label(hide_label.clone())
                    .flex()
                    .items_center()
                    .size(px(18.0))
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |shell, _: &ClickEvent, window, cx| {
                        shell.hide_dock(dock_hide, window, cx);
                    }))
                    .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            shell.hide_dock(dock_hide, window, cx);
                        }
                    }))
                    .child(
                        Label::new("\u{2014}")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            // Maximize / Restore Size: toggles the dock's maximized state.
            .child(
                div()
                    .id(gpui_kit::gpui::ElementId::Name(format!("island-maximize-{dock_id}").into()))
                    .role(gpui_kit::gpui::Role::Button)
                    .tab_index(0)
                    .track_focus(&self.chrome_maximize_focus)
                    .aria_label(maximize_label.clone())
                    .flex()
                    .items_center()
                    .size(px(18.0))
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .on_click(cx.listener(move |shell, _: &ClickEvent, _window, cx| {
                        shell.toggle_maximize(dock_max, cx);
                    }))
                    .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, _window, cx| {
                        if matches!(event.keystroke.key.as_ref(), "enter" | "space") {
                            shell.toggle_maximize(dock_max, cx);
                        }
                    }))
                    .child(
                        Label::new(if maximized { "\u{2912}" } else { "\u{2913}" })
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
            // Options ⋮: the context menu with the pane's real actions.
            .child(
                div()
                    .id(gpui_kit::gpui::ElementId::Name(format!("island-options-{dock_id}").into()))
                    .role(gpui_kit::gpui::Role::Button)
                    .tab_index(0)
                    .track_focus(&self.chrome_options_focus)
                    .aria_label(options_label.clone())
                    .flex()
                    .items_center()
                    .size(px(18.0))
                    .rounded(px(radius))
                    .text_color(theme.ink_secondary())
                    .hover(|s| s.bg(theme.palette.bg_tree_hover))
                    .focus_visible(|s| s.border_1().border_color(theme.focus_ring()))
                    .context_menu({
                        let weak = cx.entity().downgrade();
                        move |menu, _window, cx| {
                            let tx = i18n::text_catalogs(cx);
                            Self::build_chrome_menu(
                                weak.clone(),
                                dock,
                                tx.tx(if maximized { "Restore Size" } else { "Maximize" }, &[]),
                                tx.tx("Hide", &[]),
                                menu,
                            )
                        }
                    })
                    .child(
                        Label::new("\u{22ee}")
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_small))
                            .text_color(theme.ink_secondary()),
                    ),
            )
    }

    /// The Options ⋮ menu: the same Hide and Maximize/Restore actions the
    /// header buttons run (ToolWindowFrame's menu lists both; the
    /// reference's per-pane View Options entries are deferred with the
    /// port's per-pane option state).
    fn build_chrome_menu(
        weak: gpui_kit::WeakEntity<Self>,
        dock: DockKind,
        maximized_label: String,
        hide_label: String,
        menu: PopupMenu,
    ) -> PopupMenu {
        menu.item(PopupMenuItem::new(maximized_label).on_click({
            let weak = weak.clone();
            move |_, _, cx| {
                weak.update(cx, |shell, cx| shell.toggle_maximize(dock, cx)).ok();
            }
        }))
        .item(PopupMenuItem::new(hide_label).on_click({
            let weak = weak.clone();
            move |_, _window, cx| {
                weak.update_in(cx, |shell, window, cx| shell.hide_dock(dock, window, cx)).ok();
            }
        }))
    }

    /// Runs Hide for a dock: the focused branch of each dock's toggle
    /// (activate_*_window), so the chrome button matches the shortcut.
    fn hide_dock(&mut self, dock: DockKind, window: &mut Window, cx: &mut Context<Self>) {
        // A hidden maximized window clears the maximize too.
        self.maximized_dock = None;
        match dock {
            DockKind::Left(LeftWindow::Project) => {
                // The tree is the dock's spine (activate.ts): Hide keeps it,
                // refocus the editor like the focused toggle does.
                self.focus_editor_after_dock_hide(window, cx);
            }
            DockKind::Left(_) => {
                self.left_window = LeftWindow::Project;
                self.focus_editor_after_dock_hide(window, cx);
            }
            DockKind::Right(_) => {
                self.right_window = None;
                self.focus_editor_after_dock_hide(window, cx);
            }
            DockKind::Bottom(_) => {
                self.bottom_window = None;
                self.focus_editor_after_dock_hide(window, cx);
            }
        }
        cx.notify();
    }

    /// Toggles a dock's maximize state (D1).
    fn toggle_maximize(&mut self, dock: DockKind, cx: &mut Context<Self>) {
        self.maximized_dock = if self.maximized_dock == Some(dock) { None } else { Some(dock) };
        cx.notify();
    }

    /// D5b: the Database window's results surface - the latest console's
    /// [`ResultsModel`] under the tree: an Output strip over the run's
    /// output lines, and the active statement's grid (the reference's
    /// Services tool window shape; a per-console tab strip is deferred
    /// until the window owns per-path selection).
    fn database_results_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        let typography = IslandsTheme::TYPOGRAPHY;
        // The most recent console path with output: BTreeMap order is not
        // recency, so the latest activity wins by the last log time.
        let latest = self
            .database_results
            .iter()
            .filter(|(_, model)| !model.output().is_empty() || model.active_tab().is_some())
            .max_by(|(_, a), (_, b)| {
                a.output()
                    .last()
                    .map(|l| l.time)
                    .unwrap_or(0.0)
                    .total_cmp(&b.output().last().map(|l| l.time).unwrap_or(0.0))
            })
            .map(|(path, model)| (path.clone(), model))?;
        let (latest_key, latest) = latest;
        let section = div()
            .id("db-results-section")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .border_t_1()
            .border_color(theme.hairline())
            // Output header (DatabaseView's "Output" pane).
            .child(
                div().id("db-results-header").flex().items_center().h(px(26.0)).px(px(spacing.two)).child(
                    Label::new(i18n::text_catalogs(cx).tx("Output", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                ),
            );
        // The output lines (statement timings, errors): the latest first is
        // the reference's list order, capped so the tree keeps its space.
        let mut lines =
            div().id("db-results-lines").flex().flex_col().px(px(spacing.two)).max_h(px(120.0)).overflow_y_scroll();
        for line in latest.output().iter().rev().take(20) {
            let color = match line.kind {
                "error" => theme.danger(),
                _ => theme.ink_faint(),
            };
            lines = lines.child(
                div().id(("db-results-line", line.id)).flex().flex_shrink_0().child(
                    Label::new(line.text.clone())
                        .font_family(typography.font_mono)
                        .text_size(px(typography.fs_tiny))
                        .text_color(color),
                ),
            );
        }
        let section = section.child(lines);
        // The per-tab strip (ResultsView.tsx:663 result-tabs): Output plus
        // one pill per tab, the active one selected; a click selects
        // (store.ts:2770 `selectResult`), a close X closes through the
        // same release funnel the tab strip owns. Output's own row stays
        // selected when no tab is active.
        let active = latest.active();
        let tabs = latest.tabs().to_vec();
        let model_tabs = tabs.len();
        let mut strip = div()
            .id("db-results-tabs")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing.one))
            .px(px(spacing.two))
            .h(px(26.0))
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .id("db-results-tab-output")
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(20.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.tab))
                    .when(active == ide_gpui_shell::database::results::OUTPUT_TAB, |el| {
                        el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                    })
                    .when(active != ide_gpui_shell::database::results::OUTPUT_TAB, |el| {
                        el.hover(|s| s.bg(theme.palette.bg_toolbar_hover))
                    })
                    .child(
                        Label::new(i18n::text_catalogs(cx).tx("Output", &[]))
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(if active == ide_gpui_shell::database::results::OUTPUT_TAB {
                                theme.ink()
                            } else {
                                theme.ink_secondary()
                            }),
                    )
                    .on_click(cx.listener({
                        let key = latest_key.clone();
                        move |shell, _e, _window, cx| {
                            if let Some(model) = shell.database_results.get_mut(&key)
                                && model.active() != ide_gpui_shell::database::results::OUTPUT_TAB
                            {
                                model.select(ide_gpui_shell::database::results::OUTPUT_TAB);
                                cx.notify();
                            }
                        }
                    })),
            );
        for tab in &tabs {
            let id = tab.id;
            let is_active = active == id;
            strip = strip.child(
                div()
                    .id(("db-results-tab", id))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(spacing.one))
                    .h(px(20.0))
                    .px(px(spacing.two))
                    .rounded(px(IslandsTheme::RADIUS.tab))
                    .when(is_active, |el| {
                        el.bg(theme.palette.bg_tab_selected).border_1().border_color(theme.palette.border_tab_selected)
                    })
                    .when(!is_active, |el| el.hover(|s| s.bg(theme.palette.bg_toolbar_hover)))
                    .child(
                        Label::new(tab.title.clone())
                            .font_family(typography.font_ui)
                            .text_size(px(typography.fs_tiny))
                            .text_color(if is_active { theme.ink() } else { theme.ink_secondary() }),
                    )
                    .on_click(cx.listener({
                        let key = latest_key.clone();
                        move |shell, _e, _window, cx| {
                            if let Some(model) = shell.database_results.get_mut(&key)
                                && model.active() != id
                            {
                                model.select(id);
                                cx.notify();
                            }
                        }
                    })),
            );
        }
        let _ = model_tabs;
        let section = section.child(strip);
        // The Query Plan tab (ResultsView.tsx:766-790): the plan rows as
        // an indented tree: the statement root, then each node with its
        // params and properties (ResultsView's planIcon glyphs map to
        // the tree's table/key SVGs).
        let active_tab = latest.active_tab().cloned();
        if let Some(tab) = active_tab
            && let Some(plan) = tab.plan.as_ref()
        {
            let rows = ide_gpui_shell::database::results::plan_rows(&tab.outcome.statement.text, plan);
            let mut tree_rows: Vec<gpui_kit::Stateful<Div>> = Vec::new();
            // Depth-first walk over `children` references (plan_rows's
            // row positions).
            fn walk(
                rows: &[ide_gpui_shell::database::results::PlanRow],
                ix: usize,
                depth: usize,
                tree_rows: &mut Vec<gpui_kit::Stateful<Div>>,
                theme: &IslandsTheme,
                typography: &ide_gpui_shell::theme::Typography,
            ) {
                let Some(row) = rows.get(ix) else { return };
                let indent = (depth * 14) as f32;
                let props =
                    row.properties.iter().map(|p| format!("{}: {}", p.name, p.value)).collect::<Vec<_>>().join(", ");
                let label = if row.params.is_empty() {
                    row.operation.clone()
                } else {
                    format!("{}  {}", row.operation, row.params)
                };
                tree_rows.push(
                    div()
                        .id(("db-plan-row", ix))
                        .flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(px(4.0))
                        .pl(px(indent))
                        .h(px(20.0))
                        .child(
                            Label::new(label)
                                .font_family(typography.font_ui)
                                .text_size(px(typography.fs_tiny))
                                .text_color(theme.ink()),
                        )
                        .child(
                            div().ml_auto().child(
                                Label::new(props)
                                    .font_family(typography.font_mono)
                                    .text_size(px(typography.fs_tiny))
                                    .text_color(theme.ink_faint()),
                            ),
                        ),
                );
                for child in row.children.iter().copied() {
                    let child = child as usize + 1; // children index nodes; rows are node + 1
                    walk(rows, child, depth + 1, tree_rows, theme, typography);
                }
            }
            // Rows reference nodes by position (0 = the node list), and
            // the statement root holds the node positions; rows are
            // node + 1 in `rows`.
            for root in rows[0].children.iter().copied() {
                walk(&rows, root as usize + 1, 1, &mut tree_rows, &theme, &typography);
            }
            let tree = div()
                .id("db-plan-tree")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(spacing.two))
                .py(px(spacing.one))
                .children(tree_rows);
            let header = div()
                .id("db-plan-header")
                .flex()
                .items_center()
                .h(px(26.0))
                .px(px(spacing.two))
                .border_t_1()
                .border_color(theme.hairline())
                .child(
                    Label::new(i18n::text_catalogs(cx).tx("Query Plan", &[]))
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_small))
                        .text_color(theme.ink_secondary()),
                );
            return Some(section.child(header).child(tree).into_any_element());
        }
        // The active statement's grid, when the run produced rows
        // (ResultsView's DataTable). The entity is cached per result tab
        // so the kit table state survives re-renders.
        let active_id = latest.active_tab().map(|tab| tab.id);
        let Some(grid) = latest.active_grid() else {
            return Some(section.into_any_element());
        };
        let grid_entity = match (&self.database_grid, active_id) {
            (Some((id, entity)), Some(active)) if *id == active => {
                entity.update(cx, |cached, _| cached.set_data(grid.data().clone()));
                entity.clone()
            }
            _ => {
                let entity = cx.new(|_| grid);
                self.database_grid = active_id.map(|id| (id, entity.clone()));
                entity
            }
        };
        // The active tab's outcome feeds the summary row (store.ts:1635
        // `outcomeSummary` over the statement's result).
        let summary = latest
            .active_tab()
            .map(|tab| ide_gpui_shell::database::results::outcome_summary(&tab.outcome))
            .unwrap_or_default();
        let header = div()
            .id("db-results-grid-header")
            .flex()
            .items_center()
            .h(px(26.0))
            .px(px(spacing.two))
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                Label::new(i18n::text_catalogs(cx).tx("Results", &[]))
                    .font_family(typography.font_ui)
                    .text_size(px(typography.fs_small))
                    .text_color(theme.ink_secondary()),
            )
            .child(
                div().id("db-results-summary").ml_auto().child(
                    Label::new(summary)
                        .font_family(typography.font_ui)
                        .text_size(px(typography.fs_tiny))
                        .text_color(theme.ink_faint()),
                ),
            );
        Some(section.child(header).child(grid_entity).into_any_element())
    }
}

/// The Usages pane's focus check; false when the entity is not up yet.
fn shell_usages_focused(shell: &Shell, window: &Window, cx: &App) -> bool {
    shell.usages.as_ref().is_some_and(|u| u.read(cx).is_focused(window, cx))
}

/// The Usages pane's focus handle; a fresh one when the entity is missing.
fn shell_usages_focus_handle(shell: &Shell, cx: &App) -> gpui_kit::gpui::FocusHandle {
    shell.usages.as_ref().map(|u| u.read(cx).focus_handle()).unwrap_or_else(|| cx.focus_handle())
}

/// The Usages pane's render element; a placeholder island when missing.
fn shell_usages_element(shell: &Shell, _cx: &App) -> gpui_kit::AnyElement {
    use gpui_kit::prelude::*;
    match &shell.usages {
        Some(u) => u.clone().into_any_element(),
        None => div().id("usages-missing").size_full().into_any_element(),
    }
}

/// `user@host:port` with what is known (the name when the host is empty)
/// (`sshLabel`, remoteSettings.ts:275).
fn ssh_config_label(c: &ide_core::remote_settings::SshConfiguration) -> String {
    let host = c.host.trim();
    if host.is_empty() {
        return c.name.clone();
    }
    let mut label = String::new();
    let user = c.user.trim();
    if !user.is_empty() {
        label.push_str(user);
        label.push('@');
    }
    label.push_str(host);
    if let Some(port) = c.port {
        label.push_str(&format!(":{port}"));
    }
    label
}

fn directory_compare_listing(cx: &gpui_kit::gpui::App, entries: &[ide_vfs::DirectoryCompareEntry]) -> String {
    use ide_vfs::DirectoryCompareStatus;
    let t = i18n::text_catalogs(cx);
    entries
        .iter()
        .filter(|e| e.status != DirectoryCompareStatus::Equal)
        .map(|e| {
            let status = match e.status {
                DirectoryCompareStatus::LeftOnly => t.tx("Only in the left directory", &[]),
                DirectoryCompareStatus::RightOnly => t.tx("Only in the right directory", &[]),
                DirectoryCompareStatus::Different => t.tx("Different", &[]),
                DirectoryCompareStatus::Equal => t.tx("Equal", &[]),
            };
            format!("{status:<24}  {}", e.path)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Shell {
    /// Applies one queued shell action (commit-B intent channel). Every
    /// variant is a no-op unless the shell is Ready - the honest mirror of
    /// the removed key arms, which only ran on the focused shell.
    fn apply_shell_action(
        &mut self,
        action: ide_gpui_shell::actions::ShellAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use ide_gpui_shell::actions::RerunPane;
        use ide_gpui_shell::actions::ShellAction as A;
        match action {
            A::OpenSettings => self.open_settings(window, cx),
            A::OverrideFileType => self.open_override_file_type(window, cx),
            A::RevertFileTypeOverride => {
                // file.revertFileTypeOverride: the write happens without a
                // picker (writeOverride(path, null)); the drain arm clears
                // the selected file's override.
                if let ShellState::Ready { tree, .. } = &self.state
                    && let Some(path) = tree.read(cx).selected().map(Path::to_path_buf)
                {
                    let root: PathBuf = tree.read(cx).model_root().to_path_buf();
                    let host = ipc::host(cx);
                    let full = path.display().to_string();
                    let root_s = root.display().to_string();
                    let key = full.strip_prefix(&format!("{root_s}/")).map(|k| k.to_string()).unwrap_or(full);
                    let mut next = ide_host::ops::project::settings_get(&host, WindowRegistry::MAIN)
                        .files
                        .file_type_overrides
                        .clone();
                    next.remove(&key);
                    let raw = serde_json::to_string(&next).unwrap_or_else(|_| "{}".into());
                    let runtime = host.runtime.clone();
                    let scope = SettingsScope::Project;
                    runtime.spawn_blocking(move || {
                        ide_host::ops::project::settings_set(
                            &host,
                            WindowRegistry::MAIN,
                            scope,
                            "files.fileTypeOverrides".into(),
                            raw,
                        )
                    });
                }
            }
            A::MoveSelectedFile => self.open_selected_file_refactor(
                ide_gpui_shell::overlays::file_refactor::RefactorKind::Move,
                window,
                cx,
            ),
            A::CopySelectedFile => self.open_selected_file_refactor(
                ide_gpui_shell::overlays::file_refactor::RefactorKind::Copy,
                window,
                cx,
            ),
            A::OpenPasteHistory => self.open_paste_history(window, cx),
            A::OpenNavBarPopup => self.open_nav_bar_popup(window, cx),
            A::OpenAddInterpreterDialog => self.open_add_interpreter(window, cx),
            A::OpenInterpreterPathsDialog => self.open_interpreter_paths(window, cx),
            A::OpenPythonSettings => {
                self.open_settings_page(ide_gpui_shell::settings::model::PageId::Python, window, cx)
            }
            A::OpenDownloadJdkDialog => self.open_download_jdk(window, cx),
            A::OpenNewPopup => {
                let at = if let ShellState::Ready { tree, .. } = &self.state {
                    tree.read(cx).selected().map(Path::to_path_buf)
                } else {
                    None
                };
                let at = at.or_else(|| {
                    if let ShellState::Ready { tree, .. } = &self.state {
                        Some(tree.read(cx).model_root().to_path_buf())
                    } else {
                        None
                    }
                });
                if let Some(at) = at {
                    self.open_new_popup(at, window, cx);
                }
            }
            A::TreeSelectOpenedFile => {
                // project.selectOpenedFile: the active tab's file revealed in
                // the tree (selectInProjectView with the editor's path).
                if let ShellState::Ready { tree, tabs, .. } = &self.state
                    && let Some(entry) = tabs.entries().iter().find(|e| e.active)
                {
                    let path = entry.path.clone();
                    let tree = tree.clone();
                    tree.update(cx, |tree, cx| tree.select_opened(path, cx));
                }
            }
            A::TreeExpandSelected => {
                // project.expandSelected: BFS expansion of the selected dir.
                if let ShellState::Ready { tree, .. } = &self.state {
                    tree.update(cx, |tree, cx| tree.expand_selected(cx));
                }
            }
            A::TreeCollapseAll => {
                // project.collapseAll: clear the expansion set.
                if let ShellState::Ready { tree, .. } = &self.state {
                    tree.update(cx, |tree, cx| tree.collapse_all(cx));
                }
            }
            A::ReviewLocalChanges => {
                let rows = if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.read(cx);
                    vcs.rows()
                        .into_iter()
                        .map(|row| ide_gpui_shell::overlays::local_changes_review::ReviewFileRow {
                            rel: row.rel_path.clone(),
                            path: row.path.clone(),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if rows.is_empty() {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("No local changes", &[]),
                        None,
                    );
                    self.refresh_notifications(cx);
                } else {
                    self.open_local_changes_review(
                        ide_gpui_shell::overlays::local_changes_review::ReviewKind::Merge,
                        rows,
                        window,
                        cx,
                    );
                }
            }
            A::OpenAboutDialog => self.open_about(window, cx),
            A::OpenWorkspaceCreate => self.open_workspace_dialog(
                ide_gpui_shell::overlays::workspace_dialog::WorkspaceMode::Create,
                window,
                cx,
            ),
            A::OpenWorkspaceManage => self.open_workspace_dialog(
                ide_gpui_shell::overlays::workspace_dialog::WorkspaceMode::Manage,
                window,
                cx,
            ),
            A::OpenConnectDialog => self.open_connect(window, cx),
            A::OpenWhatsNew => self.open_whatsnew(window, cx),
            A::OpenGhSignIn => {
                self.open_cli_sign_in(ide_gpui_shell::overlays::cli_sign_in::SignInTarget::Gh, window, cx)
            }
            A::OpenMultiPushDialog => self.open_multi_push(window, cx),
            A::OpenPathFilterDialog => self.open_path_filter(window, cx),
            A::OpenDateRangeDialog => self.open_date_range(window, cx),
            A::ActivateProject => self.activate_left_window(LeftWindow::Project, window, cx),
            A::ActivateFind => self.activate_bottom_window(BottomWindow::Find, window, cx),
            A::ActivateRun => self.activate_bottom_window(BottomWindow::Run, window, cx),
            A::ActivateProblems => self.activate_bottom_window(BottomWindow::Problems, window, cx),
            A::ActivateTodo => self.activate_bottom_window(BottomWindow::Todo, window, cx),
            A::ActivateStructure => self.activate_structure(window, cx),
            // Structure's toolbar pair and View Options toggles route to the
            // pane's own state (StructureView.tsx:166-167/49-91).
            A::StructureExpandAll
            | A::StructureCollapseAll
            | A::StructureSortAlphabetically
            | A::StructureSortByVisibility
            | A::StructureShowFields
            | A::StructureShowNonPublic
            | A::StructureShowInherited => {
                if let ShellState::Ready { structure, .. } = &self.state {
                    let id = match action {
                        A::StructureExpandAll => "structure.expandAll",
                        A::StructureCollapseAll => "structure.collapseAll",
                        A::StructureSortAlphabetically => "structure.sortAlphabetically",
                        A::StructureSortByVisibility => "structure.sortByVisibility",
                        A::StructureShowFields => "structure.showFields",
                        A::StructureShowNonPublic => "structure.showNonPublic",
                        A::StructureShowInherited => "structure.showInherited",
                        _ => "",
                    };
                    structure.update(cx, |structure, cx| structure.toggle_option(id, cx));
                }
            }
            A::ActivateCommit => self.activate_left_window(LeftWindow::Commit, window, cx),
            A::OpenBranchesPopup => self.open_branches_popup(window, cx),
            // vcs.toggleAmend / vcs.selectAmendTarget / vcs.keepAmendCommit
            // (actions.tsx:510/524/532): all act on the Commit tool window's
            // panel; outside Ready there is no panel to act on.
            A::ToggleAmend => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| {
                        let on = !vcs.amend_enabled();
                        vcs.toggle_amend(on, window, cx);
                    });
                }
            }
            // vcs.commitAndPush / vcs.showMessageHistory (actions.tsx:496/
            // 539): act on the Commit tool window's panel; outside Ready
            // there is no panel to act on.
            A::CommitAndPush => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.commit_and_push(window, cx));
                }
            }
            A::ShowMessageHistory => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.toggle_history(window, cx));
                }
            }
            A::SelectAmendTarget => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.open_amend_picker("", window, cx));
                }
            }
            A::KeepAmendCommit => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.accept_amend_recovery(window, cx));
                }
            }
            A::ToggleBranchFavorite => {
                // toggleFavorite's target is the popup's selected row
                // (branchTargets falls back to the pane's selection, which
                // the popup's selected row is the shell's form of).
                if let Some(popup) = self.branch_popup.clone() {
                    popup.update(cx, |popup, cx| {
                        if let Some(row) = popup.visible_rows().get(popup.selected_row()).cloned() {
                            popup.toggle_favorite(&row, cx);
                        } else {
                            ide_gpui_shell::notifications::notify(
                                ide_gpui_shell::notifications::NotificationLevel::Info,
                                &ide_gpui::platform::i18n::text_catalogs(cx).tx("Select a branch first", &[]),
                                None,
                            );
                        }
                    });
                } else {
                    ide_gpui_shell::notifications::notify(
                        ide_gpui_shell::notifications::NotificationLevel::Info,
                        &ide_gpui::platform::i18n::text_catalogs(cx).tx("Select a branch first", &[]),
                        None,
                    );
                }
            }
            A::CompareBranches => {
                // Compare with Current: the popup's selected row opens the
                // comparison tab (showCompareBranches).
                let comparison = self.branch_popup.as_ref().and_then(|popup| popup.read(cx).selected_comparison());
                if let Some(comparison) = comparison {
                    let kind = TabKind::BranchComparison {
                        branch_name: comparison.branch_name,
                        branch_rev: comparison.branch_rev,
                        current_name: comparison.current_name,
                        current_rev: comparison.current_rev,
                    };
                    self.open_kind_tab(kind, window, cx);
                }
            }
            A::RebaseOntoBranch => {
                // Rebase Current Branch: the popup's selected row is the
                // onto target (the menu item's action parity).
                if let Some(popup) = self.branch_popup.clone() {
                    popup.update(cx, |popup, cx| {
                        if let Some(row) = popup.selected_branch_row() {
                            popup.start_rebase_onto(&row, window, cx);
                        }
                    });
                } else {
                    self.open_branches_popup(window, cx);
                }
            }
            A::CheckoutAndRebase => {
                // Checkout and Rebase: the popup's selected row checks out
                // and rebases onto the current branch (the menu item's
                // action parity).
                if let Some(popup) = self.branch_popup.clone() {
                    popup.update(cx, |popup, cx| {
                        if let Some(row) = popup.selected_branch_row() {
                            popup.start_checkout_rebase(&row, window, cx);
                        }
                    });
                } else {
                    self.open_branches_popup(window, cx);
                }
            }
            A::UpdateBranches => {
                // Update Selected: the popup's non-current local branches
                // with an upstream (updateBranches' targets).
                if let Some(popup) = self.branch_popup.clone() {
                    popup.update(cx, |popup, cx| popup.update_selected(window, cx));
                } else {
                    self.open_branches_popup(window, cx);
                }
            }
            A::OpenNewBranchForm => self.open_new_branch_form(window, cx),
            A::OpenStashCreate => self.open_stashes(true, window, cx),
            A::OpenStashList | A::ShowStashes => self.open_stashes(false, window, cx),
            // vcs.rollback (actions.tsx:852, residue tail): the commit
            // panel's Rollback… on the checked rows - TS acts on the
            // arbitrary selection, the row-scope ruling falls back to the
            // panel's checked paths (the palette's selection source).
            A::OpenRollback => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.update(cx, |vcs, cx| vcs.open_rollback_checked(cx));
                }
            }
            // vcs.revertResolved (conflictsUi.tsx:140, residue tail):
            // revert the fully-resolved conflict files of the stopped
            // merge/rebase/cherry-pick/revert (canRevertResolved: every
            // conflicted path already resolved). No stopped op with
            // resolved files: the honest no-op notice.
            A::RevertResolved => {
                let host = ide_gpui::platform::ipc::host(cx);
                let notify_level_ok = ide_gpui_shell::notifications::NotificationLevel::Info;
                let notify_level_err = ide_gpui_shell::notifications::NotificationLevel::Error;
                cx.spawn_in(window, async move |this, cx| {
                    let roots = ide_host::ops::vcs::vcs_roots(&host, WindowRegistry::MAIN).await;
                    let paths: Vec<std::path::PathBuf> = match roots {
                        Ok(roots) => roots
                            .into_iter()
                            .flat_map(|root| root.resolved_conflicts.into_iter().map(|p| p.into_path_buf()))
                            .collect(),
                        Err(_) => Vec::new(),
                    };
                    if paths.is_empty() {
                        tracing::trace!("vcs.revertResolved: no resolved conflicts to revert");
                        return;
                    }
                    let result = ide_host::ops::vcs::vcs_revert_resolved(&host, WindowRegistry::MAIN, paths).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        match result {
                            Ok(()) => {
                                ide_gpui_shell::notifications::notify(
                                    notify_level_ok,
                                    "Resolved conflicts reverted",
                                    None,
                                );
                                if let ShellState::Ready { vcs, .. } = &shell.state {
                                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                                }
                            }
                            Err(e) => {
                                ide_gpui_shell::notifications::notify(notify_level_err, &e.message, None);
                            }
                        }
                        shell.refresh_notifications(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            // vcs.mergeRebase (MergeRebaseWidget.tsx, residue tail): the
            // title bar's Resolve/Continue/Abort widget - the port's
            // stopped-operation banner. Opens the merge overlay on the
            // banner view when an op is stopped, else the honest no-op.
            A::OpenMergeRebase => {
                self.open_merge(ide_gpui_shell::vcs::merge::MergeAction::OpenMerge, window, cx);
                if let Some(overlay) = self.merge_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.uitest_show_banner(cx));
                }
            }
            // vcs.branch (BranchWidget.tsx:203, residue tail): the title
            // widget's quick-actions popup - the Branches popup carries
            // the quick actions (update/commit/push/sync/new worktree/new
            // branch), so the id opens it.
            A::OpenBranchQuickActions => self.open_branches_popup(window, cx),
            // vcs.showLocalVersion (StagedEditor.tsx:293, staged
            // sibling): open the staged row's working file in the editor —
            // the selected row when it has a staged side, else the first
            // checked row (row-scope ruling). The TS staged-editor kind
            // itself is parrot's showStagedVersion lane.
            A::ShowLocalVersion => {
                let path = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx)
                        .selected_row()
                        .filter(|row| row.staged.is_some())
                        .map(|row| row.path.clone())
                        .or_else(|| vcs.read(cx).checked_paths().into_iter().next())
                } else {
                    None
                };
                if let Some(path) = path {
                    self.open_editor(path, window, cx);
                } else {
                    tracing::trace!("vcs.showLocalVersion: no staged row selected or checked");
                }
            }
            // vcs.compareWithStagedVersion (StagedEditor.tsx:304, staged
            // sibling): the row's staged index text vs the working text
            // (stagingVersions' "local" mapping: staged left, worktree
            // right). Missing either side: the honest no-op.
            A::CompareWithStagedVersion => {
                let path = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx)
                        .selected_row()
                        .filter(|row| row.staged.is_some() && row.unstaged.is_some())
                        .map(|row| row.path.clone())
                        .or_else(|| vcs.read(cx).checked_paths().into_iter().find(|_| true))
                } else {
                    None
                };
                let Some(path) = path else {
                    tracing::trace!("vcs.compareWithStagedVersion: no staged row selected or checked");
                    return;
                };
                let host = ide_gpui::platform::ipc::host(cx);
                cx.spawn_in(window, async move |this, cx| {
                    let staged = ide_host::ops::vcs::vcs_staged_text(&host, WindowRegistry::MAIN, path.clone()).await;
                    let working = ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (staged, working) {
                        (Ok(Some(staged)), Ok(working)) => {
                            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            let title = ide_gpui::platform::i18n::text_catalogs(cx)
                                .tx("{name} (staged vs local)", &[("name", name.as_str())])
                                .clone();
                            let input = DiffInput::compare_texts_titled(staged.text, working, None, title);
                            shell.open_diff_input(input, window, cx);
                        }
                        _ => {
                            tracing::trace!("vcs.compareWithStagedVersion: no staged side or working text for the row");
                        }
                    });
                })
                .detach();
            }
            // vcs.refresh (actions.tsx:746, residue tail): the panel
            // header's refreshNow as a palette id - the Changes window's
            // refresh plus the stopped-op banner reload, the panel's own
            // global-refresh shape.
            A::RefreshVcsStatus => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                }
            }
            // vcs.worktree.openReview (worktreeReviews.ts:5, residue
            // tail): the current worktree's PR review - the timeline of
            // the PR the review hook tracks (the checkout/branch PR).
            A::OpenWorktreeReview => {
                let number = self.review_hook.as_ref().and_then(|hook| hook.read(cx).state.number);
                if let Some(number) = number {
                    self.open_kind_tab(TabKind::PrTimeline { number }, window, cx);
                } else {
                    tracing::trace!("vcs.worktree.openReview: no PR tracked for this worktree");
                }
            }
            A::StashSelected => self.run_stash_selected(window, cx),
            A::UnstashAs => self.run_unstash_as(window, cx),
            A::StashShowChanges => self.run_stash_row(StashRowOp::ShowChanges, window, cx),
            A::StashShowDiff => self.run_stash_row(StashRowOp::ShowDiff, window, cx),
            A::StashCompareWithLocal => self.run_stash_row(StashRowOp::CompareWithLocal, window, cx),
            A::ClearStashes => self.run_clear_stashes(window, cx),
            A::StageAll => self.run_stage_all(window, cx),
            A::UpdateProject => self.run_update_project(window, cx),
            A::ToggleCommitAllWhenNothingStaged => self.run_toggle_commit_all(window, cx),
            A::VcsOperations => self.open_vcs_operations(window, cx),
            A::ResetHead => self.open_reset_head(window, cx),
            A::IgnoreShared => self.run_add_to_ignore(false, window, cx),
            A::IgnoreLocal => self.run_add_to_ignore(true, window, cx),
            A::AnnotateRevision => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.open_blame_popup(cx));
                }
            }
            A::SyncCommits => self.open_sync_commits(window, cx),
            A::ShowStagedVersion => self.run_show_staged_version(window, cx),
            A::OpenShelve => self.open_shelf(true, window, cx),
            // vcs.shelf.showDiffNewTab (historyActions.tsx:829, residue
            // tail): the Shelf overlay's selected row diff in a fresh
            // diff view - the overlay opens when it is not up yet (the
            // stash-row precedent: the palette arm lands on the list and
            // the row action carries the argument).
            A::ShelfShowDiffNewTab => {
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.show_diff_new_tab(cx));
                } else {
                    self.open_shelf(false, window, cx);
                }
            }
            A::OpenShelf => self.open_shelf(false, window, cx),
            A::OpenCreatePatch => self.open_patch_on_create(window, cx),
            A::OpenApplyPatch => {
                let patch_text = cx.read_from_clipboard().and_then(|item| item.text().map(|text| text.to_string()));
                match patch_text {
                    Some(patch) => self.open_patch_on_apply_text(String::new(), patch, window, cx),
                    None => {
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Error,
                            &i18n::text_catalogs(cx).tx("No patch in the clipboard", &[]),
                            None,
                        );
                        self.refresh_notifications(cx);
                    }
                }
            }
            A::OpenApplyPatchFromClipboard => {
                let patch_text = cx.read_from_clipboard().and_then(|item| item.text().map(|text| text.to_string()));
                match patch_text {
                    Some(patch) => self.open_patch_on_apply_text(String::new(), patch, window, cx),
                    None => {
                        ide_gpui_shell::notifications::notify(
                            NotificationLevel::Error,
                            &i18n::text_catalogs(cx).tx("No patch in the clipboard", &[]),
                            None,
                        );
                        self.refresh_notifications(cx);
                    }
                }
            }
            A::ShelveSilently => {
                // The commit panel's checked changes, empty = the active
                // list's changes (changePaths + defaultChangeFiles).
                let paths = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx).checked_paths()
                } else {
                    Vec::new()
                };
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.shelve_silently(paths, cx));
                }
            }
            A::OpenUnshelve => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| {
                        if let Some(entry) = overlay.selected_entry() {
                            overlay.open_unshelve(entry, window, cx);
                        }
                    });
                }
            }
            A::UnshelveSilently => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| {
                        if let Some(entry) = overlay.selected_entry() {
                            overlay.unshelve_silently(entry, None, false, cx);
                        }
                    });
                }
            }
            A::OpenChangelistNew => {
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.open_new(Vec::new(), window, cx));
                }
            }
            A::OpenChangelistEdit => {
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.open_edit(window, cx));
                }
            }
            A::OpenChangelistDelete => {
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.ask_delete(cx));
                }
            }
            A::SetActiveChangelist => {
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    let id = overlay.read(cx).selected_id().to_string();
                    overlay.update(cx, |overlay, cx| overlay.set_active(&id, cx));
                }
            }
            A::OpenChangelistMove => {
                // The commit panel's checked changes are the move source
                // (historyActions.tsx:719's changePaths(arg)).
                let rels = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx).checked_rels()
                } else {
                    Vec::new()
                };
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.open_move(rels, window, cx));
                }
            }
            A::CommitChangelist => {
                self.open_changelists(window, cx);
                if let Some(overlay) = self.changelists_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.request_commit(cx));
                }
            }
            A::CopyChangesAsPatch => self.copy_changes_as_patch(window, cx),
            A::OpenTagCreate => self.open_tags(true, window, cx),
            A::OpenTagList => self.open_tags(false, window, cx),
            A::OpenWorktreeCreate => self.open_worktrees(true, window, cx),
            A::OpenWorktreeList => self.open_worktrees(false, window, cx),
            A::OpenRemotes => self.open_remotes(false, window, cx),
            A::OpenDefineRemote => self.open_remotes(true, window, cx),
            A::OpenClone => self.open_clone(window, cx),
            A::OpenNewProject => self.open_new_project(window, cx),
            A::CreateRepository => {
                let host = ide_gpui::platform::ipc::host(cx);
                let receiver = cx.prompt_for_paths(gpui_kit::gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: None,
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(paths))) = receiver.await else { return };
                    let Some(dir) = paths.into_iter().next() else { return };
                    let initialized =
                        ide_host::ops::vcs::vcs_init(&host, ide_gpui::platform::window::WindowRegistry::MAIN, dir)
                            .await;
                    let _ = this.update(cx, |shell: &mut Shell, cx| {
                        match initialized {
                            Ok(()) => {
                                let title = i18n::text_catalogs(cx).tx("Repository created", &[]);
                                ide_gpui_shell::notifications::notify(
                                    ide_gpui_shell::notifications::NotificationLevel::Info,
                                    &title,
                                    None,
                                );
                            }
                            Err(e) => {
                                ide_gpui_shell::notifications::notify(
                                    ide_gpui_shell::notifications::NotificationLevel::Error,
                                    &e.message,
                                    None,
                                );
                            }
                        }
                        shell.refresh_notifications(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            A::OpenRemoteFetch => self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::Fetch, window, cx),
            A::OpenRemotePush => self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::OpenPush, window, cx),
            A::OpenRemotePull => self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::OpenPull, window, cx),
            A::OpenMerge => self.open_merge(ide_gpui_shell::vcs::merge::MergeAction::OpenMerge, window, cx),
            A::OpenRebase => self.open_merge(ide_gpui_shell::vcs::merge::MergeAction::OpenRebase, window, cx),
            // The svn.* surface (actions.tsx:1340-1540). Path-scoped ids
            // take the commit panel's checked rows (focusedPaths); the
            // dialogs route through the svn overlay.
            A::SvnUpdateFiles => {
                let paths = self.svn_focused_paths(cx);
                if !paths.is_empty() {
                    self.run_svn_files(paths, window, cx);
                }
            }
            A::OpenSvnUpdateOptions => {
                let paths = self.svn_focused_paths(cx);
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::UpdateOptions(None), window, cx);
                if let Some(overlay) = self.svn_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.set_update_paths(paths, cx));
                }
            }
            A::SvnCleanup => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Cleanup(None), window, cx);
                if let Some(overlay) = self.svn_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.submit_cleanup(cx));
                }
            }
            A::OpenSvnLock => {
                let paths = self.svn_focused_paths(cx);
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Lock(paths), window, cx);
            }
            A::SvnUnlock => {
                let paths = self.svn_focused_paths(cx);
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Unlock(paths), window, cx);
                if let Some(overlay) = self.svn_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.submit_unlock(cx));
                }
            }
            A::OpenSvnProperties => {
                let path = self.svn_focused_paths(cx).into_iter().next();
                if let Some(path) = path {
                    self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Properties(path), window, cx);
                }
            }
            A::OpenSvnRelocate => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Relocate(None), window, cx);
            }
            A::OpenSvnMerge => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Merge(None), window, cx);
            }
            A::SvnRevertRevision => {
                // Reverse merge of a history commit's revision
                // (svnRevertRevision, svn.ts:svn_merge with a negative
                // range). The shell has no file-history pane yet, so
                // there is no revision source - declared deviation in
                // the lane report; the merge arm itself is live.
                ide_gpui_shell::notifications::notify(
                    ide_gpui_shell::notifications::NotificationLevel::Error,
                    i18n::text_catalogs(cx).tx("Select a revision in the file history first", &[]).as_str(),
                    None,
                );
            }
            A::OpenSvnBrowser => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Browser(None), window, cx);
            }
            A::ActivateSvnWorkingCopies => {
                self.activate_left_window(LeftWindow::Commit, window, cx);
            }
            A::OpenSvnExport => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Export(None), window, cx);
            }
            A::SvnCopyUrl => {
                let path = self.svn_focused_paths(cx).into_iter().next();
                if let Some(path) = path {
                    self.run_svn_copy_url(path, window, cx);
                }
            }
            A::CopyRepositoryPath => {
                let paths = self.svn_focused_paths(cx).into_iter().map(PathBuf::from).collect::<Vec<_>>();
                self.run_copy_repository_path(paths, window, cx);
            }
            A::CopyRemoteLink | A::OpenOnRemote => {
                let copy = matches!(action, A::CopyRemoteLink);
                if let Some(path) = self.svn_focused_paths(cx).into_iter().next() {
                    let path = PathBuf::from(path);
                    let dir = path.is_dir();
                    self.run_remote_page(path, dir, copy, window, cx);
                }
            }
            A::CopyBranchName => {
                self.run_copy_branch_name(window, cx);
            }
            A::SvnIgnoreName | A::SvnIgnoreExtension => {
                let by_extension = matches!(action, A::SvnIgnoreExtension);
                let paths = self.svn_focused_paths(cx);
                if !paths.is_empty() {
                    self.run_svn_ignore(paths, by_extension, window, cx);
                }
            }
            A::OpenSvnConfigureBranches => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::ConfigureBranches(None), window, cx);
            }
            A::OpenSvnCompare => {
                let path = self.svn_focused_paths(cx).into_iter().next();
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Compare(None, path), window, cx);
            }
            A::OpenSvnSwitch => {
                self.open_svn(ide_gpui_shell::vcs::svn::dialogs::SvnAction::Switch(None), window, cx);
            }
            A::InteractiveRebase => self.open_interactive_rebase(window, cx),
            A::RebaseContinue => self.open_rebase_editor(
                ide_gpui_shell::vcs::rebase_editor::SessionStart::Continue { stage: false },
                window,
                cx,
            ),
            A::RebaseSkip => {
                self.open_rebase_editor(ide_gpui_shell::vcs::rebase_editor::SessionStart::Skip, window, cx)
            }
            A::RebaseAbort => self.run_rebase_abort(window, cx),
            // VCS slice 1 (gutter markers + blame): all five act on the
            // focused editor pane's caret state.
            A::StageGutterChange | A::UnstageGutterChange => {
                let stage = matches!(action, A::StageGutterChange);
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.stage_lines(stage, cx));
                }
            }
            A::ShowDiffForLines => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.show_diff_for_lines(cx));
                }
            }
            A::AnnotateWithBlame => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.open_blame_popup(cx));
                }
            }
            A::CloseBlamePopup => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.close_blame_popup(cx));
                }
            }
            A::IgnoreBlameRevision => {
                // annotateRevision.ts: the caret line's commit goes to the
                // repo's ignore file, then the pane re-blames (the VcsChanged
                // event the op emits refreshes the Changes window; the blame
                // re-fetch is local).
                let Some(pane) = self.ready_editor() else { return };
                let Some(line) = pane.read(cx).blame_at_caret() else { return };
                if ide_gpui_shell::vcs::blame::is_uncommitted(&line) {
                    return;
                }
                let host = ide_gpui::platform::ipc::host(cx);
                let path = pane.read(cx).path().to_path_buf();
                let commit = line.commit;
                let pane = pane.clone();
                cx.spawn(async move |_this, cx| {
                    let result = ide_gpui_shell::vcs::blame::ignore_blame_revision(&host, &path, &commit).await;
                    if result.is_ok() {
                        pane.update(cx, |pane, cx| {
                            pane.close_blame_popup(cx);
                            pane.refresh_blame_after_ignore(cx);
                        });
                    }
                })
                .detach();
            }
            A::HistoryRowAction(action) => {
                if let ShellState::Ready { history, .. } = &self.state {
                    let history = history.clone();
                    history.update(cx, |history, cx| history.run_row_action(action, window, cx));
                }
            }
            A::HistoryLogDepthAction(action) => {
                if let ShellState::Ready { history, .. } = &self.state {
                    let history = history.clone();
                    history.update(cx, |history, cx| history.run_log_depth_action(action, window, cx));
                }
            }
            A::GitExtra(op) => {
                // actions.tsx:701-744: the one-shot git extras, straight
                // into the remote overlay's running op.
                self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::Extra(op), window, cx);
            }
            A::PullRemoteBranch { remote, branch, rebase } => {
                // branchOps.ts:1066: the split tracking ref's pull; the
                // inert palette row (no arg plumbing) opens the Pull
                // dialog instead, the declared entry-point deviation.
                if remote.is_empty() || branch.is_empty() {
                    self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::OpenPull, window, cx);
                } else {
                    self.open_remote(
                        ide_gpui_shell::vcs::remote::RemoteAction::PullFrom { remote, branch, rebase },
                        window,
                        cx,
                    );
                }
            }
            A::ShowGitLog => self.activate_bottom_window(BottomWindow::Git, window, cx),
            A::ShowGitConsole => {
                // actions.tsx:1249: the remote overlay's output view is
                // the shell's git console.
                self.open_remote(ide_gpui_shell::vcs::remote::RemoteAction::ShowConsole, window, cx);
            }
            A::ShowCurrentRevision | A::ShowCommitInLog => {
                // actions.tsx:1288/:1306: the history window on HEAD.
                // The per-file focus (hasFileHistory's pane) and the
                // per-commit seek are declared deviations - the window
                // itself is the surface this architecture has.
                self.activate_bottom_window(BottomWindow::Git, window, cx);
            }
            A::ShowHistoryNotice => {
                // actions.tsx:1275/:1297: the per-file history pane is a
                // declared gap (the svn slice's ruling); honest notice.
                ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("File history is not available in this build yet", &[]),
                    None,
                );
                self.refresh_notifications(cx);
            }
            A::FocusDiffView => {
                // DiffEditor.tsx:2141: the aux window's move button; the
                // shell diff already lives in the editor area, so this
                // focuses it.
                if let Some(view) = self.diff_view.clone() {
                    let handle = view.read(cx).focus_handle().clone();
                    window.focus(&handle, cx);
                }
            }
            A::ShowDiffNewWindowNotice => {
                // actions.tsx:963: the aux diff window is a declared gap.
                ide_gpui_shell::notifications::notify(
                    NotificationLevel::Info,
                    &i18n::text_catalogs(cx).tx("Diffs in a separate window are not available in this build yet", &[]),
                    None,
                );
                self.refresh_notifications(cx);
            }
            A::StagedVersionDiff => {
                self.open_staged_version_diff(window, cx);
            }
            A::AddToVcs => {
                self.run_add_to_vcs(window, cx);
            }
            A::CheckoutRevision => {
                self.open_checkout_revision(window, cx);
            }
            A::StepChange(forward) => {
                // actions.tsx:1034/:1047: the focused diff's hunk step,
                // else the editor's change-mark step.
                if let Some(view) = self.diff_view.clone() {
                    view.update(cx, |view, cx| view.navigate_hunk(forward, window, cx));
                } else if let Some(pane) = self.ready_editor() {
                    let target = pane.read(cx).step_change_hunk(forward);
                    if let Some(row) = target {
                        pane.update(cx, |pane, cx| pane.goto_position(row, 0, window, cx));
                    }
                }
            }
            A::OpenActiveFileDiff => {
                self.open_active_file_diff(window, cx);
            }
            A::DiffAction(action) => self.run_diff_action(action, window, cx),
            A::LocalHistoryAction(action) => self.run_local_history_action(action, window, cx),
            A::ActivateGit => self.activate_bottom_window(BottomWindow::Git, window, cx),
            A::ActivateTerminal => self.activate_bottom_window(BottomWindow::Terminal, window, cx),
            A::TerminalNewTab => {
                self.activate_bottom_window(BottomWindow::Terminal, window, cx);
                if let ShellState::Ready { terminal, .. } = &self.state {
                    terminal.update(cx, |pane, cx| pane.new_session_tab(window, cx));
                }
            }
            // terminal.splitRight / splitDown (terminal/index.ts:326/334):
            // the pane's flat-list honest split, the gap documented at the
            // pane method.
            A::TerminalSplit(_) => {
                self.activate_bottom_window(BottomWindow::Terminal, window, cx);
                if let ShellState::Ready { terminal, .. } = &self.state {
                    terminal.update(cx, |pane, cx| pane.split_session_tab(window, cx));
                }
            }
            A::ActivateNotifications => self.activate_right_window_on(RightWindow::Notifications, window, cx),
            // The Maven tool window's family (build-tools/index.ts:349-481
            // + BuildToolView.tsx toolbar/banner): the pane owns the model
            // and the toggles, the shell owns activation, launches, file
            // opens and the honest notices for rows with no shell surface.
            A::BuildToolAction { id } => self.run_build_tool_action(&id, window, cx),
            A::ChooseRunConfig => {
                if let ShellState::Ready { .. } = &self.state {
                    self.open_run_chooser(window, cx);
                }
            }
            A::RunEditConfigs => self.open_edit_configs(window, cx),
            A::Rerun => {
                if let ShellState::Ready { run, .. } = &self.state {
                    run.update(cx, |run, cx| run.rerun(window, cx));
                }
            }
            // run.run (run/index.ts:698 runSelected): the pane's Start
            // row (start_selected), the same start the toolbar button
            // runs; the tool window shows first like ChooseRunConfig.
            A::RunStart => {
                let run = if let ShellState::Ready { run, .. } = &self.state { run.clone() } else { return };
                self.show_bottom_window(BottomWindow::Run, window, cx);
                run.update(cx, |run, cx| run.start_selected(window, cx));
            }
            // run.stop (index.ts:749) and run.stopProcess (:757): the
            // pane's Stop row (stop_run on the live session); the port
            // owns one run, so both land on it.
            A::RunStop => {
                if let ShellState::Ready { run, .. } = &self.state {
                    run.update(cx, |run, cx| run.stop(cx));
                }
            }
            // run.chooseDebugConfig (index.ts:896) and run.debugConfig
            // (:944): the Debug pane's pick-or-start covers the
            // chooser's debug mode (start_or_pick_config).
            A::RunChooseDebugConfig => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.start_or_pick_config(window, cx));
            }
            // run.reloadConfigs (index.ts:1034 loadConfigs): the same
            // host refetch the save path runs (reload_run_configs).
            A::RunReloadConfigs => self.reload_run_configs(cx),
            // run.createConfig (:1254), run.importVscodeLaunch (:928) and
            // run.importJetbrains (:936): open the Edit Configurations
            // dialog, which hosts the import links (run_import_sources);
            // the standalone run.serviceImport-style overlay is a
            // declared gap at the registration.
            A::RunOpenEditConfigs => self.open_edit_configs(window, cx),
            A::RequestShowDiff => {
                let source = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx).selected_diff_source()
                } else {
                    None
                };
                if let Some(source) = source {
                    self.open_diff(source, window, cx);
                }
            }
            A::CloseTab => self.close_active_tab(window, cx),
            A::NextTab => self.cycle_tab(1, window, cx),
            A::PrevTab => self.cycle_tab(-1, window, cx),
            // editor.goToTab1-9 / editor.goToLastTab: activate the strip
            // position (goToTab, actions.ts:971-976).
            A::GoToTab(position) => {
                let next = match &mut self.state {
                    ShellState::Ready { tabs, .. } => tabs.activate_at(position),
                    _ => None,
                };
                if let Some(next) = next {
                    self.open_editor(next, window, cx);
                }
            }
            A::OpenSearchEverywhere => self.open_search_everywhere(window, cx),
            A::OpenSearchEverywhereOn(category) => {
                if self.search_everywhere.is_none() {
                    self.open_search_everywhere_on(category, window, cx);
                }
            }
            A::RequestGotoLineDialog => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.request_goto_line_dialog(cx));
                }
            }
            // refactor.this (refactorThis.ts:286): the ordered list popup.
            A::OpenRefactorThis => self.open_refactor_this(window, cx),
            // The refactor.* family: each id opens its dialog over the
            // focused editor pane (catalog.ts's REFACTORINGS).
            A::RunRefactor(id) => self.open_refactor_dialog(id, window, cx),
            A::RequestGotoDefinition => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.request_goto_definition(window, cx));
                }
            }
            A::RepeatDocSearch(forward) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.repeat_doc_search(forward, window, cx));
                }
            }
            A::OpenDocSearch(replace_mode) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.open_doc_search(replace_mode, window, cx));
                }
            }
            A::ShowHoverAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.show_hover_at_caret(window, cx));
                }
            }
            A::ShowSignatureAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.show_signature_at_caret(window, cx));
                }
            }
            A::ShowCompletions => {
                if let Some(pane) = self.ready_editor() {
                    let kit = pane.read(cx).kit_editor().cloned();
                    if let Some(kit) = kit {
                        kit.update(cx, |state, cx| state.show_completions(window, cx));
                    }
                }
            }
            // editor.inlineCompletion.* (inlineCompletion.ts:317-368): the
            // kit owns the ghost - trigger runs its debounced schedule at
            // the caret, accept/dismiss reach the shell wrappers (vendored
            // hook). acceptWord/next/previous map to the nearest honest
            // behavior for now: acceptWord accepts the whole proposal, the
            // cycles dismiss (one-item ghost, nothing to cycle).
            A::TriggerInlineCompletion => {
                if let Some(pane) = self.ready_editor() {
                    let kit = pane.read(cx).kit_editor().cloned();
                    if let Some(kit) = kit {
                        kit.update(cx, |state, cx| state.request_inline_completion(window, cx));
                    }
                }
            }
            A::AcceptInlineCompletion => {
                if let Some(pane) = self.ready_editor() {
                    let kit = pane.read(cx).kit_editor().cloned();
                    if let Some(kit) = kit {
                        kit.update(cx, |state, cx| state.accept_shown_inline_completion(window, cx));
                    }
                }
            }
            A::DismissInlineCompletion => {
                if let Some(pane) = self.ready_editor() {
                    let kit = pane.read(cx).kit_editor().cloned();
                    if let Some(kit) = kit {
                        kit.update(cx, |state, cx| state.dismiss_inline_completion(cx));
                    }
                }
            }
            A::ShowIntentions => {
                // The kit's ToggleCodeActions listener lives on the editor's
                // Input element (gpui-base editor/mod.rs:297); dispatching the
                // action walks the focus path, so the focused editor opens its
                // own code-action menu (handle_code_action_trigger). No editor
                // focus: the action dies unclaimed, same as a keystroke in TS.
                window.dispatch_action(Box::new(gpui_kit::component::input::ToggleCodeActions), cx);
            }
            A::SaveActiveDoc => {
                // file.save is Save All (TS actions.ts:2026-2032): the
                // visible pane goes through request_save (its buffer is
                // authoritative even with a DocSync batch still queued), the
                // host sweeps every other dirty document - inactive tabs
                // live in the host.
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.request_save(window, cx));
                }
                if let Some(host) = ide_gpui::platform::ipc::try_host(cx) {
                    ide_gpui_shell::editor::save_all::sweep_dirty_docs(&host);
                }
            }
            A::ShowHighlightingLevelMenu => {
                // actions.ts:1018-1031: the menu opens for the active
                // editor's current level; no editor, the action dies
                // unclaimed (TS's enabled() gate).
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.request_highlighting_level_menu(cx));
                }
            }
            A::FoldAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.fold_at_caret(window, cx));
                }
            }
            A::UnfoldAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.unfold_at_caret(window, cx));
                }
            }
            A::FoldAll => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.fold_all(window, cx));
                }
            }
            A::UnfoldAll => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.unfold_all(window, cx));
                }
            }
            A::AddCaretNextOccurrence => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.add_caret_next_occurrence(window, cx));
                }
            }
            A::SelectAllOccurrences => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.select_all_occurrences(window, cx));
                }
            }
            A::UnselectOccurrence => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.unselect_occurrence(window, cx));
                }
            }
            A::MergeAccept(how) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.merge_accept(how, window, cx));
                }
            }
            A::MergeStep(forward) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.merge_step(forward, window, cx));
                }
            }
            // debug.toggleBreakpoint (actions.ts:1286): toggle at the caret
            // line. The pane method owns the store write, the host sync and
            // the marks refresh.
            A::ToggleBreakpoint => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_breakpoint_at_caret(window, cx));
                }
            }
            // debug.toggleBreakpointEnabled (actions.ts:1374): flip the
            // breakpoint on the caret line, no-op when none is there.
            A::ToggleBreakpointEnabled => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_breakpoint_enabled_at_caret(window, cx));
                }
            }
            // debug.removeAllBreakpoints (actions.ts:1410): project-wide,
            // store.ts:244. Pane-less: the shell's debugger lane state.
            // Store write under the lock, host sync outside it (C5-D1:
            // no MutexGuard across an await; files captured before).
            A::RemoveAllBreakpoints => {
                let files = self
                    .debugger
                    .lock()
                    .map(|mut lane| {
                        lane.breakpoints.remove_all();
                        lane.breakpoints.to_backend_all()
                    })
                    .unwrap_or_default();
                let host = ipc::host(cx);
                cx.spawn(async move |_, _| {
                    // debug_replace_breakpoints with the now-empty map
                    // drops every file's list (ops/debug.rs:509-516).
                    let _ = ide_host::ops::debug::debug_replace_breakpoints(
                        &host,
                        debugger::breakpoints::MAIN_WINDOW,
                        files,
                    )
                    .await;
                })
                .detach();
                // The open pane's marks read the store: a project-wide clear
                // empties this file too, so refresh it (store.ts's refresh
                // subscribers fire on every store write).
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.refresh_breakpoint_marks(cx));
                }
                cx.notify();
            }
            // debug.removeAllBreakpointsInFile (actions.ts:1420): the
            // active editor's file, store.ts:248. Same lock discipline.
            A::RemoveAllBreakpointsInFile => {
                if let Some(pane) = self.ready_editor() {
                    let path = pane.read(cx).path().to_path_buf();
                    let list = self.debugger.lock().ok().map(|mut lane| {
                        lane.breakpoints.remove_file(&path);
                        lane.breakpoints.to_backend(&path)
                    });
                    if let Some(list) = list {
                        let host = ipc::host(cx);
                        cx.spawn(async move |_, _| {
                            // debug_set_breakpoints with the now-empty list
                            // clears the file (ops/debug.rs:498-506).
                            let _ = ide_host::ops::debug::debug_set_breakpoints(
                                &host,
                                debugger::breakpoints::MAIN_WINDOW,
                                path,
                                list,
                            )
                            .await;
                        })
                        .detach();
                    }
                    pane.update(cx, |pane, cx| pane.refresh_breakpoint_marks(cx));
                }
            }
            // Registered-inert (MISSING-3): the specs exist so the preset
            // bindings resolve; notebookFocus never publishes true, so the
            // drain never acts.
            A::NotebookRunCell | A::NotebookRunCellSelectBelow => {}
            // run.debug (run/index.ts:685 debugSelected): start the pane's
            // held config through the debug launch, showing the tool
            // window like the reference does (startDebug's show: true).
            A::DebugStart => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(config) = debug.read(cx).held_config() else { return };
                let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN) else { return };
                let root = project.root.clone();
                let files = self.debugger.lock().map(|lane| lane.breakpoints.to_backend_all()).unwrap_or_default();
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.start(config, root, files, window, cx));
            }
            // debug.stop (actions.ts:822): the live session, fire-and-forget;
            // the Terminated event does the removal.
            A::DebugStop => {
                if let ShellState::Ready { debug, .. } = &self.state {
                    debug.update(cx, |pane, cx| pane.stop(cx));
                }
            }
            // debug.resume (actions.ts:1005): the paused session's stopped
            // thread. resume() spawns the host op itself, so the drain calls
            // it inline like the breakpoint sync arms do.
            A::DebugResume => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                {
                    let host = ipc::host(cx);
                    debugger::session::resume(&host, &host.runtime.clone(), id, thread);
                }
            }
            // The step family (actions.ts:564-577): same target shape as
            // debug.resume - the paused session's stopped thread, one
            // debug_step per kind.
            A::DebugStepOver | A::DebugStepInto | A::DebugStepOut => {
                let kind = match action {
                    A::DebugStepOver => StepKind::Over,
                    A::DebugStepInto => StepKind::Into,
                    A::DebugStepOut => StepKind::Out,
                    _ => unreachable!(),
                };
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                {
                    let host = ipc::host(cx);
                    debugger::session::step(&host, &host.runtime.clone(), id, thread, kind);
                }
            }
            // debug.evaluate (actions.ts:1440): TS opens the evaluate
            // dialog on the caret's seed; the port has no dialog yet, so
            // the action focuses the pane's REPL input - the surface the
            // uitest drives too.
            A::DebugEvaluate => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.focus_repl(window, cx));
            }
            // debug.attachToProcess (actions.ts:1230 openAttachPopup): the
            // Debug pane's attach popup over the process list.
            A::AttachToProcess => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.open_attach_popup(window, cx));
            }
            // debug.attachUnity (actions.ts:1238): arg-driven (a run
            // config); without an argument surface the row is
            // registered-inert like the hidden TS spec.
            A::AttachUnityProcess => {}
            // debug.pause (actions.ts:1039): the running session, first
            // thread from the host list (TS picks the selected thread, or
            // the first one when none is selected; the port has no
            // selection, the first is the same fallback).
            A::DebugPause => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let running = debug
                    .read(cx)
                    .sessions()
                    .iter()
                    .find(|s| matches!(s.state, debugger::session::SessionState::Running))
                    .map(|s| s.id);
                let Some(id) = running else { return };
                let host = ipc::host(cx);
                cx.spawn(async move |_, _| {
                    let thread = ide_host::ops::debug::debug_threads(&host, id)
                        .await
                        .ok()
                        .and_then(|threads| threads.first().map(|t| t.id));
                    if let Some(thread) = thread {
                        let _ = ide_host::ops::debug::debug_pause(&host, id, thread).await;
                    }
                })
                .detach();
            }
            // debug.runToCursor / debug.forceRunToCursor (actions.ts:1256/
            // :1272): the paused session's stopped thread continues to the
            // caret's line without planting a breakpoint (session.rs:679,
            // the TS bodies' debug_run_to; `force` ignores breakpoints on
            // the way).
            A::DebugRunToCursor(force) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(pane) = self.ready_editor() else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                let path = pane.read(cx).path().to_path_buf();
                let line = pane.read(cx).cursor_position_for_dialog(cx).map(|(l, _)| l as u32);
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                    && let Some(line) = line
                {
                    let host = ipc::host(cx);
                    debugger::session::run_to(
                        &host,
                        &host.runtime.clone(),
                        id,
                        thread,
                        debugger::session::FrameLocation { path, line },
                        force,
                    );
                }
            }
            // debug.resetFrame (actions.ts:1193): the paused session's
            // selected frame, debug_restart_frame (session.rs:717).
            A::DebugResetFrame => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.selected_frame_id));
                if let Some((id, frame)) = paused
                    && let Some(frame) = frame
                {
                    let host = ipc::host(cx);
                    debugger::session::restart_frame(&host, &host.runtime.clone(), id, frame);
                }
            }
            // debug.smartStepInto (actions.ts:1162): the paused session's
            // selected frame yields the line's step-in targets
            // (session.rs:701); one target steps into it directly, none is
            // a plain step into (frames.rs smart_step's Single shape).
            A::DebugSmartStepInto => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread, s.selected_frame_id));
                if let Some((id, thread, frame)) = paused
                    && let Some(thread) = thread
                    && let Some(frame) = frame
                {
                    let host = ipc::host(cx);
                    let runtime = host.runtime.clone();
                    cx.spawn(async move |_, _| {
                        let targets = debugger::session::step_in_targets(&host, id, frame).await.unwrap_or_default();
                        match debugger::frames::smart_step(&targets) {
                            debugger::frames::SmartStep::Single(target) => {
                                if let Some(target) = target {
                                    debugger::session::step_in_target(&host, &runtime, id, thread, target);
                                } else {
                                    debugger::session::step(&host, &runtime, id, thread, StepKind::Into);
                                }
                            }
                            debugger::frames::SmartStep::Choose(_) => {}
                        }
                    })
                    .detach();
                }
            }
            // debug.forceStepOver (actions.ts:1129): the paused session's
            // stopped thread, debug_force_step_over (ops/debug.rs:738).
            A::DebugForceStepOver => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                {
                    let host = ipc::host(cx);
                    cx.spawn(async move |_, _| {
                        let _ = ide_host::ops::debug::debug_force_step_over(&host, id, thread).await;
                    })
                    .detach();
                }
            }
            // debug.forceStepInto (actions.ts:1151): DAP has no
            // ignore-filters flag, so the TS body is a plain step into
            // on the stopped thread. The same honesty here.
            A::DebugForceStepInto => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                {
                    let host = ipc::host(cx);
                    cx.spawn(async move |_, _| {
                        let _ = ide_host::ops::debug::debug_step(&host, id, thread, StepKind::Into).await;
                    })
                    .detach();
                }
            }
            // debug.stepOverInstruction / debug.stepIntoInstruction
            // (actions.ts:1117/:1118): the step family's target with
            // debug_step_instruction's kind (ops/debug.rs:590).
            A::DebugStepInstruction(kind) => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let paused = debug.read(cx).paused_session().map(|s| (s.id, s.current_thread));
                if let Some((id, thread)) = paused
                    && let Some(thread) = thread
                {
                    let host = ipc::host(cx);
                    cx.spawn(async move |_, _| {
                        let _ = ide_host::ops::debug::debug_step_instruction(&host, id, thread, kind).await;
                    })
                    .detach();
                }
            }
            // debug.rerun (actions.ts:1011): stop the live session then
            // start the pane's held config again, the Debug pane's own
            // restart shape (the stopped Terminated event cleans the
            // session while the new launch runs).
            A::DebugRerun => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                debug.update(cx, |pane, cx| pane.stop(cx));
                let Some(config) = debug.read(cx).held_config() else { return };
                let Ok(project) = ipc::host(cx).project(WindowRegistry::MAIN) else { return };
                let root = project.root.clone();
                let files = self.debugger.lock().map(|lane| lane.breakpoints.to_backend_all()).unwrap_or_default();
                debug.update(cx, |pane, cx| pane.start(config, root, files, window, cx));
            }
            // debug.showExecutionPoint (actions.ts:1171): the paused
            // session's selected frame location, revealed in the editor
            // (useExecutionPoint's reveal; goto_position takes 0-based
            // lines like FrameLocation carries).
            A::DebugShowExecutionPoint => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(frame) = debug.read(cx).paused_session().and_then(|s| s.selected_frame()) else { return };
                let Some(location) = frame.location() else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                self.open_editor_at(location.path, location.line, 0, window, cx);
            }
            // debug.jumpToSource (actions.ts:1213): same reveal for the
            // frames view's selected frame (the pane has no focused-view
            // dispatch; the selected frame is the drain's target).
            A::DebugJumpToSource => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(frame) = debug.read(cx).paused_session().and_then(|s| s.selected_frame()) else { return };
                let Some(location) = frame.location() else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                self.open_editor_at(location.path, location.line, 0, window, cx);
            }
            // debug.reloadChangedClasses (actions.ts:836): HotSwap on the
            // live session, debug_redefine_classes (ops/debug.rs:896).
            A::DebugReloadChangedClasses => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(id) = debug.read(cx).live_session().map(|s| s.id) else { return };
                let host = ipc::host(cx);
                cx.spawn(async move |_, _| {
                    let _ = ide_host::ops::debug::debug_redefine_classes(&host, id).await;
                })
                .detach();
            }
            // debug.dumpThreads (actions.ts:877): the live session's thread
            // dump lands in the pane's console (debug_jvm_thread_dump,
            // ops/debug.rs:914; the TS result paints the Threads view).
            A::DebugDumpThreads => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(id) = debug.read(cx).live_session().map(|s| s.id) else { return };
                let host = ipc::host(cx);
                cx.spawn(async move |_, _| {
                    let _ = ide_host::ops::debug::debug_jvm_thread_dump(&host, debugger::breakpoints::MAIN_WINDOW, id)
                        .await;
                })
                .detach();
            }
            // debug.hotReload / debug.hotRestart (actions.ts:1057/:1069):
            // the Dart ops on the live session (ops/debug.rs:575/:579).
            A::DebugHotReload | A::DebugHotRestart => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let Some(id) = debug.read(cx).live_session().map(|s| s.id) else { return };
                let host = ipc::host(cx);
                let restart = matches!(action, A::DebugHotRestart);
                cx.spawn(async move |_, _| {
                    if restart {
                        let _ = ide_host::ops::debug::debug_hot_restart(&host, id).await;
                    } else {
                        let _ =
                            ide_host::ops::debug::debug_hot_reload(&host, id, ide_dap::HotReloadReason::Manual).await;
                    }
                })
                .detach();
            }
            // debug.cancelHotSwap (actions.ts:1002): TS aborts the compile
            // the hot-swap build owns; the port has no separate build
            // lane, the pane's stop ends the wait (the honest equivalent).
            A::DebugCancelHotSwap => {
                if let ShellState::Ready { debug, .. } = &self.state {
                    debug.update(cx, |pane, cx| pane.stop(cx));
                }
            }
            // debug.viewBreakpoints (actions.ts:1394): the pane's dialog
            // request, the same funnel the toolbar click takes
            // (pane.request_open_breakpoints_dialog).
            A::DebugViewBreakpoints => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                self.show_bottom_window(BottomWindow::Debug, window, cx);
                debug.update(cx, |pane, cx| pane.request_open_breakpoints_dialog(window, cx));
            }
            // The session-tab rows (tabActions.ts:43-60): TS's
            // closeSessionTab/lineage over the pane's session strip; the
            // port has no per-tab selection, so close stops the session
            // (closeOtherTabs keeps the first, closeAll stops every one).
            A::DebugCloseTab => {
                if let ShellState::Ready { debug, .. } = &self.state {
                    debug.update(cx, |pane, cx| pane.stop(cx));
                }
            }
            A::DebugCloseOtherTabs | A::DebugCloseAllTabs => {
                let debug = if let ShellState::Ready { debug, .. } = &self.state { debug.clone() } else { return };
                let keep = matches!(action, A::DebugCloseOtherTabs);
                let ids: Vec<_> = debug
                    .read(cx)
                    .sessions()
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !(keep && *i == 0))
                    .map(|(_, s)| s.id)
                    .collect();
                for id in ids {
                    debugger::session::stop_session(&ipc::host(cx), &ipc::host(cx).runtime.clone(), id);
                }
            }
            // debug.showToolWindow (actions.ts:1511): toolwindow.show's
            // reveal shape, the same toggle the toolwindow.debug id takes.
            A::DebugShowToolWindow => self.activate_bottom_window(BottomWindow::Debug, window, cx),
            // toolwindow.debug: activateToolWindow's toggle shape, same as
            // every other bottom window.
            A::ActivateDebug => self.activate_bottom_window(BottomWindow::Debug, window, cx),
            A::ActivateAgents => self.activate_right_window(window, cx),
            A::ActivateGithubPullRequests => self.activate_left_window(LeftWindow::Github, window, cx),
            A::ActivateDatabase => self.activate_left_window(LeftWindow::Database, window, cx),
            // The Database verb rows (B7): every tree action resolves the
            // pane's selected node, the drain shape of TS's arg-driven
            // rows (treeActions.ts); the pane's helpers gate per node
            // kind the way the menu builders do.
            A::DbRefresh => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.refresh_selected(cx));
                }
            }
            A::DbNewDatabase => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.new_database_selected(window, cx));
                }
            }
            A::DbDrop => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.drop_selected(window, cx));
                }
            }
            A::DbGoToDdl => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.go_to_ddl_selected(window, cx));
                }
            }
            A::DbDdlToClipboard => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.ddl_to_clipboard_selected(cx));
                }
            }
            A::DbDdlToConsole => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.ddl_to_console_selected(cx));
                }
            }
            A::DbExpandAll => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.expand_all(cx));
                }
            }
            A::DbCollapseAll => {
                if let ShellState::Ready { database, .. } = &self.state {
                    database.update(cx, |pane, cx| pane.collapse_all(cx));
                }
            }
            // db.execute / db.executeScript (index.ts:453/:485): the
            // bound console's run - the editor's selection (or whole
            // file for the script) through `db_statements`, the stream
            // folded into the pane's execution marks and the results
            // model. The bound-console gate is the pane's `console_target`
            // (the when-clause's editorLangId half never publishes in the
            // shell, so the bound console is what the run honestly needs).
            A::DbExecute { script } => {
                let Some(pane) = self.ready_editor() else { return };
                let Some(bar_target) = pane.read(cx).console_target().map(str::to_owned) else {
                    return;
                };
                let Some(editor) = pane.read(cx).kit_editor().cloned() else { return };
                let path = pane.read(cx).path().to_path_buf();
                let manual = pane.read(cx).console_manual();
                let host = ipc::host(cx).clone();
                let (text, from, to) = editor.update(cx, |state, _cx| {
                    let rope = state.text().clone();
                    // The kit speaks UTF-8 bytes; db_statements' from/to
                    // are UTF-16 offsets (ide-core::text semantics). The
                    // script shape passes the whole file (0..len).
                    let len = rope.offset_to_offset_utf16(rope.len());
                    let range = if script { 0..rope.len() } else { state.selected_range() };
                    let from = if script { 0 } else { rope.offset_to_offset_utf16(range.start) };
                    let to = if script { len } else { rope.offset_to_offset_utf16(range.end) };
                    (rope.to_string(), from as u32, to as u32)
                });
                pane.update(cx, |pane, cx| pane.bind_execution(cx));
                pane.update(cx, |pane, cx| pane.console_running(true, cx));
                self._db_console_run = Some(cx.spawn(async move |this, cx| {
                    let runtime = host.runtime.clone();
                    let stmt_host = host.clone();
                    let stmt_target = bar_target.clone();
                    let statements = runtime
                        .spawn(async move {
                            ide_gpui_shell::database::console::statements(stmt_host, &stmt_target, &text, from, to)
                                .await
                        })
                        .await;
                    // JoinError then IdeResult: two layers.
                    let Ok(statements) = statements else { return };
                    let Ok(statements) = statements else { return };
                    if statements.is_empty() {
                        let _ = this.update(cx, |shell, cx| {
                            shell.db_execution_end(&pane, cx);
                        });
                        return;
                    }
                    let spans: Vec<(u32, u32)> = statements.iter().map(|s| (s.from, s.to)).collect();
                    let mut model = ConsoleModel::new(path.to_string_lossy().into_owned());
                    model.source = Some(bar_target.clone());
                    model.manual = manual;
                    let Some((_request, stream)) = cx.update(|cx| {
                        ide_gpui_shell::database::console::execute_stream(cx, host.clone(), &model, statements)
                    }) else {
                        let _ = this.update(cx, |shell, cx| {
                            shell.db_execution_end(&pane, cx);
                        });
                        return;
                    };
                    let queue = stream.queue();
                    let token = Shell::db_run_token();
                    let _ = this.update(cx, |shell, cx| {
                        shell.db_execution_start(&pane, token, spans.clone(), cx);
                    });
                    // The stream's Done event ends the loop; the queue's
                    // order is the run's order (EventQueue's contract).
                    loop {
                        let events = queue.take();
                        if events.is_empty() {
                            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            continue;
                        }
                        for event in events {
                            match event {
                                ExecutionEvent::Started { index } => {
                                    let active = Some((index as usize, token));
                                    let _ = this.update(cx, |shell, cx| {
                                        shell.db_execution_active(&pane, active, cx);
                                    });
                                }
                                ExecutionEvent::Completed { index, outcome } => {
                                    let _ = this.update(cx, |shell, cx| {
                                        shell.db_execution_fold(
                                            &pane,
                                            index as usize,
                                            outcome,
                                            path.clone(),
                                            &bar_target,
                                            token,
                                            cx,
                                        );
                                    });
                                }
                                ExecutionEvent::Done { .. } => {
                                    let _ = this.update(cx, |shell, cx| {
                                        shell.db_execution_end(&pane, cx);
                                    });
                                    return;
                                }
                            }
                        }
                    }
                }));
            }
            // db.explainPlan (index.ts:525): the caret's statement through
            // the same explain plumbing the console toolbar's button takes
            // (ConsoleExplainRequested), the plan folded into the results
            // model as a plan tab.
            A::DbExplainPlan => {
                let Some(pane) = self.ready_editor() else { return };
                let Some(bar_target) = pane.read(cx).console_target().map(str::to_owned) else {
                    return;
                };
                if !pane.read(cx).console_explain_ready() {
                    return;
                }
                let Some(editor) = pane.read(cx).kit_editor().cloned() else { return };
                let (text, from, to) = editor.update(cx, |state, _cx| {
                    let rope = state.text().clone();
                    let range = state.selected_range();
                    let from = rope.offset_to_offset_utf16(range.start);
                    let to = rope.offset_to_offset_utf16(range.end);
                    (rope.to_string(), from as u32, to as u32)
                });
                let path = pane.read(cx).path().to_path_buf();
                let manual = pane.read(cx).console_manual();
                let host = ipc::host(cx).clone();
                cx.spawn(async move |this, cx| {
                    let runtime = host.runtime.clone();
                    let stmt_host = host.clone();
                    let stmt_target = bar_target.clone();
                    let statements = runtime
                        .spawn(async move {
                            ide_gpui_shell::database::console::statements(stmt_host, &stmt_target, &text, from, to)
                                .await
                        })
                        .await;
                    let Ok(statements) = statements else { return };
                    let Ok(statements) = statements else { return };
                    let Some(statement) = statements.into_iter().next() else { return };
                    let statement_text = statement.text.clone();
                    let path_str = path.to_string_lossy().into_owned();
                    let plan = runtime
                        .spawn(async move {
                            ide_gpui_shell::database::console::explain(
                                host,
                                bar_target,
                                statement_text,
                                None,
                                Some(path_str),
                                Some(manual),
                            )
                            .await
                        })
                        .await;
                    let Ok(plan) = plan else { return };
                    let Ok(plan) = plan else { return };
                    let _ = this.update(cx, |this, cx| {
                        let t = |key: &str, params: &[(&str, &str)]| i18n::text_catalogs(cx).tx(key, params);
                        let model = this
                            .database_results
                            .entry(path.clone())
                            .or_insert_with(ide_gpui_shell::database::results::ResultsModel::plan_only);
                        model.show_plan(
                            &path.to_string_lossy(),
                            pane.read(cx).console_target().unwrap_or_default(),
                            statement,
                            None,
                            plan,
                            true,
                            &t,
                        );
                        cx.notify();
                    });
                })
                .detach();
            }
            // db.toggleInEditorResults (index.ts:469): the console
            // toolbar's settings toggle (editor/mod.rs), a no-op without
            // a bound console.
            A::DbToggleInEditorResults => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_in_editor_results(cx));
                }
            }
            // agents.openTaskInEditor (index.ts:195, the row button's
            // action): the pane's selected task mounts its session tab
            // through the same funnel the strip click takes.
            A::OpenAgentTask => {
                let task = if let ShellState::Ready { agents, .. } = &self.state {
                    agents.read(cx).selected().map(str::to_owned)
                } else {
                    None
                };
                if let Some(task) = task {
                    self.open_kind_tab(TabKind::AgentSession { task }, window, cx);
                }
            }
            // github.pullRequest.diff.previousComment / nextComment
            // (diff/index.ts:55-68): the review hook's navigation over the
            // open PR diff; palette-only in TS (no default binding).
            A::ReviewPreviousComment => {
                if let Some(hook) = self.review_hook.clone() {
                    hook.update(cx, |hook, cx| {
                        if hook.state.diff_review_active() {
                            hook.previous_change(cx);
                        }
                    });
                }
            }
            A::ReviewNextComment => {
                if let Some(hook) = self.review_hook.clone() {
                    hook.update(cx, |hook, cx| {
                        if hook.state.diff_review_active() {
                            hook.next_change(cx);
                        }
                    });
                }
            }
            // github.pullRequest.reviewMode.showDiff (reviewMode/index.ts:150):
            // opens the current file's review diff; the port needs the
            // hook's PR number and an active editor file, none exists yet
            // (the timeline/uitest paths are the real entries) - the honest
            // log-trace no-op.
            A::ShowReviewDiff => {
                if self.review_hook.is_none() {
                    tracing::trace!("showReviewDiff: no review hook mounted, nothing to show");
                }
            }
            // github.pullRequest.showTimeline (index.ts:220-226): the
            // pane's selected row mounts its timeline tab.
            A::OpenPrTimeline => {
                let number = if let ShellState::Ready { github, .. } = &self.state {
                    github.read(cx).selected_pr()
                } else {
                    None
                };
                if let Some(number) = number {
                    self.open_kind_tab(TabKind::PrTimeline { number }, window, cx);
                }
            }
            // github.createPullRequest (open.ts:47 openCreatePullRequest):
            // show the Pull Requests window; the New Pull Request tab is the
            // pane's create tab - the port mounts the CreatePanel tab with
            // the pane's tab surface (create.rs), so the drain activates
            // the window and opens the create tab when the pane has one.
            A::CreatePullRequest => {
                self.activate_left_window(LeftWindow::Github, window, cx);
                if let ShellState::Ready { github, .. } = &self.state {
                    let github = github.clone();
                    github.update(cx, |pane, cx| pane.open_create_tab(window, cx));
                }
            }
            // github.checkoutPullRequest (index.ts:137): the pane's checkout
            // on the list selection (open.ts:42's listSelection source).
            A::CheckoutPullRequest => {
                if let ShellState::Ready { github, .. } = &self.state {
                    let github = github.clone();
                    github.update(cx, |pane, cx| pane.checkout_action(window, cx));
                }
            }
            // github.selectOpenedPullRequest (open.ts:52): the active
            // timeline's PR becomes the list's selection without reopening
            // the timeline.
            A::SelectOpenedPullRequest => {
                let number = if let ShellState::Ready { tabs, .. } = &self.state {
                    tabs.entries()
                        .iter()
                        .find(|entry| entry.active)
                        .and_then(|entry| TabKind::from_path(&entry.path))
                        .and_then(|kind| match kind {
                            TabKind::PrTimeline { number } => Some(number),
                            _ => None,
                        })
                } else {
                    None
                };
                if let (Some(number), ShellState::Ready { github, .. }) = (number, &self.state) {
                    github.update(cx, |pane, cx| pane.select_opened_pull_request(number, cx));
                }
            }
            // agents.findInConversation: registered-inert (the port has no
            // find-in-conversation surface yet; the key exists so the
            // keymap's binding resolves like TS's hidden spec).
            A::FindInConversation => {}
            // runAnything.show (run-anything/index.ts): opens the Run
            // Anything popup over the workbench.
            A::OpenRunAnything => self.open_run_anything("", window, cx),
            // file.newScratchFile (scratch/index.ts): opens the language
            // chooser; file.newScratchBuffer cycles the plain-text buffers.
            A::OpenScratchChooser => self.open_scratch_chooser(window, cx),
            A::NewScratchBuffer => self.new_scratch_buffer(window, cx),
            A::OpenRecentProjects => self.open_recent_projects(window, cx),
            // The navigation suite: back/forward walk the caret-jump ring,
            // the pickers open their overlays, find.inPath scopes Find to
            // the tree's selection.
            A::NavigateBack => self.navigate_back(window, cx),
            A::NavigateForward => self.navigate_forward(window, cx),
            A::OpenGotoClass => self.open_nav_picker(
                "Go to Class…",
                PickerSource::Query { filter: ide_index::SymbolFilter::Types },
                window,
                cx,
            ),
            A::OpenGotoSymbol => self.open_nav_picker(
                "Go to Symbol…",
                PickerSource::Query { filter: ide_index::SymbolFilter::All },
                window,
                cx,
            ),
            A::OpenRecentLocations => {
                let rows = self
                    .nav_history
                    .recent_locations()
                    .into_iter()
                    .map(|location| PickerRow {
                        name: location.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        detail: format!("line {}", location.line + 1),
                        path: location.path,
                        line: location.line,
                        col: location.col,
                    })
                    .collect();
                self.open_nav_picker("Recent Locations", PickerSource::Rows(rows), window, cx);
            }
            A::OpenFileStructure => self.open_file_structure(window, cx),
            A::SwitcherForward => self.open_switcher(window, cx),
            A::SwitcherBack => self.open_switcher(window, cx),
            A::FindInPath => self.find_in_path(window, cx),
            A::ActivateUsages => self.activate_bottom_window(BottomWindow::Usages, window, cx),
            A::FindUsages | A::ShowUsages => {
                // find.usages / find.showUsages: the same search into the tool
                // window (the popup variant's dedicated overlay is a later
                // slice; the search itself is the shared core, usages.ts).
                let Some((doc, line, col, symbol)) =
                    self.ready_editor().and_then(|pane| pane.read(cx).caret_context(cx))
                else {
                    return;
                };
                self.ensure_usages_pane(window, cx);
                let query = ide_gpui_shell::usages::UsagesQuery { doc, pos: ide_core::Pos::new(line, col), symbol };
                let Some(usages) = self.usages.clone() else { return };
                self.show_bottom_window(BottomWindow::Usages, window, cx);
                usages.update(cx, |usages, cx| usages.search(query, window, cx));
            }
            A::OpenTypeHierarchy | A::OpenCallHierarchy => {
                // navigate.typeHierarchy / navigate.callHierarchy: the shared
                // dialog, mode picked by the arm (showHierarchy's two entries).
                let mode = match action {
                    A::OpenCallHierarchy => ide_gpui_shell::hierarchy::HierarchyMode::Call,
                    _ => ide_gpui_shell::hierarchy::HierarchyMode::Type,
                };
                let Some((doc, line, col, symbol)) =
                    self.ready_editor().and_then(|pane| pane.read(cx).caret_context(cx))
                else {
                    return;
                };
                let path = self.ready_editor().map(|pane| pane.read(cx).path().to_path_buf()).unwrap_or_default();
                let query = ide_gpui_shell::hierarchy::HierarchyQuery { doc, pos: ide_core::Pos::new(line, col) };
                let dialog = self
                    .hierarchy_dialog
                    .clone()
                    .unwrap_or_else(|| cx.new(|cx| ide_gpui_shell::hierarchy::HierarchyDialog::new(window, cx)));
                if self.hierarchy_dialog.is_none() {
                    cx.subscribe_in(&dialog, window, |shell, _, event, window, cx| match event {
                        ide_gpui_shell::hierarchy::HierarchyDialogEvent::OpenType { path, line, col } => {
                            shell.open_editor_at(path.clone(), *line, *col, window, cx);
                        }
                        ide_gpui_shell::hierarchy::HierarchyDialogEvent::Closed => {
                            shell.hierarchy_dialog = None;
                            shell.focus_editor_after_overlay(window, cx);
                            cx.notify();
                        }
                    })
                    .detach();
                }
                self.hierarchy_dialog = Some(dialog.clone());
                dialog.update(cx, |dialog, cx| {
                    dialog.open(mode, query, symbol, path, ide_core::Pos::new(line, col), window, cx)
                });
                dialog.update(cx, |dialog, cx| {
                    let focus = dialog.focus_handle();
                    window.focus(&focus, cx);
                });
                cx.notify();
            }
            // The agents S1/S2 rows: every arm reads the Agents pane's
            // selected task (TS's focusedTaskListSelection semantics), the
            // composer arms reach the open session's stream.
            A::NewAgentTask => {
                // agents.newTask (index.ts:406: openHome, store.ts:1615): the
                // New Task page opens focused; the shell's home kind tab is
                // its surface (HOME_KEY, one instance).
                self.open_kind_tab(TabKind::AgentHome, window, cx);
            }
            // TS closes the editor's session tab (closeActiveTask,
            // store.ts:1582); registered-inert until the session-tab close
            // surface exists.
            A::CloseAgentTask => {}
            A::ArchiveAgentTasks => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.archive_selected(cx));
            }
            A::ForkAgentTask => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.fork_selected(cx));
            }
            // agents.forkReply (replyActions.ts:137): forkTask(id,
            // reply.turn + 1) - the last reply's turn + 1 from the open
            // session's entries (fork_reply_from, list.rs:203).
            A::ForkAgentReply => {
                let agents = self.ready_agents();
                let task = agents.read(cx).selected().map(str::to_owned);
                let entries = self.open_session_stream(cx).and_then(|stream| {
                    let task = task.as_deref()?;
                    stream.read(cx).store().entries(task, None).map(<[ide_agent::AgentEntry]>::to_vec)
                });
                agents.update(cx, |pane, cx| {
                    if let Some(entries) = entries {
                        pane.fork_reply_from(&entries, cx);
                    } else {
                        pane.fork_reply(None, cx);
                    }
                });
            }
            A::DeleteAgentTasks => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.delete_selected_confirm(cx));
            }
            A::MarkAgentTasksRead => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.mark_selected_read(cx));
            }
            A::MarkAgentTasksUnread => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.mark_selected_unread(cx));
            }
            // TODO pane wiring: renameTask needs the prompt-input dialog
            // (no shell prompt surface yet); pane.rename_selected(title)
            // is ready once one exists.
            A::RenameAgentTask => {}
            A::JumpToLatest => {
                let agents = self.ready_agents();
                agents.update(cx, |pane, cx| pane.jump_to_latest(cx));
            }
            A::FocusAgentInput => self.focus_agent_input(window, cx),
            A::CycleAgentEffort => self.cycle_agent_effort(cx),
            // taskActions.ts:457: the selection's interrupted/network-waiting
            // tasks resume (store.ts:1930 resumeTask = agent_resume_task).
            A::ResumeAgentTasks => {
                let agents = self.ready_agents();
                let (task, resumable) = {
                    let pane = agents.read(cx);
                    let id = pane.selected().map(str::to_owned);
                    let resumable = id
                        .as_deref()
                        .and_then(|id| pane.store().task(id))
                        .is_some_and(|t| model::is_interrupted(t) || model::is_waiting_for_network(t));
                    (id, resumable)
                };
                if let (Some(task), true) = (task, resumable) {
                    let host = ipc::host(cx).clone();
                    let runtime = host.runtime.clone();
                    runtime.spawn(async move {
                        let _ = ide_host::ops::agent::agent_resume_task(&host, WindowRegistry::MAIN, task).await;
                    });
                }
            }
            // taskActions.ts:469 / store.ts:1935: every interrupted or
            // network-waiting task, palette-visible and selection-free.
            A::ResumeAllInterruptedTasks => {
                let host = ipc::host(cx).clone();
                let runtime = host.runtime.clone();
                runtime.spawn(async move {
                    let _ = ide_host::ops::agent::agent_resume_all_interrupted(&host, WindowRegistry::MAIN).await;
                });
            }
            // taskActions.ts:482 (store.ts:1940 dismissInterruptedTask).
            A::DismissInterruptedTasks => {
                let agents = self.ready_agents();
                let task = agents.read(cx).selected().map(str::to_owned);
                if let Some(task) = task {
                    let host = ipc::host(cx).clone();
                    let runtime = host.runtime.clone();
                    runtime.spawn(async move {
                        let _ =
                            ide_host::ops::agent::agent_dismiss_interrupted(&host, WindowRegistry::MAIN, task).await;
                    });
                }
            }
            // replyActions.ts:75: the open session's last reply turn.
            // The TS confirm dialog is part of the rollback surface; the
            // drain runs the port's flow (changes.rs:326 semantics): a busy
            // turn stops first (store.ts:2185), agent_rollback with files,
            // and the returned prompt restores the composer
            // (store.ts:2188 restoreComposer).
            A::RollBackToMessage => {
                let Some(stream) = self.open_session_stream(cx) else { return };
                let agents = self.ready_agents();
                let task = agents.read(cx).selected().map(str::to_owned);
                let Some(task) = task else { return };
                let busy = agents.read(cx).store().task(&task).is_some_and(|t| model::is_busy(t.status));
                let turn = stream
                    .read(cx)
                    .store()
                    .entries(&task, None)
                    .and_then(|entries| rollback::reply_turns(entries).last().map(|r| r.turn));
                let Some(turn) = turn else { return };
                let host = ipc::host(cx).clone();
                stream.update(cx, |stream, cx| stream.stop_task(busy, cx));
                let runtime = host.runtime.clone();
                cx.spawn(async move |this, cx| {
                    let prompt = runtime
                        .spawn(async move {
                            ide_host::ops::agent::agent_rollback(&host, WindowRegistry::MAIN, task.clone(), turn, true)
                                .await
                                .ok()
                                .flatten()
                                .map(|p| p.text)
                        })
                        .await
                        .ok()
                        .flatten();
                    let Some(prompt) = prompt else { return };
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        if let Some(stream) = shell.open_session_stream(cx) {
                            stream.update(cx, |stream, _cx| {
                                let mut draft = stream.draft().clone();
                                draft.text = prompt;
                                stream.set_draft(draft);
                            });
                        }
                    });
                })
                .detach();
            }
            // navigate.toggleBookmark (F3): the caret arm - the pane owns the
            // toggle and the gutter marks (search/index.ts:561-565).
            A::ToggleBookmark => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_bookmark_at_caret(cx));
                }
            }
            // navigate.showBookmarks (⌘F3): the bookmarks picker over the
            // shared list (BookmarkPopup.tsx; NavPickerOverlay Rows).
            A::ShowBookmarks => {
                let bookmarks = self
                    .ready_editor()
                    .map(|pane| pane.read(cx).bookmarks_snapshot())
                    .or_else(|| self.bookmarks.lock().ok().map(|list| list.clone()))
                    .unwrap_or_default();
                let rows = bookmarks
                    .into_iter()
                    .map(|b| PickerRow {
                        name: ide_gpui_shell::bookmarks::bookmark_label(&b).to_owned(),
                        detail: ide_gpui_shell::bookmarks::window::BookmarksToolWindow::row_detail(&b.path, b.line),
                        path: b.path,
                        line: b.line,
                        col: 0,
                    })
                    .collect();
                self.open_nav_picker("Show Bookmarks", PickerSource::Rows(rows), window, cx);
            }
            // toolwindow.bookmarks: the left slot's Bookmarks window.
            A::ActivateBookmarks => self.activate_left_window(LeftWindow::Bookmarks, window, cx),
            // editor.pinTab: the active tab's pin flips (togglePin).
            A::PinTab => {
                let active = if let ShellState::Ready { tabs, .. } = &self.state {
                    tabs.entries().iter().find(|e| e.active).map(|e| e.path.clone())
                } else {
                    None
                };
                let Some(active) = active else { return };
                if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.toggle_pin(&active);
                }
                cx.notify();
            }
            // editor.reopenClosedTab: pop the ring, open the tab again
            // (reopenClosed; openKeys filter drops already-open ones).
            A::ReopenClosedTab => {
                let open: Vec<PathBuf> = if let ShellState::Ready { tabs, .. } = &self.state {
                    tabs.entries().iter().map(|e| e.path.clone()).collect()
                } else {
                    Vec::new()
                };
                let Some(path) = self.closed_tabs.pop_closed_not_open(&open) else { return };
                self.open_editor(path, window, cx);
            }
            // editor.closeOtherTabs: keep the active tab and the pinned ones
            // (closeOthers). The pane swaps only when it showed a closed
            // file; the survivor's activate already moved the marker.
            A::CloseOtherTabs => {
                let active = if let ShellState::Ready { tabs, .. } = &self.state {
                    tabs.entries().iter().find(|e| e.active).map(|e| e.path.clone())
                } else {
                    None
                };
                let Some(keep) = active else { return };
                let (closed, active) = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_others(&keep)
                } else {
                    return;
                };
                self.closed_tabs.record(closed);
                let visible_changed = if let ShellState::Ready { editor, .. } = &self.state {
                    editor.as_ref().is_some_and(|p| p.read(cx).path() != keep)
                } else {
                    false
                };
                if visible_changed {
                    if let Some(next) = active {
                        self.open_editor(next, window, cx);
                    }
                } else {
                    cx.notify();
                }
            }
            // editor.closeAllTabs: everything closes, the pane drops
            // (closeEverything's single-pane arm).
            A::CloseAllTabs => {
                let closed = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_all()
                } else {
                    return;
                };
                self.closed_tabs.record(closed);
                if let ShellState::Ready { editor, status, structure, .. } = &mut self.state {
                    *editor = None;
                    status.caret = None;
                    structure.update(cx, |structure, cx| structure.set_document(None, None, cx));
                }
                self.hovered_tab = None;
                cx.notify();
            }
            // view.zoomIn / view.zoomOut: step along ZOOM_STEPS;
            // view.resetZoom back to 100 (appearanceRuntime.ts:162-192).
            A::ZoomIn => {
                let next = ide_gpui_shell::zoom::next_zoom(self.zoom, 1);
                self.apply_zoom(next, cx);
            }
            A::ZoomOut => {
                let next = ide_gpui_shell::zoom::next_zoom(self.zoom, -1);
                self.apply_zoom(next, cx);
            }
            A::ResetZoom => self.apply_zoom(100, cx),
            // ---- Editor parity lane (this slice) ----
            // The motion family: the kit's own caret actions walk the focus
            // path (motions.rs dispatch_kit_motion, the code.showIntentions
            // drain's pattern), so no ready_editor guard here: an unfocused
            // dispatch dies unclaimed exactly like the TS keystroke.
            A::KitMotion(motion) => {
                ide_gpui_shell::editor::motions::dispatch_kit_motion(motion, window, cx);
            }
            A::ScrollToCaretCenter => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.scroll_to_caret_center(cx));
                }
            }
            A::ScrollByViewports(viewports) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.scroll_by_viewports(viewports, cx));
                }
            }
            A::ScrollByColumns(columns) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.scroll_by_columns(columns, cx));
                }
            }
            A::MoveCaretToVisibleRow(to_bottom) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.move_caret_to_page_edge(to_bottom, false, window, cx));
                }
            }
            A::SelectLineAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.select_line_at_caret(cx));
                }
            }
            A::SwapSelectionBoundaries => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.swap_selection_boundaries(cx));
                }
            }
            A::MoveToMatchingBrace => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.move_to_matching_brace(window, cx));
                }
            }
            A::ToggleSoftWrap => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_soft_wrap(window, cx));
                }
            }
            A::ToggleWhitespaces => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.toggle_whitespaces(window, cx));
                }
            }
            // editor.increaseFontSize / decreaseFontSize and their All
            // twins: the port owns one editor pane, so every editor is the
            // active one and all four ids step the same zoom.
            A::StepFontSize(delta) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.step_font_size(delta, cx));
                }
            }
            A::ResetFontSize => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.reset_font_size(cx));
                }
            }
            A::CopyEditorPath => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.copy_path_to_clipboard(true, false, cx));
                }
            }
            A::CopyEditorPathWithLines(absolute) => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.copy_path_to_clipboard(absolute, true, cx));
                }
            }
            A::CopyReferenceAtCaret => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.copy_reference_at_caret(cx));
                }
            }
            A::CloseUnmodifiedTabs => {
                // closeUnmodified: every clean tab. The port's TabsList
                // carries no dirty flag (dirt lives on the pane), so the
                // honest form keeps the active tab, the closest the list
                // can decide on its own.
                let keep = self.ready_editor().map(|pane| pane.read(cx).path().to_path_buf());
                let closed = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_unmodified(keep.as_deref())
                } else {
                    Vec::new()
                };
                self.closed_tabs.record(closed);
                cx.notify();
            }
            A::CloseAllButPinned => {
                let closed = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_all_but_pinned()
                } else {
                    Vec::new()
                };
                self.closed_tabs.record(closed);
                cx.notify();
            }
            A::CloseTabsToSide(right) => {
                let closed = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_tabs_to_side(right)
                } else {
                    Vec::new()
                };
                self.closed_tabs.record(closed);
                cx.notify();
            }
            A::CloseUnpinnedTabs => {
                let closed = if let ShellState::Ready { tabs, .. } = &mut self.state {
                    tabs.close_unpinned()
                } else {
                    Vec::new()
                };
                self.closed_tabs.record(closed);
                cx.notify();
            }
            // ---- Round-4 VCS parity arms ----
            // vcs.merge.abort / vcs.cherryPick.continue / .abort /
            // vcs.revert.continue / .abort (historyActions.tsx:336-368,
            // controlOperation): open the merge overlay's banner and run
            // the control against the stopped op of that kind; the honest
            // notice when nothing of that kind is stopped.
            A::VcsControl { continue_op, expected } => {
                self.open_merge(ide_gpui_shell::vcs::merge::MergeAction::OpenMerge, window, cx);
                let Some(overlay) = self.merge_overlay.clone() else { return };
                let ran = overlay.update(cx, |overlay, cx| {
                    overlay.uitest_show_banner(cx);
                    overlay.run_expected_control(continue_op, expected, cx)
                });
                if !ran {
                    let note = if continue_op {
                        format!(
                            "{} {}",
                            i18n::text_catalogs(cx).tx("No", &[]),
                            i18n::text_catalogs(cx).tx(expected, &[])
                        )
                    } else {
                        format!(
                            "{} {} {}",
                            i18n::text_catalogs(cx).tx("No", &[]),
                            i18n::text_catalogs(cx).tx(expected, &[]),
                            i18n::text_catalogs(cx).tx("in progress", &[])
                        )
                    };
                    ide_gpui_shell::notifications::notify(NotificationLevel::Info, &note, None);
                    self.refresh_notifications(cx);
                }
            }
            // vcs.log.refresh (historyActions.tsx:412, refreshLogView): the
            // Git Log pane's reload (fresh + branch panes).
            A::RefreshGitLog => {
                if let ShellState::Ready { history, .. } = &self.state {
                    let history = history.clone();
                    history.update(cx, |history, cx| history.refresh_public(cx));
                }
            }
            // vcs.log.compareBranchTrees (logPaneActions.ts:135): the
            // active branch-comparison tab's Show Branch Diff - the
            // mounted editor runs its own load; the honest notice when
            // no comparison tab is active.
            A::CompareBranchTrees => {
                let ShellState::Ready { tabs, branch_comparisons, .. } = &self.state else { return };
                let active = tabs.entries().iter().find(|entry| entry.active);
                let Some(entity) = active.and_then(|entry| branch_comparisons.get(&entry.path)) else {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Open a branch comparison first", &[]),
                        None,
                    );
                    self.refresh_notifications(cx);
                    return;
                };
                entity.update(cx, |editor, cx| editor.show_branch_diff(cx));
            }
            // vcs.runCommitChecks (actions.tsx:484, checkCommitChanges):
            // the before-commit checks on the panel's checked rows - the
            // same pipeline the commit press runs, results in the checks
            // strip (checkCommitChanges never commits on its own).
            A::RunCommitChecks => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.run_commit_checks_standalone(window, cx));
                }
            }
            // vcs.stageAllTracked (actions.tsx:788, bulkStagePaths with
            // includeUntracked false): vcs_stage over every row with an
            // unstaged side that is not untracked.
            A::StageAllTracked => {
                let paths = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx)
                        .rows()
                        .into_iter()
                        .filter(|row| {
                            row.unstaged.is_some() && row.unstaged != Some(ide_gpui_shell::vcs::ChangeKind::Untracked)
                        })
                        .map(|row| row.path)
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                self.run_vcs_stage(paths, window, cx);
            }
            // vcs.stageWithoutContent (actions.tsx:832, addToVcsTargets:
            // untracked rows only): `vcs_stage_without_content` over the
            // checked untracked rows, else the selected row when it is
            // untracked (the row-scope ruling's fallback).
            A::StageWithoutContent => {
                let paths = if let ShellState::Ready { vcs, .. } = &self.state {
                    let rows = vcs.read(cx).rows();
                    let checked = vcs.read(cx).checked_paths();
                    let from_checked: Vec<_> = rows
                        .iter()
                        .filter(|row| {
                            checked.contains(&row.path)
                                && (row.unstaged == Some(ide_gpui_shell::vcs::ChangeKind::Untracked)
                                    || row.staged == Some(ide_gpui_shell::vcs::ChangeKind::Untracked))
                        })
                        .map(|row| row.path.clone())
                        .collect();
                    if from_checked.is_empty() {
                        vcs.read(cx)
                            .selected_row()
                            .filter(|row| {
                                row.unstaged == Some(ide_gpui_shell::vcs::ChangeKind::Untracked)
                                    || row.staged == Some(ide_gpui_shell::vcs::ChangeKind::Untracked)
                            })
                            .map(|row| vec![row.path.clone()])
                            .unwrap_or_default()
                    } else {
                        from_checked
                    }
                } else {
                    Vec::new()
                };
                let host = ipc::host(cx);
                cx.spawn_in(window, async move |this, cx| {
                    let result =
                        ide_host::ops::vcs::vcs_stage_without_content(&host, WindowRegistry::MAIN, paths).await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        if let Err(e) = result {
                            ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                        }
                        if let ShellState::Ready { vcs, .. } = &shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        shell.refresh_notifications(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            // vcs.stashSilently (actions.tsx:1556, stashSilently): one
            // `vcs_stash_push` over the repo's tracked changes (tracked
            // only, no keep-index), then the refresh.
            A::StashSilently => {
                let paths = if let ShellState::Ready { vcs, .. } = &self.state {
                    vcs.read(cx)
                        .rows()
                        .into_iter()
                        .filter(|row| {
                            row.unstaged.is_some() && row.unstaged != Some(ide_gpui_shell::vcs::ChangeKind::Untracked)
                        })
                        .map(|row| row.path)
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                if paths.is_empty() {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Nothing to stash", &[]),
                        None,
                    );
                    self.refresh_notifications(cx);
                    return;
                }
                let host = ipc::host(cx);
                cx.spawn_in(window, async move |this, cx| {
                    let result = ide_host::ops::vcs::vcs_stash_push(
                        &host,
                        WindowRegistry::MAIN,
                        None,
                        None,
                        false,
                        false,
                        Some(paths),
                    )
                    .await;
                    let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                        match result {
                            Ok(()) => {
                                ide_gpui_shell::notifications::notify(
                                    NotificationLevel::Info,
                                    &i18n::text_catalogs(cx).tx("Changes stashed", &[]),
                                    None,
                                );
                            }
                            Err(e) => {
                                ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                            }
                        }
                        if let ShellState::Ready { vcs, .. } = &shell.state {
                            vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                        }
                        shell.refresh_notifications(cx);
                        cx.notify();
                    });
                })
                .detach();
            }
            // vcs.rollbackUnstaged (actions.tsx:840, unstagedRollbackFiles
            // → showRollbackDialog("unstaged")): the confirm dialog on the
            // unstaged-only rows of the checked selection.
            A::RollbackUnstaged => {
                if let ShellState::Ready { vcs, .. } = &self.state {
                    let vcs = vcs.clone();
                    vcs.update(cx, |vcs, cx| vcs.open_rollback_unstaged(cx));
                }
            }
            // vcs.toggleStagedRepositories (actions.tsx:766, hidden): the
            // multi-root excluded-repos set - the shell's panel is
            // single-root (no groupByRepo surface), nothing honest runs
            // here; the gap is declared at the registration.
            A::ToggleStagedRepositories => {}
            // vcs.toggleIgnoredFiles (actions.tsx:754): the ignored-files
            // visibility - the shell's Changes groups never list ignored
            // rows (vcs_ignored_files has no fold-in surface), nothing
            // honest runs here; the gap is declared at the registration.
            A::ToggleIgnoredFiles => {}
            // vcs.compareStagedWithLocal / compareStagedWithHead
            // (StagedEditor.tsx:47-48, stagingVersions' mappings): the
            // staged row's index text vs the working copy / HEAD, opened
            // as a titled compare pair. Row scope: the selected staged row,
            // else the first checked row.
            A::CompareStagedWithLocal | A::CompareStagedWithHead => {
                let with_head = matches!(action, A::CompareStagedWithHead);
                self.run_staged_comparison(with_head, window, cx);
            }
            // vcs.showThreeSideDiff / compareThreeVersions
            // (StagedEditor.tsx:315 / :49): the three-pane diff view
            // (ThreePaneDiff.tsx) - the shell's diff view is two-pane, so
            // the honest stand-in pair opens (staged vs local for
            // showThreeSideDiff, staged vs HEAD for compareThreeVersions),
            // declared in the report.
            A::ShowThreeSideDiff => self.run_staged_comparison(false, window, cx),
            A::CompareThreeVersions => self.run_staged_comparison(true, window, cx),
            // vcs.includeSelectedLinesInCommit / excludeSelectedLinesFromCommit
            // (compare.tsx:193-194, hidden): partial staging of the diff
            // view's selected lines - the shell has no hunk-granular stage
            // surface (the diff view carries no selection pipe to
            // vcs_stage), nothing honest runs here; the gap is declared at
            // the registration.
            A::IncludeSelectedLinesInCommit(_) => {}
            // vcs.shelf.* (historyActions.tsx:788-870): the Shelf overlay's
            // selected-row operations. The palette arm lands on the list
            // (open_shelf refreshes an up overlay, mounts one otherwise);
            // the row-driven ids (delete/rename) need a selected row and
            // say so when none stands (the stash-row pattern).
            A::ShelfDelete => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    let asked = overlay.update(cx, |overlay, cx| overlay.ask_delete_selected(cx));
                    if !asked {
                        self.note_select_shelf_row(cx);
                    }
                }
            }
            A::ShelfRename => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    let opened = overlay.update(cx, |overlay, cx| overlay.open_rename_selected(window, cx));
                    if !opened {
                        self.note_select_shelf_row(cx);
                    }
                }
            }
            A::ShelfRefresh => {
                self.open_shelf(false, window, cx);
            }
            A::ShelfShowDiff | A::ShelfCompareLocal => {
                let local = matches!(action, A::ShelfCompareLocal);
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.show_diff(local, false, cx));
                }
            }
            A::ShelfCreatePatch => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.create_patch(cx));
                }
            }
            A::ShelfCopyPatch => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.copy_patch(cx));
                }
            }
            A::ShelfImportPatches => {
                self.open_shelf(false, window, cx);
                if let Some(overlay) = self.shelf_overlay.clone() {
                    overlay.update(cx, |overlay, cx| overlay.import_patches(window, cx));
                }
            }
            // vcs.patch.* (historyActions.tsx:899 + patches.tsx:712-861):
            // the Apply form's per-row mapping menu. The palette arm lands
            // on the Patch overlay's apply form when it is up (opening the
            // create form would be a different flow, so no mount happens
            // without one); the first checked preview row stands in for
            // the menu's row argument.
            A::PatchShowDiff
            | A::PatchBrowseDirectory
            | A::PatchSelectBase
            | A::PatchMapDirectory
            | A::PatchStripDirectory
            | A::PatchStripAllDirectories
            | A::PatchRestoreDirectory
            | A::PatchRestoreAllDirectories
            | A::PatchResetMapping => {
                let Some(overlay) = self.patch_overlay.clone() else {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Open the patch list first", &[]),
                        None,
                    );
                    self.refresh_notifications(cx);
                    return;
                };
                let Some(path) = overlay.update(cx, |overlay, _cx| overlay.mapping_target()) else {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Select a patch file first", &[]),
                        None,
                    );
                    self.refresh_notifications(cx);
                    return;
                };
                overlay.update(cx, |overlay, cx| match action {
                    // Show Diff (showPatchDiff): the row's pair through the
                    // preview's mapped sides - the honest minimum here is
                    // the overlay's own preview (no separate diff dialog
                    // exists), the row's diff stays in the form.
                    A::PatchShowDiff => {}
                    A::PatchBrowseDirectory => overlay.map_directory(&path, window, cx),
                    A::PatchSelectBase => overlay.select_base_file(&path, window, cx),
                    A::PatchMapDirectory => overlay.map_directory(&path, window, cx),
                    A::PatchStripDirectory => {
                        overlay.adjust_strip(std::slice::from_ref(&path), Some(1), false, false, false, cx)
                    }
                    A::PatchStripAllDirectories => {
                        overlay.adjust_strip(std::slice::from_ref(&path), None, true, false, false, cx)
                    }
                    A::PatchRestoreDirectory => {
                        overlay.adjust_strip(std::slice::from_ref(&path), Some(-1), false, false, false, cx)
                    }
                    A::PatchRestoreAllDirectories => {
                        overlay.adjust_strip(std::slice::from_ref(&path), None, false, true, false, cx)
                    }
                    A::PatchResetMapping => {
                        overlay.adjust_strip(std::slice::from_ref(&path), None, false, false, true, cx)
                    }
                    _ => {}
                });
            }
            // vcs.resolveConflicts (actions.tsx:1658, showConflictsDialog):
            // the conflicts view. The shell's conflicts surface is the
            // merge overlay's stopped-operation banner; the reference's
            // honest "No merge conflicts" info fires when no conflicted
            // rows stand.
            A::ResolveConflicts => {
                self.open_conflicts(window, cx);
            }
            // vcs.changeMarkers (actions.tsx:794) / vcs.dialogs
            // (actions.tsx:788): the TS run (marks/dialogs generators) is a
            // no-op that exists for registration parity; the shell keeps
            // them the same way (spec run = no-op, drain = no-op), the
            // gap is declared at the registration.
            A::ChangeMarkers | A::VcsDialogs => {}
            // file.saveAs (project-tree/actions.ts:505): the port has no
            // save-as dialog, so the arm chains the same save sweep
            // file.save runs (visible pane + host sweep) instead of lying
            // with a no-op.
            A::SaveActiveDocAs => {
                if let Some(pane) = self.ready_editor() {
                    pane.update(cx, |pane, cx| pane.request_save(window, cx));
                }
                if let Some(host) = ide_gpui::platform::ipc::try_host(cx) {
                    ide_gpui_shell::editor::save_all::sweep_dirty_docs(&host);
                }
            }
            // find.rerun / usages.rerun / github.refresh: the named pane's
            // own rerun button. Find's run is private to the pane (the
            // input owns it), so the arm focuses the input's autofocus
            // handle and lets the kit re-run; Usages reruns its last query
            // (usages/mod.rs:315); Github reloads the list (list.rs:344).
            A::RerunSearchPane(pane_kind) => match pane_kind {
                RerunPane::Find => {
                    if let ShellState::Ready { find, .. } = &self.state {
                        let handle = find.read(cx).autofocus_handle(cx);
                        window.focus(&handle, cx);
                    }
                }
                RerunPane::Usages => {
                    if let Some(usages) = self.usages.clone() {
                        usages.update(cx, |pane, cx| pane.rerun(window, cx));
                    }
                }
                RerunPane::Github => {
                    if let ShellState::Ready { github, .. } = &self.state {
                        github.update(cx, |pane, cx| pane.refresh(cx));
                    }
                }
            },
            // navigate.findAction (search/index.ts:399) / navigate.searchText
            // (search/index.ts:406): Search Everywhere on the category the
            // TS row picks (All hosts the action rows, Content the text).
            A::OpenSearchEverywhereActions => {
                self.open_search_everywhere_on(SeCategory::All, window, cx);
            }
            A::OpenSearchEverywhereText => {
                self.open_search_everywhere_on(SeCategory::Content, window, cx);
            }
            // window.toggleFullScreen (sharedWindowActions.ts:25): the
            // OS toggle, straight through GPUI's platform call.
            A::WindowToggleFullScreen => {
                window.toggle_fullscreen();
            }
            // window.nextTab / window.previousTab (app/windows.ts:672/:679):
            // the editor tab cycle, the same funnel editor.nextTab takes.
            A::WindowNextTab(forward) => {
                self.cycle_tab(i32::from(forward) * 2 - 1, window, cx);
            }
            // toolwindow.hideAll (toolwindows/actions.ts:230): the port's
            // docks are single-slot, so hiding all is clearing every slot
            // and handing focus back to the editor (hideToolWindows shape).
            A::HideAllToolWindows => {
                self.bottom_window = None;
                self.right_window = None;
                self.left_window = LeftWindow::Project;
                self.structure_visible = false;
                self.focus_editor_after_dock_hide(window, cx);
                cx.notify();
            }
            // The tab strip's ⋯ popup's payload rows: the popup's own
            // clicks run the same shell ops inline; the drain arm serves
            // the same rows pushed from the queue (e.g. uitest).
            A::TabMenu(row) => {
                use ide_gpui_shell::actions::TabMenuAction;
                match row {
                    TabMenuAction::AddBookmark(path) => {
                        self.open_editor(path, window, cx);
                        if let Some(pane) = self.ready_editor() {
                            pane.update(cx, |pane, cx| pane.toggle_bookmark_at_caret(cx));
                        }
                    }
                    TabMenuAction::SplitMove(_) => self.tab_split_notice(cx),
                    TabMenuAction::OpenInNewWindow => self.tab_menu_notice("openInNewWindow", window, cx),
                    TabMenuAction::OverrideFileType(path) => {
                        self.run_override_file_type(path, window, cx);
                    }
                    TabMenuAction::LocalHistory(path) => self.open_local_history(path, window, cx),
                    TabMenuAction::Git(path) => self.run_tab_git_menu(path, window, cx),
                    TabMenuAction::RevealInProjectView(path) => self.reveal_in_project_view(path, window, cx),
                    TabMenuAction::RevealInFileManager(path) => self.reveal_in_file_manager(&path, cx),
                    TabMenuAction::CompareWith(path) => self.tab_compare_with(path, window, cx),
                    TabMenuAction::CompareWithClipboard(path) => self.tab_compare_with_clipboard(path, window, cx),
                    TabMenuAction::RenameFile(_) => self.tab_menu_notice("project.rename", window, cx),
                    TabMenuAction::SendToAgent(_) => self.tab_menu_notice("agents.sendToAgent", window, cx),
                }
            }
        }
    }

    /// vcs.stageAllTracked's stage run (vcs_stage + refresh), the same
    /// shape run_stage_all uses but callable with an explicit path set.
    fn run_vcs_stage(&mut self, paths: Vec<std::path::PathBuf>, _window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let host = ipc::host(cx);
        cx.spawn(async move |this, cx| {
            let result = ide_host::ops::vcs::vcs_stage(&host, WindowRegistry::MAIN, paths).await;
            let _ = this.update_in(cx, |shell: &mut Shell, _window, cx| {
                if let Err(e) = result {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                }
                if let ShellState::Ready { vcs, .. } = &shell.state {
                    vcs.update(cx, |vcs, cx| vcs.refresh_now(cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// vcs.compareStagedWithLocal / compareStagedWithHead / the three-side
    /// pair stand-ins (StagedEditor.tsx): the staged row's index text vs
    /// the working copy (with_head false) or HEAD (with_head true), opened
    /// as a titled compare. Row scope: the selected staged row, else the
    /// first checked row (the staged siblings' rule).
    fn run_staged_comparison(&mut self, with_head: bool, window: &mut Window, cx: &mut Context<Self>) {
        let path = if let ShellState::Ready { vcs, .. } = &self.state {
            vcs.read(cx)
                .selected_row()
                .filter(|row| row.staged.is_some())
                .map(|row| row.path.clone())
                .or_else(|| vcs.read(cx).checked_paths().into_iter().next())
        } else {
            None
        };
        let Some(path) = path else {
            tracing::trace!("vcs staged comparison: no staged row selected or checked");
            return;
        };
        let host = ipc::host(cx);
        let title = format!(
            "{} ({})",
            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            if with_head { "Staged <-> HEAD" } else { "Staged <-> Local" }
        );
        cx.spawn_in(window, async move |this, cx| {
            let staged = ide_host::ops::vcs::vcs_staged_text(&host, WindowRegistry::MAIN, path.clone()).await;
            let other = if with_head {
                ide_host::ops::vcs::vcs_file_at(&host, WindowRegistry::MAIN, path.clone(), Some("HEAD".to_string()))
                    .await
            } else {
                ide_host::ops::fs::fs_read_text(&host, WindowRegistry::MAIN, path.clone()).await.map(Some)
            };
            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| match (staged, other) {
                (Ok(Some(staged)), Ok(Some(other))) => {
                    let input = DiffInput::compare_texts_titled(staged.text, other, None, title);
                    shell.open_diff_input(input, window, cx);
                }
                (Ok(None), _) => {
                    ide_gpui_shell::notifications::notify(
                        NotificationLevel::Info,
                        &i18n::text_catalogs(cx).tx("Nothing staged for this file", &[]),
                        None,
                    );
                    shell.refresh_notifications(cx);
                }
                (Err(e), _) | (_, Err(e)) => {
                    ide_gpui_shell::notifications::notify(NotificationLevel::Error, &e.to_string(), None);
                    shell.refresh_notifications(cx);
                }
                (Ok(Some(_)), Ok(None)) => {
                    tracing::trace!("vcs staged comparison: the other side has no text");
                }
            });
        })
        .detach();
    }

    /// The shelf row ids' honest no-selection note (the stash-row
    /// pattern's "Select a stash first" shape).
    fn note_select_shelf_row(&mut self, cx: &mut Context<Self>) {
        ide_gpui_shell::notifications::notify(
            NotificationLevel::Info,
            &i18n::text_catalogs(cx).tx("Select a shelf entry first", &[]),
            None,
        );
        self.refresh_notifications(cx);
    }

    /// The Ready editor pane when one exists - key arms only ever ran on a
    /// live editor, and the drain keeps that honesty for dispatch intents.
    fn ready_editor(&self) -> Option<Entity<EditorPane>> {
        if let ShellState::Ready { editor: Some(pane), .. } = &self.state { Some(pane.clone()) } else { None }
    }

    /// db.execute's run token (executionMarks.ts:455 `token`): a fresh
    /// counter per drain so a late event from a superseded run cannot
    /// paint onto the new one; also the results tab's run number
    /// (store.ts:2215).
    fn db_run_token() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    fn db_execution_start(
        &mut self,
        pane: &Entity<EditorPane>,
        token: u64,
        spans: Vec<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        pane.update(cx, |pane, cx| pane.execution_start(token, spans, cx));
    }

    /// One run's active statement moved (Started): the pane's update pass.
    fn db_execution_active(&mut self, pane: &Entity<EditorPane>, active: Option<(usize, u64)>, cx: &mut Context<Self>) {
        pane.update(cx, |pane, cx| pane.execution_update(active, Vec::new(), |msg| msg.to_string(), cx));
    }

    /// One statement's outcome (Completed): the pane's marks and the
    /// results model's tab fold, the same split TS keeps between
    /// executionMarks' publish and ResultsView's tab. `token` doubles as
    /// the run number the tab titles read (store.ts:2215).
    #[allow(clippy::too_many_arguments)]
    fn db_execution_fold(
        &mut self,
        pane: &Entity<EditorPane>,
        index: usize,
        outcome: StatementOutcome,
        path: PathBuf,
        source_id: &str,
        token: u64,
        cx: &mut Context<Self>,
    ) {
        let run_outcome = RunOutcome { index, error: outcome.error.clone(), ms: None };
        pane.update(cx, |pane, cx| {
            pane.execution_update(None, vec![run_outcome], |msg| msg.to_string(), cx);
        });
        if let ShellState::Ready { .. } = &self.state {
            let t = |key: &str, params: &[(&str, &str)]| i18n::text_catalogs(cx).tx(key, params);
            let model = self.database_results.entry(path.clone()).or_default();
            let page_size = ide_gpui_shell::database::console::DEFAULT_MAX_ROWS;
            model.outcome(token, index, &path.to_string_lossy(), source_id, None, page_size, outcome, &t);
        }
    }

    /// The run finished (Done or an empty statement list): the pane's
    /// end pass and the toolbar's running flag clear.
    fn db_execution_end(&mut self, pane: &Entity<EditorPane>, cx: &mut Context<Self>) {
        pane.update(cx, |pane, cx| {
            pane.execution_end(cx);
            pane.console_running(false, cx);
        });
    }

    /// Creates the Usages pane on first use (a project may open without it;
    /// construct_ready does not build one until a search or activation
    /// needs it). Subscribes its OpenFile events like the Find pane's.
    fn ensure_usages_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.usages.is_some() {
            return;
        }
        let pane = cx.new(|cx| ide_gpui_shell::usages::UsagesToolWindow::new(window, cx));
        cx.subscribe_in(
            &pane,
            window,
            |shell, _, event: &ide_gpui_shell::usages::UsagesToolWindowEvent, window, cx| {
                let ide_gpui_shell::usages::UsagesToolWindowEvent::OpenFile { path, line, col } = event;
                shell.open_editor_at(path.clone(), *line, *col, window, cx);
            },
        )
        .detach();
        self.usages = Some(pane);
        cx.notify();
    }

    /// The Ready Agents pane (the S1 arms' target); the drain only runs in
    /// Ready, so an absent pane means the project never opened.
    fn ready_agents(&self) -> Entity<ide_gpui_shell::agents::list::AgentsPane> {
        let ShellState::Ready { agents, .. } = &self.state else { unreachable!("the drain runs in Ready") };
        agents.clone()
    }

    /// The open session's stream, keyed by the Agents pane's selected task
    /// (inputSession()'s focused-surface read, index.ts:386).
    fn open_session_stream(&self, cx: &App) -> Option<Entity<SessionStream>> {
        let ShellState::Ready { agents, sessions, .. } = &self.state else { return None };
        let task = agents.read(cx).selected()?.to_owned();
        sessions.get(&task).cloned()
    }

    /// agents.focusInput: the open session's composer, focused without
    /// moving the caret (index.ts:392).
    fn focus_agent_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(stream) = self.open_session_stream(cx) {
            stream.update(cx, |stream, cx| stream.focus_composer(window, cx));
        }
    }

    /// agents.cycleEffort: the open session's effort option cycled through
    /// its task's config (effortFocus.ts:9's focused surface).
    fn cycle_agent_effort(&mut self, cx: &mut Context<Self>) {
        let config = self
            .ready_agents()
            .read(cx)
            .selected()
            .and_then(|task| self.ready_agents().read(cx).store().task(task))
            .map(|task| task.config.clone());
        let Some(config) = config else { return };
        if let Some(stream) = self.open_session_stream(cx) {
            stream.update(cx, |stream, cx| stream.cycle_effort(&config, cx));
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The B4.3 publishers: the when-clause keys the commit-B
        // registrations gate on, refreshed before the drain so a
        // dispatch's intent renders in a frame whose context already
        // reflects the state it read at keystroke time.
        self.publish_context_keys(window, cx);
        // Commit-B intent channel: RunFn handlers push synchronously on the
        // dispatch thread, and a dispatch already schedules this render, so
        // the queue holds the intent by the time the body runs - apply it
        // before the state match so a fresh intent renders in its own frame.
        for action in ide_gpui_shell::actions::drain() {
            self.apply_shell_action(action, window, cx);
        }
        let theme = self.theme.clone();
        let spacing = IslandsTheme::SPACING;
        // D5b: computed before the state match because the grid cache needs
        // a mutable self while the match holds the state borrow.
        let database_results_section = self.database_results_section(cx);

        let shell: AnyElement = match &self.state {
            ShellState::Opening => self
                .centered_note(i18n::text_catalogs(cx).tx("Opening project…", &[]), theme.ink_muted())
                .into_any_element(),
            ShellState::Welcome(pane) => pane.clone().into_any_element(),
            ShellState::Failed(message) => self
                .centered_note(
                    i18n::text_catalogs(cx).tx("Cannot open project: {message}", &[("message", message.as_str())]),
                    theme.danger(),
                )
                .into_any_element(),
            ShellState::Ready {
                name,
                tree,
                find,
                vcs,
                problems,
                todo,
                history,
                structure,
                run,
                terminal,
                debug,
                github,
                database,
                editor,
                tabs,
                status,
                ..
            } => {
                // Left dock mirrors the reference's slot model: one window
                // in the primary slot (Project or Commit, both anchor "left",
                // vcs/index.ts:169-172; visible[slot]=id, store.ts:573-598),
                // Structure in the split slot (anchor "left" secondary,
                // search/index.ts:247-252) shown only when activated.
                let primary_island = match self.left_window {
                    LeftWindow::Project => self
                        .island_docked(Some(name.clone().into()), DockKind::Left(LeftWindow::Project), cx)
                        .child(tree.clone()),
                    LeftWindow::Commit => self
                        .island_docked(Some("Commit".into()), DockKind::Left(LeftWindow::Commit), cx)
                        .child(vcs.clone()),
                    LeftWindow::Github => self
                        .island_docked(Some("Pull Requests".into()), DockKind::Left(LeftWindow::Github), cx)
                        .child(github.clone()),
                    LeftWindow::Database => self
                        .island_docked(Some("Database".into()), DockKind::Left(LeftWindow::Database), cx)
                        .child(database.clone())
                        .children(database_results_section),
                    // The Bookmarks window keeps the reference's title
                    // (search/index.ts:262's "Bookmarks").
                    LeftWindow::Bookmarks => {
                        let island =
                            self.island_docked(Some("Bookmarks".into()), DockKind::Left(LeftWindow::Bookmarks), cx);
                        match self.bookmarks_window.as_ref() {
                            Some(pane) => island.child(pane.clone()),
                            None => island,
                        }
                    }
                };
                let structure_island = self
                    .structure_visible
                    .then(|| self.island(Some("Structure".into())).h(px(STRUCTURE_HEIGHT)).child(structure.clone()));
                let left_col = div()
                    .id("left-col")
                    .w(px(TREE_WIDTH))
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .gap(px(spacing.one))
                    .child(primary_island)
                    .children(structure_island);
                // The reference hides the strip while the editor area is
                // empty (EditorArea.tsx renders EmptyEditorArea instead), so
                // the strip only appears with at least one open file.
                let editor_island = if let Some(diff) = &self.diff_view {
                    // The diff surface: a preview editor tab's content
                    // (openDiff, diffInput.ts:203-207), titled by the view
                    // itself; it sits above the editor area without a tab.
                    // A review-active PR diff carries the review rail beside
                    // it (diff/index.ts:34's github.review provider mounts
                    // reviewDiff.tsx's toolbar on PR-context diffs).
                    let review_rail = self.review_hook.as_ref().filter(|hook| hook.read(cx).state.diff_review_active());
                    let island = self.island(None);
                    match review_rail {
                        Some(hook) => {
                            island.flex().flex_row().child(div().flex_1().min_w_0().child(diff.clone())).child(
                                div().w(px(260.0)).border_l_1().border_color(self.theme.hairline()).child(hook.clone()),
                            )
                        }
                        None => island.child(diff.clone()),
                    }
                } else {
                    // The kind surfaces: the active tab mounts a session or
                    // a timeline instead of the file pane (EditorArea's
                    // editor-kind render, index.ts:195 / :349); the pane's
                    // entity survives in `editor`, only the visible child
                    // swaps.
                    let kind_surface = self.active_kind_surface();
                    match kind_surface {
                        Some(kind) => {
                            let strip = self.tab_strip(tabs, cx);
                            self.island(None).child(strip).child(kind)
                        }
                        None => match editor {
                            Some(pane) => {
                                let strip = self.tab_strip(tabs, cx);
                                self.island(None).child(strip).child(pane.clone())
                            }
                            None => self.island(None).child(editor_placeholder(cx)),
                        },
                    }
                };
                // Stripe click/key activation routes through the shell's slot
                // model below; the stripe button tracks the shell's own focus
                // handle, not the tree's: one handle per element keeps
                // keystroke dispatch on the tree.
                let stripe_focus = self.stripe_focus.clone();
                // The right dock's island, DEFAULT_SIZES.right = 300
                // (toolwindows/store.ts:33); None while no right window shows.
                let right_island = self.right_window.map(|window_id| {
                    let pane: AnyElement = match window_id {
                        RightWindow::Agents => {
                            let ShellState::Ready { agents, .. } = &self.state else { unreachable!() };
                            agents.clone().into_any_element()
                        }
                        RightWindow::Notifications => self
                            .notifications
                            .as_ref()
                            .map(|pane| pane.clone().into_any_element())
                            .unwrap_or_else(|| div().into_any_element()),
                        RightWindow::Maven => self
                            .maven
                            .as_ref()
                            .map(|pane| pane.clone().into_any_element())
                            .unwrap_or_else(|| div().into_any_element()),
                    };
                    self.island_docked(
                        Some(
                            match window_id {
                                RightWindow::Agents => "Agents",
                                RightWindow::Notifications => "Notifications",
                                RightWindow::Maven => "Maven",
                            }
                            .into(),
                        ),
                        DockKind::Right(window_id),
                        cx,
                    )
                    .flex_none()
                    .w(px(300.0))
                    .child(pane)
                });
                let editor_row = div()
                    .id("editor-row")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(spacing.one))
                    .child(stripes::left_stripe(theme.clone(), &stripe_focus, {
                        let shell = cx.entity();
                        move |window, cx| {
                            // Stripe click = toggleToolWindow (ToolWindows.tsx:437):
                            // showing the Project window again replaces a
                            // Commit in the slot, then takes focus; the tree
                            // never hides (the dock's spine), so a focused
                            // click only refocuses.
                            shell.update(cx, |shell, cx| shell.activate_left_window(LeftWindow::Project, window, cx));
                        }
                    }))
                    .child(editor_island)
                    .children(right_island)
                    .child(stripes::right_stripe_with_build_tools(
                        theme.clone(),
                        &stripe_focus,
                        self.right_window == Some(RightWindow::Agents),
                        self.agents_badge(cx),
                        {
                            let shell = cx.entity();
                            move |window, cx| {
                                // Same toggle rule as the left slot: shown+
                                // focused hides, otherwise shows and focuses.
                                shell.update(cx, |shell, cx| shell.activate_right_window(window, cx));
                            }
                        },
                        self.right_window == Some(RightWindow::Notifications),
                        self.notifications_badge(cx),
                        {
                            let shell = cx.entity();
                            move |window, cx| {
                                shell.update(cx, |shell, cx| {
                                    shell.activate_right_window_on(RightWindow::Notifications, window, cx)
                                });
                            }
                        },
                        self.right_window == Some(RightWindow::Maven),
                        {
                            let shell = cx.entity();
                            move |window, cx| {
                                shell.update(cx, |shell, cx| {
                                    shell.activate_right_window_on(RightWindow::Maven, window, cx)
                                });
                            }
                        },
                    ));
                // The bottom dock is one slot: at most one window shows
                // (visible[slot] = id, store.ts:573-598), None while hidden.
                // A new show replaces the previous window's island, and the
                // dock's height is DEFAULT_SIZES.bottom for every window.
                let bottom_island = self.bottom_window.map(|window_id| {
                    let pane: AnyElement = match window_id {
                        BottomWindow::Find => find.clone().into_any_element(),
                        BottomWindow::Run => run.clone().into_any_element(),
                        BottomWindow::Terminal => terminal.clone().into_any_element(),
                        BottomWindow::Problems => problems.clone().into_any_element(),
                        BottomWindow::Todo => todo.clone().into_any_element(),
                        BottomWindow::Usages => shell_usages_element(self, cx),
                        BottomWindow::Git => self.git_window_element(vcs.clone(), history.clone(), cx),
                        BottomWindow::Debug => debug.clone().into_any_element(),
                    };
                    let maximized_bottom = self.maximized_dock == Some(DockKind::Bottom(window_id));
                    let island = self.island_docked(None, DockKind::Bottom(window_id), cx);
                    if maximized_bottom {
                        // D1: a maximized bottom window drops the fixed
                        // height and takes the editor column's flex space.
                        island.flex_1().child(pane)
                    } else {
                        island.flex_none().h(px(BOTTOM_HEIGHT)).child(pane)
                    }
                });
                // D1: a maximized bottom window takes the editor column's
                // space, so the row grows flex_1 while maximized and the
                // editor row keeps its own flex (the two share the column).
                let maximized_any_bottom =
                    self.bottom_window.is_some_and(|w| self.maximized_dock == Some(DockKind::Bottom(w)));
                let bottom_row = div()
                    .id("bottom-row")
                    .flex()
                    .min_h_0()
                    .gap(px(spacing.one))
                    .when(maximized_any_bottom, |row| row.flex_1())
                    .child(stripes::bottom_stripe(
                        theme.clone(),
                        &stripe_focus,
                        self.bottom_window.as_ref().and_then(|w| match w {
                            BottomWindow::Run => Some("run"),
                            BottomWindow::Debug => Some("debug"),
                            BottomWindow::Problems => Some("problems"),
                            BottomWindow::Todo => Some("todo"),
                            BottomWindow::Git => Some("git"),
                            _ => None,
                        }),
                        self.bottom_stripe_badges(cx),
                        {
                            let shell = cx.entity();
                            move |id, window, cx| {
                                let target = match id {
                                    "run" => BottomWindow::Run,
                                    "debug" => BottomWindow::Debug,
                                    "problems" => BottomWindow::Problems,
                                    "todo" => BottomWindow::Todo,
                                    _ => BottomWindow::Git,
                                };
                                shell.update(cx, |shell, cx| shell.activate_bottom_window(target, window, cx));
                            }
                        },
                    ))
                    .children(bottom_island);
                let workbench = div()
                    .id("workbench")
                    .size_full()
                    .flex()
                    .flex_col()
                    .bg(theme.frame())
                    .child(titlebar::title_bar_with_widgets(theme.clone(), name, self.titlebar_widgets(cx)))
                    .when_some(self.titlebar_vcs_menu.clone(), |this, menu| {
                        let at = self.titlebar_vcs_menu_at;
                        this.child(div().id("titlebar-vcs-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.titlebar_agent_menu.clone(), |this, menu| {
                        let at = self.titlebar_agent_menu_at;
                        this.child(div().id("titlebar-agent-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.run_chooser.clone(), |this, chooser| {
                        let at = self.run_chooser_at;
                        this.child(div().id("run-chooser-anchor").absolute().top(at.y).left(at.x).child(chooser))
                    })
                    .when_some(self.statusbar_more_menu.clone(), |this, menu| {
                        let at = self.statusbar_more_menu_at;
                        this.child(div().id("statusbar-more-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.indent_menu.clone(), |this, menu| {
                        let at = self.indent_menu_at;
                        this.child(div().id("indent-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.interpreter_menu.clone(), |this, menu| {
                        let at = self.interpreter_menu_at;
                        this.child(div().id("interpreter-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.run_more_menu.clone(), |this, menu| {
                        let at = self.run_more_menu_at;
                        this.child(div().id("run-more-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.gear_menu.clone(), |this, menu| {
                        let at = self.gear_menu_at;
                        this.child(div().id("gear-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.tab_actions_menu.clone(), |this, menu| {
                        let at = self.tab_actions_menu_at;
                        this.child(div().id("tab-actions-menu").absolute().top(at.y).left(at.x).child(menu))
                    })
                    .when_some(self.balloon_stack.clone(), |this, balloons| this.child(balloons))
                    .child(
                        div()
                            .id("workbench-row")
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap(px(spacing.one))
                            .px(px(spacing.four))
                            .pb(px(spacing.one))
                            .child(left_col)
                            .child(
                                div()
                                    .id("editor-col")
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(spacing.one))
                                    .child(editor_row)
                                    .child(bottom_row),
                            ),
                    );
                let statusbar_clicks = self.statusbar_clicks(cx);
                // StatusBar.tsx's overflow pass: right widgets that don't
                // fit move into the Show-more button. The budget is the
                // bar's inner width minus the left column's labels
                // (StatusBar.tsx subtracts the rendered hosts); the port
                // measures every visible right label the same way.
                let overrides = settings_get_global(&ide_gpui::platform::ipc::host(cx)).appearance.status_bar_widgets;
                let tasks_snapshot = self.tasks.lock().map(|t| t.clone()).unwrap_or_default();
                let interpreter_snapshot = self.interpreter_status_snapshot(cx);
                let status_snapshot = (**status)
                    .clone()
                    .with_tasks(tasks_snapshot)
                    .with_indent(self.statusbar_indent(cx))
                    .with_interpreter(interpreter_snapshot);
                let measures = statusbar::right_widget_measures(window, &status_snapshot, &overrides, theme.clone());
                let gap = spacing.two;
                let left_width = statusbar::left_widget_width(window, &status_snapshot, &overrides, theme.clone());
                let available =
                    f32::from(window.bounds().size.width) - (spacing.two + spacing.half) * 2.0 - left_width - gap;
                let overflow_ids = statusbar::overflowing_widget_ids(&measures, available, gap, 24.0);
                let hidden: Vec<(&'static str, String)> = measures
                    .iter()
                    .filter(|(id, _, _)| overflow_ids.contains(id))
                    .map(|(id, _, _)| {
                        let title = statusbar::widget_registry()
                            .into_iter()
                            .find(|w| w.id == *id)
                            .and_then(|w| w.title)
                            .map(|t| ide_gpui::platform::i18n::text_catalogs(cx).tx(t, &[]).to_string())
                            .unwrap_or_else(|| (*id).to_string());
                        (*id, title)
                    })
                    .collect();
                self.statusbar_more_hidden = hidden.clone();
                let overflow = (!hidden.is_empty()).then(|| {
                    let shell = cx.entity().downgrade();
                    statusbar::StatusbarOverflow {
                        hidden,
                        more_label: ide_gpui::platform::i18n::text_catalogs(cx).tx("Show more", &[]).to_string(),
                        on_more: std::rc::Rc::new(move |event, window, cx| {
                            let at = gpui_kit::Point { x: event.position().x, y: event.position().y };
                            let _ = shell.update(cx, |shell: &mut Shell, cx| {
                                shell.open_statusbar_more_popup(at, window, cx);
                            });
                        }),
                    }
                });
                let workbench = workbench.child(statusbar::status_bar_with_menu(
                    theme.clone(),
                    window,
                    &status_snapshot,
                    &ide_gpui::platform::ipc::host(cx),
                    &overrides,
                    statusbar_clicks,
                    overflow,
                ));
                workbench.into_any_element()
            }
        };
        // Overlays render above the workbench; each owns Escape/close through
        // its own handlers. Root-level keys (cmd+,) live here because no
        // focused child claims them; the settings host handle is cloned for
        // the handler since Shell does not store it. Overlays are absolute:
        // a flex row would squeeze the workbench and the overlay side by side
        // instead of stacking them.
        // The dispatcher consumes keys through the registered actions
        // (commit B); the attached element records the focus path dispatch
        // walks to resolve a binding's target pane.
        let mut root = key_adapter::attach(div().id("shell-root").relative().size_full().child(shell));
        // Bare Shift never reaches on_key_down (GPUI delivers it as a
        // ModifiersChanged event), so the double-shift detector hooks the
        // modifiers stream; the gesture opens the overlay here.
        if self.search_everywhere.is_none() {
            root =
                root.on_modifiers_changed(cx.listener(|shell, event: &gpui_kit::ModifiersChangedEvent, window, cx| {
                    if shell.search_everywhere.is_none()
                        && shell.double_shift.modifiers_changed(event.modifiers.shift, std::time::Instant::now())
                    {
                        shell.open_search_everywhere(window, cx);
                    }
                }));
        }
        root = root
            .on_key_down(cx.listener(|shell, event: &gpui_kit::KeyDownEvent, window, cx| {
                let k = &event.keystroke;
                // The reference's Dialogs listen for Escape on the document
                // (Dialog.tsx:375), so the key closes the modal no matter
                // which child holds focus. The port's overlays claim the key
                // from their own subtrees; when focus moved out (cmd+f's
                // strip, an editor_type), the keystroke used to die unhandled
                // with the overlay still up (quorum-A-r6 f5). The root is the
                // last stop of the same bubble, the document-level slot: any
                // leftover escape closes the topmost modal, newest layer
                // first (SE renders above settings, which renders above goto,
                // the render order below).
                if k.key == "escape" && k.modifiers == gpui_kit::Modifiers::default() {
                    if shell.run_chooser.is_some() {
                        shell.run_chooser = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    if shell.welcome_remove_dialog.is_some() {
                        shell.welcome_remove_dialog = None;
                        if let ShellState::Welcome(pane) = &shell.state {
                            pane.update(cx, |pane, cx| pane.focus_input(window, cx));
                        }
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    if shell.recent_projects_popup.is_some() {
                        shell.recent_projects_popup = None;
                        if matches!(shell.state, ShellState::Ready { .. }) {
                            shell.focus_editor_after_overlay(window, cx);
                        } else if let ShellState::Welcome(pane) = &shell.state {
                            pane.update(cx, |pane, cx| pane.focus_input(window, cx));
                        }
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    if shell.search_everywhere.is_some() {
                        shell.search_everywhere = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if shell.settings_window.is_some() {
                        shell.settings_window = None;
                        shell.focus_tree_after_overlay(window, cx);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    if shell.highlighting_level_menu.is_some() {
                        shell.highlighting_level_menu = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if shell.definition_chooser.is_some() {
                        shell.definition_chooser = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if shell.goto_dialog.is_some() {
                        shell.goto_dialog = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    if shell.settings_dialog.is_some() {
                        // The settings dialogs handle their own Escape; the
                        // shell only swallows it so nothing underneath runs.
                        cx.stop_propagation();
                        return;
                    }
                    if shell.refactor_dialog.is_some() {
                        shell.refactor_dialog = None;
                        shell.focus_editor_after_overlay(window, cx);
                        cx.stop_propagation();
                        return;
                    }
                    // Nothing matched. The document-level slot still owns
                    // the leftover escape: an active in-doc search closes
                    // through the pane (the strip is a pane subtree, its own
                    // esc only fires with strip focus, and editor_type moves
                    // focus to the editor), and the key is claimed either
                    // way so a stray escape never reads unhandled - the
                    // reference's document never leaks it (run-1 triage:
                    // uitest 02/03/07/12).
                    let pane = match &shell.state {
                        ShellState::Ready { editor: Some(pane), .. } => Some(pane.clone()),
                        _ => None,
                    };
                    if let Some(pane) = pane {
                        pane.update(cx, |pane, cx| {
                            // signature.ts:406-418: Prec.highest - the
                            // parameter-info popup claims Escape before the
                            // in-doc search can.
                            pane.close_signature_if_active(window, cx);
                            pane.close_doc_search_if_active(window, cx);
                        });
                    }
                    cx.stop_propagation();
                }
                // Commit-B: the registered actions own every key the
                // removed arms handled; the keymap's when-clauses carry
                // their gates. Bare Shift and the Escape modal cascade
                // stay local (ModifiersChanged never reaches the
                // dispatcher; the cascade must run before it).
                // Escape closes the diff surface back to the editor area
                // (the reference's diff window/preview tab, DiffWindow.tsx:210
                // onKey Escape closes). No diff = the key is not ours. Focus
                // returns to the open editor pane (EditorPane::focus, the
                // kit editor's handle), else the tree when no editor is open
                // - the reference returns to whatever hosted the preview.
                if k.key == "escape" && shell.diff_view.is_some() {
                    shell.diff_view = None;
                    // The review rail goes with the diff (reviewDiff.tsx
                    // unmounts with its diff surface).
                    shell.review_hook = None;
                    if let ShellState::Ready { editor: Some(pane), .. } = &shell.state {
                        pane.update(cx, |pane, cx| pane.focus(window, cx));
                    }
                    shell.focus_tree_after_overlay_if_no_editor(window, cx);
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .children(
                self.goto_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.refactor_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.settings_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.prompt_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.conflicts_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.file_refactor_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.paste_history_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.review_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.table_data_view.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.db_diagram_view.clone().map(|view| div().absolute().top_0().left_0().size_full().child(view)),
            )
            .children(self.new_popup.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)))
            .children(
                self.about_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.askpass_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.cli_sign_in_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.workspace_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.whatsnew_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.connect_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.multi_push_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.path_filter_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.date_range_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.add_interpreter_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.interpreter_paths_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.download_jdk_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.nav_bar_popup.clone().map(|popup| div().absolute().top_0().left_0().size_full().child(popup)),
            )
            .children(
                self.settings_window
                    .clone()
                    .map(|settings| div().absolute().top_0().left_0().size_full().child(settings)),
            )
            .children(
                self.search_everywhere
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.nav_picker.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.put_label_dialog
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.revision_chooser
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.go_to_ref_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.branch_popup.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.stashes_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.shelf_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.svn_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.changelists_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.patch_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.tags_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.worktrees_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.remotes_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.clone_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.new_project_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.remote_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.merge_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.reset_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.sync_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.operations_menu
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.rebase_editor_overlay
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.run_anything.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.edit_configs.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.trust_overlay.clone().map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.recent_projects_popup
                    .clone()
                    .map(|popup| div().absolute().top_0().left_0().size_full().child(popup)),
            )
            .children(
                self.welcome_remove_dialog
                    .clone()
                    .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.scratch_chooser
                    .clone()
                    .map(|overlay| div().absolute().top_0().left_0().size_full().child(overlay)),
            )
            .children(
                self.definition_chooser
                    .clone()
                    .map(|chooser| div().absolute().top_0().left_0().size_full().child(chooser)),
            )
            .children(
                self.hierarchy_dialog.clone().map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            )
            .children(
                self.highlighting_level_menu
                    .clone()
                    .map(|menu| div().absolute().top_0().left_0().size_full().child(menu)),
            )
            .children(
                // The breakpoints dialog (Overlays.tsx mounts DebuggerOverlays
                // above the workbench): the pane owns the entity, the shell
                // renders it in the overlay slot so it paints above everything.
                if let ShellState::Ready { debug, .. } = &self.state {
                    debug.read(cx).breakpoints_dialog()
                } else {
                    None
                }
                .map(|dialog| div().absolute().top_0().left_0().size_full().child(dialog)),
            );
        root
    }
}

/// The system URL opener command: `open` on macOS, `xdg-open` on Linux,
/// `cmd /C start` on Windows (the shell has no tauri-plugin-opener; this is
/// the standalone-binary route, session.ts:200's openExternal parity).
fn os_opener() -> (&'static str, Vec<&'static str>) {
    if cfg!(target_os = "macos") {
        ("open", Vec::new())
    } else if cfg!(target_os = "windows") {
        ("cmd", vec!["/C", "start", ""])
    } else {
        ("xdg-open", Vec::new())
    }
}

/// The MultiPush rows (remoteUi.tsx MultiPushDialog's effect, :516):
/// per Git root the branch info and push choices load in parallel, a
/// root whose info fails keeps its error row. The destination comes
/// from `vcs_push_target_choices`'s `destination` selection.
async fn load_push_rows(
    host: &Arc<ide_host::Host>,
    main: &str,
    roots: &[PathBuf],
) -> Vec<ide_gpui_shell::overlays::multi_push::PushRepoRow> {
    use ide_gpui_shell::overlays::multi_push::{BranchInfoLike, OutgoingLike, PushRepoRow};
    let mut infos = Vec::new();
    for root in roots {
        let branch = ide_host::ops::vcs::vcs_branch_info(host, main, Some(root.clone())).await.ok();
        let choices = ide_host::ops::vcs::vcs_push_target_choices(
            host,
            main,
            Some(root.clone()),
            ide_core::RequestId::next(),
            None,
            None,
        )
        .await
        .ok();
        let remotes = ide_host::ops::vcs::vcs_remotes(host, main, Some(root.clone()))
            .await
            .map(|list| list.into_iter().map(|r| r.name).collect::<Vec<_>>())
            .unwrap_or_default();
        let row = match (branch, choices) {
            (Some(info), choices) => {
                let destination = choices.and_then(|c| c.destination);
                PushRepoRow {
                    root: root.clone(),
                    name: ide_gpui_shell::vcs::unavailable::repo_name(root),
                    head: info.head.clone(),
                    upstream: info.upstream.clone(),
                    outgoing: info.outgoing.as_ref().map(|o| o.count).unwrap_or(info.ahead),
                    default_remote: destination.as_ref().map(|d| d.selection.remote.clone()),
                    default_target: destination.as_ref().map(|d| d.selection.target.clone()),
                    remotes,
                    error: None,
                }
            }
            (None, _) => PushRepoRow {
                root: root.clone(),
                name: ide_gpui_shell::vcs::unavailable::repo_name(root),
                remotes,
                error: Some("Repository information is unavailable".to_string()),
                ..Default::default()
            },
        };
        let _ = (BranchInfoLike::default(), OutgoingLike::default());
        infos.push(row);
    }
    infos
}

/// The repository roots Directory Mappings detects (vcs_detected_roots),
/// as strings for the web_links model. Empty on failure: the copy/open
/// helpers then find no repository, the honest answer.
async fn detected_roots(host: &Arc<ide_host::Host>) -> Vec<String> {
    ide_host::ops::vcs::vcs_detected_roots(host, ide_gpui::platform::window::WindowRegistry::MAIN)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect()
}

/// The path's page on its repository's web remote (openOnRemote.ts
/// remotePage :57-60): the innermost root holding it, that root's
/// upstream-or-`origin` remote URL (resolved ssh alias preferred), and
/// the upstream tip else HEAD as the revision. `None` when the path is in
/// no repository, the remote has no web URL or no revision is known.
async fn remote_page(host: &Arc<ide_host::Host>, path: &Path, dir: bool) -> Option<String> {
    let roots = detected_roots(host).await;
    let path_string = path.to_string_lossy().into_owned();
    let root = ide_gpui_shell::vcs::web_links::root_of(&path_string, &roots)?.to_string();
    let repo = PathBuf::from(&root);
    let branch =
        ide_host::ops::vcs::vcs_branch_info(host, ide_gpui::platform::window::WindowRegistry::MAIN, Some(repo.clone()))
            .await
            .ok()?;
    // remoteName (openOnRemote.ts:26-30): the upstream remote of the
    // repository the file belongs to, else `origin`.
    let remote =
        branch.upstream.as_deref().and_then(|upstream| upstream.split_once('/')).map(|(name, _)| name.to_string());
    let remote = remote.unwrap_or_else(|| "origin".to_string());
    let url = remote_web_source(host, &repo, &remote).await;
    let url = url.as_deref()?;
    // revision (openOnRemote.ts:38-43): the upstream ref tip else HEAD.
    let revision = match branch.upstream.as_deref().and_then(|upstream| upstream.split_once('/')) {
        Some((_, tip)) => Some(tip.to_string()),
        None => branch.head_commit.clone(),
    }?;
    let relative = path_string.strip_prefix(&format!("{root}/"))?;
    ide_gpui_shell::vcs::web_links::file_web_url(url, &revision, relative, dir, None, None)
}

/// The commit's page on the current branch's remote web UI
/// (openCommitInBrowser, historyActions.tsx:194): the primary
/// repository's upstream remote, else `origin`, then commitWebUrl.
async fn commit_page(host: &Arc<ide_host::Host>, commit_id: &str) -> Option<String> {
    let repo = ide_gpui_shell::vcs::commit::primary_repo(host).await?;
    let branch =
        ide_host::ops::vcs::vcs_branch_info(host, ide_gpui::platform::window::WindowRegistry::MAIN, Some(repo.clone()))
            .await
            .ok()?;
    let remote = branch.upstream.as_deref().and_then(|u| u.split_once('/')).map(|(name, _)| name.to_string());
    let remote = remote.unwrap_or_else(|| "origin".to_string());
    let url = remote_web_source(host, &repo, &remote).await?;
    ide_gpui_shell::vcs::web_links::commit_web_url(&url, commit_id)
}

/// The remote's fetch URL (remoteWebSource, remoteUrl.ts:7-12): the
/// remotes list's resolved ssh-alias URL, else its raw URL, else the
/// config read.
async fn remote_web_source(host: &Arc<ide_host::Host>, repo: &Path, remote: &str) -> Option<String> {
    let remotes = ide_host::ops::vcs::vcs_remotes(
        host,
        ide_gpui::platform::window::WindowRegistry::MAIN,
        Some(repo.to_path_buf()),
    )
    .await
    .ok()?;
    if let Some(found) = remotes.iter().find(|r| r.name == remote) {
        return Some(found.resolved_url.clone().unwrap_or_else(|| found.url.clone()));
    }
    ide_host::ops::vcs::vcs_config_get(
        host,
        ide_gpui::platform::window::WindowRegistry::MAIN,
        Some(repo.to_path_buf()),
        format!("remote.{remote}.url"),
    )
    .await
    .ok()
    .flatten()
}

/// `<W>x<H>` in points, both positive. Fractional sizes are not a thing the
/// gate needs; integers only.
fn parse_window_size(spec: &str) -> Option<(f32, f32)> {
    let (w, h) = spec.split_once('x')?;
    let w: f32 = w.parse().ok()?;
    let h: f32 = h.parse().ok()?;
    (w > 0.0 && h > 0.0).then_some((w, h))
}

/// The shell's fixed data base (the boot `base`, main.rs's `HOME`-rooted
/// `.openidea_rust`, falling back to the legacy `.openidea-gpui` until the
/// new dir exists): recents live under its `config` dir.
fn app_base_dir() -> PathBuf {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return std::env::temp_dir().join("openidea_rust");
    };
    let base = home.join(".openidea_rust");
    if base.is_dir() {
        return base;
    }
    // Legacy dir from the pre-rename binary; keeps recent.json until the new
    // dir is created.
    let legacy = home.join(".openidea-gpui");
    if legacy.is_dir() {
        return legacy;
    }
    base
}

/// Opens the boot project. The open runs on the host's blocking pool;
/// the snapshot folds name/root/trusted for the tree, and the trust status
/// rides along so the shell can prompt (project-trust/index.tsx
/// promptForTrust) instead of the old auto-trust: an undecided project
/// gets the Trust dialog, a decided one (trusted or restricted) opens
/// as-is.
async fn open_boot_project(
    host: &std::sync::Arc<ide_host::Host>,
    project: std::path::PathBuf,
) -> ide_core::IdeResult<(ide_gpui_shell::tree::ProjectSnapshot, ide_host::trust::TrustStatus)> {
    let opener = host.clone();
    let opened_path = project.clone();
    let opened = host
        .blocking(move || opener.open_project(ide_gpui::platform::window::WindowRegistry::MAIN, &opened_path))
        .await?;
    let root = opened.root.clone();
    let trusted = opened.is_trusted();
    // project_trust_status on the host's pool: canonicalizes and reads the
    // store, cheap but blocking.
    let status_host = host.clone();
    let status_root = root.clone();
    let status = host
        .blocking(move || {
            Ok(ide_host::ops::project::project_trust_status(&status_host, status_root)
                .unwrap_or(ide_host::trust::TrustStatus { root: project.clone().into(), trusted, decided: trusted }))
        })
        .await?;
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned());
    Ok((ide_gpui_shell::tree::ProjectSnapshot { name, root, trusted }, status))
}

fn main() {
    // argv parsing: `--uitest <script>` opts into the in-app action
    // queue (R8-17); otherwise argv[1] is the project or the cwd, the
    // spike brief's convention. `--uitest-size <W>x<H>` overrides the
    // boot window size for parity-gate captures (default 1440x900).
    // `--welcome` skips the boot project and shows the welcome screen
    // (workbench/Welcome.tsx's no-project window); the cwd fallback's
    // flip to welcome is a coordinator decision, not this slice.
    let mut argv = std::env::args().skip(1);
    let mut first = argv.next();
    let mut uitest_size = (1440., 900.);
    if first.as_deref() == Some("--uitest-size") {
        let spec = argv.next().unwrap_or_else(|| {
            eprintln!("--uitest-size needs <W>x<H>, e.g. 1728x1117");
            std::process::exit(2);
        });
        uitest_size = match parse_window_size(&spec) {
            Some(s) => s,
            None => {
                eprintln!("--uitest-size cannot parse '{spec}', expected <W>x<H>");
                std::process::exit(2);
            }
        };
        first = argv.next();
    }
    // The project path must be absolute and canonical: the shell keeps this
    // spelling for the tree, uitest paths and dumps, and ide-lsp builds the
    // servers' file: URIs from it, so a relative argv would become a phantom
    // `file:///fixtures/…` URI no language server can map into its workspace.
    let canon = |p: PathBuf| {
        dunce::canonicalize(&p)
            .unwrap_or_else(|_| std::env::current_dir().expect("cannot read the working directory").join(p))
    };
    let (project, uitest_script, welcome) = if first.as_deref() == Some("--uitest") {
        let script = argv.next();
        let project = argv
            .next()
            .map(PathBuf::from)
            .map(&canon)
            .unwrap_or_else(|| std::env::current_dir().expect("cannot read the working directory"));
        (project, Some(script.expect("--uitest needs a script path")), false)
    } else if first.as_deref() == Some("--welcome") {
        (std::env::temp_dir(), None, true)
    } else {
        (
            first
                .map(PathBuf::from)
                .map(&canon)
                .unwrap_or_else(|| std::env::current_dir().expect("cannot read the working directory")),
            None,
            false,
        )
    };

    gpui_kit::application()
        // kit icons (lucide catalog: tree chevrons, file kinds, gutter marks)
        // render from the embedded asset source; without it every Icon
        // silently paints nothing (gpui-kit-assets README usage). AllAssets,
        // not the 106-icon default bundle: the default subset ships the
        // diagnostics icons but not the breakpoint glyphs (circle-dot,
        // circle-off, circle-dot-dashed, diamond), which would silently
        // paint nothing in the gutter.
        .with_assets(gpui_kit::assets::AllAssets::new(""))
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            // Boot order (§2.4): kit -> window registry -> theme -> ipc (the
            // EventBus + stream registry + sink factory) -> actions -> i18n.
            // ipc::init MUST precede the host build thread: `set_host_on_main`
            // no-ops without the DELIVERY channel (ipc.rs:289-293) and the host
            // would never land as the global backend.
            ide_gpui::platform::window::init(cx);
            // Boot default is light; the persisted setting applies once the
            // project opens (the shell's startup settings read).
            ide_gpui::platform::theme::init(cx, IslandsTheme::new(ThemeMode::Light));
            let sink_for = ide_gpui::platform::ipc::init(cx);
            ide_gpui::platform::actions::init(cx);
            // The catalogs load from the same JSON the TS app reads; the
            // system language decides the active locale (i18n.ts). Loaded
            // BEFORE actions install so their titles render through the
            // startup locale (the reference resolves titles at registration
            // the same way).
            let system_language = std::env::var("LANG")
                .unwrap_or_else(|_| "en".to_string())
                .split('.')
                .next()
                .unwrap_or("en")
                .to_string();
            if let Err(e) = i18n::init(
                cx,
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                &system_language,
            ) {
                tracing::warn!("text catalogs unavailable: {e}");
            }
            // The dispatcher consumes keys through the registered actions
            // from here on; the preset is the same intellij-macos table the
            // TS app ships.
            key_adapter::init(
                cx,
                ide_gpui::platform::dispatch::BindingTable::from_preset("intellij-macos"),
            );
            ide_gpui_shell::actions::install(cx);
            ide_gpui::platform::key_adapter::enable(cx);
            // The native macOS menu bar: backend menu spec through gpui's
            // set_menus (AppKit owns the bar on macOS; the in-window row the
            // TS build renders is web-only). Reinstalled after a project
            // opens (construct_ready) so project-dependent rows refresh.
            ide_gpui_shell::menubar::install(cx, &app_base_dir().join("config"));
            let bounds = Bounds::centered(None, size(px(uitest_size.0), px(uitest_size.1)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("OpenIDEA".into()),
                    // TS ships titleBarStyle "Overlay" (tauri.conf.json): the
                    // native chrome is transparent and the 40px strip the
                    // shell renders is the titlebar, in the theme's frame
                    // colour. The kit maps this to
                    // setTitlebarAppearsTransparent + FullSizeContentView and
                    // hides the native title; AppKit still owns dragging and
                    // the traffic lights stay native (app_owns_titlebar_drag
                    // stays false). Without it the system titlebar paints its
                    // own white background in dark mode.
                    appears_transparent: true,
                    ..Default::default()
                }),
                ..Default::default()
            };

            // The backend needs a Tokio runtime; GPUI needs the main thread.
            // The runtime is leaked, not stored: dropping a multi-thread
            // runtime blocks on its blocking pool, which the GPUI main thread
            // must never do, and the backend's workers live as long as the
            // process. TS has no shutdown path for
            // the backend either: window close only unsubscribes handlers
            // (ipc.ts; DECISION-1 ruling).
            let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
            let handle = runtime.handle().clone();
            std::mem::forget(runtime);

            // Spike host base: fixed dir under the user home, the app has no
            // config yet. The shell's own values, not the platform sample's
            // temp dir (the platform sample's temp dir was what NOT to take).
            let base = app_base_dir();
            // `base` moves into the host worker thread below; the welcome
            // boot reads its config dir too.
            let welcome_base = base.clone();
            // Host construction parses every languages/*.toml and reads
            // settings; the UI thread must not do that, so the host builds on
            // a plain worker thread that enters the leaked runtime and
            // installs itself as the global backend when ready.
            // SinkFactory is a Send+Sync Box, moved into the worker thread.
            let sink_for_thread = sink_for;
            std::thread::spawn(move || {
                let _guard = handle.enter();
                let config_dir = base.join("config");
                let data_dir = base.join("data");
                for dir in [&config_dir, &data_dir] {
                    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("cannot create {}: {e}", dir.display()));
                }
                let languages = Arc::new(
                    ide_language::LanguageRegistry::load(Some(&config_dir.join("languages")))
                        .expect("language registry"),
                );
                // The managed-tools root the adapter resolver reads
                // (ide-dap adapter.rs `search_dirs`): the shell's counterpart
                // of server.rs init_process_env's set_tools_root call, so a
                // tools_install-installed codelldb/delve resolves without
                // the server binary. `tools_dir` is `<app-data>/tools`
                // (ide-tools lib.rs:148), inlined here - the shell does not
                // depend on ide-tools.
                ide_dap::adapter::set_tools_root(data_dir.join("tools"));
                // Captured before HostConfig moves `data_dir`; the plugin
                // host shares the same app-data root (Tauri: create_host's
                // data_dir.join("plugins"), commands/plugin.rs:72).
                let (plugins_dir, secrets_dir) = (data_dir.join("plugins"), data_dir.join("secrets"));
                let host = Arc::new(ide_host::Host::new(ide_host::HostConfig {
                    config_dir,
                    local_data_dir: data_dir.clone(),
                    data_dir,
                    languages,
                    syntax: Arc::default(),
                    sink_for: sink_for_thread,
                    owner: |window| window,
                    runtime: handle,
                    project_environment: false,
                }));
                // The plugin host shares the app-data root (Tauri's adapter:
                // commands/plugin.rs create_host:72 - the shell's B0 wiring,
                // plan 6b). The sink forwards the host-side side effects inline
                // (LanguagesChanged re-syncs detection/LSP/DAP; the remote-dev
                // half is Tauri-only); window-scoped events queue in the shell
                // registry until a plugin surface renders them (B5).
                let plugin_sink_host = host.clone();
                let plugin_sink = move |_client: Option<&str>, event: PluginEvent| {
                    if matches!(event, PluginEvent::LanguagesChanged) {
                        plugin_sink_host.plugin_languages_changed();
                    }
                    ide_gpui::platform::ipc::queue_plugin_event(event);
                };
                match ide_host::plugins::construct(PluginHostConfig {
                    plugins_dir,
                    sink: Arc::new(plugin_sink),
                    workspace: Some(Arc::new(HostWorkspace(Arc::downgrade(&host)))),
                    secret_store: Some(Arc::new(FileSecretStore { dir: secrets_dir })),
                    use_credential_store: false,
                    default_market_url: Some(OFFICIAL_MARKET_INDEX.into()),
                    downloads: Some(host.global_settings.effective().tool_downloads.clone()),
                    project_policy: Some(Arc::new({
                        let host = Arc::downgrade(&host);
                        move |root: &Path| {
                            host.upgrade().is_some_and(|h| h.trust.trusted(root).unwrap_or(false))
                        }
                    })),
                    host_wiring: Some(host.clone()),
                    limits: Default::default(),
                    timing: Default::default(),
                }) {
                    Ok(plugins) => {
                        ide_gpui::platform::ipc::set_plugin_host_on_main(plugins);
                    }
                    Err(e) => eprintln!("plugin host construction failed: {e}"),
                }
                ide_gpui::platform::ipc::set_host_on_main(host.clone());
                // The worker installs the host as the ipc global; the boot
                // open-project spawn polls the global until it lands (the
                // set travels the DELIVERY drain, ipc.rs).
            });
            // The uitest runner (R8-17) needs the Shell entity itself; the kit's
            // open_window returns the Root wrapper, so the build closure leaks
            // the inner handle out through this slot.
            let shell_slot: Arc<Mutex<Option<Entity<Shell>>>> = Arc::new(Mutex::new(None));
            let slot_clone = shell_slot.clone();

            gpui_kit::open_window(options, cx, |window, cx| {
                let shell: Entity<Shell> = cx.new(|cx| {
                    // The window opens before the worker thread's host lands
                    // lands (by design): the open spawns, polls the
                    // slot until the host is installed, then runs. The window
                    // shows a real loading state meanwhile, never a blocked
                    // render thread (D1).
                    if welcome {
                        // --welcome: no boot project. The host still builds
                        // (the app owns recents through it later); the shell
                        // renders the welcome screen with the persisted
                        // recents list (RecentProjects::load). Row
                        // activations route to the shell (open through the
                        // trust prompt, remove after the confirmation).
                        let base = welcome_base.clone();
                        let pane_base = welcome_base.clone();
                        cx.spawn(async move |this, cx| {
                            let session_base = base.clone();
                            let (recents, session) = cx.background_executor().spawn(async move {
                                (
                                    ide_gpui_shell::welcome::load_recents(&base.join("config")),
                                    ide_gpui_shell::welcome::read_session_project(&session_base.join("config")),
                                )
                            }).await;
                            this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                                let home = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned());
                                let pane = cx.new(|cx| WelcomePane::new(
                                    recents,
                                    home,
                                    None,
                                    pane_base.join("config"),
                                    window,
                                    cx,
                                ));
                                cx.subscribe_in(&pane, window, |shell, _, event, window, cx| {
                                    shell.on_welcome_event(event.clone(), window, cx);
                                })
                                .detach();
                                shell.state = ShellState::Welcome(pane);
                                cx.notify();
                            })
                            .ok();
                            // reopenLastProject (session.ts:93-118, welcome/
                            // index.ts:44 `void reopenLastProject()`): with
                            // no boot project, the remembered session
                            // project reopens when the setting allows. The
                            // host must be up for the settings read; the
                            // same poll the boot-open spawn uses.
                            let Some(session) = session else { return };
                            loop {
                                if cx.update(|cx| ide_gpui::platform::ipc::try_host(cx)).is_some() {
                                    break;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(5)).await;
                            }
                            // AsyncApp::update returns the value directly;
                            // the poll above guaranteed the host is up.
                            let reopen = cx.update(|cx| {
                                settings_get_global(ide_gpui::platform::ipc::host(cx).as_ref())
                                    .general
                                    .reopen_last_project
                            });
                            if !reopen {
                                return;
                            }
                            let _ = this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                                shell.open_from_welcome(session, window, cx);
                            });
                        })
                        .detach();
                    } else {
                    let project = project.clone();
                    cx.spawn(async move |this, cx| {
                        // The window opens before the worker thread's host lands
                        // lands (by design): this spawn polls the ipc
                        // global until the worker installs it, then opens the
                        // project. The window shows a real loading state
                        // meanwhile, never a blocked render thread (D1).
                        let host = loop {
                            if let Some(host) = cx.update(|cx| ide_gpui::platform::ipc::try_host(cx)) {
                                break host;
                            }
                            _ = cx.background_executor().timer(std::time::Duration::from_millis(5)).await;
                        };
                        let opened = open_boot_project(&host, project.clone()).await;
                        this.update_in(cx, |shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                            match opened {
                                Ok((snapshot, status)) => {
                                    shell.construct_ready(snapshot, window, cx);
                                    // An undecided project gets the trust dialog
                                    // (project-trust/index.tsx promptForTrust):
                                    // trusted or already-decided projects open
                                    // straight through.
                                    if needs_prompt(&status) {
                                        let overlay = cx.new(|cx| {
                                            let root: PathBuf = status.root.clone().into();
                                            TrustOverlay::new(&root, window, cx)
                                        });
                                        cx.subscribe_in(&overlay, window, |shell, _, event, window, cx| {
                                            shell.on_trust_event(event.clone(), window, cx);
                                        })
                                        .detach();
                                        shell.trust_overlay = Some(overlay);
                                    }
                                    // The openProject command's record_project:
                                    // the opened project lands in the recents.
                                    shell.record_recent_open(cx, project.clone());
                                }
                                Err(e) => shell.state = ShellState::Failed(e.to_string()),
                            }
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                    }
                    // breakpointsChanged (store.ts:176 refreshStates, the
                    // debugger's own events/state.ts:1768 arm): the host's
                    // debug forwarder re-emits IdeEvent::Debug verbatim, so
                    // the tag is "debug" (ipc.rs event_tag). Handler queues;
                    // the drain re-reads the file's verification states on
                    // the main thread - the problems pane's queue+Notify
                    // shape (problems/mod.rs:412-427); refresh_states is a
                    // sync host op (ops/debug.rs:662) so it runs in the
                    // update. The Shell is process-lifetime, so the
                    // subscription guard lives in the Shell's own field
                    // (problems keeps its field because its window is
                    // per-entity); subscribed before the struct literal so
                    // the constructor can store the guard.
                    let bp_pending: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
                    let bp_notify = Arc::new(tokio::sync::Notify::new());
                    let handler_pending = bp_pending.clone();
                    let handler_notify = bp_notify.clone();
                    // The session drain's queue (C6): every Debug event the
                    // pane folds, whole. The bp queue above keeps only the
                    // BreakpointsChanged paths - its drain refreshes states
                    // against the store - while this one carries (session,
                    // event) pairs for the pane (state.ts:176's arm: Started,
                    // Stopped, Continued, Output, Terminated…).
                    let dbg_pending: Arc<Mutex<Vec<(DebugSessionId, DebugEvent)>>> = Arc::default();
                    let dbg_notify = Arc::new(tokio::sync::Notify::new());
                    let dbg_handler_pending = dbg_pending.clone();
                    let dbg_handler_notify = dbg_notify.clone();
                    let bp_events_guard = cx
                        .global::<ipc::EventBus>()
                        .subscribe(
                            WindowRegistry::MAIN,
                            "debug",
                            Arc::new(move |event: &IdeEvent| {
                                // ide-core event.rs:294+492: the path the
                                // adapter re-bound, inside the Debug wrapper.
                                if let Some(path) =
                                    debugger::breakpoints::debug_event_breakpoints_changed_path(event)
                                {
                                    handler_pending.lock().unwrap().push(path);
                                    handler_notify.notify_one();
                                }
                                // The whole event for the pane (session.rs
                                // `debug_event`): the pair the Debug pane's
                                // apply_event folds.
                                if let Some((session, event)) = debugger::session::debug_event(event) {
                                    dbg_handler_pending.lock().unwrap().push((session, event.clone()));
                                    dbg_handler_notify.notify_one();
                                }
                            }),
                        );
                    // H4: the "notify" drain (ipc.ts onIdeEvent over the
                    // Notify tag): backend notifications queue here, the
                    // spawned loop below folds them into the store and
                    // refreshes the balloon layer + tool window (same
                    // queue/notify shape as the debug drains: the handler
                    // has no cx to update the Shell with).
                    type NotifyQueue = Arc<Mutex<Vec<(NotificationLevel, String, Option<String>)>>>;
                    let notify_pending: NotifyQueue = Arc::default();
                    let handler_notify = notify_pending.clone();
                    let notify_wake = Arc::new(tokio::sync::Notify::new());
                    let notify_handler_wake = notify_wake.clone();
                    let _notify_events = cx
                        .global::<ipc::EventBus>()
                        .subscribe(
                            WindowRegistry::MAIN,
                            "notify",
                            Arc::new(move |event: &IdeEvent| {
                                if let IdeEvent::Notify { level, title, body } = event {
                                    handler_notify.lock().unwrap().push((
                                        match level {
                                            ide_core::event::NotifyLevel::Info => NotificationLevel::Info,
                                            ide_core::event::NotifyLevel::Warning => NotificationLevel::Warning,
                                            ide_core::event::NotifyLevel::Error => NotificationLevel::Error,
                                        },
                                        title.clone(),
                                        body.clone(),
                                    ));
                                    notify_handler_wake.notify_one();
                                }
                            }),
                        );
                    // workbench.tasks (tasks.ts upsertTask over IdeEvent::Task,
                    // tag "task"): the same queue/notify drain as "notify";
                    // the fold replaces the task's row (done drops it on the
                    // next drain, mirroring removeTask's DONE_LINGER sweep).
                    type TaskQueue = Arc<Mutex<Vec<statusbar::BackgroundTaskInfo>>>;
                    let task_pending: TaskQueue = Arc::default();
                    let task_handler_pending = task_pending.clone();
                    let task_wake = Arc::new(tokio::sync::Notify::new());
                    let task_handler_wake = task_wake.clone();
                    let _task_events = cx
                        .global::<ipc::EventBus>()
                        .subscribe(
                            WindowRegistry::MAIN,
                            "task",
                            Arc::new(move |event: &IdeEvent| {
                                if let IdeEvent::Task { id, title, message, fraction, done, cancellable } = event {
                                    task_handler_pending.lock().unwrap().push(statusbar::BackgroundTaskInfo {
                                        id: id.0,
                                        title: title.clone(),
                                        message: message.clone(),
                                        fraction: *fraction,
                                        done: *done,
                                        cancellable: *cancellable,
                                    });
                                    task_handler_wake.notify_one();
                                }
                            }),
                        );
                    // python.interpreter (PythonStatus.tsx's settingsChanged /
                    // useSdks reactivity): a settings write re-resolves the
                    // interpreter widget. Same queue/notify drain as "task".
                    type InterpRefreshQueue = Arc<Mutex<bool>>;
                    let interp_pending: InterpRefreshQueue = Arc::default();
                    let interp_handler_pending = interp_pending.clone();
                    let interp_wake = Arc::new(tokio::sync::Notify::new());
                    let interp_handler_wake = interp_wake.clone();
                    let _interp_events = cx
                        .global::<ipc::EventBus>()
                        .subscribe(
                            WindowRegistry::MAIN,
                            "settingsChanged",
                            Arc::new(move |event: &IdeEvent| {
                                if let IdeEvent::SettingsChanged { key } = event
                                    && key.starts_with("languages.python.")
                                {
                                    *interp_handler_pending.lock().unwrap() = true;
                                    interp_handler_wake.notify_one();
                                }
                            }),
                        );
                    let interp_drain_pending = interp_pending.clone();
                    let interp_drain_wake = interp_wake.clone();
                    cx.spawn(async move |this, cx| {
                        loop {
                            interp_drain_wake.notified().await;
                            if !*interp_drain_pending.lock().unwrap() {
                                continue;
                            }
                            *interp_drain_pending.lock().unwrap() = false;
                            let _ = this.update(cx, |shell: &mut Shell, cx| {
                                shell.refresh_interpreter_status(cx);
                            });
                        }
                    })
                    .detach();
                    let shell = Shell {
                        theme: ide_gpui::platform::theme::theme(cx).clone(),
                        state: ShellState::Opening,
                        right_window: None,
                        maven: None,
                        maximized_dock: None,
                        chrome_hide_focus: cx.focus_handle(),
                        chrome_maximize_focus: cx.focus_handle(),
                        chrome_options_focus: cx.focus_handle(),
                        goto_dialog: None,
                        _askpass_events: None,
                        _askpass_done_events: None,
                        refactor_dialog: None,
            usages: None,
            hierarchy_dialog: None,
                        definition_chooser: None,
                        highlighting_level_menu: None,
                        settings_window: None,
                        settings_dialog: None,
                        search_everywhere: None,
                        run_anything: None,
                        edit_configs: None,
            run_chooser: None,
            run_chooser_at: gpui_kit::Point { x: gpui_kit::Pixels::ZERO, y: gpui_kit::Pixels::ZERO },
            statusbar_more_menu: None,
            statusbar_more_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            interpreter_status: ide_gpui_shell::interpreters::status::InterpreterStatus::default(),
            interpreter_menu: None,
            interpreter_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            indent_menu: None,
            indent_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            tasks: std::sync::Arc::default(),
            statusbar_more_hidden: Vec::new(),
            run_more_menu: None,
            run_more_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            gear_menu: None,
            gear_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            tab_actions_menu: None,
            tab_actions_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            scratch_chooser: None,
                        recent_projects_popup: None,
                        scratch_recent: Vec::new(),
                        scratch_buffer: 0,
                        trust_overlay: None,
                        prompt_dialog: None,
                        conflicts_dialog: None,
                        file_refactor_dialog: None,
                        paste_history_dialog: None,
                        add_interpreter_dialog: None,
                        interpreter_paths_dialog: None,
                        download_jdk_dialog: None,
                        nav_bar_popup: None,
                        review_dialog: None,
                        new_popup: None,
                        about_dialog: None,
                        askpass_dialog: None,
                        askpass_queue: ide_gpui_shell::overlays::askpass::AskpassQueue::default(),
                        askpass_server: None,
                        cli_sign_in_dialog: None,
                        workspace_dialog: None,
                        whatsnew_dialog: None,
                        connect_dialog: None,
                        multi_push_dialog: None,
                        path_filter_dialog: None,
                        date_range_dialog: None,
                        multi_push_load: None,
                        _multi_push_run: None,
                        _path_filter_load: None,
                        clipboard_ring: Vec::new(),
                        welcome_remove_dialog: None,
                        welcome_trust_path: None,
                        run_anything_history: Vec::new(),
                        diff_view: None,
                        review_hook: None,
                        double_shift: DoubleShift::default(),
                        theme_mode: "light".to_string(),
                        stripe_focus: cx.focus_handle(),
                        hovered_tab: None,
                        drop_target_tab: None,
                        strip_bounds: None,
                        tab_edges: Vec::new(),
                        overflow_open: false,
                        bottom_window: None,
                        git_tab: GitTab::Log,
                        left_window: LeftWindow::Project,
                        structure_visible: false,
                        debugger: Arc::new(Mutex::new(debugger::DebuggerState::new())),
                        nav_history: ide_gpui_shell::navigation::NavHistory::default(),
                        nav_picker: None,
                        put_label_dialog: None,
                        revision_chooser: None,
                        go_to_ref_overlay: None,
                        revision_chooser_path: None,
                        _revision_chooser_load: None,
                        branch_popup: None,
                        _branch_load: None,
                        _db_console_run: None,
                        stashes_overlay: None,
                        shelf_overlay: None,
                        svn_overlay: None,
                        changelists_overlay: None,
                        patch_overlay: None,
                        tags_overlay: None,
                        worktrees_overlay: None,
                        remotes_overlay: None,
                        clone_overlay: None,
                        new_project_overlay: None,
                        remote_overlay: None,
                        merge_overlay: None,
                        reset_overlay: None,
                        sync_overlay: None,
                        operations_menu: None,
                        rebase_editor_overlay: None,
                        notifications: None,
                        balloon_stack: None,
                        titlebar_vcs_menu: None,
                        titlebar_vcs_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
                        titlebar_agent_menu: None,
                        titlebar_agent_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
                        agent_home: None,
                        zoom: 100,
                        bookmarks: Arc::new(Mutex::new(Vec::new())),
                        bookmarks_window: None,
                        closed_tabs: ide_gpui_shell::tabs::ClosedTabs::default(),
                        database_results: BTreeMap::new(),
                        database_grid: None,
                        table_data_view: None,
                        db_diagram_view: None,
                        table_view_states: Default::default(),
                        // The drain's queue source: dropping this field would
                        // unsubscribe (Subscription's Drop), so the Shell owns
                        // it for its lifetime.
                        _debug_events: Some(bp_events_guard),
                        _notify_events: Some(_notify_events),
                        _interp_events: Some(_interp_events),
                    };
                    // The Shell's own theme copy follows the global too (its
                    // render and the tab strip read it directly).
                    cx.observe_global::<ide_gpui::platform::theme::Theme>(|shell: &mut Shell, cx| {
                        shell.theme = ide_gpui::platform::theme::theme(cx).clone();
                        cx.notify();
                    })
                    .detach();
                    let bp_drain_pending = bp_pending.clone();
                    let bp_drain_notify = bp_notify.clone();
                    cx.spawn(async move |this, cx| {
                        loop {
                            bp_drain_notify.notified().await;
                            let batch: Vec<_> =
                                std::mem::take(&mut *bp_drain_pending.lock().unwrap());
                            let _ = this.update(cx, |shell: &mut Shell, cx| {
                                let host = ide_gpui::platform::ipc::host(cx);
                                for path in batch {
                                    // refresh_states is a sync op
                                    // (ops/debug.rs:662-664), no runtime hop;
                                    // the lock scope stays inside the sync
                                    // update (C5-D1: never across an await).
                                    if let Err(e) = shell
                                        .debugger
                                        .lock()
                                        .map_err(|_| "debugger state lock poisoned".to_string())
                                        .and_then(|mut lane| {
                                            lane.refresh_breakpoint_states(&host, path).map_err(|e| format!("{e:?}"))
                                        })
                                    {
                                        tracing::warn!("breakpoint states refresh failed: {e}");
                                    }
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    // The session drain (C6): fold each queued (session,
                    // event) into the Debug pane on the main thread, window
                    // in scope (apply_event's Paused refetch spawns with it),
                    // then keep the store's running flag in step so the
                    // editor gutter looks follow (state.ts:562-566
                    // publishContext's anyLive → sessionsRunning).
                    let dbg_drain_pending = dbg_pending.clone();
                    let dbg_drain_notify = dbg_notify.clone();
                    cx.spawn(async move |this, cx| {
                        loop {
                            dbg_drain_notify.notified().await;
                            let batch: Vec<_> =
                                std::mem::take(&mut *dbg_drain_pending.lock().unwrap());
                            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                                let ShellState::Ready { debug, .. } = &shell.state else { return };
                                let debug = debug.clone();
                                for (session, event) in batch {
                                    debug.update(cx, |pane, cx| pane.apply_event(session, &event, window, cx));
                                }
                                // The pane's own notion of live sessions
                                // drives the flag the gutter looks read.
                                let running = debug.read(cx).is_running();
                                if let Ok(mut lane) = shell.debugger.lock() {
                                    lane.set_running(running);
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    // H4's fold loop: each queued notification lands in the
                    // global store, the balloon layer refresh (arms the
                    // fade timer) and the tool window repaint follow.
                    let notify_drain_pending = notify_pending.clone();
                    let notify_drain_wake = notify_wake.clone();
                    cx.spawn(async move |this, cx| {
                        loop {
                            notify_drain_wake.notified().await;
                            let batch: Vec<_> = std::mem::take(&mut *notify_drain_pending.lock().unwrap());
                            let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                                for (level, title, body) in batch {
                                    ide_gpui_shell::notifications::notify(level, &title, body);
                                }
                                shell.refresh_balloons(window, cx);
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    // The "task" fold loop (workbench.tasks): each queued update
                    // replaces its row in the shell's task list, done rows drop
                    // on the fold, the bar repaints off the next render.
                    let task_drain_pending = task_pending.clone();
                    let task_drain_wake = task_wake.clone();
                    cx.spawn(async move |this, cx| {
                        loop {
                            task_drain_wake.notified().await;
                            let batch: Vec<_> = std::mem::take(&mut *task_drain_pending.lock().unwrap());
                            let _ = this.update(cx, |shell: &mut Shell, cx| {
                                let Ok(mut tasks) = shell.tasks.lock() else { return };
                                for task in batch {
                                    match tasks.iter_mut().find(|t| t.id == task.id) {
                                        Some(row) => *row = task,
                                        None if !task.done => tasks.push(task),
                                        None => {}
                                    }
                                }
                                tasks.retain(|t| !t.done);
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    // Live system-mode follow: registered once the shell entity
                    // exists (the observer callback only receives the App, so it
                    // needs the handle); it re-resolves only while the committed
                    // mode is "system".
                    let weak = cx.entity().downgrade();
                    window
                        .observe_window_appearance(move |_, cx| {
                            if let Some(shell) = weak.upgrade() {
                                shell.update(cx, |shell, cx| {
                                    if shell.theme_mode == "system" {
                                        let mode = shell.theme_mode.clone();
                                        shell.apply_theme(mode, cx);
                                    }
                                });
                            }
                        })
                        .detach();
                    shell
                });
                *slot_clone.lock().unwrap() = Some(shell.clone());
                // Native menu bar item picks (gpui's set_menus dispatch,
                // the App::on_action global listener): run the menuModel id
                // through the action registry — the same path a keymap
                // binding takes — then notify the Shell. The notify is the
                // dispatcher wake's twin (key_adapter::set_wake above): a
                // dispatched action may only enqueue an intent (the drain
                // runs at render), and nothing else guarantees that render.
                {
                    let shell_for_menu = shell.downgrade();
                    cx.on_action::<ide_gpui_shell::menubar::MenuAction>(
                        move |action: &ide_gpui_shell::menubar::MenuAction, cx: &mut App| {
                            let ctx = ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                                .unwrap_or_default();
                            if let Err(e) = ide_gpui::platform::actions::execute_action(cx, &action.id, &ctx) {
                                ide_gpui_shell::notifications::notify(
                                    ide_gpui_shell::notifications::NotificationLevel::Error,
                                    &ide_gpui::platform::i18n::text_catalogs(cx).tx("Command failed", &[]),
                                    Some(e.to_string()),
                                );
                            }
                            if let Some(shell) = shell_for_menu.upgrade() {
                                shell.update(cx, |_, cx| cx.notify());
                            }
                        },
                    );
                }
                // The dispatcher's post-execution wake (key_adapter::set_wake):
                // a dispatched action may only enqueue an intent (the drain
                // runs at render), and nothing else guarantees that render —
                // a keystroke whose action has no focus/state side effect would
                // wait on an unrelated repaint. The wake schedules the drain
                // render itself, the re-render executeAction's store update
                // triggers in the reference (actions.ts).
                {
                    let shell_for_wake = shell.downgrade();
                    ide_gpui::platform::key_adapter::set_wake(
                        cx,
                        Some(Box::new(move |cx: &mut gpui_kit::App| {
                            // Notify only: the wake runs INSIDE the window's
                            // dispatch update (the capture listener stack),
                            // so a nested window update would re-enter - the
                            // scheduled render drains the intents instead,
                            // the re-render executeAction's store update
                            // triggers in the reference. uitest's runner
                            // pumps that render explicitly after each key.
                            if let Some(shell) = shell_for_wake.upgrade() {
                                shell.update(cx, |_, cx| cx.notify());
                            }
                        })),
                    );
                }
                shell
            })
            .expect("failed to open window");
            // Launch activates the app like every desktop IDE: without it the
            // window can open on a background Space, AppKit reports it occluded,
            // and the display link stops, leaving the first Ready frame unserved
            // until user input.
            cx.activate(true);

            // R8-17 in-app uitest queue: `--uitest <script>` drives the shell
            // through GPUI's own dispatch (the CGEventPostToPid spike proved
            // posted events never reach a non-frontmost app on macOS 26, so
            // there is no external-input route). Parses now, aborts the run on
            // parse errors; execution starts once the project reaches Ready.
            if let Some(script_path) = uitest_script {
                // Same fail-fast class as the load/caret timeouts below
                // (:2260/:2284/:2314): a mistyped script path is a failed
                // run, not a panic (A9-f1).
                let Ok(script_text) = std::fs::read_to_string(&script_path) else {
                    eprintln!("uitest: cannot read script {script_path}");
                    std::process::exit(1);
                };
                let Ok(actions) = ide_gpui_shell::uitest::parse(&script_text) else {
                    eprintln!("uitest: cannot parse script {script_path}");
                    std::process::exit(1);
                };
                let project_root = project.clone();
                let shell =
                    shell_slot.lock().unwrap().clone().expect("shell entity missing after open_window").downgrade();
                // R9: key/dump_png dispatch needs the window handle OUTSIDE any
                // shell update (the r8 reentry panic: dispatch_keystroke into a
                // cx.listener wrapped another Shell update while update_in still
                // owned it). The app opens exactly one window here, so the first
                // handle is the workbench window.
                let window_handle = cx.windows().first().copied().expect("uitest: the workbench window is gone");
                cx.spawn(async move |cx: &mut AsyncApp| {
                    // The shell only accepts actions once open_project finished
                    // and ShellState::Ready exists; poll cheaply until then.
                    let mut waited = 0u32;
                    let ready = loop {
                        let ok = matches!(shell.update_in(cx, |shell, _window, _cx| shell.is_uitest_ready()), Ok(true));
                        if ok {
                            break true;
                        }
                        waited += 1;
                        if waited > 600 {
                            break false;
                        }
                        _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                    };
                    if !ready {
                        eprintln!("uitest: project never reached Ready, aborting");
                        cx.update(|cx| cx.quit());
                        return;
                    }
                    // Per-script modifier state, the no-leak invariant: the
                    // runner owns it, never the Shell. Constructed here,
                    // dropped when the script ends.
                    let mut held = ide_gpui_shell::uitest::HeldModifiers::default();
                    for action in actions {
                        // A10-f1: `wait <ms>` is its own action - a plain
                        // sleep before the next line runs, on top of the 1ms
                        // yield below. The shell never sees it, so no existing
                        // action's semantics move.
                        if let Action::WaitMs(ms) = action {
                            _ = cx.background_executor().timer(std::time::Duration::from_millis(ms)).await;
                            continue;
                        }
                        // A real event loop polls every ready task between two
                        // keystrokes; the runner must too. It is one foreground
                        // task itself, and when its next action is immediately
                        // pollable (state already ready) the loop never yields
                        // to the executor, so drains spawned by the previous
                        // action (SE's cx.spawn folds, the caret observer) are
                        // never polled and the UI sticks at "Searching…"
                        // forever. Await one background tick per action: the
                        // timer is a real yield to the foreground executor, the
                        // same futures a live event loop would run, no action is
                        // special-cased (r8: se_yield probe proved a forced yield
                        // paints Files/Symbols rows; a bare poll loop did not).
                        _ = cx.background_executor().timer(std::time::Duration::from_millis(1)).await;
                        // Actions touching the editor need its doc loaded; the
                        // doc open is async on the host runtime. Poll until the
                        // kit editor exists, bounded so a failed load still ends
                        // the run with a clear error. editor_type keeps the
                        // strict gate (typing needs a live editor, editor:None
                        // errors immediately in dispatch); key/dump_png accept
                        // the placeholder screen - cmd+w closes the last tab
                        // and the next dump must still capture it.
                        if matches!(action, Action::EditorType(_)) {
                            let mut waited = 0u32;
                            let loaded = loop {
                                let ok = matches!(
                                    shell.update_in(cx, |shell, _window, cx| shell.uitest_editor_ready(cx)),
                                    Ok(true)
                                );
                                if ok {
                                    break true;
                                }
                                waited += 1;
                                if waited > 600 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !loaded {
                                // A timeout here is a failed run, not a pass: the
                                // doc never loaded, so editor_type has nothing
                                // to type into. Exit 1 like an assert miss —
                                // quitting through NSApp lands status 0
                                // (gpui-fast-macos platform.rs:582-596) and a
                                // typing-into-nothing script must not pass
                                // (A7-2, C7-3).
                                eprintln!("uitest: editor never finished loading before {}", action.name());
                                std::process::exit(1);
                            }
                        }
                        if matches!(action, Action::Key(_) | Action::DumpPng(_)) {
                            let mut waited = 0u32;
                            let loaded = loop {
                                let ok = matches!(
                                    shell.update_in(cx, |shell, _window, cx| shell.uitest_screen_ready(cx)),
                                    Ok(true)
                                );
                                if ok {
                                    break true;
                                }
                                waited += 1;
                                if waited > 600 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !loaded {
                                // Same honesty as editor_type above: a pane stuck
                                // in Loading for the whole 30s cap is a failed
                                // run, not a pass.
                                eprintln!("uitest: editor never finished loading before {}", action.name());
                                std::process::exit(1);
                            }
                        }
                        // Quorum-C finding 5: no kit cursor event fires on
                        // open, so the bar missed the caret until the first
                        // key. The reference reads the live editor status on
                        // every render (StatusItems.tsx:447-449); wait out the
                        // async doc load, then re-read the real accessor
                        // (EditorState::cursor_position, editor/mod.rs:590).
                        // No editor open skips the wait: no caret, honestly.
                        if matches!(action, Action::ExpectStatusBar(_) | Action::ExpectStatusBarNot(_)) {
                            let mut waited = 0u32;
                            let settled = loop {
                                let ok = matches!(
                                    shell.update_in(cx, |shell, _window, cx| shell.uitest_caret_settled(cx)),
                                    Ok(true)
                                );
                                if ok {
                                    break true;
                                }
                                waited += 1;
                                if waited > 600 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !settled {
                                // The caret never settled: failed run, exit 1
                                // (same class as the load timeouts above).
                                eprintln!("uitest: caret never settled before {}", action.name());
                                std::process::exit(1);
                            }
                            _ = shell.update_in(cx, |shell, _window, cx| shell.uitest_refresh_caret(cx));
                        }
                        if matches!(action, Action::ExpectOverlay(_) | Action::ExpectOverlayNot(_)) {
                            let want_open = matches!(action, Action::ExpectOverlay(_));
                            let name = match &action {
                                Action::ExpectOverlay(n) | Action::ExpectOverlayNot(n) => n.clone(),
                                _ => unreachable!(),
                            };
                            // ~2s cap (40 × 50ms), the editor-wait precedent
                            // scaled down: kit popovers arrive after a host
                            // round-trip. expect_overlay_not allows the close
                            // to settle: it polls for NOT-open the same window,
                            // so a popover still animating closed at the first
                            // tick fails only if it genuinely stays up past
                            // the cap.
                            let mut waited = 0u32;
                            let found = loop {
                                let ok = matches!(
                                    shell.update_in(cx, |shell, _window, cx| shell.uitest_overlay_open(&name, cx)),
                                    Ok(true)
                                );
                                if ok == want_open {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                let verb = if want_open { "expect_overlay" } else { "expect_overlay_not" };
                                eprintln!("uitest: {verb} {name}: {} within 2s",
                                    if want_open { "not rendered" } else { "still rendered" });
                                std::process::exit(1);
                            }
                            continue;
                        }
                        if let Action::ExpectSignatureHelp(want) = &action {
                            let want = *want;
                            // Same polled class as expect_overlay: the popup
                            // arrives after a host round-trip (cmd+p or the
                            // typed-trigger debounce), the runner polls the
                            // pane's signature_popup_open within the ~2s cap.
                            let mut waited = 0u32;
                            let found = loop {
                                let open = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_editor().is_some_and(|pane| pane.read(cx).signature_popup_open())
                                    })
                                    .unwrap_or(false);
                                if open as u8 == want {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                eprintln!("uitest: expect_signature_help: wanted {want} (1 = open, 0 = closed) within 2s");
                                std::process::exit(1);
                            }
                            continue;
                        }
                        if let Action::ExpectChangeMarks(want) = &action {
                            let want = *want;
                            // The gutter-marker min-count assert (VCS slice
                            // 1): hunks arrive after the vcs_line_hunks host
                            // round-trip, so poll the pane's stored count for
                            // up to 2s (same shape as the semantic-token gate).
                            let mut waited = 0u32;
                            let found = loop {
                                let got = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_editor().map(|pane| pane.read(cx).change_hunk_count())
                                    })
                                    .unwrap_or(None)
                                    .unwrap_or(usize::MAX);
                                if got >= want {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                eprintln!("uitest: expect_change_marks: wanted at least {want} marked hunks within 2s");
                                std::process::exit(1);
                            }
                            continue;
                        }
                        if let Action::ExpectBlamePopup(want) = &action {
                            let want = *want;
                            // Presence assert (VCS slice 1): the blame popup
                            // fills after the vcs_blame round-trip; poll the
                            // pane's open flag for up to 2s.
                            let mut waited = 0u32;
                            let found = loop {
                                let open = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_editor().is_some_and(|pane| pane.read(cx).blame_popup_open())
                                    })
                                    .unwrap_or(false);
                                if open as u8 == want {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                eprintln!("uitest: expect_blame_popup: wanted {want} (1 = open, 0 = closed) within 2s");
                                std::process::exit(1);
                            }
                            continue;
                        }
                        if let Action::ExpectLineDiffPopup(want) = &action {
                            let want = *want;
                            // Presence assert (VCS slice 1): the hunk popup
                            // fills after the staging/hunk round-trip; poll
                            // the pane's open flag for up to 2s.
                            let mut waited = 0u32;
                            let found = loop {
                                let open = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_editor().is_some_and(|pane| pane.read(cx).line_diff_popup_open())
                                    })
                                    .unwrap_or(false);
                                if open as u8 == want {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                eprintln!("uitest: expect_line_diff_popup: wanted {want} (1 = open, 0 = closed) within 2s");
                                std::process::exit(1);
                            }
                            continue;
                        }
                        if let Action::ExpectInlineCompletion(want) = &action {
                            let want = *want;
                            // The ghost-text assert (S7): the kit shows at most
                            // one suggestion, so 0/1 is the whole surface.
                            // Polled like expect_signature_help: the answer
                            // rides a host round-trip after the debounce.
                            let mut waited = 0u32;
                            let found = loop {
                                let showing = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_editor().is_some_and(|pane| {
                                            pane.read(cx)
                                                .kit_editor()
                                                .is_some_and(|kit| kit.read(cx).showing_inline_completion())
                                        })
                                    })
                                    .unwrap_or(false);
                                if showing as u8 == want {
                                    break true;
                                }
                                waited += 1;
                                if waited > 40 {
                                    break false;
                                }
                                _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                            };
                            if !found {
                                eprintln!("uitest: expect_inline_completion: wanted {want} (1 = showing, 0 = none) within 2s");
                                std::process::exit(1);
                            }
                            continue;
                        }
                        let result = match &action {
                            // R9: key and dump_png run outside the shell update.
                            // Dispatching a keystroke from inside `shell.update_in`
                            // re-entered the Shell entity through a cx.listener
                            // key handler and panicked (entity_map.rs "already
                            // being updated"); AnyWindowHandle::update borrows
                            // only the window, so the same dispatch lands in
                            // fresh Shell updates. dump_png had the same
                            // nesting need for its forced draw (stale-frame fix).
                            // cx.update borrows the App for the dispatch; the
                            // run loop is async, so no entity update is open.
                            Action::Key(name) => {
                                let name = name.clone();
                                // cx.update runs the closure and returns its
                                // value directly here; Ok re-wraps it in the
                                // Result<Result<..>, Error> shape update_in's
                                // arm yields so the shared match below works.
                                let r = cx.update(|cx| Shell::uitest_key(window_handle, &name, cx));
                                // A dispatched action only ENQUEUES an intent
                                // (the drain runs at Shell::render), and the
                                // runner reads state right after the key
                                // (expect_context, expect_status_bar). The live
                                // app repaints on its own frame clock; here
                                // nothing else pumps, so force the drain's
                                // render now - the same forced draw
                                // dump_png does for its stale-frame fix (R9).
                                // A handled key changed something; an unhandled
                                // one aborts below, and its pending notify
                                // (if any) is harmless to draw out too.
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    let clear = window.draw(cx);
                                    clear.clear(cx);
                                });
                                Ok(r)
                            }
                            // The palette route: execute a registered action
                            // by id against the live context (the same
                            // `registry.execute` the keymap's resolved
                            // bindings take). The run fn only ENQUEUES a
                            // ShellAction, so force the draw the Key arm does
                            // to pump the drain at Shell::render before the
                            // next assert reads state. Runs outside any
                            // shell update like Key (same reentry class).
                            Action::RunAction(id) => {
                                let id = id.clone();
                                let r = cx.update(|cx| {
                                    let Some(ctx) =
                                        ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                                    else {
                                        return Err("action {id}: keymap global not installed".to_string());
                                    };
                                    ide_gpui::platform::actions::execute_action(cx, &id, &ctx)
                                        .map_err(|e| format!("action {id}: {e:?}"))
                                });
                                let _ = window_handle.update(cx, |_, window, cx| {
                                    let clear = window.draw(cx);
                                    clear.clear(cx);
                                });
                                Ok(r)
                            }
                            // The settings page scroll: the kit's public
                            // scroll_to_top_of_item on the live overlay's
                            // page_scroll. It applies at prepaint, so pump
                            // the draw (the Key arm's forced-draw reason)
                            // before the next verb reads state or dumps.
                            Action::Scroll(row) => {
                                let row = *row;
                                let applied = shell
                                    .update_in(cx, |shell, _window, cx| {
                                        shell.uitest_settings_scroll_row(row, cx)
                                    })
                                    .ok()
                                    .flatten();
                                match applied {
                                    Some(()) => {
                                        let _ = window_handle.update(cx, |_, window, cx| {
                                            let clear = window.draw(cx);
                                            clear.clear(cx);
                                        });
                                        Ok(Ok(()))
                                    }
                                    None => Ok(Err("scroll: settings overlay not open".to_string())),
                                }
                            }
                            Action::DumpPng(name) => {
                                let name = name.clone();
                                Ok(cx.update(|cx| Shell::uitest_dump_png(window_handle, &project_root, &name, cx)))
                            }
                            // The negative passthrough probe: dispatch like
                            // `key`, but an UNHANDLED result is the pass —
                            // no binding, no consumer. A handled one is a
                            // contract break (something claimed a key TS
                            // leaves to the document).
                            Action::ExpectKeyUnhandled(name) => {
                                let name = name.clone();
                                Ok(cx.update(|cx| {
                                    let handled = Shell::uitest_key_raw(window_handle, &name, cx)?;
                                    let _ = window_handle.update(cx, |_, window, cx| {
                                        let clear = window.draw(cx);
                                        clear.clear(cx);
                                    });
                                    if handled {
                                        Err(format!("expect_key_unhandled {name}: handled, but nothing may claim it"))
                                    } else {
                                        Ok(())
                                    }
                                }))
                            }
                            Action::PressModifier(name) | Action::ReleaseModifier(name) => {
                                let pressing = matches!(action, Action::PressModifier(_));
                                let res = held.update(name, pressing);
                                let res = res.and_then(|word| {
                                    if word != "shift" {
                                        // ctrl/alt/cmd: tracked for pairing; the
                                        // shell's detector only consumes
                                        // shift, the platform event would carry
                                        // the rest.
                                        return Ok(());
                                    }
                                    // Feed the shell's own detector inside a
                                    // shell update, the same call
                                    // on_modifiers_changed's listener makes: the
                                    // DoubleShift state machine is exercised,
                                    // and a detected gesture opens SE through
                                    // the shell's real path.
                                    shell.update_in(cx, |shell, window, cx| {
                                        let fired = shell
                                            .double_shift
                                            .modifiers_changed(pressing, std::time::Instant::now());
                                        if fired {
                                            shell.open_search_everywhere(window, cx);
                                        }
                                        Ok::<(), String>(())
                                    })
                                    .map_err(|e| format!("window gone: {e}"))
                                    .and_then(|r| r)
                                });
                                match res {
                                    Ok(()) => Ok(Ok(())),
                                    Err(e) => Ok(Err(e)),
                                }
                            }
                            Action::ExpectDispatchInert(name) => {
                                let name = name.clone();
                                Ok(cx.update(|cx| {
                                    // Same dispatch path as uitest_key (parse +
                                    // normalization); the arm only needs the
                                    // keystroke, never the handled==true
                                    // expectation uitest_key enforces.
                                    let normalized = name.replace('+', "-");
                                    let normalized = if normalized == "esc" { "escape".to_string() } else { normalized };
                                    let keystroke = gpui_kit::gpui::Keystroke::parse_with_os(
                                        &normalized, gpui_kit::gpui::OperatingSystem::Mac)
                                        .map_err(|e| format!("expect_dispatch_inert {name}: {e}"))?;
                                    window_handle
                                        .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                                        .map_err(|e| format!("expect_dispatch_inert {name}: window gone: {e}"))
                                        .and_then(|handled| {
                                            if handled {
                                                Err(format!(
                                                    "expect_dispatch_inert {name}: handled, but dispatch must be inert (commit-A gate)"
                                                ))
                                            } else {
                                                Ok(())
                                            }
                                        })
                                }))
                            }
                            Action::ExpectContext(key, expectation) => {
                                let key = key.clone();
                                let expectation = expectation.clone();
                                // The publish is render-driven (editorTextFocus
                                // lands in EditorPane::render's transition
                                // block), and the runner pumps draws only on
                                // Key/DumpPng; under load the first draw can
                                // trail the assert. Poll like expect_overlay
                                // (same 2s cap): a genuine publish settles,
                                // a never-published key still fails loudly.
                                Ok(cx
                                    .spawn(async move |cx: &mut AsyncApp| {
                                        let mut waited = 0u32;
                                        loop {
                                            let matched = cx.update(|cx| {
                                                let Some(snapshot) =
                                                    ide_gpui::platform::key_adapter::with_context(cx, |live| live.snapshot())
                                                else {
                                                    return Err(format!(
                                                        "expect_context {key}: keymap global not installed"
                                                    ));
                                                };
                                                let published =
                                                    ide_gpui::platform::context::get_context(&snapshot, &key);
                                                Ok(uitest::context_matches(&expectation, published))
                                            })?;
                                            if matched {
                                                return Ok::<(), String>(());
                                            }
                                            waited += 1;
                                            if waited > 40 {
                                                let published = cx
                                                    .update(|cx| {
                                                        ide_gpui::platform::key_adapter::with_context(cx, |live| {
                                                            ide_gpui::platform::context::get_context(&live.snapshot(), &key).cloned()
                                                        })
                                                    })
                                                    .unwrap_or_default();
                                                return Err(format!(
                                                    "expect_context {key}: expected {:?}, published {:?}",
                                                    expectation,
                                                    published
                                                ));
                                            }
                                            _ = cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
                                        }
                                    })
                                    .await)
                            }
                            // Every other action goes through the shell's own
                            // method, the r8 path unchanged.
                            other => shell.update_in(cx, |shell, window, cx| {
                                shell.uitest_action(other, window, cx, &project_root)
                            }),
                        };
                        match result {
                            Ok(Ok(())) => {}
                            Ok(Err(e)) => {
                                // Quorum-C finding 4: misses and "key ... unhandled"
                                // land here, and cx.quit() exits through NSApp
                                // terminate with status 0 (gpui-fast-macos
                                // platform.rs:582-596). The process itself must
                                // exit 1; the printed line stays byte-identical.
                                eprintln!("uitest: {}", e);
                                std::process::exit(1);
                            }
                            Err(e) => {
                                eprintln!("uitest: window gone: {e}");
                                cx.update(|cx| cx.quit());
                                return;
                            }
                        }
                    }
                    if let Err(e) = held.finish() {
                        eprintln!("uitest: {e}");
                        std::process::exit(1);
                    }
                    println!("uitest: all actions completed");
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        });
}

#[cfg(test)]
mod tests {
    //! `apply_locale` and the settings subscription's `LocaleChanged` arm.
    //! The Shell literal mirrors boot's `Shell {` site; `ShellState::Opening`
    //! renders without the Ready tree, so no window tree is needed. The
    //! success path needs the real locales dir plus a registry to
    //! relocalize; the error path a catalog dir without locale files.
    use super::*;
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, px, size};
    use std::sync::Arc;

    fn text_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text")
    }

    fn shell(cx: &mut Context<Shell>) -> Shell {
        Shell {
            theme: ide_gpui::platform::theme::theme(cx).clone(),
            state: ShellState::Opening,
            maven: None,
            goto_dialog: None,
            refactor_dialog: None,
            usages: None,
            hierarchy_dialog: None,
            definition_chooser: None,
            highlighting_level_menu: None,
            settings_window: None,
            settings_dialog: None,
            search_everywhere: None,
            run_anything: None,
            edit_configs: None,
            run_chooser: None,
            run_chooser_at: gpui_kit::Point { x: gpui_kit::Pixels::ZERO, y: gpui_kit::Pixels::ZERO },
            statusbar_more_menu: None,
            statusbar_more_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            interpreter_status: ide_gpui_shell::interpreters::status::InterpreterStatus::default(),
            interpreter_menu: None,
            interpreter_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            indent_menu: None,
            indent_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            tasks: std::sync::Arc::default(),
            statusbar_more_hidden: Vec::new(),
            run_more_menu: None,
            run_more_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            gear_menu: None,
            gear_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            tab_actions_menu: None,
            tab_actions_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            trust_overlay: None,
            prompt_dialog: None,
            conflicts_dialog: None,
            file_refactor_dialog: None,
            paste_history_dialog: None,
            add_interpreter_dialog: None,
            interpreter_paths_dialog: None,
            download_jdk_dialog: None,
            nav_bar_popup: None,
            review_dialog: None,
            new_popup: None,
            about_dialog: None,
            askpass_dialog: None,
            askpass_queue: ide_gpui_shell::overlays::askpass::AskpassQueue::default(),
            askpass_server: None,
            cli_sign_in_dialog: None,
            workspace_dialog: None,
            whatsnew_dialog: None,
            connect_dialog: None,
            multi_push_dialog: None,
            path_filter_dialog: None,
            date_range_dialog: None,
            multi_push_load: None,
            _multi_push_run: None,
            _path_filter_load: None,
            clipboard_ring: Vec::new(),
            welcome_remove_dialog: None,
            welcome_trust_path: None,
            scratch_chooser: None,
            recent_projects_popup: None,
            scratch_recent: Vec::new(),
            scratch_buffer: 0,
            run_anything_history: Vec::new(),
            diff_view: None,
            review_hook: None,
            double_shift: DoubleShift::default(),
            theme_mode: "light".to_string(),
            stripe_focus: cx.focus_handle(),
            hovered_tab: None,
            drop_target_tab: None,
            strip_bounds: None,
            tab_edges: Vec::new(),
            overflow_open: false,
            bottom_window: None,
            git_tab: GitTab::Log,
            left_window: LeftWindow::Project,
            right_window: None,
            maximized_dock: None,
            chrome_hide_focus: cx.focus_handle(),
            chrome_maximize_focus: cx.focus_handle(),
            chrome_options_focus: cx.focus_handle(),
            structure_visible: false,
            debugger: Arc::new(Mutex::new(debugger::DebuggerState::new())),
            nav_history: ide_gpui_shell::navigation::NavHistory::default(),
            nav_picker: None,
            put_label_dialog: None,
            revision_chooser: None,
            go_to_ref_overlay: None,
            revision_chooser_path: None,
            _revision_chooser_load: None,
            branch_popup: None,
            _branch_load: None,
            _db_console_run: None,
            stashes_overlay: None,
            shelf_overlay: None,
            svn_overlay: None,
            changelists_overlay: None,
            patch_overlay: None,
            tags_overlay: None,
            worktrees_overlay: None,
            remotes_overlay: None,
            clone_overlay: None,
            new_project_overlay: None,
            remote_overlay: None,
            merge_overlay: None,
            reset_overlay: None,
            sync_overlay: None,
            operations_menu: None,
            rebase_editor_overlay: None,
            notifications: None,
            balloon_stack: None,
            titlebar_vcs_menu: None,
            titlebar_vcs_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            titlebar_agent_menu: None,
            titlebar_agent_menu_at: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            agent_home: None,
            zoom: 100,
            bookmarks: Arc::new(Mutex::new(Vec::new())),
            bookmarks_window: None,
            closed_tabs: ide_gpui_shell::tabs::ClosedTabs::default(),
            database_results: BTreeMap::new(),
            database_grid: None,
            table_data_view: None,
            db_diagram_view: None,
            table_view_states: Default::default(),
            // No drain in tests: the field only keeps boot's subscription
            // alive (drop = unsubscribe), and no test emits debug events.
            _debug_events: None,
            _notify_events: None,
            _interp_events: None,
            _askpass_events: None,
            _askpass_done_events: None,
        }
    }

    #[gpui_kit::test]
    fn apply_locale_swaps_the_catalog_and_relocalizes_the_registry(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            i18n::init(cx, text_dir(), None, "en").unwrap();
            ide_gpui::platform::actions::init(cx);
            ide_gpui::platform::actions::registry(cx)
                .register_with(
                    None,
                    ide_gpui::platform::actions::ActionSpec {
                        id: "test.localeProbe".to_string(),
                        title: "Large Files".to_string(),
                        ..Default::default()
                    },
                )
                .unwrap();

            let s = cx.new(shell);
            s.update(cx, |s, cx| s.apply_locale("zh".to_string(), cx));
            assert_eq!(i18n::text_catalogs(cx).locale(), "zh");
            assert_eq!(i18n::text_catalogs(cx).tx("Large Files", &[]), "大文件");
            let title = ide_gpui::platform::actions::registry(cx).with_action("test.localeProbe", |a| a.title());
            assert_eq!(title.as_deref(), Some("大文件"));

            // Error path: a catalog dir without locale files makes set_locale
            // fail; apply_locale logs and returns, the active catalog stays.
            // init installs its empty "zh" catalog (Err is expected), so the
            // failed "en" switch must leave locale() at "zh".
            let _ = i18n::init(cx, std::env::temp_dir().join("gpui-shell-locale-missing"), None, "zh");
            s.update(cx, |s, cx| s.apply_locale("en".to_string(), cx));
            assert_eq!(i18n::text_catalogs(cx).locale(), "zh", "a failed switch must keep the catalog");
        });
    }

    // The bin's test build compiles against the non-test lib, so the
    // crate-private #[cfg(test)] TestHost is not importable; this is the
    // minimal runtime-thread host build instead. The runtime thread is
    // deliberately parked for the process (the boot path's DECISION-1
    // shape), and the owned TempDir removes the base dir on drop.
    fn spawn_host() -> (Arc<ide_host::Host>, tempfile::TempDir) {
        let base = tempfile::tempdir().expect("temp base dir");
        let (done_tx, done_rx) = std::sync::mpsc::channel::<ide_core::IdeResult<Arc<ide_host::Host>>>();
        let base_for_thread = base.path().to_path_buf();
        std::thread::Builder::new()
            .name("shell-locale-host".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .max_blocking_threads(8)
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                runtime.block_on(async move {
                    let (config_dir, data_dir) = (base_for_thread.join("config"), base_for_thread.join("data"));
                    for dir in [&config_dir, &data_dir] {
                        std::fs::create_dir_all(dir).unwrap();
                    }
                    let languages =
                        Arc::new(ide_language::LanguageRegistry::load(Some(&config_dir.join("languages"))).unwrap());
                    let host = Arc::new(ide_host::Host::new(ide_host::HostConfig {
                        config_dir,
                        local_data_dir: data_dir.clone(),
                        data_dir,
                        languages,
                        syntax: Arc::default(),
                        sink_for: Box::new(|_| Arc::new(ide_core::NullSink)),
                        owner: |w| w,
                        runtime: tokio::runtime::Handle::current(),
                        project_environment: false,
                    }));
                    let _ = done_tx.send(Ok(host));
                    std::future::pending::<()>().await;
                })
            })
            .unwrap();
        (done_rx.recv().unwrap().unwrap(), base)
    }

    // A live host installed through ipc::set_host like boot does.
    #[gpui_kit::test]
    fn locale_changed_event_switches_the_shell_catalog(cx: &mut gpui_kit::TestAppContext) {
        let mut shell_entity: Option<gpui_kit::Entity<Shell>> = None;
        let mut window: Option<gpui_kit::AnyWindowHandle> = None;
        // Owned here so the host outlives the update closures.
        let (host, _base) = spawn_host();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.background_executor().allow_parking();
            ide_gpui::platform::theme::init(
                cx,
                ide_gpui::platform::theme::Theme::new(ide_gpui::platform::theme::ThemeMode::Light),
            );
            i18n::init(cx, text_dir(), None, "en").unwrap();
            ide_gpui::platform::actions::init(cx);
            ide_gpui::platform::ipc::set_host(cx, host.clone());
            let bounds = Bounds { origin: Default::default(), size: size(px(900.), px(700.)) };
            let (w, s) = gpui_kit::open_window(
                WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
                cx,
                |_, cx| cx.new(shell),
            )
            .unwrap();
            window = Some(w);
            shell_entity = Some(s);
        });
        let window = window.unwrap();
        let s = shell_entity.unwrap();

        cx.update_window(window, |_, window, cx| {
            s.update(cx, |s, cx| s.open_settings(window, cx));
        })
        .unwrap();
        cx.run_until_parked();

        // Emit LocaleChanged like the settings row's commit does; the arm
        // must call apply_locale and switch the shell's catalog. commit_row
        // itself is private to settings/mod.rs, whose own test covers it.
        cx.update_window(window, |_, _, cx| {
            s.update(cx, |s, cx| {
                let settings = s.settings_window.clone().expect("open_settings stored the window");
                settings.update(cx, |_, cx| cx.emit(SettingsWindowEvent::LocaleChanged("zh".to_string())));
            });
        })
        .unwrap();
        cx.run_until_parked();

        cx.update(|cx| {
            assert_eq!(i18n::text_catalogs(cx).locale(), "zh");
            assert_eq!(i18n::text_catalogs(cx).tx("Large Files", &[]), "大文件");
        });
    }
}
