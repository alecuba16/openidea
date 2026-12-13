//! Commit-B action registrations (root-migration-spec §1c/§4, diff-plan B1-B3).
//!
//! The 26 ActionSpecs the key adapter dispatches once `key_adapter::enable`
//! runs at the flip. Every `run` handler is a pure push onto the
//! [`SHELL_ACTIONS`] queue — `RunFn` has no window/cx
//! (platform/actions.rs:40), so the Shell (main.rs, root lane) drains at
//! render time and owns every window-taking call. Titles are the TS
//! registrations' literals: wave-4's tx() sweep turns them into catalog keys
//! (textCatalog.test.ts's Rust literal scan counts them as used meanwhile).
//!
//! Explicit non-registrations (registrations.md §5, grep-verifiable):
//! `navigate.searchEverywhere` (double-Shift stays the shell's
//! `on_modifiers_changed` MERGE feed), `toolwindow.focusEditor` (preset
//! Escape must pass through to the root cascade, criterion 8).

use crate::search_everywhere::SeCategory;
use crate::splits::SplitEdge;
use gpui_kit::App;
use ide_dap::StepKind;
use ide_gpui::platform::actions::{self, ActionSpec};
use ide_lsp::types::GotoKind;
use std::path::PathBuf;
use std::sync::Mutex;

/// The when clause every editor-scoped action shares, the TS registration's
/// `EDITOR_WHEN` verbatim (editor/core/actions.ts:185).
const EDITOR_WHEN: &str = "textEditorActive && (editorFocus || !toolWindowFocus)";

/// Tab cycling's clause, TS's `TABS_WHEN` verbatim (actions.ts:184).
const TABS_WHEN: &str = "editorTabsOpen && !toolWindowFocus";

/// The text-action clause, TS's `TEXT_WHEN` verbatim (actions.ts:196-198):
/// Find Action keeps text actions runnable while a popup holds focus, so it
/// is wider than EDITOR_WHEN.
const TEXT_WHEN: &str = "editorTextFocus || textEditorActive && popupOpen && !toolWindowFocus && !suspendEditorKeys && !embeddedEditorFocus";

/// An intent a `run` handler queues for the Shell. Payloads per the prereq
/// precheck (macaque's three findings, absorbed): the queue stays
/// `RunFn`-shaped (no window/cx at push time), the drain (main.rs render
/// site, root lane) maps each variant to the removed local arm's body.
///
/// - `ChooseRunConfig` carries no payload on purpose: the drain looks up
///   the run pane itself (`ShellState::Ready { run, .. }`), then
///   `show_bottom_window(Run)` + `run.choose_config` — the two-step the
///   main.rs:1667 arm performed inline.
/// - `request_goto_line_dialog` (editor/mod.rs:723) takes cx WITHOUT
///   window; the asymmetry lives at the drain, not here — the drain site
///   has window anyway and skips passing it for this variant.
/// - The editor-pane variants take their second hop at the drain via
///   `ShellState::Ready { editor, .. }` — all pane handlers are private,
///   so the drain forwards, nothing here reaches around.
/// - `code.completion` has NO shell method by design: the drain hops to
///   the pane's kit-owned `EditorState`
///   (`editor.update(cx, |state, cx| state.show_completions(window, cx))`,
///   gpui-base completions.rs:324) — kit owns the popup, not the shell.

#[derive(Clone, Debug)]
pub enum ShellAction {
    OpenSettings,
    /// file.overrideFileType: the tree's "Override File Type" picker
    /// (OverrideFileTypePopup.tsx), on the tree's selected file.
    OverrideFileType,
    /// file.revertFileTypeOverride: back to the detected type
    /// (fileTypesRuntime.ts writeOverride(path, null)).
    RevertFileTypeOverride,
    /// project.move (Move File…): opens the Move dialog on the tree's
    /// selected file (FileRefactorDialogs.tsx's MoveDialog).
    MoveSelectedFile,
    /// agents.importSessions (taskActions.ts:319): the Import Sessions
    /// dialog (ImportSessionsDialog.tsx) on external sessions.
    ImportSessions,
    /// project.copyElement (Copy…): opens the Copy dialog on the tree's
    /// selected file (FileRefactorDialogs.tsx's CopyDialog).
    CopySelectedFile,
    /// editor.pasteFromHistory (clipboardHistory's Paste from History,
    /// ⇧⌘V): the ring dialog over the focused editor.
    OpenPasteHistory,
    /// markdown.editorOnly (viewers/index.ts:106): the markdown tab's
    /// Editor Only layout mode.
    MarkdownEditorOnly,
    /// markdown.editorAndPreview: Editor and Preview.
    MarkdownEditorAndPreview,
    /// markdown.previewOnly: Preview Only (the editor pane hides, its
    /// caret keeps driving the preview).
    MarkdownPreviewOnly,
    /// markdown.preview.increaseFontSize (previewFontActions.ts:16):
    /// one zoom step up on the focused preview.
    MarkdownPreviewIncreaseFontSize,
    /// markdown.preview.decreaseFontSize: one zoom step down.
    MarkdownPreviewDecreaseFontSize,
    MarkdownExtractEmbeddedImages,
    /// navigate.navigationBar (core/actions.ts:1790): the breadcrumbs
    /// popup (NavBarPopup.tsx) over the editor's location chain.
    OpenNavBarPopup,
    /// navigate.selectIn (project-tree/actions.ts:272): the Select In
    /// popup over the active editor's file (actions.ts:135).
    OpenSelectInPopup,
    /// mobile.pair (mobile-pairing/index.ts:15-23): the Pair Mobile
    /// Device dialog (PairDialog.tsx).
    OpenPairDialog,
    /// python.addInterpreter (PythonStatus.tsx:290): the Add Python
    /// Interpreter dialog (AddInterpreterDialog.tsx).
    OpenAddInterpreterDialog,
    /// python.showInterpreterPaths (PythonInterpretersPage.tsx:156's
    /// interpreter-paths surface, InterpreterPathsDialog.tsx).
    OpenInterpreterPathsDialog,
    /// python.interpreterSettings (PythonStatus.tsx:287) and
    /// python.interpreterPopup's fallback: Settings › Languages &
    /// Frameworks › Python.
    OpenPythonSettings,
    /// settings.projectStructure / file.projectStructure
    /// (settings/index.ts:85/:101): the settings window's Project
    /// Structure page (ProjectStructurePage.tsx modules + facets).
    OpenProjectStructure,
    /// java.downloadJdk (platform/jdk.ts:11 DOWNLOAD_JDK_ACTION):
    /// the Download JDK dialog (DownloadJdkDialog.tsx).
    OpenDownloadJdkDialog,
    /// project.newFile / project.newInThisDirectory's popup form
    /// (actions.ts:318's showNewPopup, NewPopup.tsx): the typed create.
    OpenNewPopup,
    /// analyze.inspectCode (analysis/index.ts:65): the Inspect Code
    /// scope dialog (AnalysisDialogs.tsx:23).
    OpenInspectCodeDialog,
    /// analyze.locateDuplicates (analysis/index.ts:94): the Locate
    /// Duplicates dialog (AnalysisDialogs.tsx:232).
    OpenDuplicatesDialog,
    /// project.selectOpenedFile (HeaderActions.tsx:116): the active
    /// editor's file revealed in the tree (selectInProjectView).
    TreeSelectOpenedFile,
    /// project.expandSelected (HeaderActions.tsx:124, store.ts:1906):
    /// BFS expansion of the selected dir.
    TreeExpandSelected,
    /// project.collapseAll (HeaderActions.tsx:131, store.ts:2054):
    /// clear the expansion set.
    TreeCollapseAll,
    /// tree.scrollToCenter (toolwindows/actions.ts:282, Tree.tsx
    /// centerSelection): the focused tree's selected row scrolled to
    /// the viewport's middle.
    TreeScrollToCenter,
    /// navigate.headerSource (navigation/index.ts:347): Switch
    /// Header/Source, clangd's counterpart or the same-stem file.
    GotoHeaderSource,
    /// project.renameInline (actions.ts:425): the inline rename editor
    /// over the tree row.
    TreeRenameInline,
    /// project.newFolder (actions.ts:360): the inline New Directory
    /// editor (beginNew("dir")).
    TreeNewFolder,
    /// project.findInFolder (actions.ts:599): Find in Files scoped to
    /// the row's folder.
    FindInFolder,
    /// project.undoMove (actions.ts:441): undo the last file move or
    /// rename and its reference updates.
    UndoFileMove,
    /// project.showHistory (actions.ts:610): Local History for the
    /// row's path.
    ShowLocalHistoryForSelection,
    /// project.openInTerminal (actions.ts:588): the terminal tool
    /// window on the row's folder.
    OpenInTerminalAtSelection,
    /// project.copyReference (actions.ts:550): the Java qualified
    /// name of the selection to the clipboard.
    CopyReferenceOfSelection,
    /// project.refresh (actions.ts:739, reloadAll): rescan the tree
    /// from disk.
    TreeRefresh,
    /// file.editColors (actions.ts:767): Settings on the File Colors
    /// page.
    OpenFileColorsSettings,
    /// templates.new.file (templates/index.ts:88, t.id "file"): the
    /// New Empty File form in the row's folder.
    NewEmptyFile,
    /// vcs.reviewLocalChanges (reviewLocalChanges, checkout/merge
    /// blocked): the changed-files review surface.
    ReviewLocalChanges,
    /// app.about (appActions.ts:101 showAbout): the About dialog.
    OpenAboutDialog,
    /// workspace.create (windows.ts:476): the New Workspace dialog.
    OpenWorkspaceCreate,
    /// workspace.manage (windows.ts:496): the Manage Workspace dialog.
    OpenWorkspaceManage,
    /// remote.connect (remote-dev/index.ts:129): the Connect dialog.
    OpenConnectDialog,
    /// app.whatsNew (whats-new/index.ts:21): the What's New surface.
    OpenWhatsNew,
    /// app.quit (appActions.ts:102 quitApp): close the window; GPUI's
    /// quit exits the process through NSApp terminate.
    Quit,
    /// python.console.show (python-console/index.ts:26): show the
    /// Python Console window.
    ActivatePythonConsole,
    /// python.console.executeSelection (python-console/index.ts:34):
    /// the editor's selection run in the console.
    PythonConsoleExecuteSelection,
    /// python.packages.show (python-packages/index.ts): show the Python
    /// Packages window.
    ActivatePythonPackages,
    /// toolwindow.inspection (analysis/index.ts:38 id "inspection",
    /// anchor bottom, order 36): the Inspection Results window.
    ActivateInspection,
    /// toolwindow.duplicates (analysis/index.ts:49 id "duplicates",
    /// anchor bottom, order 37): the Duplicates window.
    ActivateDuplicates,
    /// toolwindow.pythonConsole (python-console/index.ts id
    /// "pythonConsole", anchor bottom, order 27): the window toggle,
    /// unlike python.console.show which only shows.
    ActivatePythonConsoleWindow,
    /// toolwindow.pythonPackages (python-packages/index.ts id
    /// "pythonPackages", anchor bottom, order 28): the window toggle.
    ActivatePythonPackagesWindow,
    /// toolwindow.database (database/store.ts:87 id "database", anchor
    /// right, order 20): the Database window toggle.
    ActivateDatabaseWindow,
    /// build.buildProject (build/index.ts:81).
    BuildProject,
    /// build.buildModule (build/index.ts:101).
    BuildModule,
    /// build.compileFile (build/index.ts:115, title "Recompile").
    CompileFile,
    /// build.rebuildProject (build/index.ts:130).
    RebuildProject,
    /// build.buildArtifacts (build/index.ts:143).
    BuildArtifacts,
    /// analyze.inspectCode (analysis/index.ts:65): the whole project.
    AnalyzeInspectCode,
    /// analyze.inspectFile (analysis/index.ts:71): the current file.
    AnalyzeInspectFile,
    /// analyze.locateDuplicates (analysis/index.ts:94).
    AnalyzeLocateDuplicates,
    /// code.cleanup (analysis/index.ts:80): the Code Cleanup dialog
    /// (showCodeCleanupDialog) first, like inspectCode.
    OpenCodeCleanupDialog,
    /// code.reformatFiles (analysis/index.ts:88): the Reformat Code
    /// dialog over `{ files, directories }` targets.
    OpenReformatDialog,
    /// find.structural (analysis/index.ts:113): the Structural Search dialog.
    OpenStructuralSearch,
    /// find.replaceStructural (analysis/index.ts:122): the Structural
    /// Replace dialog.
    OpenStructuralReplace,
    /// help.showLog (appActions.ts:29-38 showLog): reveal the app log
    /// file in the platform file manager.
    ShowLog,
    /// app.checkForUpdates (appActions.ts:80-92): the update check flow
    /// (updates.tsx runCheck's slice).
    CheckForUpdates,
    /// help.keymapReference (KeymapReference.tsx showKeymapReference):
    /// the shortcuts sheet over the effective keymap.
    OpenKeymapReference,
    /// file.invalidateCaches (InvalidateCaches.tsx:127): the invalidate
    /// caches dialog.
    OpenInvalidateCaches,
    /// app.installCli (cliCommand.ts:27 installCli).
    InstallCli,
    /// app.uninstallCli (cliCommand.ts:46 uninstallCli).
    UninstallCli,
    /// view.toggleTheme (shellActions.ts:98 toggleTheme): flip the theme
    /// mode between light and dark.
    ToggleTheme,
    /// ssh.configurations (ssh/index.ts:32): Settings › SSH Configurations.
    /// The port has no SSH settings page, the drain arm routes to the
    /// settings window's Version Control page as the honest fallback.
    OpenSshSettings,
    /// vim.toggle (vim/index.ts:76): flips the Vim surface state. No vim
    /// emulation engine or keymap interception exists in this port; the arm
    /// flips the session flag only.
    ToggleVim,
    /// vim.actionList (vim/index.ts:100-105): the Action List overlay
    /// (:actionlist), the string arg seeds the filter.
    OpenVimActionList,
    /// vim.settings (vim/index.ts:86): Settings › Editor › Vim.
    OpenVimSettings,
    /// gh's interactive sign-in (CliSignInDialog with SignInTarget::Gh,
    /// the GithubConnectionGate's button); hidden until the shell's
    /// GitHub gate mounts.
    OpenGhSignIn,
    /// vcs.push with several roots (remoteUi.tsx MultiPushDialog).
    OpenMultiPushDialog,
    /// vcs.filterByPaths (LogFilter's path editor, PathFilterDialog.tsx).
    OpenPathFilterDialog,
    /// vcs.filterByDate (LogFilter's DateFilterPopup).
    OpenDateRangeDialog,
    ActivateProject,
    ActivateFind,
    ActivateRun,
    /// toolwindow.viewMode.<mode> (ToolWindows.tsx:159 VIEW_MODES,
    /// actions.ts:337): one id per mode, the arg is the tool window id.
    SetToolWindowViewMode {
        mode: crate::detached::ToolWindowViewMode,
        id: String,
    },
    /// toolwindow.services (contributions.ts SERVICES_WINDOW): the
    /// Services tool window, the run provider's tree over the run
    /// configurations (run/services.tsx).
    ActivateServices,
    ActivatePorts,
    ActivateGraphQL,
    ActivateHttpClient,
    /// run.services.runAll (services.tsx:707): Run All on the Services
    /// tree's selected group.
    ServicesRunAll,
    /// run.services.restartAll (services.tsx:708).
    ServicesRestartAll,
    /// run.services.stopAll (services.tsx:709).
    ServicesStopAll,
    /// run.services.addType (services.tsx:729): Add Service on the
    /// selected group.
    ServicesAddType,
    /// run.services.hideConfig (services.tsx:739): Remove from Services
    /// on the selected configuration.
    ServicesHideConfig,
    /// docker.refresh (services/index.ts:181): re-read every connection's
    /// snapshot.
    DockerRefresh,
    /// docker.start (services/index.ts:195): start the selected Docker
    /// node's stopped containers (a Compose project through Compose).
    DockerStart,
    /// docker.stop (services/index.ts:204): stop the selected node's
    /// running containers.
    DockerStop,
    /// docker.restart (services/index.ts:214): restart the selected
    /// container or Compose project.
    DockerRestart,
    /// docker.remove (services/index.ts:222): the delete confirm over
    /// the selected object.
    DockerRemove,
    /// docker.openLogInEditor (services/index.ts:252).
    DockerOpenLogInEditor,
    /// docker.toggleStoppedContainers (services/index.ts:322).
    DockerToggleStoppedContainers,
    /// docker.toggleUntaggedImages (services/index.ts:331).
    DockerToggleUntaggedImages,
    /// docker.execShell (services/index.ts:337): a terminal tab running
    /// docker exec in the selected container.
    DockerExecShell,
    /// docker.pullImage (services/index.ts:345): the pull prompt.
    DockerPullImage,
    /// docker.pushImage (ops.ts pushPrompt :172): the Push Image prompt
    /// over the selected image node.
    DockerPushImage,
    /// docker.prune (services/index.ts:352): the prune confirm (arg
    /// target, default system).
    DockerPrune,
    /// docker.composeUp (services/index.ts:363): the Compose target at
    /// the caret runs as a temporary configuration.
    DockerComposeUp,
    ActivateProblems,
    ActivateTodo,
    /// Structure's View Options menu (StructureView.tsx:49-91) and the
    /// expand/collapse toolbar pair: each toggle routes through the pane's
    /// own option state so the menu, action and any keymap agree.
    StructureExpandAll,
    StructureCollapseAll,
    StructureSortAlphabetically,
    StructureSortByVisibility,
    StructureShowFields,
    StructureShowNonPublic,
    StructureShowInherited,
    /// The badge-visibility setting gate (appearance.showToolWindowBadges,
    /// ToolWindows.tsx:381): hidden badges need a repaint of the stripes.
    /// (No drain arm needed: render reads the setting every frame.)
    ActivateStructure,
    ActivateCommit,
    ActivateGit,
    ActivateTerminal,
    /// terminal.new (terminal/index.ts:213): a new session tab, the
    /// pane's toolbar + action both spawn; ⌘T's keyWhen is terminalFocus.
    TerminalNewTab,
    /// terminal.splitRight / terminal.splitDown (terminal/index.ts:326/334,
    /// store.ts:581 splitTab): the reference opens a second tab group
    /// with a new session in the source tab's cwd; the shell's pane is a
    /// flat session list (no GroupLayout yet), so the split honestly
    /// opens the new session as a sibling tab instead, the gap named at
    /// the registration. `true` = down.
    TerminalSplit(bool),
    /// terminal.moveToEditor (terminal/index.ts:192): the active session
    /// re-parents into an editor tab.
    TerminalMoveToEditor,
    /// terminal.clear (terminal/index.ts:402): the active tab's grid
    /// drops its scrollback and screen.
    TerminalClear,
    /// terminal.closeSession (terminal/index.ts:409): the active tab
    /// closes, live session or not.
    TerminalCloseSession,
    /// bookmarks.newList (search/index.ts:587): the bookmark-list naming
    /// prompt over the shared lists.
    BookmarksNewList,
    /// terminal.splitAndMoveRight / terminal.splitAndMoveDown
    /// (terminal/index.ts:342/349): true split-and-move needs the same
    /// GroupLayout; registered inert with the gap named.
    /// terminal.unsplit (terminal/index.ts:356): inert for the same reason.
    /// php.languageLevelPopup (settings/languages/PhpStatus.tsx:168):
    /// the status widget's language-level popup; without a linked
    /// project row the TS falls back to the Languages settings page
    /// (executeAction("file.settings", "languages.php")), the arm opens
    /// the port's PHP settings page.
    OpenPhpSettings,
    /// php.selectLanguageLevel (settings/languages/PhpStatus.tsx:179,
    /// hidden): writes `languages.php.languageLevel` (Project scope); the
    /// port has no arg context, so the arm clears the key (the TS "Auto"
    /// row's empty-string write, PhpStatus.tsx:186).
    PhpSetLanguageLevelAuto,
    ActivateNotifications,
    ActivateEndpoints,
    /// toolwindow.plots (plots/index.ts:4-11): the Plots tool window.
    ActivatePlots,
    /// toolwindow.githubIssues (github/index.ts:421-431): the GitHub
    /// Issues tool window.
    ActivateGithubIssues,
    /// toolwindow.githubActions (github/index.ts:433-438): the GitHub
    /// Actions tool window.
    ActivateGithubActions,
    /// toolwindow.logcat (logcat/index.ts:10-21): the Logcat tool
    /// window.
    ActivateLogcat,
    /// toolwindow.nuget (dotnet/index.ts:48-56): the NuGet Packages tool
    /// window.
    ActivateNuGet,
    /// toolwindow.coverage: open the Coverage tool window
    /// (coverage/index.ts:19 registerToolWindow id "coverage").
    ActivateCoverage,
    /// run.coverage (coverage/index.ts:35): the selected configuration
    /// runs with coverage (executor.ts prepare/collect).
    CoverageRun,
    /// run.coverageContext (coverage/index.ts:44): the context
    /// configuration of the active file runs with coverage; the port
    /// resolves nothing per-caret, so it runs the selected configuration
    /// (the pane's rows do the same).
    CoverageRunContext,
    /// coverage.importReport (coverage/index.ts:56, reports.tsx:59):
    /// the report picker plus coverage_import.
    CoverageImportReport,
    /// coverage.show (coverage/index.ts:86): show the suite and open the
    /// tool window.
    CoverageShow,
    /// coverage.hide (coverage/index.ts:77): hide the suite's coverage.
    CoverageHide,
    /// toolwindow.unitTests (run/index.ts:619-627): the Unit Tests
    /// tool window (stripe "onUse").
    ActivateUnitTests,
    /// unitTests.run (run/index.ts:633): the tests selected in the Unit
    /// Tests window run, or all of them.
    UnitTestsRun,
    /// unitTests.debug (run/index.ts:642): the selected tests debug.
    UnitTestsDebug,
    /// unitTests.refresh (run/index.ts:664): the test projects build
    /// and their tests list again.
    UnitTestsRefresh,
    /// The package-manager dependency rows (BL35): every id routes the
    /// shell's live arm that resolves the manifest and starts the run
    /// (npm.install, go.mod.*, swift.package.*, cocoapods.*,
    /// dart.pub*, flutter.*, xcode.*, php.composerInstall).
    PackageAction {
        id: String,
    },
    RefreshEndpoints,
    ChooseRunConfig,
    RunEditConfigs,
    /// The run family's real chains (run/index.ts): `run.run` starts the
    /// pane's selected config (runSelected, :698), `run.stop` and the
    /// hidden `run.stopProcess` stop the live session (:749/:757),
    /// `run.chooseDebugConfig` and the hidden `run.debugConfig` route
    /// through the Debug pane's pick-or-start (:896/:944),
    /// `run.reloadConfigs` refetches the config list (:1034), and the
    /// hidden `run.createConfig` plus the import rows (:1254/:928/:936)
    /// land on the Edit Configurations dialog: it hosts the import
    /// links; the standalone import overlay is a declared gap at those
    /// rows. The family's remaining ids register inert (vcs.marks
    /// pattern, no variant, no drain arm) with the gap named at each
    /// registration.
    RunStart,
    RunStop,
    /// run.runContext (⌃⇧R) / run.debugContext (⌃⇧D): the active file's
    /// innermost runnable target mapped to its configuration template
    /// (contextRun.ts runContextAction), run or debugged.
    RunContext,
    DebugContext,
    /// run.modifyContext: the resolved template opened in the edit dialog
    /// (modifyContext).
    ModifyContext,
    RunChooseDebugConfig,
    RunReloadConfigs,
    RunOpenEditConfigs,
    AnalyzeStackTrace,
    Rerun,
    CloseTab,
    NextTab,
    PrevTab,
    /// editor.goToTab1-9 / editor.goToLastTab (actions.ts:2001-2016): the
    /// strip position the drain activates.
    GoToTab(crate::tabs::TabPosition),
    OpenSearchEverywhere,
    OpenSearchEverywhereOn(SeCategory),
    RequestGotoLineDialog,
    RequestGotoDefinition,
    /// navigate.typeDeclaration (lsp/actions.ts:477 gotoAction): the
    /// host's goto op with TypeDefinition.
    RequestGotoKind(GotoKind),
    /// code.quickDefinition / code.quickTypeDefinition (hover.ts
    /// quickDefinition): the popup over the goto ask.
    RequestQuickDefinition(GotoKind),
    /// navigate.sourceDefinition (lsp/actions.ts:479): the host's
    /// lsp_source_definition op.
    RequestSourceDefinition,
    RequestShowDiff,
    /// vcs.branches (Branches…, actions.tsx:1151): open the Git
    /// Branches popup over `vcs_branches`.
    OpenBranchesPopup,
    /// vcs.toggleAmend (actions.tsx:510): flips the commit panel's Amend
    /// checkbox; toggled state lives in the panel.
    ToggleAmend,
    /// vcs.commitAndPush (actions.tsx:496): the Commit panel's commit
    /// flow with the push step armed.
    CommitAndPush,
    /// vcs.showMessageHistory (actions.tsx:539): opens the commit
    /// panel's message-history picker.
    ShowMessageHistory,
    /// vcs.reformatCommitMessage (actions.tsx:550): re-wraps the commit
    /// message body to vcs.commit.bodyLimit when limitBody is on.
    ReformatCommitMessage,
    /// vcs.selectAmendTarget (amendTargets.ts:5, hidden): opens the commit
    /// panel's amend-target picker.
    SelectAmendTarget,
    /// vcs.keepAmendCommit (changeOps.tsx:65, hidden): accepts the pending
    /// amend-conflict recovery.
    KeepAmendCommit,
    /// vcs.log.branches.toggleFavorite (logPaneActions.ts:216,
    /// "Mark/Unmark As Favorite", hidden): the branch popup's selected
    /// row toggles its star.
    ToggleBranchFavorite,
    /// vcs.rebaseOntoBranch (branchMenu.ts:217, `Rebase '{cur}' onto
    /// '{b.name}'`): the popup's selected row is the onto target.
    RebaseOntoBranch,
    /// vcs.checkoutAndRebase (actions.tsx:1196, "Checkout and Rebase",
    /// hidden): the popup's selected row checks out and rebases onto the
    /// current branch.
    CheckoutAndRebase,
    /// vcs.log.compareBranches ("Compare with Current", logPaneActions.ts:126,
    /// hidden): the popup's selected row opens the comparison tab.
    CompareBranches,
    /// vcs.log.branches.update ("Update Selected", logPaneActions.ts:198,
    /// hidden): fast-forwards the popup's non-current local branches.
    UpdateBranches,
    /// vcs.newBranch (New Branch…, BranchWidget.tsx:209): open the Create
    /// form of the branches popup (source = HEAD). Runs the popup's own
    /// open when the popup is up; from elsewhere it opens the popup on
    /// the form.
    OpenNewBranchForm,
    /// vcs.stash (Stash Changes…, actions.tsx:1548, A6-1): open the
    /// Stashes overlay on the Stash Changes dialog.
    OpenStashCreate,
    /// vcs.unstash (Unstash Changes…, actions.tsx:1652, A6-1): open the
    /// Stashes overlay on the list (the Unstash dialog's entry point).
    OpenStashList,
    /// vcs.stashSelected (Stash Selected Files…, actions.tsx:1573):
    /// stash the commit panel's checked paths (`vcs_stash_push` paths).
    StashSelected,
    /// vcs.unstashAs (Unstash As…, actions.tsx:1640, hidden): the Stashes
    /// overlay's Unstash dialog on the selected row, As new branch filled.
    UnstashAs,
    /// vcs.stash.showChanges / vcs.stash.showDiff / vcs.stash.compareWithLocal
    /// (actions.tsx:1592/1602/1613, hidden): the selected stash row's views
    /// (Show Changes list, stash-vs-parent diff, stash-vs-local diff).
    StashShowChanges,
    StashShowDiff,
    StashCompareWithLocal,
    /// vcs.clearStashes (Clear Stashes…, actions.tsx:1630, hidden): the
    /// Stashes overlay's Clear danger confirm.
    ClearStashes,
    /// vcs.stageAll (Stage All, actions.tsx:798): stage every unstaged and
    /// untracked row in one `vcs_stage` call.
    StageAll,
    /// vcs.update (Update Project…, actions.tsx:590): pull the current
    /// branch's upstream (the shell's single-root shape).
    UpdateProject,
    /// vcs.toggleCommitAllWhenNothingStaged (actions.tsx:808): flip the
    /// `vcs.commit.commitAllWhenNothingStaged` global setting.
    ToggleCommitAllWhenNothingStaged,
    /// vcs.operations (VCS Operations…, actions.tsx:467): the quick-list
    /// popup over the shell's registered VCS actions.
    VcsOperations,
    /// vcs.resetHead (Reset HEAD…, historyActions.tsx:374): the Git Reset
    /// dialog (target rev + mode) over `vcs_operation` Reset.
    ResetHead,
    /// vcs.ignoreShared / vcs.ignoreLocal (actions.tsx:1332): add the
    /// focused paths to .gitignore / .git/info/exclude.
    IgnoreShared,
    IgnoreLocal,
    /// vcs.annotateRevision (annotateRevisionProvider.ts:24): toggle the
    /// blame annotations on the focused editor (the shell's editor-side
    /// surface of the TS diff-provider id).
    AnnotateRevision,
    /// vcs.syncCommits (Show Incoming and Outgoing Commits, actions.tsx:1323):
    /// the sync popup over the current branch's ahead/behind commits.
    SyncCommits,
    /// vcs.showStagedVersion (StagedEditor.tsx:282): open the staged
    /// version of the focused file.
    ShowStagedVersion,
    /// vcs.shelve (Shelve Changes…, actions.tsx:1548's shelf twin, b.md
    /// #28): open the Shelf overlay on the Shelve Changes dialog.
    OpenShelve,
    /// vcs.showShelf (Shelf, b.md #28): open the Shelf overlay on the
    /// list (Unshelve's entry point).
    OpenShelf,
    /// vcs.createPatch (Create Patch…, patches.tsx, b.md #30): open the
    /// Patch overlay on the Create form with the current changes.
    OpenCreatePatch,
    /// vcs.applyPatch (Apply Patch…, patches.tsx, b.md #30): open the
    /// Patch overlay on the Apply form from the clipboard.
    OpenApplyPatch,
    /// vcs.applyPatchFromClipboard (historyActions.tsx:892): the Apply
    /// form seeded from the clipboard patch.
    OpenApplyPatchFromClipboard,
    /// vcs.shelveSilently (historyActions.tsx:748): one shelf per
    /// changelist of the commit panel's checked changes, no dialog.
    ShelveSilently,
    /// vcs.unshelve (historyActions.tsx:763): open the Shelf overlay on
    /// the selected row's Unshelve dialog (the list when nothing is
    /// selected).
    OpenUnshelve,
    /// vcs.unshelveSilently (historyActions.tsx:775): silent unshelve of
    /// the shelf's selection, keep the shelf.
    UnshelveSilently,
    /// vcs.changelist.new (historyActions.tsx:680): open the Changelists
    /// overlay on the New form.
    OpenChangelistNew,
    /// vcs.changelist.edit (historyActions.tsx:689): open the
    /// Changelists overlay on the selected list's Edit form.
    OpenChangelistEdit,
    /// vcs.changelist.delete (historyActions.tsx:698): open the
    /// Changelists overlay and ask delete on the selected list.
    OpenChangelistDelete,
    /// vcs.changelist.setActive (historyActions.tsx:706): set the
    /// overlay's selected list active.
    SetActiveChangelist,
    /// vcs.changelist.move (historyActions.tsx:715): open the overlay's
    /// Move form on the commit panel's checked changes.
    OpenChangelistMove,
    /// vcs.changelist.commit (historyActions.tsx:727): the commit
    /// panel's checks become the selected list's files, commit opens.
    CommitChangelist,
    /// vcs.copyPatch (historyActions.tsx:877): the patch of the commit
    /// panel's checked changes to the clipboard.
    CopyChangesAsPatch,
    /// vcs.fetch (Fetch, actions.tsx:685, A5-5): open the remote overlay
    /// and start the fetch op at once (FetchButton's fetch).
    OpenRemoteFetch,
    /// vcs.push (Push…, actions.tsx:574, A5-5): open the remote overlay
    /// on the Push dialog (PushDialog over vcs_push_target_choices).
    OpenRemotePush,
    /// vcs.pull (Pull…, actions.tsx:599, A5-5): open the remote overlay
    /// on the Pull dialog (the upstream, with or without rebase).
    OpenRemotePull,
    /// vcs.merge (Merge…, actions.tsx:619, A5-6): open the merge
    /// overlay on the Merge dialog.
    OpenMerge,
    /// vcs.rebase (Rebase…, actions.tsx:628, A5-6): open the merge
    /// overlay on the Rebase dialog.
    OpenRebase,
    /// vcs.log.interactiveRebase (Interactively Rebase from Here…,
    /// historyActions.tsx:630, round-2): the selected log commit's
    /// rewrite range through the host rebase editor.
    InteractiveRebase,
    /// vcs.rebase.continue (Continue Rebase, historyActions.tsx:314):
    /// resume a stopped rebase through the editor op.
    RebaseContinue,
    /// vcs.rebase.skip (Skip Commit, historyActions.tsx:328): skip the
    /// stopped commit through the editor op.
    RebaseSkip,
    /// vcs.rebase.abort (Abort Rebase, historyActions.tsx:321): the
    /// banner's abort (merge.rs run_control owns it; inert here when no
    /// rebase is live).
    RebaseAbort,
    /// vcs.newTag (New Tag…, historyActions.tsx:372, round-2): open the
    /// Tags overlay on the New Tag form.
    OpenTagCreate,
    /// vcs.mergeTag's entry surface: the Tags overlay on the list (the
    /// row action merges the selected tag; Merge Tag itself is
    /// arg-driven and hidden in TS, so the list is the shell's entry).
    OpenTagList,
    /// vcs.newWorktree (New Worktree…, actions.tsx:650, round-2): open
    /// the Worktrees overlay on the New Worktree form.
    OpenWorktreeCreate,
    /// vcs.worktrees (Worktrees…, actions.tsx:674, round-2): open the
    /// Worktrees overlay on the list.
    OpenWorktreeList,
    /// vcs.manageRemotes (Manage Remotes…, actions.tsx:635, round-2):
    /// open the Remotes overlay on the list.
    OpenRemotes,
    /// vcs.defineRemote (Define Remote, actions.tsx:643, round-2): open
    /// the Remotes overlay straight into the add form.
    OpenDefineRemote,
    /// vcs.clone / vcs.cloneProject (Get/Project from Version Control…,
    /// actions.tsx:557/566, round-2): open the Clone overlay's form.
    OpenClone,
    /// vcs.createRepository (Create Git Repository…, actions.tsx:548,
    /// round-2): the folder picker + `vcs_init` on it.
    CreateRepository,
    /// svn.updateFiles (Update Files, actions.tsx:1367): `svn update` on
    /// the focused paths, no dialog.
    SvnUpdateFiles,
    /// svn.updateOptions (Update Directory…, actions.tsx:1493): open the
    /// svn overlay on the Update Options form.
    OpenSvnUpdateOptions,
    /// svn.cleanup (Cleanup, actions.tsx:1445): `svn cleanup` with the
    /// working-copy options, no dialog.
    SvnCleanup,
    /// svn.lock (Lock…, actions.tsx:1454): open the svn overlay's Lock
    /// form on the focused paths.
    OpenSvnLock,
    /// svn.unlock (Unlock, actions.tsx:1463): `svn unlock` on the focused
    /// paths.
    SvnUnlock,
    /// svn.properties (Properties…, actions.tsx:1481): open the svn
    /// overlay's Properties form on the focused path.
    OpenSvnProperties,
    /// svn.relocate (Relocate…, actions.tsx:1472): open the svn overlay's
    /// Relocate form.
    OpenSvnRelocate,
    /// svn.merge (Merge From…, actions.tsx:1340): open the svn overlay's
    /// Merge form.
    OpenSvnMerge,
    /// svn.revertRevision (Reverse Merge Revision, actions.tsx:1349):
    /// reverse-merge the history selection's revision.
    SvnRevertRevision,
    /// svn.browseRepository (Browse Subversion Repository…,
    /// actions.tsx:1376): open the svn overlay's repository browser.
    OpenSvnBrowser,
    /// svn.showWorkingCopies (Show Working Copies, actions.tsx:1433):
    /// activate the Working Copies pane.
    ActivateSvnWorkingCopies,
    /// svn.export (Export from Subversion…, actions.tsx:1392): open the
    /// svn overlay's Export form.
    OpenSvnExport,
    /// svn.copyUrl (Copy URL, actions.tsx:1505): the focused path's
    /// repository URL to the clipboard.
    SvnCopyUrl,
    /// vcs.copyRepositoryPath (Copy Path From Repository Root,
    /// copyRepositoryPath.ts:40): the checked paths, each from its
    /// repository's root.
    CopyRepositoryPath,
    /// vcs.copyRemoteLink (Copy Link to Git Remote, openOnRemote.ts:102):
    /// the checked path's page on the repository's web remote.
    CopyRemoteLink,
    /// vcs.openOnRemote (Open on Git Remote, openOnRemote.ts:89): the
    /// checked path's page on the web remote, in the browser.
    OpenOnRemote,
    /// vcs.copyBranchName (Copy Branch Name, copyBranchName.ts:31): the
    /// current branch's name to the clipboard.
    CopyBranchName,
    /// svn.ignoreName (Ignore in svn:ignore, actions.tsx:1517): add the
    /// focused names to the parent's svn:ignore.
    SvnIgnoreName,
    /// svn.ignoreExtension (Ignore Extension in svn:ignore,
    /// actions.tsx:1528): add the shared extension to svn:ignore.
    SvnIgnoreExtension,
    /// svn.configureBranches (Configure Branches…, actions.tsx:1423): open
    /// the svn overlay's Configure Branches form.
    OpenSvnConfigureBranches,
    /// svn.compareWithBranch (Compare with Branch…, actions.tsx:1411):
    /// open the svn overlay's Compare form.
    OpenSvnCompare,
    /// svn.switchUrl (Switch to URL…, actions.tsx:1402): open the svn
    /// overlay's Switch form.
    OpenSvnSwitch,
    /// vcs.stageGutterChange (Stage Change, actions.tsx:1060): stage the
    /// caret's gutter hunks (gutter.ts updateStagedLines).
    StageGutterChange,
    /// vcs.unstageGutterChange (Unstage Change, actions.tsx:1069): unstage
    /// the caret's gutter hunks.
    UnstageGutterChange,
    /// vcs.showDiffForLines (Show Diff for Lines, actions.tsx:1078): the
    /// hunk popup at the caret (HunkPopup.tsx's shell edition).
    ShowDiffForLines,
    /// vcs.annotate (Annotate with Git Blame, actions.tsx:1108): the blame
    /// surface toggle — the slice's strip + popup are always-on, so the
    /// action opens the blame popup at the caret (the annotations view is
    /// a later slice; declared in the report).
    AnnotateWithBlame,
    /// The blame popup's close (BlamePopup closeBlamePopup).
    CloseBlamePopup,
    /// vcs.ignoreBlameRevision (Ignore Revision, annotateRevision.ts):
    /// add the caret line's commit to the blame ignore file.
    IgnoreBlameRevision,
    /// vcs.initSubmodules / syncSubmodules / lfsPull / unshallow
    /// (actions.tsx:701-744, slice 13): the one-shot git extras, run
    /// through the remote overlay's op machinery.
    GitExtra(crate::vcs::git_extras::ExtraOp),
    /// vcs.pullRemoteBranch (branchOps.ts:1066, hidden arg action): the
    /// split tracking ref's pull. Registered inert like TS's hidden
    /// row — the branches row menu routes here (slice 13 declares the
    /// entry-point deviation).
    PullRemoteBranch {
        remote: String,
        branch: String,
        rebase: bool,
    },
    /// vcs.showLog (actions.tsx:1260): activate the Git Log tool window.
    ShowGitLog,
    /// vcs.showConsole (actions.tsx:1249): the remote overlay's output
    /// view, the shell's git console.
    ShowGitConsole,
    /// vcs.showCurrentRevision (actions.tsx:1288): the history window
    /// on HEAD (the per-file focus is a declared deviation).
    ShowCurrentRevision,
    /// vcs.showCommit (actions.tsx:1306, hidden): the history window
    /// (the per-commit seek seam is a declared deviation).
    ShowCommitInLog,
    /// vcs.showHistory / vcs.showHistoryForSelection (actions.tsx:1275,
    /// :1297): the per-file history pane is a declared gap (svn slice's
    /// ruling); the drain shows the honest notice.
    ShowHistoryNotice,
    /// vcs.showDiffInEditorTab (DiffEditor.tsx:2141, hidden): the shell
    /// diff already lives in the editor area; the drain focuses it.
    FocusDiffView,
    /// vcs.showDiffInNewWindow (actions.tsx:963): the aux diff window is
    /// a declared gap; the drain shows the honest notice.
    ShowDiffNewWindowNotice,
    /// vcs.stagedVersion (StagedEditor.tsx:338): the staged text of the
    /// active editor file in a diff against the worktree copy.
    StagedVersionDiff,
    /// vcs.addToVcs (actions.tsx:1539): stage the untracked files under
    /// the tree selection.
    AddToVcs,
    /// vcs.checkoutRevision (actions.tsx:1205): the revision chooser,
    /// vcs_has_commit check, detached checkout.
    CheckoutRevision,
    /// vcs.nextChange / vcs.prevChange (actions.tsx:1034/:1047): the
    /// focused diff's hunk step, else the editor's change-mark step.
    StepChange(bool),
    /// vcs.openDiff (contentTab.ts:207, hidden arg action): the active
    /// file's diff against HEAD.
    OpenActiveFileDiff,
    /// vcs.log.* row-action family (slice 3): run one action over the
    /// history pane's selected commit. The variant carries the log
    /// action; the ids map one-to-one in install_vcs.
    HistoryRowAction(crate::history::actions::LogRowAction),
    /// One `vcs.log.*` depth id (slice 12): the pane's own run entry,
    /// same selected-row contract as HistoryRowAction.
    HistoryLogDepthAction(crate::history::logdepth::LogDepthAction),
    /// diff.* navigator + dialog family and the vcs compare trio (slice
    /// 4): the variant carries the diff action; the ids map one-to-one in
    /// install_diff.
    DiffAction(crate::diff::actions::DiffAction),
    /// localHistory.putLabel / localHistory.recentChanges / vcs.localHistory
    /// (localHistoryActions.ts:32-52, actions.tsx:1136-1146): the local
    /// history lane's rows; KEPT_WITHOUT_GIT, all projectOpen.
    LocalHistoryAction(crate::history::local::LocalHistoryAction),
    /// editor.toggleBreadcrumbs (actions.ts:1126): breadcrumbs.ts's
    /// per-tab override flip on the active editor pane.
    ToggleBreadcrumbs,
    RepeatDocSearch(bool),
    OpenDocSearch(bool),
    ShowHoverAtCaret,
    /// code.generate (lsp/actions.ts:551): the generate-kind pick; opens
    /// the kit's code-action menu, the surface code.showIntentions uses.
    ShowGenerateMenu,
    ShowCompletions,
    /// refactor.this (Refactor This…, refactorThis.ts:286): the
    /// IDEA-ordered list popup; the pick routes to RunRefactor.
    OpenRefactorThis,
    /// The refactor.* dialog family (lsp/actions.ts:527-561, catalog.ts's
    /// REFACTORINGS): the drain opens the dialog the id maps to over the
    /// focused editor pane.
    RunRefactor(crate::editor::refactor_dialogs::RefactorId),
    TriggerInlineCompletion,
    AcceptInlineCompletion,
    DismissInlineCompletion,
    ShowIntentions,
    ShowSignatureAtCaret,
    SaveActiveDoc,
    ShowHighlightingLevelMenu,
    FoldAtCaret,
    UnfoldAtCaret,
    FoldAll,
    UnfoldAll,
    /// editing.ts occurrence commands (code.addCaretNextOccurrence /
    /// code.selectAllOccurrences / code.unselectOccurrence).
    AddCaretNextOccurrence,
    SelectAllOccurrences,
    UnselectOccurrence,
    /// Merge editor: resolve the conflict block at the caret, or step the
    /// caret between blocks (merge.rs / merge_toolbar.rs). TS registers all
    /// five palette-only; editorTextFocus gates them.
    MergeAccept(crate::editor::merge::Resolution),
    MergeStep(bool),
    /// mergeActions.ts:19's resolveImportConflicts: the Java import
    /// union resolver (merge_imports.rs), toolbar button + palette row.
    MergeResolveImports,
    /// Line breakpoints (debug.*, features/debugger/actions.ts:1286-1420).
    /// Toggle/remove operate on the shell's debugger lane state
    /// (debugger::DebuggerState); the drain owns the host sync.
    ToggleBreakpoint,
    ToggleBreakpointEnabled,
    RemoveAllBreakpoints,
    RemoveAllBreakpointsInFile,
    /// Inert by construction: the drain never acts on these — the specs
    /// exist so the preset bindings resolve (ledger MISSING-3 closes as
    /// REGISTERED-INERT), and `notebookFocus` never publishes true, so the
    /// keyWhen is the inertness mechanism itself.
    NotebookRunCell,
    NotebookRunCellSelectBelow,
    /// The notebook tail (notebook/index.ts:84-121, convert.ts:71-95):
    /// variables.show toggles the tool window, the convert pair writes
    /// the file beside the source through fs_create_file_bytes and opens
    /// it, debugCell/debug flows are inert (gap comments at the drain),
    /// the jupyter-server rows are inert (no dialog surface).
    NotebookVariablesShow,
    NotebookConvertToPython,
    NotebookConvertToNotebook,
    NotebookDebugCell,
    NotebookConnectJupyterServer,
    NotebookRemoveJupyterServer,
    /// The Debug route (C6): `run.debug` starts the selected config's
    /// debug launch through the Debug pane (TS debugSelected,
    /// run/index.ts:328-340), `debug.stop`/`debug.resume` act on the
    /// live session (actions.ts:822/:1005), `toolwindow.debug` shows
    /// the pane (the TS registerToolWindow id "debug", index.ts:107).
    /// The C7 session rows: the step family and evaluate gate on the
    /// paused session exactly like `debug.resume` (actions.ts:564-577,
    /// :1440 — the `paused` clause `debugSessionPaused &&
    /// !debugStreamTracing`; the port has no stream tracing, so the
    /// keyWhen is just `debugSessionPaused`).
    DebugStepOver,
    DebugStepInto,
    DebugStepOut,
    DebugEvaluate,
    DebugStart,
    DebugStop,
    DebugResume,
    ActivateDebug,
    ActivateAgents,
    ActivateGithubPullRequests,
    ActivateDatabase,
    /// `agents.openTaskInEditor` (taskActions.ts:324): a hidden drop/row
    /// action, its payload (the task id) resolves at the drain — `RunFn`
    /// carries no arg, so the drain reads the Agents pane's selected task.
    OpenAgentTask,
    /// `agents.findInConversation` (index.ts:320): opens the focused
    /// session's find surface; the drain owns that surface.
    FindInConversation,
    /// `github.pullRequest.showTimeline` (github/index.ts:222): opens the
    /// selected PR's timeline tab; the drain reads the PR pane's selection.
    OpenPrTimeline,
    /// `github.pullRequest.submitReview` (github/index.ts:329): submits a
    /// review on the target PR; the drain resolves it (the active timeline
    /// tab, else the pane's selection).
    SubmitPrReview,
    /// `runAnything.show` (run-anything/index.ts): opens the Run Anything
    /// popup; the drain owns the overlay, the run pane and the command
    /// history.
    OpenRunAnything,
    /// `file.newScratchFile` (scratch/index.ts:110-119): opens the language
    /// chooser; the drain owns the overlay and the host fs calls.
    OpenScratchChooser,
    /// `file.newProject` (New Project…, projectActions.ts:216, wave-3): open
    /// the New Project wizard overlay over the scaffold ops.
    OpenNewProject,
    /// `file.openProject` (shellActions.ts:20-42, openProjectDialog): the OS
    /// folder picker, then the picked path through the open routes.
    OpenProject,
    /// `file.openProjectPath` (windows.ts:691, hidden arg action): open a
    /// specific path through the open routes. Registered inert like
    /// PullRemoteBranch (no arg plumbing, ide-gpui actions.rs:42-46); an
    /// empty path falls back to the picker (the file.openProject flow).
    /// TS's new-window choice (openProjectWindow) is the single-window
    /// gap (OpenInNewWindow precedent).
    OpenProjectPath {
        path: String,
    },
    /// `project.attachFolder` (windows.ts:441, hidden) and the visible
    /// `project.attach` picker row (windows.ts:428-437): attach a trusted
    /// folder to the workspace without replacing the project; an empty
    /// path runs the picker first.
    AttachFolder {
        path: String,
    },
    /// `project.newModule` (projectActions.ts:218, New Module…): the New
    /// Project wizard in module mode (NewProject.tsx moduleRoot); the
    /// created folder stays in the project, withNewModule writes the
    /// projectStructure.modules entry (projectModules.ts:15).
    NewModule,
    /// `file.closeProject` (shellActions.ts:70-86, closeProject): closes
    /// the host project and returns to the welcome screen; `projectOpen`
    /// gated like the TS registration.
    CloseProject,
    /// `file.newScratchBuffer` (scratch/index.ts:120-130): cycles the next
    /// plain-text buffer and opens it.
    NewScratchBuffer,
    /// `welcome.recentProjects` / `file.openRecent` (welcome/index.ts:26-37:
    /// both run showRecentProjectsPopup, no default keybinding): the Recent
    /// Projects popup over whatever state the shell is in.
    OpenRecentProjects,
    /// The agents task-lifecycle ids (taskActions.ts / replyActions.ts /
    /// index.ts). Every handler acts on the Agents pane's selected task
    /// (TS's `focusedTaskListSelection`); the drain resolves it.
    NewAgentTask,
    CloseAgentTask,
    ArchiveAgentTasks,
    ForkAgentTask,
    ForkAgentReply,
    DeleteAgentTasks,
    MarkAgentTasksRead,
    MarkAgentTasksUnread,
    RenameAgentTask,
    JumpToLatest,
    FocusAgentInput,
    CycleAgentEffort,
    /// taskActions.ts:457/:469/:482 — the interrupted-task recovery rows;
    /// resumeAllInterrupted also wakes network-waiting tasks (store.ts:1935).
    ResumeAgentTasks,
    ResumeAllInterruptedTasks,
    DismissInterruptedTasks,
    /// replyActions.ts:75, hidden: the reply target resolves at the drain.
    RollBackToMessage,
    /// agents.openTask (taskActions.ts:363, hidden): the selected task's
    /// session tab, the same drain as openTaskInEditor's selection read.
    OpenAgentTaskTab,
    /// agents.openSwarm (index.ts:348): the active coordinator task's
    /// swarm board tab (the TS arg forms: a swarm id string or
    /// {swarmId, member}; the RunFn carries no arg, so the shell's
    /// session/selection read stands in for swarmTarget's third arm,
    /// index.ts:582-586).
    OpenAgentSwarm,
    /// agents.retryConversation (taskActions.ts:327, hidden): the open
    /// session's entries refetched (loadEntries).
    RetryAgentConversation,
    /// agents.unarchiveTasks (taskActions.ts:468, hidden): the selected
    /// archived task unarchived (agent_unarchive).
    UnarchiveAgentTasks,
    /// github/index.ts:128/:137/:239 (open.ts openCreatePullRequest /
    /// the list's checkout / selectOpenedPullRequest).
    CreatePullRequest,
    CheckoutPullRequest,
    SelectOpenedPullRequest,
    /// debugger/actions.ts:1230/:1238 — the Attach to Process popup
    /// (pane.open_attach_popup); unity's variant is arg-driven and lands
    /// registered-inert like TS's hidden row without an argument surface.
    AttachToProcess,
    AttachUnityProcess,
    /// The session control surface (session.rs): pause, run to cursor
    /// (run_to), reset frame (restart_frame), smart step into
    /// (step_in_targets + step_in_target), force step over
    /// (debug_force_step_over), the instruction steps
    /// (debug_step_instruction, kind Over/Into), rerun (pane.stop +
    /// pane.start on the held config, actions.ts:1011's rerun body) and
    /// showExecutionPoint (the selected frame's location reveal,
    /// actions.ts:1171). One variant each: the drain resolves the paused
    /// session and frame like the step family.
    DebugPause,
    DebugRunToCursor(bool),
    DebugResetFrame,
    DebugSmartStepInto,
    DebugForceStepOver,
    /// Force Step Into (actions.ts:1151): DAP has no ignore-filters flag,
    /// so the body is a plain step into, the same honesty the TS keeps.
    DebugForceStepInto,
    DebugStepInstruction(StepKind),
    DebugRerun,
    DebugShowExecutionPoint,
    DebugJumpToSource,
    /// The run-life cycle extensions over the live Debug pane: the JVM/
    /// Flutter host ops (reloadChangedClasses = debug_redefine_classes,
    /// dumpThreads = debug_jvm_thread_dump, hotReload/hotRestart =
    /// debug_hot_reload/debug_hot_restart, cancelHotSwap = the pane's
    /// stop like TS's abort), viewBreakpoints = the pane's dialog
    /// request (pane.request_open_breakpoints_dialog), the session-tab
    /// rows (tabActions.ts closeSessionTab over owners, the pane's
    /// session strip) and showToolWindow (toolwindow.show, the same
    /// toggle the toolwindow.debug id chains).
    DebugReloadChangedClasses,
    DebugDumpThreads,
    /// xcode.bsp.check (tools/xcodeBsp.ts:130, hidden): rerun the
    /// project's build server config check with `again`.
    XcodeBspCheck,
    /// The generate-failure notification's Try Again (xcodeBsp.ts:97):
    /// regenerate with the tool/container the failed attempt had.
    XcodeBspRegenerate {
        tool: String,
        container: String,
    },
    /// debug.heap.capture / open / saveDump (actions.ts:921-938):
    /// debug_heap_capture on the paused session, debug_heap_open over
    /// the picked .hprof, debug_heap_save copying the last snapshot to
    /// the picked path. The shell tracks the snapshot; no heap editor
    /// view exists in the port yet, so the outcome lands as a
    /// notification (the memory.* rows stay inert).
    DebugHeapCapture,
    DebugHeapOpen,
    DebugHeapSaveDump,
    /// The Memory tab's rows (actions.ts:940-991): each lands as the
    /// pane's own event, the pane owns the fetches; jumpToSource's
    /// lookup and open live in the shell.
    DebugMemoryRefresh,
    DebugMemoryJumpToSource,
    DebugMemoryCloseInstances,
    DebugHotReload,
    DebugHotRestart,
    DebugCancelHotSwap,
    DebugViewBreakpoints,
    DebugCloseTab,
    DebugCloseOtherTabs,
    DebugCloseAllTabs,
    DebugShowToolWindow,
    /// github.pullRequest.diff.previousComment / nextComment
    /// (diff/index.ts:55-68) and reviewMode/index.ts:150
    /// (github.pullRequest.reviewMode.showDiff): the review hook's palette
    /// surface; no default keybinding exists in TS, none invented here.
    ReviewPreviousComment,
    ReviewNextComment,
    ShowReviewDiff,
    /// github.pullRequest.diff.addComment / addMultilineComment
    /// (diff/index.ts:41-53, reviewDiff.tsx contextMenuItems :458/:464):
    /// the focused review diff's new-comment rows on the caret line / the
    /// selected lines.
    ReviewAddComment,
    ReviewAddMultilineComment,
    /// github.pullRequest.diff.refreshReview (diff/index.ts:72-78): the
    /// review diff's Refresh Review Data.
    ReviewRefresh,
    /// github.issue.show (github/index.ts:74, IssuesToolWindow.tsx:57): view
    /// the issue's description and comments (timeline surface).
    GithubIssueShow,
    /// github.pullRequest.openInWorktree (github/index.ts:310, ListPanel
    /// .tsx:35, runtime.ts:86): fetch the PR branch into a Git worktree and
    /// open it.
    GithubPrOpenInWorktree,
    /// github.issue.create / openInBrowser / copyUrl / createBranch
    /// (github/index.ts:66-96, IssuesToolWindow.tsx:60): the issue family.
    /// create opens the repo's new-issue page in the browser; createBranch
    /// routes through the new-branch flow in the drain.
    GithubNewIssue,
    GithubIssueOpenInBrowser,
    GithubIssueCopyUrl,
    GithubIssueCreateBranch,
    /// github.pullRequest.openInBrowser / copyUrl / checkoutBranch /
    /// show / showInToolWindow (github/index.ts:252-346): act on the pane's
    /// selected pull request (the dialog host carries the number prompt
    /// the checkout needs when no row is selected).
    GithubPrOpenInBrowser,
    GithubPrCopyUrl,
    GithubPrCheckoutBranch,
    GithubPrShow,
    GithubPrShowInToolWindow,
    /// github.changeRepository (index.ts:128, GHPRSwitchRemoteAction):
    /// drop the connection so the gate's repository selector shows again.
    GithubChangeRepository,
    /// github.actions.* (index.ts:147-177, actions/store.ts): the
    /// GitHub Actions rows; the refresh and re-runs go through gh_api in
    /// the drain, the tool window itself is a declared gap below.
    GithubActionsRefresh,
    GithubActionsRerunFailedJobs,
    GithubActionsRerunAllJobs,
    GithubActionsRerunJob,
    GithubActionsOpenInBrowser,
    /// The navigation suite (search/index.ts:364-437): back/forward over
    /// the caret-jump ring, goto class/symbol pickers, switcher and
    /// recent locations, file structure (index.ts:527).
    NavigateBack,
    NavigateForward,
    OpenGotoClass,
    OpenGotoSymbol,
    OpenRecentLocations,
    OpenFileStructure,
    SwitcherForward,
    SwitcherBack,
    /// find.inPath (search/index.ts:459): Find in Files scoped to the
    /// tree's selection.
    FindInPath,
    /// toolwindow.usages: show/hide the Usages tool window.
    ActivateUsages,
    /// find.usages (code-insight/index.ts:149, ⌥F7 intellij-macos.ts:302):
    /// searches the caret symbol's usages into the Usages tool window.
    FindUsages,
    /// find.showUsages (code-insight/index.ts:152, ⌥⌘F7 intellij-macos.ts:78):
    /// same search, the popup opens the tool window with its results.
    ShowUsages,
    /// navigate.typeHierarchy (code-insight/index.ts:205, ⌃H
    /// intellij-macos.ts:30): the type hierarchy of the caret type.
    OpenTypeHierarchy,
    /// navigate.callHierarchy (code-insight/index.ts:198, ⌃⌥H
    /// intellij-macos.ts:29): the call hierarchy of the caret method.
    OpenCallHierarchy,
    /// navigate.toggleBookmark (search/index.ts:544, F3): bookmark the
    /// caret's line, or remove its bookmark. The gutter's ⌘-click and the
    /// editor context menu funnel into the same row.
    ToggleBookmark,
    /// navigate.toggleBookmark0-9 (search/index.ts:608-615, ⌃⇧digit):
    /// toggleMnemonic on the caret line with the bound digit.
    ToggleBookmarkMnemonic(u8),
    /// navigate.gotoBookmark0-9 (search/index.ts:618-626, ⌃digit):
    /// jump to the bookmark carrying the bound digit.
    GotoBookmarkMnemonic(u8),
    /// navigate.toggleBookmarkWithMnemonic (search/index.ts:596-605,
    /// ⌥F3): open the mnemonic chooser on the caret line.
    ToggleBookmarkWithMnemonic,
    /// navigate.showBookmarks (search/index.ts:629, ⌘F3): the bookmarks
    /// picker over the shell's bookmark list.
    ShowBookmarks,
    /// toolwindow.bookmarks (search/index.ts:260's "bookmarks" tool
    /// window, anchor left-secondary in IDEA; the port shows it in the
    /// left slot like Structure).
    ActivateBookmarks,
    /// editor.pinTab (actions.ts:1869): pin/unpin the active tab; pinned
    /// tabs sort first and are exempt from close-others/all.
    PinTab,
    /// editor.reopenClosedTab (actions.ts:1883): reopen the last closed
    /// tab off the ring.
    ReopenClosedTab,
    /// editor.closeOtherTabs (actions.ts:1824): close every unpinned tab
    /// except the active one.
    CloseOtherTabs,
    /// editor.closeAllTabs (actions.ts:1834): close every unpinned tab.
    CloseAllTabs,
    /// vcs.rollback (Rollback…, actions.tsx:852, residue A): the
    /// commit panel's Rollback confirm on the checked paths (TS acts on
    /// the arbitrary selection; the port's row scope is the standing
    /// row-scope ruling, selection falls back to the checked rows).
    OpenRollback,
    /// vcs.revertResolved (Revert Resolved Changes, conflictsUi.tsx:140,
    /// residue B): revert the fully-resolved conflict files of the
    /// stopped merge/rebase/cherry-pick/revert.
    RevertResolved,
    /// vcs.mergeRebase (Merge/Rebase, MergeRebaseWidget.tsx, residue B):
    /// open the stopped-operation banner's Resolve/Continue/Abort flow
    /// (inert-open at the merge overlay like vcs.merge when no op is
    /// stopped).
    OpenMergeRebase,
    /// vcs.branch (BranchWidget.tsx:203, residue B): the title-widget
    /// quick-actions group's popup entry point — the Branches popup
    /// (vcs.update/vcs.commit/... quick actions are the popup's rows).
    OpenBranchQuickActions,
    /// vcs.shelf.showDiffNewTab (historyActions.tsx:829, residue B): the
    /// shelf row's Show Diff in the diff view as a new tab instead of
    /// the in-place preview.
    ShelfShowDiffNewTab,
    /// vcs.worktree.openReview (actions.tsx, worktreeReviews.ts:5, residue
    /// B): open the github pane's review tab for the current worktree.
    OpenWorktreeReview,
    /// vcs.refresh (Refresh VCS Status, actions.tsx:746, residue A): the
    /// panel header refresh extended to a global VCS refresh.
    RefreshVcsStatus,
    /// vcs.showLocalVersion (Show Local Version, StagedEditor.tsx:293,
    /// staged sibling): open the staged row's working file in the editor
    /// (the TS staged-editor kind's local jump; parrot's showStagedVersion
    /// lane owns the staged view itself).
    ShowLocalVersion,
    /// vcs.compareWithStagedVersion (Compare with Staged Version,
    /// StagedEditor.tsx:304, staged sibling): the path's staged index text
    /// vs the working text (stagingVersions' "local" mapping).
    CompareWithStagedVersion,
    /// vcs.merge.abort / vcs.cherryPick.continue / vcs.cherryPick.abort /
    /// vcs.revert.continue / vcs.revert.abort (historyActions.tsx:336-368):
    /// controlOperation over the stopped op — the banner's run_control
    /// on the merge overlay, one drain arm per (control, expected) pair.
    VcsControl {
        continue_op: bool,
        expected: &'static str,
    },
    /// vcs.log.refresh (historyActions.tsx:412, Meta+R preset): reload
    /// the Git Log pane.
    RefreshGitLog,
    /// vcs.log.compareBranchTrees (logPaneActions.ts:135, hidden arg
    /// action): the branch comparison tab's Show Branch Diff — the
    /// mounted BranchComparisonEditor for the active tab runs it.
    CompareBranchTrees,
    /// vcs.runCommitChecks (actions.tsx:484): the before-commit checks on
    /// the panel's checked rows, results in the checks strip.
    RunCommitChecks,
    /// vcs.stageAllTracked (actions.tsx:788): vcs_stage over every row
    /// with an unstaged side that is not untracked (bulkStagePaths with
    /// includeUntracked false).
    StageAllTracked,
    /// vcs.stageWithoutContent (actions.tsx:832): `vcs_stage_without_content`
    /// over the checked selection.
    StageWithoutContent,
    /// vcs.stashSilently (actions.tsx:1556): `vcs_stash_push` over the
    /// repo's tracked changes, no dialog.
    StashSilently,
    /// vcs.rollbackUnstaged (actions.tsx:840): the rollback confirm on the
    /// unstaged-only rows of the checked selection (unstagedRollbackFiles).
    RollbackUnstaged,
    /// vcs.toggleStagedRepositories (actions.tsx:766, hidden toggle): the
    /// multi-root excluded-repos set is a declared gap (the panel is
    /// single-root), registered inert.
    ToggleStagedRepositories,
    /// vcs.toggleIgnoredFiles (actions.tsx:754, toggle): the ignored-files
    /// visibility is a declared gap (vcs_ignored_files rows never join the
    /// Changes groups), registered inert.
    ToggleIgnoredFiles,
    /// vcs.showThreeSideDiff (StagedEditor.tsx:315): the staged row's
    /// three-side chain — the shell's diff view is two-pane, the first
    /// staged-vs-local pair opens instead (declared in the report).
    ShowThreeSideDiff,
    /// vcs.compareStagedWithLocal (StagedEditor.tsx:47): the staged index
    /// text vs the working text (stagingVersions' "local" mapping).
    CompareStagedWithLocal,
    /// vcs.compareStagedWithHead (StagedEditor.tsx:48): the staged index
    /// text vs HEAD's text (stagingVersions' "head" mapping).
    CompareStagedWithHead,
    /// vcs.compareThreeVersions (StagedEditor.tsx:49): the three-version
    /// compare — the two-pane diff view opens the staged-vs-HEAD pair
    /// (declared in the report).
    CompareThreeVersions,
    /// vcs.includeSelectedLinesInCommit / vcs.excludeSelectedLinesFromCommit
    /// (compare.tsx:193-194, hidden): partial staging of the selected lines
    /// is a declared gap (no hunk-granular stage surface), registered inert.
    IncludeSelectedLinesInCommit(bool),
    /// vcs.shelf.* rows (historyActions.tsx:788-870): the Shelf overlay's
    /// selected-row operations; the palette arm opens the overlay when it
    /// is not up (the stash-row pattern).
    ShelfDelete,
    ShelfRename,
    ShelfRefresh,
    ShelfShowDiff,
    ShelfCompareLocal,
    ShelfCreatePatch,
    ShelfCopyPatch,
    ShelfImportPatches,
    /// vcs.patch.* rows (historyActions.tsx:899 + patches.tsx:712-861):
    /// the Apply form's per-row mapping menu over the preview's first
    /// checked row (the row menu's selection stand-in).
    PatchShowDiff,
    PatchBrowseDirectory,
    PatchSelectBase,
    PatchMapDirectory,
    PatchStripDirectory,
    PatchStripAllDirectories,
    PatchRestoreDirectory,
    PatchRestoreAllDirectories,
    PatchResetMapping,
    /// vcs.changeMarkers (index.ts:234 editor contribution): the change-
    /// markers gutter provider — always mounted per pane (editor/mod.rs's
    /// change_hunks collection), registered inert like vcs.marks (no
    /// toggle surface exists).
    ChangeMarkers,
    /// vcs.dialogs (index.ts:457 overlay): the imperative VCS dialog host
    /// — the shell mounts each dialog itself (merge/rollback/rebase), no
    /// host component exists, registered inert.
    VcsDialogs,
    /// vcs.resolveConflicts (actions.tsx:1658): open the stopped-operation
    /// banner — the shell's conflicts surface; the honest notice when no
    /// conflicted rows stand.
    ResolveConflicts,
    /// vcs.showStashes (Show Stashes, actions.tsx:1623, residue A): the
    /// Stashes overlay list (palette twin of vcs.unstash).
    ShowStashes,
    /// view.zoomIn / view.zoomOut / view.resetZoom
    /// (appearanceRuntime.ts:162-192): step the persisted
    /// appearance.zoom along ZOOM_STEPS / reset to 100.
    ZoomIn,
    ZoomOut,
    ResetZoom,
    // ---- Editor parity lane (this slice) ----
    /// editor.up/down/left/right and their WithSelection twins: the kit's
    /// own caret actions, dispatched onto the focus path (motions.rs
    /// KitMotion, the code.showIntentions drain's pattern).
    KitMotion(crate::editor::motions::KitMotion),
    /// editor.scrollToCenter (actions.ts:1359): caret row to viewport
    /// middle, caret itself stays.
    ScrollToCaretCenter,
    /// editor.scrollUp / editor.scrollDown (actions.ts:1360-1361): one
    /// viewport step without moving the caret.
    ScrollByViewports(f64),
    /// editor.scrollLeft / editor.scrollRight (actions.ts:1362-1363): the
    /// horizontal unit step.
    ScrollByColumns(f64),
    /// editor.moveToPageTop / moveToPageBottom (actions.ts:1388-1389):
    /// the caret to the first/last visible row.
    MoveCaretToVisibleRow(bool),
    /// editor.selectLine (actions.ts:1545): the caret's line selected.
    SelectLineAtCaret,
    /// editor.swapSelectionBoundaries (actions.ts:1541): flip the active
    /// selection's direction.
    SwapSelectionBoundaries,
    /// code.sortLines / code.reverseLines (actions.ts:1654/:1655, lines.ts
    /// sortLines/reverseLines): the selected lines, or the whole file
    /// without a selection, reordered.
    ReorderLines(crate::editor::lines::Reorder),
    /// editor.matchBrace (actions.ts:1511): caret to the paired bracket.
    MoveToMatchingBrace,
    /// editor.toggleSoftWrap (actions.ts:1179): flip the kit editor's wrap.
    ToggleSoftWrap,
    /// editor.toggleWhitespaces (actions.ts:1006): flip whitespace marks.
    ToggleWhitespaces,
    /// editor.increaseFontSize / decreaseFontSize (+All, actions.ts
    /// :1631-1671): step the editor font size. The port owns one editor
    /// pane, so the active editor is every editor.
    StepFontSize(i32),
    /// editor.resetFontSize (actions.ts:1631) and resetFontSizeAll (:1639):
    /// back to the default.
    ResetFontSize,
    /// editor.copyPath (actions.ts:1990): absolute path to the clipboard.
    CopyEditorPath,
    /// editor.copyPathWithLineNumber (actions.ts:2012): `path:12` form.
    CopyEditorPathWithLines(bool),
    /// editor.copyReference (actions.ts:1153): the caret's word.
    CopyReferenceAtCaret,
    /// code.copyAsPlainText (actions.ts:1253): the selection without formatting.
    CopySelectionAsPlainText,
    /// code.pasteAsPlainText (actions.ts:1248): the clipboard text into the
    /// document, bypassing any rich-paste path.
    PasteFromClipboardPlainText,
    /// code.copyAsRichText (actions.ts:1258): the selection with syntax
    /// colors, clipboard-format variant.
    CopySelectionAsRichText,
    /// editor.closeUnmodifiedTabs (actions.ts:1842).
    CloseUnmodifiedTabs,
    /// editor.closeAllButPinned (actions.ts:1845).
    CloseAllButPinned,
    /// editor.closeTabsToLeft / closeTabsToRight (actions.ts:1851-1863).
    CloseTabsToSide(bool),
    /// editor.closeReadOnlyTabs (actions.ts:1863): close the pinned-out
    /// file tabs (the port has no read-only tab state, the pinned filter
    /// keeps TS's pinned protection).
    CloseUnpinnedTabs,
    /// db.refresh on the Database tree's selection (treeActions.ts:392).
    DbRefresh,
    /// db.newDatabase on the selected source (treeActions.ts:544).
    DbNewDatabase,
    /// db.drop on the selected database node (treeActions.ts:496).
    DbDrop,
    /// db.goToDdl on the selected table (treeActions.ts:456).
    DbGoToDdl,
    /// db.ddlToClipboard on the selected table (treeActions.ts:704).
    DbDdlToClipboard,
    /// db.ddlToConsole on the selected table (treeActions.ts:715).
    DbDdlToConsole,
    /// db.expandAll / db.collapseAll (treeActions.ts:831/:837).
    DbExpandAll,
    DbCollapseAll,
    /// db.execute / db.executeScript (index.ts:453/:485): the console
    /// run over the editor's selection (or whole file for the script
    /// shape; both land as one statement list).
    DbExecute {
        script: bool,
    },
    /// db.explainPlan (index.ts:525): the caret's statement through the
    /// db-side explain plumbing.
    DbExplainPlan,
    /// db.toggleInEditorResults (index.ts:469): the settings toggle the
    /// console toolbar reads.
    DbToggleInEditorResults,
    /// file.saveAs (project-tree/actions.ts:505): Save All with a path
    /// pick; the port has no save-as dialog, the closest honest behavior
    /// is the save sweep.
    SaveActiveDocAs,
    /// find.rerun (search/index.ts:472) / usages.rerun (code-insight/index.ts:163)
    /// / github.refresh (index.ts:221): rerun the active search of the
    /// pane the id names, resolved at the drain.
    RerunSearchPane(RerunPane),
    /// navigate.findAction (search/index.ts:399): Search Everywhere on the
    /// actions category.
    OpenSearchEverywhereActions,
    /// navigate.searchText (search/index.ts:406): Search Everywhere on the
    /// text category.
    OpenSearchEverywhereText,
    /// window.toggleFullScreen (sharedWindowActions.ts:25): the OS
    /// fullscreen toggle on this window.
    WindowToggleFullScreen,
    /// The editor split family (actions.ts:2018-2095): direction + move.
    /// `SplitRight`/`SplitDown` carry the TS "row"/"column" dir.
    EditorSplit {
        down: bool,
    },
    /// Split and Move (actions.ts:1040): split, then the active tab moves.
    EditorSplitAndMove {
        down: bool,
    },
    /// Go to Next/Previous Splitter (actions.ts:2036-2047), controller.ts:1844.
    EditorGotoSplitter {
        forward: bool,
    },
    /// Move to Opposite Group (actions.ts:2049).
    EditorMoveToOpposite,
    /// Open in Opposite Group (actions.ts:2086).
    EditorOpenInOpposite,
    /// Unsplit (actions.ts:2060): remove the active group.
    EditorUnsplit,
    /// Unsplit All (actions.ts:2070).
    EditorUnsplitAll,
    /// Change Splitter Orientation (actions.ts:2077).
    EditorChangeOrientation,
    /// Maximize Editor / Normalize Splits (actions.ts:2081).
    EditorMaximizeInSplit,
    /// The splitter management family (actions.ts:2046-2226): focus
    /// edges/directions, swap, rotate and the moveSplitter edges. The
    /// TS focusAdjacentSplitter "left"/"right"/"top"/"bottom" map onto
    /// SplitEdge's four sides.
    EditorFocusEdge {
        edge: SplitEdge,
    },
    EditorSwapSplitter,
    EditorRotateSplits {
        forward: bool,
    },
    EditorMoveSplitter {
        edge: SplitEdge,
    },
    /// plugins.installFromDisk (index.ts:67): the path arg straight in,
    /// or the prompt asks for one (the TS default is the OS file
    /// dialog, the shell's primitive is a path prompt).
    PluginsInstallFromDisk {
        path: Option<PathBuf>,
    },
    /// plugins.reloadAll (index.ts:126): every installed plugin reloads.
    PluginsReloadAll,
    /// view.toggleZenMode (zenMode.ts:61): distraction free + fullscreen
    /// together, or both off.
    ToggleZenMode,
    /// editor.toggleZen (distractionFree.ts:99-108): distraction free alone.
    ToggleDistractionFree,
    /// window.nextTab / window.previousTab (windows.ts:672/:679): cycle
    /// editor tabs, the same route editor.nextTab/prevTab take.
    WindowNextTab(bool),
    /// window.maximizeActiveView (toolwindows/actions.ts:320, the run is
    /// workbench maximizeActiveView.ts:38-93): squeeze the docks and split
    /// siblings so the focused surface takes the workbench; a second press
    /// restores.
    ToggleMaximizeActiveView,
    /// toolwindow.hideAll (toolwindows/actions.ts:230): hide every docked
    /// tool window, the port's single-slot docks to None.
    HideAllToolWindows,
    /// One file tab's context-menu row: the ops named at the drain. The
    /// menu builder (main.rs tab_strip) resolves the tab's path; the id
    /// family keeps the shell's keymap ids untouched, the payload rides
    /// the variant.
    TabMenu(TabMenuAction),
    /// The Maven tool window's toolbar/banner buttons and the toolwindow.maven
    /// row: the id says which maven.* arm the drain runs (the window itself
    /// owns the model, the shell owns the panes the arms open).
    BuildToolAction {
        id: String,
    },
    /// The dotnet-ef restore/install notification's action (ef.ts:113-128
    /// offerTool): the command's arguments and the folder to run them in;
    /// the drain runs `dotnet` off the UI thread and notifies.
    EfInstall(crate::dotnet_ef::EfInstall),
    /// The Aspire Dashboard offer's action (aspireDashboard.ts:33): the
    /// drain opens the matched login URL in the system browser through
    /// the shell's own open_external_url (no uitest run launches one).
    OpenAspireDashboard {
        url: String,
    },
    /// The cloneFinished offer's Open button (clone.tsx:229-237): TS
    /// opens in a new window (windowOpenProject), the port's
    /// single-window shell switches to the folder in place (the
    /// established OpenInNewWindow declared-gap precedent).
    OpenClonedProject {
        path: std::path::PathBuf,
    },
    /// macro.* (macros/index.ts:171-219): the recorder now exists
    /// (macros.rs); the arms run through the shell for the prompt and
    /// notification surfaces.
    MacroStartRecording,
    MacroStopRecording,
    MacroPlayLast,
    MacroPlaySaved,
    MacroEdit,
    /// `django.runManageTask` (django/index.ts:38): locates the
    /// project's manage.py, notifies without one, else opens Run
    /// Anything prefilled with "manage.py ".
    DjangoRunManageTask,
    /// deployment.uploadToDefault (actions.tsx:553): upload the
    /// selection to the default server (or group, in turn).
    DeploymentUploadToDefault,
    /// deployment.uploadTo (actions.tsx:572): pick a covering server
    /// (or group), upload to each in turn.
    DeploymentUploadTo,
    /// deployment.downloadFromDefault (actions.tsx:598).
    DeploymentDownloadFromDefault,
    /// deployment.downloadFrom (actions.tsx:608).
    DeploymentDownloadFrom,
    /// deployment.syncWith (actions.tsx:636): pick a covering server,
    /// open the Sync dialog on the selection.
    DeploymentSyncWith,
    /// deployment.syncWithDefault (actions.tsx:649): open the Sync dialog
    /// on the selection against the default server.
    DeploymentSyncWithDefault,
    /// deployment.compareWithDefault (actions.tsx:618): the single
    /// selection's deployed counterpart check.
    DeploymentCompareWithDefault,
    /// deployment.compareWith (actions.tsx:627).
    DeploymentCompareWith,
    /// deployment.deleteFromServer (actions.tsx:665).
    DeploymentDeleteFromServer,
    /// deployment.toggleAutoUpload (actions.tsx:675): flip
    /// deployment.autoUpload between always and never.
    DeploymentToggleAutoUpload,
    /// deployment.openInBrowser (actions.tsx:695): the deployed URL.
    DeploymentOpenInBrowser,
    /// deployment.configure (actions.tsx:705): Settings › Build,
    /// Execution, Deployment › Deployment.
    DeploymentConfigure,
}

/// The per-tab menu's payload rows (controller.ts tabMenu:2694-2821), the
/// items the tab strip's ⋯ popup runs. The Close/Pin/Reopen family reuses
/// the keymap ids' arms; the path-bound rows carry their file and resolve
/// through the same shell ops the keymap family uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabMenuAction {
    /// "Add Bookmark" (editorTab group, search/index.ts:346): open the
    /// tab's file, bookmark its caret line.
    AddBookmark(PathBuf),
    /// "Split and Move Right/Down" (controller.ts:2758-2772): no splits in
    /// the shell (wave 4's honest notice), the inert arm fires nothing.
    SplitMove(bool),
    /// "Open in New Window" (controller.ts:2789-2793): the shell owns one
    /// window, the honest notice.
    OpenInNewWindow,
    /// "Override File Type" on the tab's file (OverrideFileTypePopup).
    OverrideFileType(PathBuf),
    /// "Local History" (controller.ts localHistoryMenu:2870): the path's
    /// Local History tab.
    LocalHistory(PathBuf),
    /// "Git" (controller.ts:2807, gitMenuItems on the path): no per-file
    /// Git menu surface yet, the honest notice.
    Git(PathBuf),
    /// "Open In › Project View" (controller.ts openInMenu:2849).
    RevealInProjectView(PathBuf),
    /// "Open In › " + the platform file manager (fileManagerName).
    RevealInFileManager(PathBuf),
    /// "Open In › Terminal" (controller.ts:2863, project.openInTerminal):
    /// the terminal tool window at the file's folder.
    OpenInTerminal(PathBuf),
    /// "Open In › Associated Application" (controller.ts:2853-2862,
    /// project.openWithAssociatedApp).
    OpenInAssociatedApp(PathBuf),
    /// "Compare With…" (controller.ts:2811, diff.compareWith).
    CompareWith(PathBuf),
    /// "Compare with Clipboard" (controller.ts:2812).
    CompareWithClipboard(PathBuf),
    /// "Copy Reference" (controller.ts:2796 + editorMenuActions' row): the
    /// path's `path#L1`-style line reference, the TS copyPath menu's colon
    /// form (agents/copyReference.ts mentionOf).
    CopyReference(PathBuf),
    /// "Git › Branches…" (contributions.ts:1963, vcs.branches on the file).
    GitBranches(PathBuf),
    /// "Git › Compare with Branch…" (contributions.ts:1949).
    GitCompareWithBranch(PathBuf),
    /// "Rename File…" (controller.ts:2814, project.rename): the shell's
    /// file rename dialog (refactor_dialogs.rs RenameFileDialog).
    RenameFile(PathBuf),
    /// "Send to Agent" (agents.sendToAgent): no agent compose surface
    /// keyed to a file, the honest notice.
    SendToAgent(PathBuf),
}

static SHELL_ACTIONS: Mutex<Vec<ShellAction>> = Mutex::new(Vec::new());

/// Which rerunning pane a `RerunSearchPane` targets (find.rerun /
/// usages.rerun / github.refresh, one id each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RerunPane {
    Find,
    Usages,
    Github,
}

/// Queue an intent from a `run` handler. One keystroke dispatches at a
/// time, so the lock is uncontended; poisoned means a handler panicked
/// mid-drain on another thread, the drop is the least-bad recovery.
pub fn push(action: ShellAction) {
    match SHELL_ACTIONS.lock() {
        Ok(mut queue) => queue.push(action),
        Err(poisoned) => tracing::warn!("shell action queue poisoned; dropping {action:?} ({poisoned})"),
    }
}

/// Take every queued intent. The Shell calls this at render time (main.rs,
/// root lane); an empty result is the steady state.
pub fn drain() -> Vec<ShellAction> {
    SHELL_ACTIONS.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}

/// One spec from the row's columns (sample.rs:31-48 template). The push
/// also feeds the macro recorder (hidden_spec_when_action's note).
fn spec(id: &str, title: &str, when: Option<&str>, key_when: Option<&str>, action: ShellAction) -> ActionSpec {
    let recorded_id = id.to_string();
    ActionSpec {
        id: id.to_string(),
        title: title.to_string(),
        when: when.map(str::to_string),
        key_when: key_when.map(str::to_string),
        keymap: true,
        run: Some(Box::new(move |_| {
            crate::macros::record_action(&recorded_id);
            push(action.clone());
        })),
        ..Default::default()
    }
}

/// One hidden, inert spec (the vcs.marks pattern, actions/mod.rs's
/// round-4 registrations): the id exists so preset bindings and the
/// parity audit resolve, nothing runs; the shell has no honest surface
/// for the behavior, the registration site names the gap.
fn hidden_spec(id: &str, title: &str) -> ActionSpec {
    ActionSpec {
        id: id.to_string(),
        title: title.to_string(),
        hidden: true,
        run: Some(Box::new(|_| {})),
        ..Default::default()
    }
}

/// A visible, inert spec with a `when` clause verbatim from the TS
/// registration: the id resolves in the registry (bindings, palette rows)
/// but nothing runs; the registration site names the missing surface.
/// Visible rows must not use the hidden_* forms (the TS row is not
/// hidden), this is their inert counterpart.
fn spec_noop(id: &str, title: &str, when: Option<&str>) -> ActionSpec {
    ActionSpec {
        id: id.to_string(),
        title: title.to_string(),
        when: when.map(str::to_string),
        keymap: true,
        run: Some(Box::new(|_| {})),
        ..Default::default()
    }
}

/// Like `hidden_spec`, but carrying a `when` clause verbatim from the
/// TS registration (the bound inert ids keep their preset binding from
/// `when` alone, like vcs.toggleStagedRepositories).
fn hidden_spec_when(id: &str, title: &str, when: &str) -> ActionSpec {
    ActionSpec { when: Some(when.to_string()), ..hidden_spec(id, title) }
}

/// Like `hidden_spec_when`, but routing to a shell action: the row stays
/// out of the palette (`hidden`) yet its bindings run real behaviour.
/// The push also feeds the macro recorder (onActionExecuted,
/// macros/index.ts:157-164): every queued action records with its exact
/// id, the recorder's own macro.* ids skip themselves.
fn hidden_spec_when_action(id: &str, title: &str, when: &str, action: ShellAction) -> ActionSpec {
    let recorded_id = id.to_string();
    ActionSpec {
        when: Some(when.to_string()),
        run: Some(Box::new(move |_| {
            crate::macros::record_action(&recorded_id);
            push(action.clone());
        })),
        ..hidden_spec(id, title)
    }
}

/// Like `hidden_spec_when`, plus the TS registration's `keyWhen` — the
/// full TS gate pair. `keyWhen` orders binding resolution
/// (BindingTable::candidates, dispatch.rs) and `is_key_enabled_with`
/// evaluates it against the raw context, so an unpublisable key reads
/// false and the preset binding passes through (the F3/F4 shape:
/// treeActions.ts:371-375's projectOpen/databaseViewFocus pair).
fn hidden_spec_gated(id: &str, title: &str, when: &str, key_when: &str) -> ActionSpec {
    ActionSpec { when: Some(when.to_string()), key_when: Some(key_when.to_string()), ..hidden_spec(id, title) }
}

/// `hidden_spec_gated` routing to a shell action (the chained form of the
/// gated row).
fn hidden_spec_gated_action(id: &str, title: &str, when: &str, key_when: &str, action: ShellAction) -> ActionSpec {
    ActionSpec {
        when: Some(when.to_string()),
        key_when: Some(key_when.to_string()),
        run: Some(Box::new(move |_| push(action.clone()))),
        ..hidden_spec(id, title)
    }
}

/// A hidden spec that still chains (the vcs.toggleStagedRepositories
/// shape): `when` stays verbatim, the run pushes a ShellAction the
/// drain resolves.
fn hidden_chain(id: &str, title: &str, when: &str, action: ShellAction) -> ActionSpec {
    ActionSpec {
        when: Some(when.to_string()),
        run: Some(Box::new(move |_| push(action.clone()))),
        ..hidden_spec(id, title)
    }
}

/// `hidden_chain` plus the TS `keyWhen` gate (the collapse-all chord's
/// projectViewFocus pair, treeActions.ts:371-375's shape).
fn hidden_chain_gated(id: &str, title: &str, when: &str, key_when: &str, action: ShellAction) -> ActionSpec {
    ActionSpec { key_when: Some(key_when.to_string()), ..hidden_chain(id, title, when, action) }
}

/// Register one spec. A malformed when clause is a developer error
/// surfaced in the log, never a boot panic (RegisterError's intent,
/// actions.rs:137-140). The title is the source (English); the registry
/// resolves it through the catalog at registration (one place, the choice
/// recorded in actions.rs's module doc), through the startup locale
/// (i18n::init precedes install, main.rs).
fn register(cx: &App, spec: ActionSpec) {
    if let Err(e) = actions::register(cx, spec) {
        tracing::warn!("action registration failed: {e}");
    }
}

/// Registers every shell action. main() calls this after
/// `actions::init(cx)` and `key_adapter::init`, immediately before
/// `key_adapter::enable(cx)` — the folded commit B (root-migration-spec §4).
pub fn install(cx: &mut App) {
    install_toolwindows(cx);
    install_run(cx);
    install_navigate(cx);
    install_editor_keys(cx);
    install_editor_parity(cx);
    install_editor_lsp_parity(cx);
    install_refactor(cx);
    install_vcs(cx);
    install_diff(cx);
    install_local_history(cx);
    install_file(cx);
    install_debug(cx);
    install_notebook(cx);
    install_agents(cx);
    install_agents_parity(cx);
    install_database(cx);
    install_services_remote_data(cx);
    install_view(cx);
    install_app_chrome(cx);
    install_f1_registry(cx);
    install_lane_h(cx);
    install_settings_chrome(cx);
}

/// The toolwindow.* family, the settings row and the run config chooser
/// (diff-plan §1a rows). TS toolwindows/actions.ts registers the family
/// from the tool-window table, so titles come from there.
fn install_toolwindows(cx: &App) {
    register(cx, spec("file.settings", "Settings…", None, None, ShellAction::OpenSettings));
    register(cx, spec("file.overrideFileType", "Override File Type", None, None, ShellAction::OverrideFileType));
    register(
        cx,
        spec(
            "file.revertFileTypeOverride",
            "Revert File Type Override",
            None,
            None,
            ShellAction::RevertFileTypeOverride,
        ),
    );
    register(cx, spec("toolwindow.project", "Project", None, None, ShellAction::ActivateProject));
    register(cx, spec("toolwindow.find", "Find", None, None, ShellAction::ActivateFind));
    register(cx, spec("toolwindow.run", "Run", None, None, ShellAction::ActivateRun));
    // toolwindow.viewMode.<mode> (actions.ts:330-355): the View Mode
    // submenu's five actions, run with the tool window id as the arg.
    // Declared gap: spec run ignores the arg, so the id stays empty and
    // the dispatch resolves the focused bottom window; TS targets the
    // menu's window id.
    for mode in crate::detached::VIEW_MODES {
        register(
            cx,
            spec(
                &format!("toolwindow.viewMode.{}", mode.action_suffix()),
                mode.label(),
                None,
                None,
                ShellAction::SetToolWindowViewMode { mode, id: String::new() },
            ),
        );
    }
    register(
        cx,
        spec(
            "run.chooseConfig",
            "Select Run/Debug Configuration…",
            Some("projectOpen"),
            None,
            ShellAction::ChooseRunConfig,
        ),
    );
    register(
        cx,
        spec("run.editConfigs", "Edit Configurations…", Some("projectOpen"), None, ShellAction::RunEditConfigs),
    );
    register(cx, spec("toolwindow.problems", "Problems", None, None, ShellAction::ActivateProblems));
    register(cx, spec("toolwindow.todo", "TODO", None, None, ShellAction::ActivateTodo));
    register(cx, spec("toolwindow.structure", "Structure", None, None, ShellAction::ActivateStructure));
    // StructureView.tsx:225-227's expand/collapse pair and :49-91's View
    // Options toggles; keyWhen gates any chord to the focused pane.
    register(
        cx,
        hidden_chain_gated(
            "structure.expandAll",
            "Expand All",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureExpandAll,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.collapseAll",
            "Collapse All",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureCollapseAll,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.sortAlphabetically",
            "Sort Alphabetically",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureSortAlphabetically,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.sortByVisibility",
            "Sort by Visibility",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureSortByVisibility,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.showFields",
            "Show Fields",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureShowFields,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.showNonPublic",
            "Show Non-Public",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureShowNonPublic,
        ),
    );
    register(
        cx,
        hidden_chain_gated(
            "structure.showInherited",
            "Show Inherited",
            "projectOpen",
            "structureViewFocus",
            ShellAction::StructureShowInherited,
        ),
    );
    register(cx, spec("toolwindow.commit", "Commit", None, None, ShellAction::ActivateCommit));
    register(cx, spec("toolwindow.git", "Git", None, None, ShellAction::ActivateGit));
    register(cx, spec("toolwindow.terminal", "Terminal", None, None, ShellAction::ActivateTerminal));
    register(cx, spec("toolwindow.notifications", "Notifications", None, None, ShellAction::ActivateNotifications));
    // code-insight/index.ts:114's tool window (id "usages", title "Find
    // Usages"); the TS toolwindow.usages row registers from the table
    // (toolwindows/actions.ts:194), no preset binds it.
    register(cx, spec("toolwindow.usages", "Find Usages", None, None, ShellAction::ActivateUsages));
    // search/index.ts:260-269's "bookmarks" tool window (anchor left,
    // secondary next to Structure in IDEA; the port's left slot holds it).
    // The toolwindow.* family registers from the tool-window table in TS
    // (title "Bookmarks"); no preset binds it.
    register(cx, spec("toolwindow.bookmarks", "Bookmarks", None, None, ShellAction::ActivateBookmarks));
    // The per-window toolwindow.* rows TS registers from the tool-window
    // table (actions.ts:178-200). Five of the port's windows live as bottom
    // or left slots, so their rows run the same toggle the stripe uses.
    register(cx, spec("toolwindow.inspection", "Inspection Results", None, None, ShellAction::ActivateInspection));
    register(cx, spec("toolwindow.duplicates", "Duplicates", None, None, ShellAction::ActivateDuplicates));
    register(
        cx,
        spec("toolwindow.pythonConsole", "Python Console", None, None, ShellAction::ActivatePythonConsoleWindow),
    );
    register(
        cx,
        spec("toolwindow.pythonPackages", "Python Packages", None, None, ShellAction::ActivatePythonPackagesWindow),
    );
    register(cx, spec("toolwindow.database", "Database", None, None, ShellAction::ActivateDatabaseWindow));
    // github/index.ts:400-408's "pullRequests" window (anchor left,
    // order 2): the port's Github left window serves it, the same pane
    // github.pullRequests opens.
    register(cx, spec("toolwindow.pullRequests", "Pull Requests", None, None, ShellAction::ActivateGithubPullRequests));
    // The window toggles whose panes do not exist yet: the ids and titles
    // land so the More menu and preset bindings resolve, the rows stay
    // inert (the port rule: no fake window, the gap named here).
    register(cx, hidden_spec("toolwindow.githubIssues", "GitHub Issues"));
    register(cx, hidden_spec("toolwindow.githubActions", "GitHub Actions"));
    register(cx, hidden_spec("toolwindow.nuget", "NuGet Packages"));
    register(cx, hidden_spec("toolwindow.databaseOutput", "Database Output"));
    register(cx, hidden_spec("toolwindow.hierarchy", "Hierarchy"));
    register(cx, hidden_spec("toolwindow.documentation", "Documentation"));
    register(cx, hidden_spec("toolwindow.jupyterVariables", "Jupyter Variables"));
    register(cx, spec("toolwindow.coverage", "Coverage", None, None, ShellAction::ActivateCoverage));
    register(cx, hidden_spec("toolwindow.profiler", "Profiler"));
    // endpoints.show / endpoints.refresh (http-client/index.ts:283/292:
    // when projectOpen, titles "Endpoints" / "Refresh Endpoints"), the
    // Endpoints tool window and its reload row.
    register(cx, spec("endpoints.show", "Endpoints", Some("projectOpen"), None, ShellAction::ActivateEndpoints));
    register(
        cx,
        spec("endpoints.refresh", "Refresh Endpoints", Some("projectOpen"), None, ShellAction::RefreshEndpoints),
    );
    // build-tools/index.ts:194-216's "maven" tool window (anchor right).
    // The row registers from the tool-window table in TS; no preset binds it.
    register(
        cx,
        spec("toolwindow.maven", "Maven", None, None, ShellAction::BuildToolAction { id: "maven.show".into() }),
    );
    // build-tools/index.ts:245-252's "gradle" tool window (anchor right).
    register(
        cx,
        spec("toolwindow.gradle", "Gradle", None, None, ShellAction::BuildToolAction { id: "gradle.show".into() }),
    );
    install_maven(cx);
    install_gradle(cx);
    install_sbt(cx);
    install_dotnet(cx);
    activate_deployment_surfaces(cx);
}

/// The sbt.* family (build-tools/index.ts:571-590): the pane owns reload
/// and expand/collapse over the sbt model; SBT_WHEN = "projectOpen &&
/// build.sbt" gates every row.
fn install_sbt(cx: &App) {
    // The sbt tool window itself (index.ts:176, anchor right, order 12).
    register(cx, spec("toolwindow.sbt", "sbt", None, None, ShellAction::BuildToolAction { id: "sbt.show".into() }));
    for (id, title, hidden) in [
        ("sbt.reload", "Reload sbt Projects", false),
        ("sbt.expandAll", "Expand All", true),
        ("sbt.collapseAll", "Collapse All", true),
    ] {
        register(
            cx,
            ActionSpec {
                hidden,
                ..spec(
                    id,
                    title,
                    Some("projectOpen && build.sbt"),
                    None,
                    ShellAction::BuildToolAction { id: id.into() },
                )
            },
        );
    }
}

/// The dotnet.* family (dotnet/index.ts:60-282): reload, cancel, the
/// solution/project-reference edit ids, build/restore/clean, format,
/// publish, the NuGet package ops, tests, TRX install. The shell owns a
/// NuGet pane surface through the BuildToolAction drain; ops whose
/// backend surface has no pane register hidden chained to the notice
/// arm (the drain's default names the op).
fn install_dotnet(cx: &App) {
    register(
        cx,
        spec(
            "dotnet.reload",
            "Reload .NET Workspace",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.reload".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.cancel",
            "Cancel .NET Operation",
            None,
            None,
            ShellAction::BuildToolAction { id: "dotnet.cancel".into() },
        ),
    );
    // #7421's hidden solution/reference edit ids: the menu rows pass
    // the paths; no arg plumbing exists yet, the drain names the gap.
    for (id, title) in [
        ("dotnet.solution.addProject", "Add Existing Project to Solution"),
        ("dotnet.solution.removeProject", "Remove Project from Solution"),
        ("dotnet.project.addReference", "Add Project Reference"),
        ("dotnet.project.removeReference", "Remove Project Reference"),
        ("dotnet.select", "Select .NET Project"),
        ("dotnet.search", "Search NuGet Packages"),
        ("dotnet.packageChange", "Change NuGet Package"),
        ("dotnet.centralRefresh", "Refresh Central Package Management"),
        ("dotnet.sources", "Refresh NuGet Package Sources"),
        ("dotnet.sourceChange", "Change NuGet Package Source"),
    ] {
        register(cx, hidden_spec(id, title));
    }
    // dotnet.project.editFile (dotnet/index.ts:132): the TS row is hidden
    // and opens the arg's project file in the editor. The port has no arg
    // plumbing, so the drain resolves the target itself (the tree's or the
    // editor's .NET project file, run_dotnet_action's editFile arm) and
    // opens it; the row stays hidden like its TS registration.
    let edit_file_id = "dotnet.project.editFile";
    register(
        cx,
        ActionSpec {
            run: Some(Box::new(move |_| push(ShellAction::BuildToolAction { id: edit_file_id.to_string() }))),
            ..hidden_spec("dotnet.project.editFile", "Edit Project File")
        },
    );
    register(
        cx,
        spec(
            "dotnet.build",
            "Build .NET Project",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.build".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.restore",
            "Restore .NET Project",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.restore".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.clean",
            "Clean .NET Project",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.clean".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.format",
            "Run dotnet format",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.format".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.formatVerify",
            "Verify dotnet format (No Changes)",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.formatVerify".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.publish",
            "Publish .NET Project…",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.publish".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.audit",
            "Audit NuGet Packages",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.audit".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.packages",
            "Refresh NuGet Packages",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.packages".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.checkUpdates",
            "Check NuGet Package Updates",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.checkUpdates".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.discover",
            "Discover .NET Tests",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.discover".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.test",
            "Run .NET Tests",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.test".into() },
        ),
    );
    register(
        cx,
        spec(
            "dotnet.installTrx",
            "Install TRX reporting",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "dotnet.installTrx".into() },
        ),
    );
    // The EF Core rows (dotnet/index.ts:195-201, EF_ACTIONS at :54-59,
    // ef.ts `flow`): the TS flow asks for the migration name, picks the
    // startup project / DbContext / framework through its workspace
    // model, then runs `dotnet ef` in the Build window over the host's
    // build_dotnet_ef; the port's run_dotnet_ef (main.rs) walks the same
    // chain with the .NET projects it reads from the solution's project
    // files, so the rows are live.
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.ef.add",
            "Add EF Core Migration…",
            "projectOpen && !build.running",
            ShellAction::BuildToolAction { id: "dotnet.ef.add".into() },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.ef.remove",
            "Remove Last EF Core Migration…",
            "projectOpen && !build.running",
            ShellAction::BuildToolAction { id: "dotnet.ef.remove".into() },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.ef.list",
            "List EF Core Migrations",
            "projectOpen && !build.running",
            ShellAction::BuildToolAction { id: "dotnet.ef.list".into() },
        ),
    );
    // xcode.bsp.check (tools/xcodeBsp.ts:130): hidden, cocoapods actions
    // rerun it after `pod install` (run/cocoapodsActions.ts).
    register(
        cx,
        hidden_spec_when_action(
            "xcode.bsp.check",
            "Check Xcode Build Server Config",
            "projectOpen",
            ShellAction::XcodeBspCheck,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.ef.update",
            "Update Database (EF Core)…",
            "projectOpen && !build.running",
            ShellAction::BuildToolAction { id: "dotnet.ef.update".into() },
        ),
    );
    // dotnet.userSecrets (dotnet/index.ts:203, userSecrets.ts:31 manageUserSecrets):
    // save all, read the UserSecretsId through `dotnet msbuild -getProperty`, offer
    // `dotnet user-secrets init` when missing, then open the secrets file the host op
    // returns in the editor.
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.userSecrets",
            "Manage User Secrets",
            "projectOpen",
            ShellAction::BuildToolAction { id: "dotnet.userSecrets".into() },
        ),
    );
    // The Assembly view rows (assembly/actions.ts:36): Decompile and Show
    // IL open the focused assembly's lead type/member. The port has no
    // Assembly editor kind (the tree surface of AssemblyView.tsx), so
    // neither has a target to act on; the ids stay registered for preset
    // bindings and resolve to the same dotnet.assembly.* drain arms, whose
    // "no .NET assembly in focus" notice names the gap.
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.assembly.decompile",
            "Decompile",
            "assemblyViewFocus",
            ShellAction::BuildToolAction { id: "dotnet.assembly.decompile".into() },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "dotnet.assembly.showIl",
            "Show IL",
            "assemblyViewFocus",
            ShellAction::BuildToolAction { id: "dotnet.assembly.showIl".into() },
        ),
    );
}

/// The deployment surface's activation rows (deployment/index.ts:86-88):
/// the Remote Host tool window and the transfer ids the shell drains
/// over `ide_host::ops::deploy`.
fn activate_deployment_surfaces(cx: &App) {
    register(
        cx,
        spec(
            "toolwindow.remotehost",
            "Remote Host",
            None,
            None,
            ShellAction::BuildToolAction { id: "deployment.browseRemoteHost".into() },
        ),
    );
}

/// The maven.* family (build-tools/index.ts:349-481): the real chains the
/// window owns (reload/cancel, toggles, expand/collapse), the rows the
/// shell routes (executeGoal, settings, download JDK); the ids whose ops
/// have no shell surface yet register inert with the gap named.
fn install_maven(cx: &App) {
    register(
        cx,
        spec(
            "maven.reload",
            "Reload All Maven Projects",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.reload".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.cancelReload",
            "Stop Reloading Maven Projects",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.cancelReload".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.generateSources",
            "Generate Sources and Update Folders For All Projects",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.generateSources".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.addProjects",
            "Add Maven Projects",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.addProjects".into() },
        ),
    );
    // maven.importExternal (build-tools/index.ts:364, "Import Module
    // from Existing Sources"): the directory picker the flow opens has
    // no port surface, the arm names the gap.
    register(
        cx,
        spec(
            "maven.importExternal",
            "Import Module from Existing Sources",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.importExternal".into() },
        ),
    );
    // build-tools.pomNavigation / pomCompletion / versionCatalog
    // (index.ts:260-263, CodeMirror editor extensions over
    // mavenGotoDeclaration / mavenDependencyCompletion /
    // mavenManagedDeclarations): the ops exist in ide-host, the
    // editor-side hover/completion extension machinery is a declared
    // gap; no spec rows exist to bind.
    register(
        cx,
        spec(
            "maven.unlinkProjects",
            "Unlink Maven Projects",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.unlinkProjects".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.executeGoal",
            "Execute Maven Goal…",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.executeGoal".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.analyzeDependencies",
            "Analyze Dependencies…",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.analyzeDependencies".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.toggleOffline",
            "Toggle Offline Mode",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.toggleOffline".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.toggleSkipTests",
            "Toggle 'Skip Tests' Mode",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.toggleSkipTests".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.expandAll",
            "Expand All",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.expandAll".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.collapseAll",
            "Collapse All",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.collapseAll".into() },
        ),
    );
    register(
        cx,
        spec(
            "maven.settings",
            "Maven Settings…",
            Some("projectOpen"),
            None,
            ShellAction::BuildToolAction { id: "maven.settings".into() },
        ),
    );
    // maven.addFileAsProject (unlinkedPom.ts:25-36): hidden and arg-driven
    // like agents.openTaskInEditor (the banner and the project view's menu
    // row execute it with the pom's path; RunFn carries no arg, so the drain
    // resolves the active editor's pom.xml, else the tree selection, and a
    // no-candidate run is a silent no-op like the TS no-arg run). WHEN is
    // the TS registration's clause verbatim (unlinkedPom.ts:31);
    // workspaceOpen never publishes in the port, unknown keys evaluate
    // false (context.rs WhenExpr), so the !workspaceOpen half passes.
    register(
        cx,
        hidden_spec_when_action(
            "maven.addFileAsProject",
            "Add as Maven Project",
            "projectOpen && !workspaceOpen",
            ShellAction::BuildToolAction { id: "maven.addFileAsProject".into() },
        ),
    );
    // maven.pluginRun (index.ts:434, hidden, a {pom, goals, debug, name,
    // saveConfiguration} arg the TS passes to the runner): the port's RunFn
    // carries no arg, so the drain opens the Execute popup preselected on
    // the active editor's pom.xml module; the goal line typed there runs
    // through the same mavenGoalConfig chain the TS request would. WHEN is
    // the TS registration's clause verbatim (index.ts:437, MAVEN_WHEN).
    register(
        cx,
        hidden_spec_when_action(
            "maven.pluginRun",
            "Run Plugin Maven Goal",
            "projectOpen && build.maven",
            ShellAction::BuildToolAction { id: "maven.pluginRun".into() },
        ),
    );
}

/// The gradle.* family (build-tools/index.ts:329-570): the ids the TS
/// registers; the shell routes the same families maven.* uses and the
/// ids whose ops have no shell surface yet register inert with the gap
/// named.
fn install_gradle(cx: &App) {
    for (id, title) in [
        ("gradle.linkProjects", "Link Gradle Projects"),
        ("gradle.unlinkProjects", "Unlink Gradle Project"),
        ("gradle.reload", "Reload All Gradle Projects"),
        ("gradle.cancelReload", "Stop Reloading Gradle Projects"),
        ("gradle.executeTask", "Execute Gradle Task…"),
        ("gradle.analyzeDependencies", "Analyze Dependencies…"),
        ("gradle.toggleOffline", "Toggle Offline Mode"),
        ("gradle.toggleSkipTests", "Toggle 'Skip Tests' Mode"),
        ("gradle.expandAll", "Expand All"),
        ("gradle.collapseAll", "Collapse All"),
    ] {
        register(cx, spec(id, title, Some("projectOpen"), None, ShellAction::BuildToolAction { id: id.into() }));
    }
}

/// The run.* family (run/index.ts:584-1266, runTabs.ts:41-71,
/// services.tsx:694-729, threadDump/actions.ts:111-123,
/// coverage/index.ts:35-49, profiler/index.ts:57-123): the real chains
/// the shell owns (Run pane start/stop, Debug pane pick-or-start,
/// config reload, the Edit Configurations dialog's import links and
/// open), the rest registered inert; the shell has no surface for
/// the behavior, the notice at each row names the gap.
fn install_run(cx: &App) {
    // run.run (index.ts:698 runSelected): the pane's Start row
    // (start_selected, the ConfigChooser's Enter accepts into it).
    register(cx, spec("run.run", "Run", Some("projectOpen"), None, ShellAction::RunStart));
    // run.stop (index.ts:749 stopAction) and the hidden run.stopProcess
    // (:757, a run id arg): the pane's Stop row (stop_run on the live
    // session); the port owns one run, so both land on it.
    register(cx, spec("run.stop", "Stop", Some("projectOpen"), None, ShellAction::RunStop));
    register(cx, hidden_chain("run.stopProcess", "Stop", "projectOpen", ShellAction::RunStop));
    // run.chooseDebugConfig (index.ts:896): the Debug pane's own
    // pick-or-start covers the chooser's debug mode; the hidden
    // run.debugConfig (:944, a config arg) rides the same route.
    register(cx, spec("run.chooseDebugConfig", "Debug…", Some("projectOpen"), None, ShellAction::RunChooseDebugConfig));
    register(
        cx,
        hidden_chain("run.debugConfig", "Debug Configuration", "projectOpen", ShellAction::RunChooseDebugConfig),
    );
    // run.reloadConfigs (index.ts:1034 loadConfigs): the same host
    // refetch the save path runs (reload_run_configs).
    register(
        cx,
        spec(
            "run.reloadConfigs",
            "Reload Run Configurations",
            Some("projectOpen"),
            None,
            ShellAction::RunReloadConfigs,
        ),
    );
    // run.editConfigs' family of dialog entries: the hidden
    // run.createConfig (:1254, a RunConfig arg) opens the dialog, and
    // the import rows (:928 vscode, :936 jetbrains) land on it too; the
    // dialog hosts the import links (run_import_sources), the
    // standalone run.serviceImport-style overlay is a declared gap.
    register(
        cx,
        hidden_chain("run.createConfig", "Create Run Configuration", "projectOpen", ShellAction::RunOpenEditConfigs),
    );
    register(
        cx,
        hidden_chain(
            "run.importVscodeLaunch",
            "Import Run Configurations from .vscode/launch.json",
            "projectOpen",
            ShellAction::RunOpenEditConfigs,
        ),
    );
    register(
        cx,
        hidden_chain(
            "run.importJetbrains",
            "Import Run Configurations from JetBrains (.run, .idea)",
            "projectOpen",
            ShellAction::RunOpenEditConfigs,
        ),
    );
    // run.runConfig / run.withExecutor / run.mcpStart / run.pluginStart:
    // the port's Run Anything routes run_config / run_temporary itself
    // (run_anything/mod.rs), and the port has no executor registry,
    // MCP run surface or plugin runner; the ids register inert.
    register(cx, hidden_spec_when("run.runConfig", "Run Configuration", "projectOpen"));
    register(cx, hidden_spec_when("run.withExecutor", "Run with Executor", "projectOpen"));
    register(cx, hidden_spec_when("run.mcpStart", "Run Configuration for an Agent", "projectOpen"));
    register(cx, hidden_spec_when("run.pluginStart", "Run Plugin Configuration", "projectOpen"));
    // run.pluginStop/pluginUpsert/agentStart carry when "projectOpen"
    // (run/index.ts); the rest have no TS gate.
    for (id, title) in [
        ("run.pluginStop", "Stop Plugin Run"),
        ("run.pluginUpsert", "Save Plugin Run Configuration"),
        ("run.agentStart", "Run Agent Command"),
    ] {
        register(cx, hidden_spec_when(id, title, "projectOpen"));
    }
    // run.sampleOutput (index.ts:584, dev-only perf harness): no perf
    // harness runs in the shell; the gap is declared here.
    register(cx, hidden_spec("run.sampleOutput", "Stream Sample Output"));
    // run.updateApplication (index.ts:690): the updatable-session
    // update flow (showApplicationUpdate); the port's pane has no
    // update-in-place surface, the gap is declared here.
    register(cx, hidden_spec_when("run.updateApplication", "Update Application", "run.updatableRunning"));
    // run.attachUnity (index.ts:714 showUnityAttach): the Unity attach
    // dialog; the port's attach dialog targets processes, not Unity
    // projects; the gap is declared here.
    register(cx, hidden_spec_when("run.attachUnity", "Attach to Unity Process", "projectOpen"));
    // The context family (index.ts:722-740: runContext, debugContext,
    // modifyContext): the active file's target resolution (runGutter.rs
    // target detection + context_config_template, contextRun.ts's
    // runContextAction slice). The drain arms open the choice popup / the
    // edit dialog over the resolved configuration.
    register(cx, hidden_chain("run.runContext", "Run Context Configuration", "projectOpen", ShellAction::RunContext));
    register(
        cx,
        hidden_chain("run.debugContext", "Debug Context Configuration", "projectOpen", ShellAction::DebugContext),
    );
    register(
        cx,
        hidden_chain("run.modifyContext", "Modify Run Configuration…", "projectOpen", ShellAction::ModifyContext),
    );
    // The CMake family (index.ts:777-812, cmake.ts): no cmake profile or
    // settings surface exists in the shell; the gap is declared here.
    register(cx, hidden_spec("run.cmakeChooseProfile", "Select CMake Profile…"));
    register(cx, hidden_spec("run.cmakeSelectProfile", "Use CMake Profile"));
    register(cx, hidden_spec("run.cmakeSettings", "CMake Settings…"));
    register(cx, hidden_spec("run.cmakeReload", "Reload CMake Project"));
    register(cx, hidden_spec("run.cmakeResetCache", "Reset Cache and Reload CMake Project"));
    // run.cmakeInstall (index.ts:901-914): the profile's `cmake --install`
    // config (the `:install` ids the detector emits). No build-title menu
    // in the shell owns it; hidden keeps the id resolvable.
    register(
        cx,
        ActionSpec {
            category: Some("Build".into()),
            description: Some("Installs the CMake project (cmake --install) after building it".into()),
            ..hidden_spec_when("run.cmakeInstall", "Install", "projectOpen && run.cmakeBuild")
        },
    );
    // The Flutter family (index.ts:819-868, flutterBuild/flutterMachine):
    // no flutter device, daemon, attach or hot-reload surface exists in
    // the shell; the gap is declared here.
    register(cx, hidden_spec_when("run.flutterChooseDevice", "Select Flutter Device…", "flutterProject"));
    register(cx, hidden_spec_when("run.flutterSelectDevice", "Use Flutter Device", "flutterProject"));
    register(cx, hidden_spec_when("run.flutterRestartDaemon", "Restart Flutter Daemon", "flutterProject"));
    register(cx, hidden_spec_when("run.flutterAttach", "Flutter Attach", "flutterProject"));
    register(cx, hidden_spec_when("run.flutterHotReload", "Hot Reload", "run.flutterHotReloadable"));
    register(cx, hidden_spec_when("run.flutterHotRestart", "Hot Restart", "run.flutterHotReloadable"));
    // The test-tree rows (index.ts:957-1025): no test tree view exists
    // in the shell (run pane is one session's console); the gap is
    // declared here.
    register(cx, hidden_spec_when("run.rerunFailed", "Rerun Failed Tests", "projectOpen && run.canRerunFailed"));
    register(
        cx,
        ActionSpec {
            key_when: Some("testTreeFocus".into()),
            ..hidden_spec_when("run.expandAllTests", "Expand All", "projectOpen && activeToolWindow == 'run'")
        },
    );
    register(
        cx,
        ActionSpec {
            key_when: Some("testTreeFocus".into()),
            ..hidden_spec_when("run.collapseAllTests", "Collapse All", "projectOpen && activeToolWindow == 'run'")
        },
    );
    register(
        cx,
        hidden_spec_when("run.exportTestResults", "Export Test Results…", "projectOpen && activeToolWindow == 'run'"),
    );
    register(cx, hidden_spec_when("run.toggleTestDurations", "Show Test Durations", "projectOpen"));
    register(cx, hidden_spec_when("run.toggleTrackRunningTest", "Track Running Test", "projectOpen"));
    register(
        cx,
        hidden_spec_when("run.toggleSelectFirstFailedTest", "Select First Failed Test When Finished", "projectOpen"),
    );
    // The run tab rows (runTabs.ts:41-71): the port's run pane owns one
    // session, no tab strip or pinning exists; the gap is declared
    // here.
    register(cx, hidden_spec("run.closeTab", "Close Tab"));
    register(cx, hidden_spec("run.closeOtherTabs", "Close Other Tabs"));
    register(cx, hidden_spec("run.closeAllTabs", "Close All Tabs"));
    register(cx, hidden_spec("run.pinTab", "Pin / Unpin Tab"));
    // The services rows (services.tsx:694-729) over the Services tool
    // window's tree: the group trio and the add/hide pair chain; the TS
    // takes a tree key as the action's arg, the port acts on the pane's
    // selection instead (the arg-carrying call sites are tree context
    // menus the port has not built yet).
    register(
        cx,
        hidden_chain(
            "run.services.runAll",
            "Run All",
            "projectOpen && activeToolWindow == 'services'",
            ShellAction::ServicesRunAll,
        ),
    );
    register(
        cx,
        hidden_chain(
            "run.services.restartAll",
            "Restart All",
            "projectOpen && activeToolWindow == 'services'",
            ShellAction::ServicesRestartAll,
        ),
    );
    register(
        cx,
        hidden_chain(
            "run.services.stopAll",
            "Stop All",
            "projectOpen && activeToolWindow == 'services'",
            ShellAction::ServicesStopAll,
        ),
    );
    // run.services.openBrowser (services.tsx:710): the reference opens a
    // running web application's HTTP address; RunInfo carries no http
    // port, the gap stays declared here.
    register(cx, hidden_spec("run.services.openBrowser", "Open in Browser"));
    register(
        cx,
        hidden_chain(
            "run.services.addType",
            "Add Service",
            "projectOpen && activeToolWindow == 'services'",
            ShellAction::ServicesAddType,
        ),
    );
    register(
        cx,
        hidden_chain(
            "run.services.hideConfig",
            "Remove from Services",
            "projectOpen && activeToolWindow == 'services'",
            ShellAction::ServicesHideConfig,
        ),
    );
    // The thread-dump rows (threadDump/actions.ts:111-123): no JVM
    // thread-dump surface exists in the shell; the gap is declared
    // here.
    register(cx, hidden_spec_when("run.dumpThreads", "Dump Threads", "run.jvmRunning"));
    register(cx, hidden_spec("run.openThreadDump", "Open Thread Dump"));
    // The coverage rows (coverage/index.ts:35-49): run.coverage and
    // run.coverageContext route through the coverage executor
    // (coverage_prepare/collect, the pane's Run row); the context arm
    // resolves no per-caret configuration in the port, so it runs the
    // selected configuration too.
    register(cx, spec("run.coverage", "Run with Coverage", Some("projectOpen"), None, ShellAction::CoverageRun));
    register(
        cx,
        spec(
            "run.coverageContext",
            "Run Context Configuration with Coverage",
            Some("projectOpen"),
            None,
            ShellAction::CoverageRunContext,
        ),
    );
    // coverage.importReport (coverage/index.ts:56): the OS report picker
    // plus coverage_import (reports.tsx:59).
    register(
        cx,
        spec(
            "coverage.importReport",
            "Import a Coverage Report…",
            Some("projectOpen"),
            None,
            ShellAction::CoverageImportReport,
        ),
    );
    // The profiler rows (profiler/index.ts:57-123) route through
    // run.withExecutor's profiler executors; the port has no profiler
    // surface, the gap is declared here.
    register(cx, hidden_spec_when("run.profile", "Profile", "projectOpen"));
    register(cx, hidden_spec_when("run.profileAllocations", "Profile Allocations", "projectOpen"));
    register(cx, hidden_spec_when("run.profileLiveObjects", "Profile Live Objects", "projectOpen"));
    register(cx, hidden_spec_when("run.profileContext", "Profile Context Configuration", "projectOpen"));
}

/// Tab cycling + search-everywhere entry points (diff-plan §1a rows).
fn install_navigate(cx: &App) {
    // editorSplit publishes false (no split editor in the port), so the TS
    // clause passes verbatim (actions.ts:1740).
    register(
        cx,
        spec(
            "editor.closeTab",
            "Close Tab",
            Some("(editorTabsOpen || editorSplit) && !toolWindowFocus"),
            None,
            ShellAction::CloseTab,
        ),
    );
    register(cx, spec("editor.nextTab", "Select Next Tab", Some(TABS_WHEN), None, ShellAction::NextTab));
    register(cx, spec("editor.prevTab", "Select Previous Tab", Some(TABS_WHEN), None, ShellAction::PrevTab));
    // The "select the tab at position N" rows (actions.ts GO_TO_TAB_TITLES
    // :207-217 mapped over ids editor.goToTab1-9 :2001-2007, plus the
    // Alt+0-style editor.goToLastTab :2010-2016). vscode presets bind
    // Ctrl+1-9/0 through the same ids.
    for (i, title) in [
        "Select Tab 1",
        "Select Tab 2",
        "Select Tab 3",
        "Select Tab 4",
        "Select Tab 5",
        "Select Tab 6",
        "Select Tab 7",
        "Select Tab 8",
        "Select Tab 9",
    ]
    .into_iter()
    .enumerate()
    {
        register(
            cx,
            spec(
                &format!("editor.goToTab{}", i + 1),
                title,
                Some(TABS_WHEN),
                None,
                ShellAction::GoToTab(crate::tabs::TabPosition::Index(i)),
            ),
        );
    }
    register(
        cx,
        spec(
            "editor.goToLastTab",
            "Select Last Tab",
            Some(TABS_WHEN),
            None,
            ShellAction::GoToTab(crate::tabs::TabPosition::Last),
        ),
    );
    // The tab-depth rows (actions.ts:1824/:1834/:1869/:1883). closeOther /
    // closeAll / pin are palette-only in TS (the tab context menu owns
    // them); presets bind reopenClosedTab on netbeans only (:3051).
    register(cx, spec("editor.closeOtherTabs", "Close Other Tabs", Some(TABS_WHEN), None, ShellAction::CloseOtherTabs));
    register(
        cx,
        spec("editor.closeAllTabs", "Close All Tabs", Some("editorTabsOpen"), None, ShellAction::CloseAllTabs),
    );
    register(
        cx,
        spec("editor.pinTab", "Pin / Unpin Tab", Some("editorTabsOpen || toolWindowFocus"), None, ShellAction::PinTab),
    );
    register(cx, spec("editor.reopenClosedTab", "Reopen Closed Tab", None, None, ShellAction::ReopenClosedTab));
    // The old arm's search_everywhere.is_none() guard moves into the drain
    // handler (open_search_everywhere keeps its own guard semantics).
    register(
        cx,
        spec(
            "navigate.gotoFile",
            "Go to File…",
            Some("projectOpen"),
            None,
            ShellAction::OpenSearchEverywhereOn(SeCategory::Files),
        ),
    );
    register(
        cx,
        spec("navigate.recentFiles", "Recent Files", Some("projectOpen"), None, ShellAction::OpenSearchEverywhere),
    );
    // run-anything/index.ts: `runAnything.show`, "Run Anything…", gated on
    // projectOpen like the TS registration; the intellij presets already
    // bind Ctrl Ctrl (presets.json runAnything.show rows), which the
    // dispatcher's DoubleModifierRecognizer drives.
    register(cx, spec("runAnything.show", "Run Anything…", Some("projectOpen"), None, ShellAction::OpenRunAnything));
    // The navigation suite, search/index.ts:364-437 / :527. TS binds all
    // of these in intellij-macos.ts (navigate.back/forward :20-21,
    // gotoClass :10, gotoSymbol :12, switcher :16-17, recentLocations :19,
    // fileStructure :26) and find.inPath :75; the Rust presets.json
    // already carries the same rows, so the bindings resolve.
    register(cx, spec("navigate.back", "Back", Some("projectOpen"), None, ShellAction::NavigateBack));
    register(cx, spec("navigate.forward", "Forward", Some("projectOpen"), None, ShellAction::NavigateForward));
    register(cx, spec("navigate.gotoClass", "Go to Class…", Some("projectOpen"), None, ShellAction::OpenGotoClass));
    register(cx, spec("navigate.gotoSymbol", "Go to Symbol…", Some("projectOpen"), None, ShellAction::OpenGotoSymbol));
    register(
        cx,
        spec(
            "navigate.recentLocations",
            "Recent Locations",
            Some("projectOpen"),
            None,
            ShellAction::OpenRecentLocations,
        ),
    );
    register(
        cx,
        spec("navigate.fileStructure", "File Structure", Some("projectOpen"), None, ShellAction::OpenFileStructure),
    );
    register(cx, spec("navigate.switcher", "Switcher", Some("projectOpen"), None, ShellAction::SwitcherForward));
    register(
        cx,
        spec("navigate.switcherBack", "Switcher (Backward)", Some("projectOpen"), None, ShellAction::SwitcherBack),
    );
    register(cx, spec("find.inPath", "Find in Files…", Some("projectOpen"), None, ShellAction::FindInPath));
    // code-insight/index.ts:149/:152 (find.usages / find.showUsages) and
    // :198/:205 (navigate.callHierarchy / navigate.typeHierarchy); the
    // intellij-macos rows ride presets.json (find.usages ⌥F7 :302,
    // find.showUsages ⌥⌘F7 :78, callHierarchy ⌃⌥H :29, typeHierarchy ⌃H :30).
    register(cx, spec("find.usages", "Find Usages", Some(EDITOR_WHEN), None, ShellAction::FindUsages));
    register(cx, spec("find.showUsages", "Show Usages", Some(EDITOR_WHEN), None, ShellAction::ShowUsages));
    // navigate.nextOccurrence / navigate.prevOccurrence (toolwindows/
    // actions.ts:290/:299, titles "Next Occurrence"/"Previous Occurrence",
    // keywords usage/result/find verbatim, when projectOpen): the TS drain
    // is goToOccurrence over registerOccurrenceNavigator contributions,
    // which has zero production registrants in TS (only test files
    // register it), so TS production always no-ops. Port parity: no
    // occurrenceNavigator seam exists in the port tool windows, so the
    // rows register inert; the presets.json bindings (f17/gpui rows
    // navigate.nextOccurrence/prevOccurrence) resolve once registered.
    for (id, title, icon) in [
        ("navigate.nextOccurrence", "Next Occurrence", "arrow-down"),
        ("navigate.prevOccurrence", "Previous Occurrence", "arrow-up"),
    ] {
        register(
            cx,
            ActionSpec {
                id: id.into(),
                title: title.into(),
                category: Some("Navigate".into()),
                icon: Some(icon.into()),
                keywords: vec!["usage".into(), "result".into(), "find".into()],
                when: Some("projectOpen".into()),
                keymap: true,
                ..Default::default()
            },
        );
    }
    // find.showUsageResults (code-insight/index.ts:191-198): hidden and
    // arg-driven like agents.openTaskInEditor: TS no-arg runs do nothing;
    // direct callers use the port's show_usage_results (usages/mod.rs:303,
    // called from the structural flow at main.rs:5257). RunFn carries no
    // arg, so the drain is a no-op.
    register(cx, hidden_spec("find.showUsageResults", "Show Usage Results"));
    // navigate.next/prevHighlightedUsage (lsp/actions.ts:488-499): step
    // the caret through find.highlightUsages' sticky ranges, falling
    // back to next/prevOccurrence without them. The port has no
    // usage-highlight ranges (find.highlightUsages' row above names the
    // lsp_document_highlights seam), and next/prevOccurrence register
    // inert themselves (no occurrenceNavigator seam), so both rows
    // register inert; the F3/⇧F3 presets resolve to them.
    register(cx, hidden_spec_when("navigate.nextHighlightedUsage", "Next Highlighted Usage", "editorTextFocus"));
    register(cx, hidden_spec_when("navigate.prevHighlightedUsage", "Previous Highlighted Usage", "editorTextFocus"));
    register(
        cx,
        spec("navigate.callHierarchy", "Call Hierarchy", Some(EDITOR_WHEN), None, ShellAction::OpenCallHierarchy),
    );
    register(
        cx,
        spec("navigate.typeHierarchy", "Type Hierarchy", Some(EDITOR_WHEN), None, ShellAction::OpenTypeHierarchy),
    );
    // The bookmark rows (search/index.ts:544/:629). F3 / ⌘F3 ride
    // presets.json's navigate.toggleBookmark / navigate.showBookmarks
    // rows on the intellij presets (no binding on the others).
    register(
        cx,
        spec("navigate.toggleBookmark", "Toggle Bookmark", Some("projectOpen"), None, ShellAction::ToggleBookmark),
    );
    register(
        cx,
        spec("navigate.showBookmarks", "Show Bookmarks", Some("projectOpen"), None, ShellAction::ShowBookmarks),
    );
}

/// The editor-pane keys (diff-plan §1b rows). Every handler is a queue
/// push; the drain forwards to `ShellState::Ready`'s editor entity.
fn install_editor_keys(cx: &App) {
    // file.save: TS registers saveAll; the port saves the active doc only.
    // id + port behaviour kept, delta noted (registrations.md §1b ruling).
    register(cx, spec("file.save", "Save All", None, None, ShellAction::SaveActiveDoc));
    register(
        cx,
        spec("navigate.gotoLine", "Go to Line:Column…", Some(EDITOR_WHEN), None, ShellAction::RequestGotoLineDialog),
    );
    register(
        cx,
        spec("find.next", "Find Next Occurrence", Some(EDITOR_WHEN), None, ShellAction::RepeatDocSearch(true)),
    );
    register(
        cx,
        spec("find.previous", "Find Previous Occurrence", Some(EDITOR_WHEN), None, ShellAction::RepeatDocSearch(false)),
    );
    // Meta+B resolves to navigate.declaration (presets.json intellij-macos
    // single look-up, diff-plan B3); the removed cmd+b arm's
    // request_goto_definition body moves to the drain.
    register(
        cx,
        spec("navigate.declaration", "Go to Declaration", Some(EDITOR_WHEN), None, ShellAction::RequestGotoDefinition),
    );
    register(cx, spec("find.inFile", "Find", Some(EDITOR_WHEN), None, ShellAction::OpenDocSearch(false)));
    // Meta+R collides with run.rerun; when resolves it (EDITOR_WHEN vs
    // activeToolWindow == 'run'), criterion 6.
    register(cx, spec("find.replaceInFile", "Replace", Some(EDITOR_WHEN), None, ShellAction::OpenDocSearch(true)));
    register(
        cx,
        spec("code.quickDocumentation", "Quick Documentation", Some(EDITOR_WHEN), None, ShellAction::ShowHoverAtCaret),
    );
    // The kit owns the completion popup: the drain reaches the pane's
    // EditorState.show_completions directly, no shell method (B2).
    register(cx, spec("code.completion", "Code Completion", Some(EDITOR_WHEN), None, ShellAction::ShowCompletions));
    // inlineCompletion.ts :317-368: the six editor.inlineCompletion.* ids.
    // The preset bindings (presets.json: intellij-macos Alt+\\ / Tab /
    // Meta+Right / Escape / Alt+] / Alt+[) ride the registered ids. Trigger
    // re-asks at the caret (the kit's schedule owns debounced typing);
    // accept/dismiss route to the kit's ghost state. acceptWord / next /
    // previous have no kit equivalent yet (declared later slice) — their
    // ids register so the bindings resolve and the keymap page lists them.
    register(
        cx,
        spec(
            "editor.inlineCompletion.trigger",
            "Call Inline Completion",
            Some(EDITOR_WHEN),
            None,
            ShellAction::TriggerInlineCompletion,
        ),
    );
    // inlineCompletion.ts:288 VISIBLE = "editorTextFocus && inlineCompletionVisible",
    // the shown() gate all five ghost actions share (inlineCompletion.ts:318-
    // 324). The port publishes inlineCompletionVisible from the focused
    // pane's render, so the weak EDITOR_WHEN no longer claims Escape in
    // dialogs with focused inputs (when_context_for_key clears editorTextFocus
    // there, keymap.ts:706-712 D4).
    let inline_when = "editorTextFocus && inlineCompletionVisible";
    register(
        cx,
        spec(
            "editor.inlineCompletion.accept",
            "Insert Inline Proposal",
            Some(inline_when),
            None,
            ShellAction::AcceptInlineCompletion,
        ),
    );
    register(
        cx,
        spec(
            "editor.inlineCompletion.acceptWord",
            "Insert Inline Proposal: Next Word",
            Some(inline_when),
            None,
            ShellAction::AcceptInlineCompletion,
        ),
    );
    register(
        cx,
        spec(
            "editor.inlineCompletion.dismiss",
            "Hide Inline Proposal",
            Some(inline_when),
            None,
            ShellAction::DismissInlineCompletion,
        ),
    );
    register(
        cx,
        spec(
            "editor.inlineCompletion.next",
            "Show Next Inline Proposal",
            Some(inline_when),
            None,
            ShellAction::DismissInlineCompletion,
        ),
    );
    register(
        cx,
        spec(
            "editor.inlineCompletion.previous",
            "Show Previous Inline Proposal",
            Some(inline_when),
            None,
            ShellAction::DismissInlineCompletion,
        ),
    );
    // intentions.ts ⌥↵: the kit owns the popup (ToggleCodeActions fires
    // handle_code_action_trigger); the drain only routes the keystroke to
    // the focused editor's kit action.
    register(
        cx,
        spec("code.showIntentions", "Show Context Actions", Some(EDITOR_WHEN), None, ShellAction::ShowIntentions),
    );
    // actions.ts:362: ⌘P parameter info; the pane owns the popup
    // (signature.rs, the shell-first ruling), the drain forwards to
    // show_signature_at_caret. The intellij-macos preset already binds
    // Meta+P to this id (presets.json:245).
    register(
        cx,
        spec("code.parameterInfo", "Parameter Info", Some(EDITOR_WHEN), None, ShellAction::ShowSignatureAtCaret),
    );
    register(
        cx,
        // actions.ts:1010-1033 PopupHector: the current file's highlighting
        // level. The when is TS's bare `textEditorActive`, not EDITOR_WHEN.
        spec(
            "editor.highlightingLevel",
            "Configure Current File Analysis…",
            Some("textEditorActive"),
            None,
            ShellAction::ShowHighlightingLevelMenu,
        ),
    );
    // actions.ts:1132-1133, 1232-1233: the four folding commands. Titles
    // are the TS literals ("Collapse"/"Expand"/"Collapse All"/"Expand
    // All"); register() tx-resolves them, so the catalog rows ride this
    // chunk's commit.
    register(cx, spec("code.fold", "Collapse", Some(EDITOR_WHEN), None, ShellAction::FoldAtCaret));
    register(cx, spec("code.unfold", "Expand", Some(EDITOR_WHEN), None, ShellAction::UnfoldAtCaret));
    register(cx, spec("code.foldAll", "Collapse All", Some(EDITOR_WHEN), None, ShellAction::FoldAll));
    register(cx, spec("code.unfoldAll", "Expand All", Some(EDITOR_WHEN), None, ShellAction::UnfoldAll));
    // actions.ts:1571: the block fold rides the folding engine's caret
    // fold (collapseBlock's TS view.fold range work maps onto it).
    register(
        cx,
        hidden_spec_when_action("code.collapseBlock", "Fold Code Block", EDITOR_WHEN, ShellAction::FoldAtCaret),
    );
    // actions.ts:1256-1257, 1546: the occurrence commands. Titles are the TS
    // literals; the preset bindings (⌃G / ⌃⌘G / ⌃⇧G on intellij-macos) ride
    // presets.json's rows, which already ship the ids.
    register(
        cx,
        spec(
            "code.addCaretNextOccurrence",
            "Add Selection for Next Occurrence",
            Some(EDITOR_WHEN),
            None,
            ShellAction::AddCaretNextOccurrence,
        ),
    );
    register(
        cx,
        spec(
            "code.selectAllOccurrences",
            "Select All Occurrences",
            Some(EDITOR_WHEN),
            None,
            ShellAction::SelectAllOccurrences,
        ),
    );
    register(
        cx,
        spec(
            "code.unselectOccurrence",
            "Unselect Occurrence",
            Some(EDITOR_WHEN),
            None,
            ShellAction::UnselectOccurrence,
        ),
    );
    // actions.ts:1485-1495: registered-inert — TS's own run() is empty (the
    // mouse selection style owns alt-click), and the kit implements the
    // caret add/remove natively (gpui-base add_cursor_at, Alt+Left). The
    // spec exists so Alt+Shift+Button1 resolves; no drain arm.
    register(
        cx,
        ActionSpec {
            id: "editor.addOrRemoveCaret".to_string(),
            title: "Add or Remove Caret".to_string(),
            when: Some("textEditorActive".to_string()),
            keymap: true,
            ..Default::default()
        },
    );
}

/// The refactor.* family (lsp/actions.ts:527-561, catalog.ts:44's
/// REFACTORINGS order): every id opens its dialog over the focused
/// editor pane (refactorThis.ts:286 / rename.ts:149 / signature.ts:179
/// / safeDelete.ts / hierarchy.ts / javaMove.ts / pythonMove.ts /
/// extractInterface.ts). Registered inert for langs with no dialog
/// port yet is not needed: the drain shows each op's honest state.
/// Wave-11 census, Editor core + editor-lsp rows: the ids the parity audit
/// found absent from the port (census-w11-hatchling.md, lane editor).
/// Registrations only: this lane touches no main.rs drain arms. Chaining
/// ids reuse existing arms where one fits; the rest are inert rows that
/// name their gap, flagged for the coordinator.
fn install_editor_lsp_parity(cx: &App) {
    // code.reformatFile / code.cleanupFile / code.optimizeImportsFile
    // (lsp/actions.ts:452-469): hidden `{ path }` variants of the
    // code.reformat / code.cleanup / code.optimizeImports family, run by
    // menu hosts that pass a file target. The port's code.* rows stay
    // inert (no drain arm applies a source action to a path yet), so the
    // file variants ride the same inert state, their TS `hidden: true`
    // kept.
    register(cx, hidden_spec_when("code.reformatFile", "Reformat File", "projectOpen"));
    register(cx, hidden_spec_when("code.cleanupFile", "Code Cleanup in File", "projectOpen"));
    register(cx, hidden_spec_when("code.optimizeImportsFile", "Optimize Imports in File", "projectOpen"));
    // code.reformatFiles (analysis/index.ts:88, the delegated Reformat
    // Code dialog opener over `{ files, directories }`): opens the
    // Reformat Code dialog (dialogs.rs) like the TS, when the caller
    // passes targets; an empty arg stays a no-op (TS filters empty
    // arrays too).
    register(cx, hidden_chain("code.reformatFiles", "Reformat Code…", "projectOpen", ShellAction::OpenReformatDialog));
    // code.applyPastedImports (importsOnPaste.ts:394): the imports-on-
    // paste popup's Add Imports accept. The popup itself needs the paste
    // inspection feed the port lacks; the id resolves for the popup row.
    register(cx, hidden_spec("code.applyPastedImports", "Add Imports"));
    // lsp.formatOnSave / lsp.rearrangeOnSave (actions.ts:314/340):
    // registerSaveParticipant rows, settings-gated save hooks, never
    // user-invocable; the port's save path has no participant chain yet,
    // so both stay inert ids.
    register(cx, hidden_spec("lsp.formatOnSave", "Reformat on Save"));
    register(cx, hidden_spec("lsp.rearrangeOnSave", "Rearrange on Save"));
    // find.scrollToResults (actions.ts:1800): the find bar preference
    // toggle, when findBarOpen, no preset binding. The port's find strip
    // keeps no scrollToResults preference yet; inert row.
    register(cx, hidden_spec_when("find.scrollToResults", "Scroll to Results During Typing", "findBarOpen"));
    // find.highlightUsages (lsp/actions.ts:496): the sticky document
    // highlights of the caret's symbol. Needs a HighlightUsages drain
    // arm plus a pane highlights request cycle (lsp_document_highlights
    // exists in ide-host); flagged for the coordinator, inert here.
    register(cx, hidden_spec_when("find.highlightUsages", "Highlight Usages in File", EDITOR_WHEN));
    // usages.exportToTextFile (code-insight/index.ts:180) and
    // find.exportToTextFile (search/index.ts:481): the Export to Text
    // File… rows over the active Usages / Find pane. Need an
    // ExportPaneToTextFile drain arm that writes the pane's rows;
    // flagged for the coordinator, inert here.
    register(
        cx,
        hidden_spec_when(
            "usages.exportToTextFile",
            "Export to Text File…",
            "projectOpen && activeToolWindow == 'usages'",
        ),
    );
    register(
        cx,
        hidden_spec_when("find.exportToTextFile", "Export to Text File…", "projectOpen && activeToolWindow == 'find'"),
    );
    // navigate.gotoEndpoint (search/index.ts:391): Search Everywhere
    // pre-opened on the Endpoints tab (the indexed request mappings).
    register(
        cx,
        spec(
            "navigate.gotoEndpoint",
            "Go to Endpoint…",
            Some("projectOpen"),
            None,
            ShellAction::OpenSearchEverywhereOn(SeCategory::Endpoints),
        ),
    );
    // bookmarks.toggleFileBookmark / bookmarks.newList (search/index.ts
    // :568/:587): the file/folder bookmark toggle stays inert (the port's
    // store keeps line bookmarks only); newList runs the naming prompt.
    register(cx, hidden_spec_when("bookmarks.toggleFileBookmark", "Toggle File Bookmark", "projectOpen"));
    // bookmarks.newList (search/index.ts:587): the naming prompt over the
    // shared lists (the tool window's own New List… row runs the same
    // shell path).
    register(
        cx,
        hidden_spec_when_action(
            "bookmarks.newList",
            "New Bookmark List…",
            "projectOpen",
            ShellAction::BookmarksNewList,
        ),
    );
    // search.editScopes (search.ts:158 EDIT_SCOPES_ACTION, the Find
    // dialog's Edit Scopes… row): no scopes editor in the port, inert.
    register(cx, hidden_spec_when("search.editScopes", "Edit Scopes…", "projectOpen"));
    // vim.jumpBack / vim.jumpForward (core/actions.ts:1875-1881): hidden
    // vim-jump history walkers over the ctrl.jump stack; the port has no
    // vim emulation engine (vim.mode stays data-dark), inert ids.
    register(cx, hidden_spec("vim.jumpBack", "Back"));
    register(cx, hidden_spec("vim.jumpForward", "Forward"));
    // templates.newFromTemplate (templates/index.ts:262): opens the new
    // file dialog pre-filled from a file template over `{ directory }`.
    // The port's New popup has no template picker yet, inert.
    register(cx, hidden_spec_when("templates.newFromTemplate", "New from Template…", "projectOpen"));
    // emmet.updateTag (templates/index.ts:254): the Emmet tag rewrite,
    // gated to markup languages verbatim from the TS registration. No
    // Emmet engine in the port, inert.
    register(
        cx,
        hidden_spec_when(
            "emmet.updateTag",
            "Update Tag with Emmet",
            "textEditorActive && (editorLangId == html || editorLangId == vue || editorLangId == svelte || editorLangId == xml)",
        ),
    );
    // scratch.createFromSelection (scratch/index.ts:39, the intention
    // row) and scratch.fromSelection (the contribution id, :47): the
    // create-scratch-from-selection pair. The port's scratch module owns
    // the chooser and buffer spawn; the selection capture needs the
    // intention pipeline, inert.
    register(cx, hidden_spec_when("scratch.createFromSelection", "Create new scratch file from selection", ""));
    register(cx, hidden_spec_when("scratch.fromSelection", "Create new scratch file from selection", ""));
    // scratch.new (scratch/index.ts:105): the New popup's menu group id
    // (menu host, not a user-invocable action); resolved inert so menu
    // ids the audit greps resolve.
    register(cx, hidden_spec("scratch.new", "Scratch File"));
    // templates.new (templates/index.ts:124): the New popup's file
    // template menu group id, same menu-host shape as scratch.new.
    register(cx, hidden_spec("templates.new", "From Template…"));
}

fn install_refactor(cx: &App) {
    register(cx, spec("refactor.this", "Refactor This…", Some(EDITOR_WHEN), None, ShellAction::OpenRefactorThis));
    for id in crate::editor::refactor_dialogs::REFACTOR_IDS {
        register(cx, spec(id.action_id(), id.title(), Some(EDITOR_WHEN), None, ShellAction::RunRefactor(*id)));
    }
    // refactor.thisMenu (lsp/actions.ts:516, the context menu's Refactor
    // This… row): same pick as refactor.this, its own IDEA id.
    register(cx, spec("refactor.thisMenu", "Refactor This…", Some(EDITOR_WHEN), None, ShellAction::OpenRefactorThis));
    // code.generate (lsp/actions.ts:551): the generate-kind popup. The
    // shell routes to the kit's code-action menu filtered the honest way:
    // the registered id resolves the binding, the drain opens the same
    // surface Show Context Actions uses (the caret's server actions).
    register(cx, spec("code.generate", "Generate…", Some(EDITOR_WHEN), None, ShellAction::ShowGenerateMenu));
    // Go To delta rows (controller.ts:1084-1101, lsp/actions.ts:477's
    // gotoAction family): the host's goto op answers TypeDeclaration and
    // SourceDefinition; no related-symbol or test op exists in ide-host,
    // so those ids stay hidden-inert until one lands.
    register(
        cx,
        spec(
            "navigate.typeDeclaration",
            "Type Declaration",
            Some(EDITOR_WHEN),
            None,
            ShellAction::RequestGotoKind(GotoKind::TypeDefinition),
        ),
    );
    register(
        cx,
        spec(
            "navigate.sourceDefinition",
            "Go to Source Definition",
            Some(EDITOR_WHEN),
            None,
            ShellAction::RequestSourceDefinition,
        ),
    );
    register(cx, hidden_spec_when("navigate.relatedSymbol", "Related Symbol…", EDITOR_WHEN));
    register(cx, hidden_spec_when("navigate.gotoTest", "Test", EDITOR_WHEN));
}

/// The editor-area parity rows (the fix lane): the 107 missing
/// user-invocable editor.* ids. Real chains where a shell surface exists
/// (the kit's caret actions, the pane's scroll/copy/tab arms), hidden
/// inert with an honest notice where none does (the addOrRemoveCaret
/// precedent). Titles mirror the TS registrations (actions.ts lines in
/// each block's comments); the 86 preset-bound ids go live through these
/// rows, the remaining 21 are palette-only.
fn install_editor_parity(cx: &App) {
    use crate::editor::motions::KitMotion;
    // Motions: actions.ts:1268-1355. The kit's own caret actions carry the
    // behavior (motions.rs dispatches them onto the focus path), TS's
    // sticky-selection and completion-open branches are the kit's input
    // state's own concern.
    let motion =
        |id: &str, title: &str, kit: KitMotion| spec(id, title, Some(EDITOR_WHEN), None, ShellAction::KitMotion(kit));
    register(cx, motion("editor.up", "Move Caret Up", KitMotion::MoveUp));
    register(cx, motion("editor.down", "Move Caret Down", KitMotion::MoveDown));
    register(cx, motion("editor.left", "Move Caret Left", KitMotion::MoveLeft));
    register(cx, motion("editor.right", "Move Caret Right", KitMotion::MoveRight));
    // actions.ts lineStart (:1306): smartHome's boundary form; the kit's
    // Home/End handlers are the same boundary moves.
    register(cx, motion("editor.lineStart", "Move Caret to Line Start", KitMotion::MoveHome));
    register(cx, motion("editor.lineEnd", "Move Caret to Line End", KitMotion::MoveEnd));
    register(cx, motion("editor.textStart", "Move Caret to Text Start", KitMotion::MoveToStart));
    register(cx, motion("editor.textEnd", "Move Caret to Text End", KitMotion::MoveToEnd));
    register(cx, motion("editor.upWithSelection", "Move Caret Up with Selection", KitMotion::SelectUp));
    register(cx, motion("editor.downWithSelection", "Move Caret Down with Selection", KitMotion::SelectDown));
    register(cx, motion("editor.leftWithSelection", "Move Caret Left with Selection", KitMotion::SelectLeft));
    register(cx, motion("editor.rightWithSelection", "Move Caret Right with Selection", KitMotion::SelectRight));
    register(
        cx,
        motion(
            "editor.lineStartWithSelection",
            "Move Caret to Line Start with Selection",
            KitMotion::SelectToStartOfLine,
        ),
    );
    register(
        cx,
        motion("editor.lineEndWithSelection", "Move Caret to Line End with Selection", KitMotion::SelectToEndOfLine),
    );
    register(
        cx,
        motion("editor.textStartWithSelection", "Move Caret to Text Start with Selection", KitMotion::SelectToStart),
    );
    register(
        cx,
        motion("editor.textEndWithSelection", "Move Caret to Text End with Selection", KitMotion::SelectToEnd),
    );
    register(cx, motion("editor.moveToPageTop", "Move Caret to Page Top", KitMotion::MovePageUp));
    register(cx, motion("editor.moveToPageBottom", "Move Caret to Page Bottom", KitMotion::MovePageDown));
    register(
        cx,
        motion("editor.moveToPageTopWithSelection", "Move Caret to Page Top with Selection", KitMotion::SelectPageUp),
    );
    register(
        cx,
        motion(
            "editor.moveToPageBottomWithSelection",
            "Move Caret to Page Bottom with Selection",
            KitMotion::SelectPageDown,
        ),
    );
    // actions.ts:1509-1510, cloneCaretAbove/Below: the kit's AddCursor
    // actions (multi_cursor.rs's gesture model, key-driven arm).
    register(cx, motion("editor.cloneCaretAbove", "Clone Caret Above", KitMotion::AddCursorAbove));
    register(cx, motion("editor.cloneCaretBelow", "Clone Caret Below", KitMotion::AddCursorBelow));
    // actions.ts:1654-1655, sortLines/reverseLines (lines.ts): the pane's
    // reorder_lines arm runs the whole lines.ts rewrite, the 3909f3bd0
    // backward-selection mapping inside.
    register(
        cx,
        spec(
            "code.sortLines",
            "Sort Lines",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ReorderLines(crate::editor::lines::Reorder::Sort),
        ),
    );
    register(
        cx,
        spec(
            "code.reverseLines",
            "Reverse Lines",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ReorderLines(crate::editor::lines::Reorder::Reverse),
        ),
    );
    // Scroll: actions.ts:1359-1387, 1416-1417. The pane arms compute off
    // the kit's line height and viewport (motions.rs's step constants).
    register(
        cx,
        spec("editor.scrollToCenter", "Scroll to Center", Some(EDITOR_WHEN), None, ShellAction::ScrollToCaretCenter),
    );
    register(
        cx,
        spec(
            "editor.scrollUp",
            "Scroll Up",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ScrollByViewports(-crate::editor::motions::SCROLL_STEP_VIEWPORTS),
        ),
    );
    register(
        cx,
        spec(
            "editor.scrollDown",
            "Scroll Down",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ScrollByViewports(crate::editor::motions::SCROLL_STEP_VIEWPORTS),
        ),
    );
    register(
        cx,
        spec(
            "editor.scrollLeft",
            "Scroll Left",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ScrollByColumns(-(crate::editor::motions::SCROLL_STEP_CHARS as f64)),
        ),
    );
    register(
        cx,
        spec(
            "editor.scrollRight",
            "Scroll Right",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ScrollByColumns(crate::editor::motions::SCROLL_STEP_CHARS as f64),
        ),
    );
    // actions.ts:1364/:1367 scrollUpAndMove/DownAndMove and :1370/:1371
    // moveUpAndScroll/moveDownAndScroll (+WithSelection :1375/:1381): the
    // kit's caret move plus the scroll; the move's own reveal covers the
    // scroll half, the same honest nearest the kit offers.
    for (id, title, kit) in [
        ("editor.scrollUpAndMove", "Scroll Up and Move if Necessary", KitMotion::MoveUp),
        ("editor.scrollDownAndMove", "Scroll Down and Move if Necessary", KitMotion::MoveDown),
        ("editor.moveUpAndScroll", "Move Up and Scroll", KitMotion::MoveUp),
        ("editor.moveDownAndScroll", "Move Down and Scroll", KitMotion::MoveDown),
        ("editor.moveUpAndScrollWithSelection", "Move Up and Scroll with Selection", KitMotion::SelectUp),
        ("editor.moveDownAndScrollWithSelection", "Move Down and Scroll with Selection", KitMotion::SelectDown),
    ] {
        register(cx, motion(id, title, kit));
    }
    register(
        cx,
        spec(
            "editor.scrollToTop",
            "Scroll to Top",
            Some(EDITOR_WHEN),
            None,
            ShellAction::KitMotion(KitMotion::MoveToStart),
        ),
    );
    register(
        cx,
        spec(
            "editor.scrollToBottom",
            "Scroll to Bottom",
            Some(EDITOR_WHEN),
            None,
            ShellAction::KitMotion(KitMotion::MoveToEnd),
        ),
    );
    // Selection edits: actions.ts:1511/:1541/:1545, real pane arms.
    register(
        cx,
        spec(
            "editor.matchBrace",
            "Move Caret to Matching Brace",
            Some(EDITOR_WHEN),
            Some("editorTextFocus"),
            ShellAction::MoveToMatchingBrace,
        ),
    );
    register(
        cx,
        spec(
            "editor.swapSelectionBoundaries",
            "Swap Selection Boundaries",
            Some(EDITOR_WHEN),
            None,
            ShellAction::SwapSelectionBoundaries,
        ),
    );
    register(
        cx,
        spec("editor.selectLine", "Select Line at Caret", Some(EDITOR_WHEN), None, ShellAction::SelectLineAtCaret),
    );
    // Font zoom: actions.ts:1631-1671, the pane's font_zoom px delta.
    // The port owns one editor pane, so the All twins share the arm
    // (every editor is the active one).
    register(
        cx,
        spec("editor.increaseFontSize", "Increase Font Size", Some("projectOpen"), None, ShellAction::StepFontSize(1)),
    );
    register(
        cx,
        spec("editor.decreaseFontSize", "Decrease Font Size", Some("projectOpen"), None, ShellAction::StepFontSize(-1)),
    );
    register(
        cx,
        spec(
            "editor.increaseFontSizeAll",
            "Increase Font Size in All Editors",
            Some("projectOpen"),
            None,
            ShellAction::StepFontSize(1),
        ),
    );
    register(
        cx,
        spec(
            "editor.decreaseFontSizeAll",
            "Decrease Font Size in All Editors",
            Some("projectOpen"),
            None,
            ShellAction::StepFontSize(-1),
        ),
    );
    register(
        cx,
        spec(
            "editor.resetFontSize",
            "Reset Font Size",
            Some("projectOpen || lightEdit"),
            None,
            ShellAction::ResetFontSize,
        ),
    );
    register(
        cx,
        spec(
            "editor.resetFontSizeAll",
            "Reset Font Size in All Editors",
            Some("projectOpen"),
            None,
            ShellAction::ResetFontSize,
        ),
    );
    // Copy rows: actions.ts:1990-2034 (copyPath :1990,
    // copyPathWithLineNumber :2012, copyAbsolutePathWithLineNumber :2026,
    // copyReference :1153), controller.ts:1045 copyPathReference.
    register(
        cx,
        spec(
            "editor.copyPath",
            "Absolute Path",
            Some("textEditorActive"),
            Some("editorFocus || !toolWindowFocus"),
            ShellAction::CopyEditorPath,
        ),
    );
    register(
        cx,
        spec(
            "editor.copyPathWithLineNumber",
            "Copy Path with Line Number",
            Some(EDITOR_WHEN),
            None,
            ShellAction::CopyEditorPathWithLines(false),
        ),
    );
    register(
        cx,
        spec(
            "editor.copyAbsolutePathWithLineNumber",
            "Copy Absolute Path with Line Number",
            Some(EDITOR_WHEN),
            None,
            ShellAction::CopyEditorPathWithLines(true),
        ),
    );
    register(
        cx,
        spec("editor.copyReference", "Copy Reference", Some(EDITOR_WHEN), None, ShellAction::CopyReferenceAtCaret),
    );
    // Copy-path popup row (controller.ts:1045): the port has no popup
    // chooser surface, registered-inert so the id and its binding resolve;
    // the four real copy arms above carry every format the popup offers.
    register(cx, hidden_spec_when("editor.copyPathReference", "Copy Path/Reference…", "textEditorActive"));
    // Tab variants: actions.ts:1842-1863, closeTabs rows. Real arms over
    // TabsList (tabs.rs), the same record-to-reopen-ring discipline the
    // closeOtherTabs drain uses.
    register(
        cx,
        spec(
            "editor.closeUnmodifiedTabs",
            "Close Unmodified Tabs",
            Some(TABS_WHEN),
            None,
            ShellAction::CloseUnmodifiedTabs,
        ),
    );
    register(
        cx,
        spec("editor.closeAllButPinned", "Close All but Pinned", Some(TABS_WHEN), None, ShellAction::CloseAllButPinned),
    );
    register(
        cx,
        spec(
            "editor.closeTabsToLeft",
            "Close Tabs to the Left",
            Some(TABS_WHEN),
            None,
            ShellAction::CloseTabsToSide(false),
        ),
    );
    register(
        cx,
        spec(
            "editor.closeTabsToRight",
            "Close Tabs to the Right",
            Some(TABS_WHEN),
            None,
            ShellAction::CloseTabsToSide(true),
        ),
    );
    // actions.ts:1863 closeReadOnlyTabs: the port's tabs carry no read-only
    // state, so the arm sweeps the unpinned ones (the pinned filter keeps
    // TS's pinned protection); the notice lives at the drain.
    register(
        cx,
        spec(
            "editor.closeReadOnlyTabs",
            "Close All Read-Only Tabs",
            Some(TABS_WHEN),
            None,
            ShellAction::CloseUnpinnedTabs,
        ),
    );
    // Appearance toggles with a real surface: actions.ts:1179 toggleSoftWrap
    // (the pane's wrap flag + the kit setter) and :1006 toggleWhitespaces.
    register(
        cx,
        spec(
            "editor.toggleSoftWrap",
            "Soft-Wrap",
            Some("textEditorActive || softWrapSurfaceFocus"),
            None,
            ShellAction::ToggleSoftWrap,
        ),
    );
    register(
        cx,
        spec(
            "editor.toggleWhitespaces",
            "Show Whitespaces",
            Some("textEditorActive"),
            None,
            ShellAction::ToggleWhitespaces,
        ),
    );
    // registered-inert blocks. Each id exists so its preset binding and the
    // palette resolve, nothing runs: the shell has no honest surface for
    // the behavior, the group notice names the gap (the addOrRemoveCaret
    // precedent, actions/mod.rs:1322).
    // Code-block and paragraph motions (actions.ts:1401-1431): the kit has
    // no code-block or paragraph walk, and no brace/blank-line scanner
    // exists in the shell to chain one through.
    for (id, title) in [
        ("editor.codeBlockStart", "Move Caret to Code Block Start"),
        ("editor.codeBlockEnd", "Move Caret to Code Block End"),
        ("editor.codeBlockStartWithSelection", "Move Caret to Code Block Start with Selection"),
        ("editor.codeBlockEndWithSelection", "Move Caret to Code Block End with Selection"),
        ("editor.paragraphForward", "Move Caret Forward a Paragraph"),
        ("editor.paragraphBackward", "Move Caret Backward a Paragraph"),
        ("editor.paragraphForwardWithSelection", "Move Caret Forward a Paragraph with Selection"),
        ("editor.paragraphBackwardWithSelection", "Move Caret Backward a Paragraph with Selection"),
    ] {
        register(cx, hidden_spec_when(id, title, EDITOR_WHEN));
    }
    // Different-humps word motions (actions.ts:1440-1463): the kit's word
    // walk is not camel-hump aware, no shell scanner splits identifiers.
    for (id, title) in [
        ("editor.nextWordInDifferentHumpsMode", "Move Caret to Next Word in Different \"CamelHumps\" Mode"),
        ("editor.previousWordInDifferentHumpsMode", "Move Caret to Previous Word in Different \"CamelHumps\" Mode"),
        (
            "editor.nextWordInDifferentHumpsModeWithSelection",
            "Move Caret to Next Word in Different \"CamelHumps\" Mode with Selection",
        ),
        (
            "editor.previousWordInDifferentHumpsModeWithSelection",
            "Move Caret to Previous Word in Different \"CamelHumps\" Mode with Selection",
        ),
    ] {
        register(cx, hidden_spec_when(id, title, EDITOR_WHEN));
    }
    // Sticky/overwrite/column modes (actions.ts:1516/:1524/:1586): no kit
    // mode exists for sticky selection, overwrite or columnar selection.
    for (id, title, when) in [
        ("editor.toggleInsertState", "Toggle Insert/Overwrite", EDITOR_WHEN),
        ("editor.toggleStickySelection", "Toggle Sticky Selection", EDITOR_WHEN),
        ("editor.toggleColumnSelection", "Column Selection Mode", "textEditorActive"),
    ] {
        register(cx, hidden_spec_when(id, title, when));
    }
    // Splits (actions.ts:1905-1980): the GroupLayout surface (splits.rs)
    // backs the family; editorSplit publishes the real state.
    register(
        cx,
        spec(
            "editor.splitRight",
            "Split Right",
            Some("editorTabsOpen"),
            None,
            ShellAction::EditorSplit { down: false },
        ),
    );
    register(
        cx,
        spec("editor.splitDown", "Split Down", Some("editorTabsOpen"), None, ShellAction::EditorSplit { down: true }),
    );
    register(
        cx,
        spec(
            "editor.splitAndMoveRight",
            "Split and Move Right",
            Some(TABS_WHEN),
            None,
            ShellAction::EditorSplitAndMove { down: false },
        ),
    );
    register(
        cx,
        spec(
            "editor.splitAndMoveDown",
            "Split and Move Down",
            Some(TABS_WHEN),
            None,
            ShellAction::EditorSplitAndMove { down: true },
        ),
    );
    register(
        cx,
        spec(
            "editor.nextSplitter",
            "Go to Next Splitter",
            Some("editorSplit"),
            None,
            ShellAction::EditorGotoSplitter { forward: true },
        ),
    );
    register(
        cx,
        spec(
            "editor.prevSplitter",
            "Go to Previous Splitter",
            Some("editorSplit"),
            None,
            ShellAction::EditorGotoSplitter { forward: false },
        ),
    );
    register(
        cx,
        spec(
            "editor.moveToOppositeGroup",
            "Move to Opposite Group",
            Some("editorSplit"),
            None,
            ShellAction::EditorMoveToOpposite,
        ),
    );
    register(
        cx,
        spec(
            "editor.openInOppositeGroup",
            "Open in Opposite Group",
            Some(TABS_WHEN),
            None,
            ShellAction::EditorOpenInOpposite,
        ),
    );
    register(cx, spec("editor.unsplit", "Unsplit", Some("editorSplit"), None, ShellAction::EditorUnsplit));
    register(cx, spec("editor.unsplitAll", "Unsplit All", Some("editorSplit"), None, ShellAction::EditorUnsplitAll));
    register(
        cx,
        spec(
            "editor.changeSplitOrientation",
            "Change Splitter Orientation",
            Some("editorSplit"),
            None,
            ShellAction::EditorChangeOrientation,
        ),
    );
    register(
        cx,
        spec(
            "editor.maximizeInSplit",
            "Maximize Editor / Normalize Splits",
            Some("editorSplit"),
            None,
            ShellAction::EditorMaximizeInSplit,
        ),
    );
    // Splitter management (actions.ts:2046-2226, vim splits.ts:136-186):
    // the focus family, swap, rotate and moveSplitter. All rows carry the
    // TS hidden+keymap pair and run real behaviour through the drain
    // (focus_edge/swap_nearest/rotate/move_to_edge on GroupLayout).
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusFirstSplitter",
            "Focus First Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::First },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusLastSplitter",
            "Focus Last Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::Last },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusLeftSplitter",
            "Focus Left Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::Left },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusRightSplitter",
            "Focus Right Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::Right },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusUpperSplitter",
            "Focus Upper Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::Up },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.focusLowerSplitter",
            "Focus Lower Splitter",
            "editorSplit",
            ShellAction::EditorFocusEdge { edge: SplitEdge::Down },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.swapSplitter",
            "Swap Splitters",
            "editorSplit",
            ShellAction::EditorSwapSplitter,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.rotateSplitsForward",
            "Rotate Splits Forward",
            "editorSplit",
            ShellAction::EditorRotateSplits { forward: true },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.rotateSplitsBackward",
            "Rotate Splits Backward",
            "editorSplit",
            ShellAction::EditorRotateSplits { forward: false },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.moveSplitterLeft",
            "Move Splitter to Far Left",
            "editorSplit",
            ShellAction::EditorMoveSplitter { edge: SplitEdge::Left },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.moveSplitterRight",
            "Move Splitter to Far Right",
            "editorSplit",
            ShellAction::EditorMoveSplitter { edge: SplitEdge::Right },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.moveSplitterTop",
            "Move Splitter to Top",
            "editorSplit",
            ShellAction::EditorMoveSplitter { edge: SplitEdge::Up },
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "editor.moveSplitterBottom",
            "Move Splitter to Bottom",
            "editorSplit",
            ShellAction::EditorMoveSplitter { edge: SplitEdge::Down },
        ),
    );
    // editor.equalizeSplits (actions.ts:2117, equalizeSplits),
    // editor.resizeSplit (:2127, resizeSplit),
    // editor.maximizeSplitHeight/:maximizeSplitWidth (:2146-2156,
    // maximizeSplitAxis) and editor.focusPreviousSplitter (:2072,
    // focusPreviousSplitter) are inert: the GroupLayout holds no
    // per-child sizes (equalize/resize/maximize axis need them) and
    // tracks no last-active group history (focusPreviousSplitter
    // needs it). The ids resolve so preset bindings and the vim window
    // command table survive.
    register(cx, hidden_spec_when("editor.equalizeSplits", "Normalize Splits", "editorSplit"));
    register(cx, hidden_spec_when("editor.resizeSplit", "Resize Split", "editorSplit"));
    register(cx, hidden_spec_when("editor.maximizeSplitHeight", "Maximize Split Height", "editorSplit"));
    register(cx, hidden_spec_when("editor.maximizeSplitWidth", "Maximize Split Width", "editorSplit"));
    register(cx, hidden_spec_when("editor.focusPreviousSplitter", "Focus Last Active Splitter", "editorSplit"));
    // Plugins tail (features/plugins/index.ts:59-131, views/logActions.ts,
    // views/contentActions.ts). plugins.installFromDisk and
    // plugins.reloadAll run real host ops; the rest are inert below
    // with each gap named. installFromDisk's TS path arg cannot ride the
    // registry (RunFn carries no action arg), so the drain asks for the
    // path through the shell's prompt.
    register(
        cx,
        spec(
            "plugins.installFromDisk",
            "Install Plugin from Disk…",
            None,
            None,
            ShellAction::PluginsInstallFromDisk { path: None },
        ),
    );
    register(cx, spec("plugins.reloadAll", "Reload Plugins", None, None, ShellAction::PluginsReloadAll));
    // plugins.installFromMarket (index.ts:75, installAllFromMarket) and
    // plugins.updateAll (:86, updateAllPlugins) are inert: the host has
    // no market repository serving them (market.ts's `marketUrl` browses
    // nothing; the plugins page documents the same gap).
    register(cx, hidden_spec_when("plugins.installFromMarket", "Install Plugins from Marketplace", "projectOpen"));
    register(cx, hidden_spec("plugins.updateAll", "Update All Plugins"));
    // plugins.importIntellijTheme (index.ts:96) and
    // plugins.importInstalledIntellijTheme (:108) are inert: no IntelliJ
    // theme import pipeline exists in the port (intellijImport.ts scans
    // JetBrains IDE installs, nothing here reads them).
    register(cx, hidden_spec_when("plugins.importIntellijTheme", "Import IntelliJ Theme from File…", "projectOpen"));
    register(
        cx,
        hidden_spec_when("plugins.importInstalledIntellijTheme", "Import Theme from JetBrains IDE…", "projectOpen"),
    );
    // plugins.log.toggleArgument (logActions.ts:43),
    // plugins.content.find and plugins.content.action (contentActions.ts)
    // are inert: the shell has no pluginLog or plugin content editor
    // input kind to address (the registry's run closure carries no
    // target key either).
    register(cx, hidden_spec("plugins.log.toggleArgument", "Toggle Log Option"));
    register(cx, hidden_spec("plugins.content.find", "Find in Editor"));
    register(cx, hidden_spec("plugins.content.action", "Run Content Editor Action"));
    // Appearance toggles with no shell surface (actions.ts:920-1014, :1041/
    // :1055, :1198-1234): the kit editor exposes no gutter-icons,
    // breadcrumbs, code-vision, rendered-docs, semantic-highlight or
    // rainbow-bracket runtime switch the shell could flip. The when
    // clauses come from each TS helper: localAppearanceSwitch :931-944
    // ("textEditorActive"), the text() default :977-989 (TEXT_WHEN);
    // rows whose TS registration carries no gate stay bare hidden_spec.
    register(
        cx,
        hidden_spec_when(
            "editor.disableStickyLinesForLanguage",
            "Disable Sticky Lines for Language",
            "textEditorActive",
        ),
    );
    // actions.ts:1126-1137 editor.toggleBreadcrumbs: breadcrumbs.ts's
    // toggle flips the per-tab override (a session-only in-memory record in
    // TS, `useBreadcrumbOverrides`), the shell mirrors it on the pane
    // (EditorPane's own flag, hidden while a tab lives): the settings row
    // carries the persistence half.
    register(
        cx,
        spec(
            "editor.toggleBreadcrumbs",
            "Show Breadcrumbs",
            Some("textEditorActive"),
            None,
            ShellAction::ToggleBreadcrumbs,
        ),
    );
    register(cx, hidden_spec_when("editor.toggleRenderedDocs", "Render Documentation Comments", "textEditorActive"));
    for (id, title) in
        [("editor.toggleCodeVision", "Code Vision"), ("editor.toggleRenderedDocsForAll", "Render All Doc Comments")]
    {
        register(cx, hidden_spec(id, title));
    }
    // actions.ts:977-989 text(): TEXT_WHEN.
    register(cx, hidden_spec_when("editor.toggleRenderedView", "Toggle Rendered View", TEXT_WHEN));
    // actions.ts:946-954 schemeSwitch and :920-928 appearanceSwitch carry
    // no when/keyWhen in TS, so they stay as-is.
    for (id, title) in [
        ("editor.toggleSemanticHighlighting", "Semantic Highlighting"),
        ("editor.toggleRainbowBrackets", "Rainbow Brackets"),
        ("editor.toggleLineNumbers", "Show Line Numbers"),
        ("editor.toggleIndentGuides", "Show Indent Guides"),
        ("editor.toggleStickyLines", "Show Sticky Lines"),
    ] {
        register(cx, hidden_spec(id, title));
    }
    // actions.ts:931-944 localAppearanceSwitch: when "textEditorActive".
    for (id, title) in [
        ("editor.toggleLocalLineNumbers", "Show Line Numbers (Current File)"),
        ("editor.toggleLocalWhitespaces", "Show Whitespaces (Current File)"),
        ("editor.toggleLocalGutterIcons", "Show Gutter Icons (Current File)"),
        ("editor.toggleLocalIndentGuides", "Show Indent Guides (Current File)"),
    ] {
        register(cx, hidden_spec_when(id, title, "textEditorActive"));
    }
    // Misc rows with no shell surface: editor.contextInfo (actions.ts:1553,
    // text() → TEXT_WHEN, actions.ts:986), the library-sources trio
    // (librarySources.ts:114-140, hidden + no gate) and editor.showHint
    // (lsp/actions.ts:612, hidden + no gate). TS itself hides the last four.
    register(cx, hidden_spec_when("editor.contextInfo", "Context Info", TEXT_WHEN));
    for (id, title) in [
        ("editor.showHint", "Show Editor Hint"),
        ("editor.downloadSources", "Download Sources"),
        ("editor.chooseSources", "Choose Sources…"),
        ("editor.cancelSourceDownload", "Cancel"),
    ] {
        register(cx, hidden_spec(id, title));
    }
    // The paste-history overlay pair (PasteHistoryDialog.tsx:49-53/:57-
    // 62): hidden + when pasteHistoryOpen + keyWhen pasteHistoryListFocus.
    // The port has no paste-history ring, so both keys stay unpublished and
    // the gates read false — bare Enter (db.execute/pasteHistory.paste
    // collision, F3) passes through to the focused dialog.
    for (id, title) in [("editor.pasteHistory.paste", "Paste"), ("editor.pasteHistory.remove", "Delete")] {
        register(cx, hidden_spec_gated(id, title, "pasteHistoryOpen", "pasteHistoryListFocus"));
    }
    // code.pasteFromHistory (actions.ts:1547, ⇧⌘V's Paste from History…):
    // the shell's ring dialog. The list-focus pair above stays hidden
    // until the context keys publish; the shell dialog owns Enter/Delete
    // itself, so no collision.
    register(
        cx,
        hidden_chain(
            "vcs.reviewLocalChanges",
            "Review Local Changes…",
            "vcsAvailable",
            ShellAction::ReviewLocalChanges,
        ),
    );
    register(
        cx,
        spec("code.pasteFromHistory", "Paste from History…", Some(EDITOR_WHEN), None, ShellAction::OpenPasteHistory),
    );
    // editor.toggleZen: distractionFree.ts:99-108. The shell's honest
    // port hides the tool windows (distractionFree's layout swap) and
    // refocuses the editor.
    register(
        cx,
        spec("editor.toggleZen", "Enter Distraction Free Mode", None, None, ShellAction::ToggleDistractionFree),
    );
    // actions.ts:1500 createRectangularSelectionOnMouseDrag: the mouse
    // selection style owns the drag, TS's own run() is a no-op; the kit's
    // alt+shift columnar drag covers the gesture (motions.rs's modifier
    // note). Registered-inert so the binding resolves, no drain arm.
    register(
        cx,
        ActionSpec {
            id: "editor.createRectangularSelectionOnMouseDrag".to_string(),
            title: "Create Rectangular Selection on Mouse Drag".to_string(),
            when: Some("textEditorActive".to_string()),
            keymap: true,
            ..Default::default()
        },
    );
}

fn install_vcs(cx: &App) {
    // keyWhen trimmed from the TS clause to !editorTextFocus (diff-plan B3
    // ledger note): the port now publishes diffEditorFocus (DiffView render,
    // this slice) but vcsLog* still has no publisher, so the full TS clause
    // stays trimmed — the editor-off half is what the showDiff gate needs.
    // The old hand-rolled vcs.is_focused gate is replaced by this keyWhen
    // (criterion 5).
    register(
        cx,
        spec("vcs.showDiff", "Show Diff", Some("vcsAvailable"), Some("!editorTextFocus"), ShellAction::RequestShowDiff),
    );
    // vcs.commit (actions.tsx:462-469, when VCS) opens the Commit tool
    // window (commitFromContext -> openCommit, commitUi.ts:50-57); the
    // port's Commit window activator is the same arm toolwindow.commit
    // uses (Meta+0, main.rs ActivateCommit).
    register(cx, spec("vcs.commit", "Commit…", Some("vcsAvailable"), None, ShellAction::ActivateCommit));
    // vcs.branches (actions.tsx:1151, title "Branches…", when VCS): opens
    // the Git Branches popup (A5-1); the TS ships no preset binding.
    register(cx, spec("vcs.branches", "Branches…", Some("vcsAvailable"), None, ShellAction::OpenBranchesPopup));
    // vcs.toggleAmend (actions.tsx:510, when VCS): flips the commit panel's
    // Amend checkbox; no preset binding in TS.
    register(cx, spec("vcs.toggleAmend", "Amend", Some("vcsAvailable"), None, ShellAction::ToggleAmend));
    // vcs.commitAndPush (actions.tsx:496, when VCS): the Commit panel's
    // commit flow with push armed; no preset binding in TS.
    register(cx, spec("vcs.commitAndPush", "Commit and Push…", Some("vcsAvailable"), None, ShellAction::CommitAndPush));
    // vcs.showMessageHistory (actions.tsx:539, when VCS): the Commit
    // panel's message-history picker; no preset binding in TS.
    register(
        cx,
        spec(
            "vcs.showMessageHistory",
            "Show Commit Message History",
            Some("vcsAvailable"),
            None,
            ShellAction::ShowMessageHistory,
        ),
    );
    // vcs.reformatCommitMessage (actions.tsx:550, when VCS, keyWhen
    // commitMessageFocus, enabled when vcs.commit.limitBody is on): the
    // code.reformat binding preset over the commit message field
    // (commitMessageReformat.test.tsx:36); the port's keyWhen is the commit
    // window guard the sibling actions use, limitBody gates the run.
    register(
        cx,
        spec(
            "vcs.reformatCommitMessage",
            "Reformat Commit Message",
            Some("vcsAvailable"),
            Some("activeToolWindow == 'commit'"),
            ShellAction::ReformatCommitMessage,
        ),
    );
    // vcs.selectAmendTarget (amendTargets.ts:5, hidden like actions.tsx:524):
    // the picker's programmatic entry.
    register(
        cx,
        ActionSpec {
            id: "vcs.selectAmendTarget".into(),
            title: "Choose Commit to Amend".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::SelectAmendTarget))),
            ..Default::default()
        },
    );
    // vcs.keepAmendCommit (changeOps.tsx:65, hidden like actions.tsx:532):
    // accepts the pending amend-conflict recovery.
    register(
        cx,
        ActionSpec {
            id: "vcs.keepAmendCommit".into(),
            title: "Create Amend Commit Anyway".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::KeepAmendCommit))),
            ..Default::default()
        },
    );
    // vcs.log.branches.toggleFavorite: the TS action is hidden and runs on
    // a branch target argument; the shell's surface is the popup's
    // selected row, so the no-popup path notifies (the reference's guard).
    register(
        cx,
        spec(
            "vcs.log.branches.toggleFavorite",
            "Mark/Unmark As Favorite",
            Some("vcsAvailable"),
            None,
            ShellAction::ToggleBranchFavorite,
        ),
    );
    // vcs.log.compareBranches ("Compare with Current"): the popup's
    // selected row opens the comparison tab (CompareBranches.tsx).
    register(
        cx,
        spec(
            "vcs.log.compareBranches",
            "Compare with Current",
            Some("vcsAvailable"),
            None,
            ShellAction::CompareBranches,
        ),
    );
    // vcs.rebaseOntoBranch (branchRebase.ts:60): rebases the current
    // branch onto the popup's selected row (GIT_ONLY, actions.tsx's VCS
    // family).
    register(
        cx,
        spec(
            "vcs.rebaseOntoBranch",
            "Rebase Current Branch",
            Some("vcsAvailable"),
            None,
            ShellAction::RebaseOntoBranch,
        ),
    );
    // vcs.checkoutAndRebase (actions.tsx:1196): checks the popup's
    // selected row out and rebases it onto the current branch (GIT_ONLY,
    // hidden in TS — the row menu is the surface, the id is the palette
    // parity).
    register(
        cx,
        spec(
            "vcs.checkoutAndRebase",
            "Checkout and Rebase",
            Some("vcsAvailable"),
            None,
            ShellAction::CheckoutAndRebase,
        ),
    );
    // vcs.log.branches.update ("Update Selected"): the popup's non-current
    // local branches with an upstream (updateBranches' targets). Hidden in
    // TS; the row menu is the surface, the id is the palette parity.
    register(
        cx,
        spec("vcs.log.branches.update", "Update Selected", Some("vcsAvailable"), None, ShellAction::UpdateBranches),
    );
    // vcs.newBranch (New Branch…, BranchWidget.tsx:209): the Create form
    // with no source row. The preset JSONs already carry the TS binding
    // parity (intellij ⌥⌘N, BranchWidget.tsx:333 shares it with Inline);
    // the spec wires the id so the keymap's binding fires.
    register(cx, spec("vcs.newBranch", "New Branch…", Some("vcsAvailable"), None, ShellAction::OpenNewBranchForm));
    // vcs.stash / vcs.unstash (actions.tsx:1548/1652, when VCS): the
    // Stashes overlay — Stash Changes opens on the create dialog,
    // Unstash Changes on the list.
    register(cx, spec("vcs.stash", "Stash Changes…", Some("vcsAvailable"), None, ShellAction::OpenStashCreate));
    register(cx, spec("vcs.unstash", "Unstash Changes…", Some("vcsAvailable"), None, ShellAction::OpenStashList));
    // vcs.showStashes (Show Stashes, actions.tsx:1623, residue A): the
    // Stashes overlay list — palette twin of vcs.unstash, same arm.
    register(cx, spec("vcs.showStashes", "Show Stashes", Some("vcsAvailable"), None, ShellAction::ShowStashes));
    // The stash family tail (actions.tsx:1573-1645, hidden in TS where the
    // Stashes rows drive them; the standing ruling keeps them palette-
    // operable on the overlay's selected row, honest notice when none).
    register(
        cx,
        spec("vcs.stashSelected", "Stash Selected Files…", Some("vcsAvailable"), None, ShellAction::StashSelected),
    );
    register(
        cx,
        ActionSpec {
            id: "vcs.unstashAs".into(),
            title: "Unstash As…".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::UnstashAs))),
            ..Default::default()
        },
    );
    for (id, title, action) in [
        ("vcs.stash.showChanges", "Show Changes", ShellAction::StashShowChanges),
        ("vcs.stash.showDiff", "Show Diff", ShellAction::StashShowDiff),
        ("vcs.stash.compareWithLocal", "Compare with Local", ShellAction::StashCompareWithLocal),
    ] {
        register(
            cx,
            ActionSpec {
                id: id.into(),
                title: title.into(),
                category: Some("Git".into()),
                hidden: true,
                run: Some(Box::new(move |_| push(action.clone()))),
                ..Default::default()
            },
        );
    }
    register(
        cx,
        ActionSpec {
            id: "vcs.clearStashes".into(),
            title: "Clear Stashes…".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::ClearStashes))),
            ..Default::default()
        },
    );
    // The panel family (actions.tsx:798/808/590/467 + historyActions.tsx:374).
    register(cx, spec("vcs.stageAll", "Stage All", Some("vcsAvailable"), None, ShellAction::StageAll));
    register(
        cx,
        spec(
            "vcs.toggleCommitAllWhenNothingStaged",
            "Commit All when Nothing Is Staged",
            Some("vcsAvailable"),
            None,
            ShellAction::ToggleCommitAllWhenNothingStaged,
        ),
    );
    register(cx, spec("vcs.update", "Update Project…", Some("vcsAvailable"), None, ShellAction::UpdateProject));
    register(cx, spec("vcs.operations", "VCS Operations…", Some("projectOpen"), None, ShellAction::VcsOperations));
    register(cx, spec("vcs.resetHead", "Reset HEAD…", Some("vcsAvailable"), None, ShellAction::ResetHead));
    // The misc singletons (actions.tsx:1332/1108 region, StagedEditor.tsx:282).
    register(cx, spec("vcs.ignoreShared", "Add to .gitignore", Some("vcsAvailable"), None, ShellAction::IgnoreShared));
    register(
        cx,
        spec("vcs.ignoreLocal", "Add to .git/info/exclude", Some("vcsAvailable"), None, ShellAction::IgnoreLocal),
    );
    register(
        cx,
        spec(
            "vcs.annotateRevision",
            "Annotate with Git Blame",
            Some("textEditorActive"),
            None,
            ShellAction::AnnotateRevision,
        ),
    );
    register(
        cx,
        spec(
            "vcs.syncCommits",
            "Show Incoming and Outgoing Commits",
            Some("vcsAvailable"),
            None,
            ShellAction::SyncCommits,
        ),
    );
    register(
        cx,
        spec(
            "vcs.showStagedVersion",
            "Show Staged Version",
            Some("vcsAvailable"),
            None,
            ShellAction::ShowStagedVersion,
        ),
    );
    // vcs.shelve / vcs.showShelf (b.md #28, the shelf actions): the Shelf
    // overlay — Shelve Changes opens on the Shelve dialog, Shelf on the
    // list.
    register(cx, spec("vcs.shelve", "Shelve Changes…", Some("vcsAvailable"), None, ShellAction::OpenShelve));
    register(cx, spec("vcs.showShelf", "Shelf", Some("vcsAvailable"), None, ShellAction::OpenShelf));
    // vcs.createPatch / vcs.applyPatch (patches.tsx): the Patch overlay —
    // Create Patch on the Create form, Apply Patch on the clipboard's
    // patch text.
    register(cx, spec("vcs.createPatch", "Create Patch…", Some("vcsAvailable"), None, ShellAction::OpenCreatePatch));
    register(cx, spec("vcs.applyPatch", "Apply Patch…", Some("vcsAvailable"), None, ShellAction::OpenApplyPatch));
    // The palette-class ids historyActions.tsx carries (when: VCS): the
    // changelist set, the silent shelf pair, unshelve, the clipboard
    // patch pair.
    register(
        cx,
        spec(
            "vcs.applyPatchFromClipboard",
            "Apply Patch from Clipboard…",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenApplyPatchFromClipboard,
        ),
    );
    register(
        cx,
        spec("vcs.shelveSilently", "Shelve Silently", Some("vcsAvailable"), None, ShellAction::ShelveSilently),
    );
    register(cx, spec("vcs.unshelve", "Unshelve…", Some("vcsAvailable"), None, ShellAction::OpenUnshelve));
    register(
        cx,
        spec("vcs.unshelveSilently", "Unshelve Silently", Some("vcsAvailable"), None, ShellAction::UnshelveSilently),
    );
    // vcs.shelf.showDiffNewTab (historyActions.tsx:829, residue tail): the
    // shelf row's Show Diff in a fresh diff view — the palette arm lands
    // on the Shelf list, the selected row carries the diff.
    register(
        cx,
        spec(
            "vcs.shelf.showDiffNewTab",
            "Show Shelved Diff in New Tab",
            Some("vcsAvailable"),
            None,
            ShellAction::ShelfShowDiffNewTab,
        ),
    );
    // Round-4: the staging family (staging.ts:23-27, ignoredFiles.ts:6,
    // actions.tsx:754-845/1556). stageAllTracked / stageWithoutContent /
    // stashSilently / rollbackUnstaged run on the panel's rows and
    // checked selection; the two toggles are hidden arg/toggle rows in TS
    // whose multi-root excluded-repos set and ignored-files visibility
    // the single-root panel does not carry — registered inert with the
    // gap stated at the drain.
    register(
        cx,
        spec("vcs.stageAllTracked", "Stage All Tracked", Some("vcsAvailable"), None, ShellAction::StageAllTracked),
    );
    register(
        cx,
        spec(
            "vcs.stageWithoutContent",
            "Stage Without Content",
            Some("vcsAvailable"),
            None,
            ShellAction::StageWithoutContent,
        ),
    );
    register(cx, spec("vcs.stashSilently", "Stash Silently", Some("vcsAvailable"), None, ShellAction::StashSilently));
    register(
        cx,
        spec(
            "vcs.rollbackUnstaged",
            "Rollback Unstaged Changes",
            Some("vcsAvailable"),
            None,
            ShellAction::RollbackUnstaged,
        ),
    );
    register(
        cx,
        ActionSpec {
            id: "vcs.toggleStagedRepositories".into(),
            title: "Toggle Repository Inclusion".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(move |_| push(ShellAction::ToggleStagedRepositories))),
            ..Default::default()
        },
    );
    register(
        cx,
        spec(
            "vcs.toggleIgnoredFiles",
            "Show Ignored Files",
            Some("vcsAvailable"),
            None,
            ShellAction::ToggleIgnoredFiles,
        ),
    );
    // Round-4: the shelf row family (historyActions.tsx:788-870).
    // delete/rename are hidden arg rows in TS (the shelf list's rows
    // drive them), registered like the stash rows — the palette arm
    // lands on the Shelf overlay and the selected row carries the
    // argument (R1). rename keeps its preset bindings (F2/Shift+F6),
    // dead until now. refresh/showDiff/compareLocal/createPatch/
    // copyPatch/importPatches are palette rows.
    register(
        cx,
        ActionSpec {
            id: "vcs.shelf.delete".into(),
            title: "Delete Shelved Changes".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::ShelfDelete))),
            ..Default::default()
        },
    );
    register(
        cx,
        ActionSpec {
            id: "vcs.shelf.rename".into(),
            title: "Rename Shelved Changes…".into(),
            category: Some("Git".into()),
            hidden: true,
            keymap: true,
            run: Some(Box::new(move |_| push(ShellAction::ShelfRename))),
            ..Default::default()
        },
    );
    register(cx, spec("vcs.shelf.refresh", "Refresh Shelf", Some("vcsAvailable"), None, ShellAction::ShelfRefresh));
    register(
        cx,
        spec("vcs.shelf.showDiff", "Show Shelved Diff", Some("vcsAvailable"), None, ShellAction::ShelfShowDiff),
    );
    register(
        cx,
        spec(
            "vcs.shelf.compareLocal",
            "Compare Shelved Changes with Local",
            Some("vcsAvailable"),
            None,
            ShellAction::ShelfCompareLocal,
        ),
    );
    register(
        cx,
        spec(
            "vcs.shelf.createPatch",
            "Create Patch from Shelved Changes…",
            Some("vcsAvailable"),
            None,
            ShellAction::ShelfCreatePatch,
        ),
    );
    register(
        cx,
        spec(
            "vcs.shelf.copyPatch",
            "Copy as Patch to Clipboard",
            Some("vcsAvailable"),
            None,
            ShellAction::ShelfCopyPatch,
        ),
    );
    register(
        cx,
        spec("vcs.shelf.importPatches", "Import Patches…", Some("vcsAvailable"), None, ShellAction::ShelfImportPatches),
    );
    // Round-4: the patch row family (historyActions.tsx:899 +
    // patches.tsx:712-861). All hidden arg rows in TS (the Apply form's
    // mapping menu drives them); registered like the stash rows — the
    // drain lands on the Patch overlay's apply form and its first
    // checked preview row stands in for the menu's row argument.
    for (id, title, action) in [
        ("vcs.patch.showDiff", "Show Diff", ShellAction::PatchShowDiff),
        ("vcs.patch.browseDirectory", "Choose Directory…", ShellAction::PatchBrowseDirectory),
        ("vcs.patch.selectBase", "Select Base File…", ShellAction::PatchSelectBase),
        ("vcs.patch.mapDirectory", "Map Directory…", ShellAction::PatchMapDirectory),
        ("vcs.patch.stripDirectory", "Remove Leading Directory", ShellAction::PatchStripDirectory),
        ("vcs.patch.stripAllDirectories", "Remove All Leading Directories", ShellAction::PatchStripAllDirectories),
        ("vcs.patch.restoreDirectory", "Restore Leading Directory", ShellAction::PatchRestoreDirectory),
        ("vcs.patch.restoreAllDirectories", "Restore All Leading Directories", ShellAction::PatchRestoreAllDirectories),
        ("vcs.patch.resetMapping", "Reset Path Mapping", ShellAction::PatchResetMapping),
    ] {
        register(
            cx,
            ActionSpec {
                id: id.into(),
                title: title.into(),
                category: Some("Git".into()),
                hidden: true,
                run: Some(Box::new(move |_| push(action.clone()))),
                ..Default::default()
            },
        );
    }
    register(
        cx,
        spec("vcs.changelist.new", "New Changelist…", Some("vcsAvailable"), None, ShellAction::OpenChangelistNew),
    );
    register(
        cx,
        spec("vcs.changelist.edit", "Edit Changelist…", Some("vcsAvailable"), None, ShellAction::OpenChangelistEdit),
    );
    register(
        cx,
        spec(
            "vcs.changelist.delete",
            "Delete Changelist",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenChangelistDelete,
        ),
    );
    register(
        cx,
        spec(
            "vcs.changelist.setActive",
            "Set Active Changelist",
            Some("vcsAvailable"),
            None,
            ShellAction::SetActiveChangelist,
        ),
    );
    register(
        cx,
        spec(
            "vcs.changelist.move",
            "Move to Another Changelist…",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenChangelistMove,
        ),
    );
    register(
        cx,
        spec("vcs.changelist.commit", "Commit Changelist…", Some("vcsAvailable"), None, ShellAction::CommitChangelist),
    );
    register(
        cx,
        spec(
            "vcs.copyPatch",
            "Copy as Patch to Clipboard",
            Some("vcsAvailable"),
            None,
            ShellAction::CopyChangesAsPatch,
        ),
    );
    // The copy/open-on-remote family (openOnRemote.ts:87-114,
    // copyRepositoryPath.ts:38-51, copyBranchName.ts): hidden palette ids in
    // the reference, driven from the tree's context menu and the checked
    // rows — the shell keeps them out of the palette the same way while the
    // tree menu calls the same handlers with the row's path.
    register(
        cx,
        spec(
            "vcs.copyRepositoryPath",
            "Copy Path From Repository Root",
            Some("vcsAvailable"),
            None,
            ShellAction::CopyRepositoryPath,
        ),
    );
    register(
        cx,
        spec("vcs.copyRemoteLink", "Copy Link to Git Remote", Some("vcsAvailable"), None, ShellAction::CopyRemoteLink),
    );
    register(cx, spec("vcs.openOnRemote", "Open on Git Remote", Some("vcsAvailable"), None, ShellAction::OpenOnRemote));
    register(
        cx,
        spec("vcs.copyBranchName", "Copy Branch Name", Some("vcsAvailable"), None, ShellAction::CopyBranchName),
    );
    // vcs.rollback / vcs.revertResolved (actions.tsx:852,
    // conflictsUi.tsx:140, residue tail): the commit panel's Rollback
    // confirm over the checked rows, and the conflicts surface's revert
    // of the fully-resolved files.
    register(cx, spec("vcs.rollback", "Rollback…", Some("vcsAvailable"), None, ShellAction::OpenRollback));
    // vcs.showLocalVersion / vcs.compareWithStagedVersion
    // (StagedEditor.tsx:293/304, staged siblings): the staged row's
    // working file in the editor, and its staged index text vs the
    // working text (stagingVersions' "local" mapping).
    register(
        cx,
        spec("vcs.showLocalVersion", "Show Local Version", Some("vcsAvailable"), None, ShellAction::ShowLocalVersion),
    );
    register(
        cx,
        spec(
            "vcs.compareWithStagedVersion",
            "Compare with Staged Version",
            Some("vcsAvailable"),
            None,
            ShellAction::CompareWithStagedVersion,
        ),
    );
    // Round-4: the staged-editor comparison family (StagedEditor.tsx:41-43/315,
    // stagingVersions.ts:7). compareStagedWithLocal/Head read the staged
    // index text against the working copy / HEAD through the same host
    // reads the staged siblings use (row scope: the selected staged row,
    // else the first checked row). showThreeSideDiff and
    // compareThreeVersions need the three-pane diff view
    // (ThreePaneDiff.tsx), which the shell's two-pane diff view is not —
    // the two-sided pair opens instead, declared in the report.
    register(
        cx,
        spec(
            "vcs.compareStagedWithLocal",
            "Compare with Local Version",
            Some("vcsAvailable"),
            None,
            ShellAction::CompareStagedWithLocal,
        ),
    );
    register(
        cx,
        spec(
            "vcs.compareStagedWithHead",
            "Compare with HEAD",
            Some("vcsAvailable"),
            None,
            ShellAction::CompareStagedWithHead,
        ),
    );
    register(
        cx,
        spec(
            "vcs.showThreeSideDiff",
            "Show Three-Side Diff",
            Some("vcsAvailable"),
            None,
            ShellAction::ShowThreeSideDiff,
        ),
    );
    register(
        cx,
        spec(
            "vcs.compareThreeVersions",
            "Compare Three Versions",
            Some("vcsAvailable"),
            None,
            ShellAction::CompareThreeVersions,
        ),
    );
    // Round-4: the hunk-inclusion pair (hunkInclusion.ts:89-90, hidden in
    // compare.tsx:193-194): partial staging of the diff view's selected
    // lines. The shell has no hunk-granular stage surface (the editor's
    // stage_lines works on gutter hunks, the diff view has no selection
    // pipe), so both register inert — the gap is stated here.
    for (id, title, include) in [
        ("vcs.includeSelectedLinesInCommit", "Include Selected Lines in Commit", true),
        ("vcs.excludeSelectedLinesFromCommit", "Exclude Selected Lines from Commit", false),
    ] {
        register(
            cx,
            ActionSpec {
                id: id.into(),
                title: title.into(),
                category: Some("Git".into()),
                hidden: true,
                run: Some(Box::new(move |_| push(ShellAction::IncludeSelectedLinesInCommit(include)))),
                ..Default::default()
            },
        );
    }
    register(
        cx,
        spec("vcs.revertResolved", "Revert Resolved Changes", Some("vcsAvailable"), None, ShellAction::RevertResolved),
    );
    // vcs.mergeRebase (MergeRebaseWidget.tsx, residue tail): the stopped
    // operation's Resolve/Continue/Abort widget; the port's banner covers
    // the stopped ops, the id opens the merge overlay's flow.
    register(cx, spec("vcs.mergeRebase", "Merge/Rebase", Some("vcsAvailable"), None, ShellAction::OpenMergeRebase));
    // vcs.branch (BranchWidget.tsx:203, residue tail): the title widget's
    // quick-actions popup — the Branches popup carries the quick actions
    // (vcs.update/vcs.commit/... are its rows).
    register(
        cx,
        spec("vcs.branch", "Branch Quick Actions", Some("vcsAvailable"), None, ShellAction::OpenBranchQuickActions),
    );
    // vcs.marks (index.ts:239 region, residue tail): the TS gutter-marks
    // scrollbar contribution; the gpui vendor has no scrollbar-marks API
    // (declared deviation — registered inert, honest notice on the
    // report).
    register(
        cx,
        ActionSpec {
            id: "vcs.marks".into(),
            title: "VCS Marks".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.changeMarkers (index.ts:234, editor contribution): the change
    // markers + blame slot + inline blame bundle. The shell mounts the
    // change-marks collection per pane (editor/mod.rs's change_hunks) and
    // the blame strip always-on; there is no per-pane toggle surface to
    // run, so the id registers inert like vcs.marks (the marks pattern,
    // declared on the report).
    register(
        cx,
        ActionSpec {
            id: "vcs.changeMarkers".into(),
            title: "Change Markers".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.dialogs (index.ts:457, overlay): the imperative VCS dialog host
    // (openDialog's stack). The shell mounts each dialog on its own
    // surface (merge/rollback/rebase overlays), no host component exists
    // to toggle — registered inert, the gap stated here.
    register(
        cx,
        ActionSpec {
            id: "vcs.dialogs".into(),
            title: "VCS Dialogs".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.commitChecks (commitSelection.ts:123, editor contribution):
    // the TS contribution invalidates the commit-check result when an
    // included file's doc changes. The shell re-runs the checks
    // pipeline on every commit (vcs::run_commit_checks_standalone),
    // there is no cached result to invalidate — registered inert, the
    // gap stated here.
    register(
        cx,
        ActionSpec {
            id: "vcs.commitChecks".into(),
            title: "Commit Checks".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.conflict (conflictBanner.ts:14, editor banner): the per-editor
    // conflict strip. The shell surfaces conflicts on the merge
    // overlay's banner and the editor toolbar instead of a per-editor
    // banner — registered inert, the gap stated here.
    register(
        cx,
        ActionSpec {
            id: "vcs.conflict".into(),
            title: "Conflict Banner".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.resolveConflicts (actions.tsx:1658, showConflictsDialog): the
    // stopped operation's conflicts view. The shell's conflicts surface
    // is the merge overlay's banner (the Conflicts group rows and the
    // Resolve/Continue/Abort controls); OPERATIONS lists the id, so this
    // registration un-drops the Resolve Conflicts row. No conflicts:
    // the reference's honest "No merge conflicts" info.
    register(
        cx,
        spec("vcs.resolveConflicts", "Resolve Conflicts…", Some("vcsAvailable"), None, ShellAction::ResolveConflicts),
    );
    // vcs.fetch / vcs.push / vcs.pull (actions.tsx:685/574/599, when VCS):
    // the remote overlay — Fetch runs at once, Push… / Pull… open their
    // dialogs. The TS ships no preset bindings for the three.
    register(cx, spec("vcs.fetch", "Fetch", Some("vcsAvailable"), None, ShellAction::OpenRemoteFetch));
    register(cx, spec("vcs.push", "Push…", Some("vcsAvailable"), None, ShellAction::OpenRemotePush));
    register(cx, spec("vcs.pull", "Pull…", Some("vcsAvailable"), None, ShellAction::OpenRemotePull));
    // vcs.merge / vcs.rebase (actions.tsx:619/628, when VCS): the merge
    // overlay — the Merge… / Rebase… dialogs over vcs_merge / vcs_rebase
    // plus the stopped-operation banner. The TS ships no preset
    // bindings for the two.
    register(cx, spec("vcs.merge", "Merge…", Some("vcsAvailable"), None, ShellAction::OpenMerge));
    // vcs.refresh (Refresh VCS Status, actions.tsx:746, residue tail): the
    // commit panel header's refreshNow as a palette id — global VCS
    // refresh (repo state + changes + banner).
    register(cx, spec("vcs.refresh", "Refresh VCS Status", Some("vcsAvailable"), None, ShellAction::RefreshVcsStatus));
    register(cx, spec("vcs.rebase", "Rebase…", Some("vcsAvailable"), None, ShellAction::OpenRebase));
    // Round-2: interactive rebase (historyActions.tsx:314-335, 630).
    // vcs.log.interactiveRebase runs on the selected log row like the
    // other vcs.log.* ids (no historySelection context key yet, the
    // no-selection path is inert). The rebase control ids gate on the
    // vcsOperation context the shell tracks through the banner state:
    // honest when is vcsAvailable && the banner reports a rebase, the
    // plain vcsAvailable gate keeps the no-selection path honest too.
    register(
        cx,
        spec(
            "vcs.log.interactiveRebase",
            "Interactively Rebase from Here…",
            Some("vcsAvailable"),
            None,
            ShellAction::InteractiveRebase,
        ),
    );
    register(
        cx,
        spec("vcs.rebase.continue", "Continue Rebase", Some("vcsAvailable"), None, ShellAction::RebaseContinue),
    );
    register(cx, spec("vcs.rebase.skip", "Skip Commit", Some("vcsAvailable"), None, ShellAction::RebaseSkip));
    register(cx, spec("vcs.rebase.abort", "Abort Rebase", Some("vcsAvailable"), None, ShellAction::RebaseAbort));
    // Round-4: the merge/cherry-pick/revert control family
    // (historyActions.tsx:336-368, titles verbatim from ide-host
    // menu.rs:738/840-843). The banner's run_control is the same op
    // (controlOperation), so the drain opens the merge overlay's banner
    // view and runs the control against the stopped operation; the
    // honest notice fires when nothing of that kind is stopped (the TS
    // `vcsOperation == …` clause needs a context key the shell does not
    // publish yet, the plain vcsAvailable gate keeps the no-selection
    // path honest like the rebase rows above).
    for (id, title, continue_op, expected) in [
        ("vcs.merge.abort", "Abort Merge", false, "merge"),
        ("vcs.cherryPick.continue", "Continue Cherry-Pick", true, "cherry-pick"),
        ("vcs.cherryPick.abort", "Abort Cherry-Pick", false, "cherry-pick"),
        ("vcs.revert.continue", "Continue Revert", true, "revert"),
        ("vcs.revert.abort", "Abort Revert", false, "revert"),
    ] {
        register(cx, spec(id, title, Some("vcsAvailable"), None, ShellAction::VcsControl { continue_op, expected }));
    }
    // Round-2: tags / worktrees / remotes / clone (historyActions.tsx:372,
    // actions.tsx:635-674, worktreeInclude.ts). vcs.deleteTag /
    // vcs.pushTag / vcs.mergeTag are arg-driven and hidden in TS; their
    // surface is the Tags overlay's list rows, so they register
    // inert-open (the list) — the row actions carry the tag argument.
    // vcs.worktree.include / .addOpenIdeaSettings / .returnToDialog
    // live on the include-file editor banner, which the shell does not
    // mount yet; they register inert against the Worktrees overlay's
    // open (the form shows the include note) — the deviation is on the
    // report.
    register(cx, spec("vcs.newTag", "New Tag…", Some("vcsAvailable"), None, ShellAction::OpenTagCreate));
    register(cx, spec("vcs.deleteTag", "Delete Tag", Some("vcsAvailable"), None, ShellAction::OpenTagList));
    register(cx, spec("vcs.pushTag", "Push Tag", Some("vcsAvailable"), None, ShellAction::OpenTagList));
    register(cx, spec("vcs.mergeTag", "Merge Tag", Some("vcsAvailable"), None, ShellAction::OpenTagList));
    register(cx, spec("vcs.newWorktree", "New Worktree…", Some("vcsAvailable"), None, ShellAction::OpenWorktreeCreate));
    register(cx, spec("vcs.worktrees", "Worktrees…", Some("vcsAvailable"), None, ShellAction::OpenWorktreeList));
    // vcs.worktree.openReview (worktreeReviews.ts:5, residue tail): the
    // current worktree's PR review — the review hook's PR timeline (the
    // checkout/branch PR); hidden in TS (OPEN_WORKTREE_REVIEW).
    register(
        cx,
        ActionSpec {
            id: "vcs.worktree.openReview".into(),
            title: "Open Worktree Review".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::OpenWorktreeReview))),
            ..Default::default()
        },
    );
    register(
        cx,
        spec("vcs.worktree.include", "Edit Files to Copy", Some("vcsAvailable"), None, ShellAction::OpenWorktreeCreate),
    );
    register(
        cx,
        spec(
            "vcs.worktree.addOpenIdeaSettings",
            "Add OpenIDEA Settings",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenWorktreeCreate,
        ),
    );
    register(
        cx,
        spec(
            "vcs.worktree.returnToDialog",
            "Return to New Worktree",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenWorktreeCreate,
        ),
    );
    register(cx, spec("vcs.manageRemotes", "Manage Remotes…", Some("vcsAvailable"), None, ShellAction::OpenRemotes));
    register(cx, spec("vcs.defineRemote", "Define Remote", Some("vcsAvailable"), None, ShellAction::OpenDefineRemote));
    // vcs.clone / vcs.cloneProject / vcs.createRepository run without a
    // project open in TS (the welcome screen), so no vcsAvailable gate.
    register(cx, spec("vcs.clone", "Get from Version Control…", None, None, ShellAction::OpenClone));
    register(cx, spec("vcs.cloneProject", "Project from Version Control…", None, None, ShellAction::OpenClone));
    register(cx, spec("vcs.createRepository", "Create Git Repository…", None, None, ShellAction::CreateRepository));
    // The svn.* set (actions.tsx:1340-1540, Subversion category): all
    // palette actions in the reference, so all 18 register. Path-scoped
    // ones (update/lock/unlock/properties/copyUrl/ignore) take the
    // commit panel's focused rows the same way their TS counterparts
    // take focusedPaths.
    register(cx, spec("svn.updateFiles", "Update Files", Some("vcsAvailable"), None, ShellAction::SvnUpdateFiles));
    register(
        cx,
        spec("svn.updateOptions", "Update Directory…", Some("vcsAvailable"), None, ShellAction::OpenSvnUpdateOptions),
    );
    register(cx, spec("svn.cleanup", "Cleanup", Some("vcsAvailable"), None, ShellAction::SvnCleanup));
    register(cx, spec("svn.lock", "Lock…", Some("vcsAvailable"), None, ShellAction::OpenSvnLock));
    register(cx, spec("svn.unlock", "Unlock", Some("vcsAvailable"), None, ShellAction::SvnUnlock));
    register(cx, spec("svn.properties", "Properties…", Some("vcsAvailable"), None, ShellAction::OpenSvnProperties));
    register(cx, spec("svn.relocate", "Relocate…", Some("vcsAvailable"), None, ShellAction::OpenSvnRelocate));
    register(cx, spec("svn.merge", "Merge From…", Some("vcsAvailable"), None, ShellAction::OpenSvnMerge));
    register(
        cx,
        spec(
            "svn.revertRevision",
            "Reverse Merge Revision",
            Some("vcsAvailable"),
            None,
            ShellAction::SvnRevertRevision,
        ),
    );
    register(
        cx,
        spec(
            "svn.browseRepository",
            "Browse Subversion Repository…",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenSvnBrowser,
        ),
    );
    register(
        cx,
        spec(
            "svn.showWorkingCopies",
            "Show Working Copies",
            Some("vcsAvailable"),
            None,
            ShellAction::ActivateSvnWorkingCopies,
        ),
    );
    register(cx, spec("svn.export", "Export from Subversion…", Some("vcsAvailable"), None, ShellAction::OpenSvnExport));
    register(cx, spec("svn.copyUrl", "Copy URL", Some("vcsAvailable"), None, ShellAction::SvnCopyUrl));
    register(
        cx,
        spec("svn.ignoreName", "Ignore in svn:ignore", Some("vcsAvailable"), None, ShellAction::SvnIgnoreName),
    );
    register(
        cx,
        spec(
            "svn.ignoreExtension",
            "Ignore Extension in svn:ignore",
            Some("vcsAvailable"),
            None,
            ShellAction::SvnIgnoreExtension,
        ),
    );
    register(
        cx,
        spec(
            "svn.configureBranches",
            "Configure Branches…",
            Some("vcsAvailable"),
            None,
            ShellAction::OpenSvnConfigureBranches,
        ),
    );
    register(
        cx,
        spec("svn.compareWithBranch", "Compare with Branch…", Some("vcsAvailable"), None, ShellAction::OpenSvnCompare),
    );
    register(cx, spec("svn.switchUrl", "Switch to URL…", Some("vcsAvailable"), None, ShellAction::OpenSvnSwitch));
    // vcs.stageGutterChange / vcs.unstageGutterChange / vcs.showDiffForLines
    // (actions.tsx:1060/1069/1078, when VCS + an editor): the gutter
    // change actions on the caret's hunks (VCS slice 1). No preset
    // bindings (the TS gutter is click-driven).
    register(
        cx,
        spec("vcs.stageGutterChange", "Stage Change", Some(EDITOR_WHEN), None, ShellAction::StageGutterChange),
    );
    register(
        cx,
        spec("vcs.unstageGutterChange", "Unstage Change", Some(EDITOR_WHEN), None, ShellAction::UnstageGutterChange),
    );
    register(
        cx,
        spec("vcs.showDiffForLines", "Show Diff for Lines", Some(EDITOR_WHEN), None, ShellAction::ShowDiffForLines),
    );
    // vcs.gutter (index.ts:239, residue tail): the TS editor context-menu's
    // Git group id — a pure group header over the gutter actions above
    // (showDiffForLines / stage / unstage lines), not a runnable verb.
    // The port has no editor context menu yet; the group registers hidden
    // and inert so the id exists (the actions it groups are live).
    register(
        cx,
        ActionSpec {
            id: "vcs.gutter".into(),
            title: "Git".into(),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // vcs.annotate (actions.tsx:1108) and the ignore-revision flow
    // (annotateRevision.ts): the blame popup at the caret; palette-only in
    // TS for ignore (the popup's own menu entry), annotate has the gutter
    // menu entry.
    register(
        cx,
        spec("vcs.annotate", "Annotate with Git Blame", Some(EDITOR_WHEN), None, ShellAction::AnnotateWithBlame),
    );
    register(
        cx,
        spec("vcs.closeBlamePopup", "Close Blame Popup", Some(EDITOR_WHEN), None, ShellAction::CloseBlamePopup),
    );
    register(
        cx,
        spec("vcs.ignoreBlameRevision", "Ignore Revision", Some(EDITOR_WHEN), None, ShellAction::IgnoreBlameRevision),
    );
    // Slice 13 (core-tail): git extras, show/view family, remaining
    // core-palette ids. All vcsAvailable unless TS narrows it.
    use crate::vcs::git_extras::ExtraOp as E;
    register(
        cx,
        spec(
            "vcs.initSubmodules",
            "Initialize Submodules",
            Some("vcsAvailable"),
            None,
            ShellAction::GitExtra(E::InitSubmodules),
        ),
    );
    register(
        cx,
        spec(
            "vcs.syncSubmodules",
            "Sync Submodule URLs",
            Some("vcsAvailable"),
            None,
            ShellAction::GitExtra(E::SyncSubmodules),
        ),
    );
    register(
        cx,
        spec("vcs.lfsPull", "Pull LFS Objects", Some("vcsAvailable"), None, ShellAction::GitExtra(E::PullLfs)),
    );
    register(
        cx,
        spec("vcs.unshallow", "Fetch Full History", Some("vcsAvailable"), None, ShellAction::GitExtra(E::Unshallow)),
    );
    // vcs.pullRemoteBranch (branchOps.ts:1066): hidden arg action in TS;
    // registered-inert like diff.compareTexts's row (the branches row
    // menu routes the split ref through the drain's dispatch arm).
    register(
        cx,
        ActionSpec {
            id: "vcs.pullRemoteBranch".into(),
            title: "Pull…".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(move |_| {
                push(ShellAction::PullRemoteBranch { remote: String::new(), branch: String::new(), rebase: true })
            })),
            ..Default::default()
        },
    );
    // vcs.push.fetchAndReview (actions.tsx:582): the rejected-push
    // recovery, arg-driven and hidden in TS. Registered-inert; the
    // PushRejected drain runs the real flow.
    register(
        cx,
        ActionSpec {
            id: "vcs.push.fetchAndReview".into(),
            title: "Fetch and Review…".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    register(cx, spec("vcs.showLog", "Show Git Log", Some("vcsAvailable"), None, ShellAction::ShowGitLog));
    register(cx, spec("vcs.showConsole", "Show Git Console", Some("vcsAvailable"), None, ShellAction::ShowGitConsole));
    register(
        cx,
        spec(
            "vcs.showCurrentRevision",
            "Show Current Revision",
            Some("vcsAvailable"),
            None,
            ShellAction::ShowCurrentRevision,
        ),
    );
    // vcs.showCommit (actions.tsx:1306): hidden in TS (the blame popup's
    // own entry); the shell's history window is the surface.
    register(
        cx,
        ActionSpec {
            id: "vcs.showCommit".into(),
            title: "Show Commit in Git Log".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(move |_| push(ShellAction::ShowCommitInLog))),
            ..Default::default()
        },
    );
    register(
        cx,
        spec("vcs.showHistory", "Show History for File", Some("vcsAvailable"), None, ShellAction::ShowHistoryNotice),
    );
    register(
        cx,
        spec(
            "vcs.showHistoryForSelection",
            "Show History for Selection",
            Some("vcsAvailable && textEditorActive"),
            None,
            ShellAction::ShowHistoryNotice,
        ),
    );
    // vcs.showDiffInEditorTab (DiffEditor.tsx:2141): the aux-window's
    // move button; the shell diff already lives in the editor area, so
    // the drain focuses it.
    register(
        cx,
        ActionSpec {
            id: "vcs.showDiffInEditorTab".into(),
            title: "Show Diff in Editor Tab".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(move |_| push(ShellAction::FocusDiffView))),
            ..Default::default()
        },
    );
    register(
        cx,
        spec(
            "vcs.showDiffInNewWindow",
            "Show Diff in New Window",
            Some("vcsAvailable"),
            None,
            ShellAction::ShowDiffNewWindowNotice,
        ),
    );
    register(
        cx,
        spec("vcs.stagedVersion", "Show Staged Version", Some("vcsAvailable"), None, ShellAction::StagedVersionDiff),
    );
    register(cx, spec("vcs.addToVcs", "Add to VCS", Some("vcsAvailable"), None, ShellAction::AddToVcs));
    register(
        cx,
        spec(
            "vcs.checkoutRevision",
            "Checkout Tag or Revision…",
            Some("vcsAvailable"),
            None,
            ShellAction::CheckoutRevision,
        ),
    );
    register(cx, spec("vcs.nextChange", "Next Change", Some("vcsAvailable"), None, ShellAction::StepChange(true)));
    register(cx, spec("vcs.prevChange", "Previous Change", Some("vcsAvailable"), None, ShellAction::StepChange(false)));
    // vcs.openDiff (contentTab.ts:207): hidden arg action in TS; the
    // drain opens the active file's diff against HEAD.
    register(
        cx,
        ActionSpec {
            id: "vcs.openDiff".into(),
            title: "Open Diff".into(),
            category: Some("Git".into()),
            hidden: true,
            when: Some("vcsAvailable".into()),
            run: Some(Box::new(move |_| push(ShellAction::OpenActiveFileDiff))),
            ..Default::default()
        },
    );
    // vcs.log.* row-action family (slice 3, historyActions.tsx:384-700):
    // palette/menu entries over the history pane's selected commit; the
    // TS ships no preset bindings. `vcsAvailable && historySelection`
    // would be the honest when, but the port has no historySelection
    // context key yet, so the run_row_action no-selection path notifies
    // (the reference's palette guard).
    use crate::history::actions::LogRowAction as L;
    let log_specs = [
        ("vcs.log.cherryPick", "Cherry-Pick", L::CherryPick),
        ("vcs.log.revert", "Revert Commit", L::Revert),
        ("vcs.log.resetToHere", "Reset Current Branch to Here…", L::ResetToHere),
        ("vcs.log.undoCommit", "Undo Commit…", L::UndoCommit),
        ("vcs.log.editMessage", "Edit Commit Message…", L::EditMessage),
        ("vcs.log.dropCommit", "Drop Commit", L::DropCommit),
        ("vcs.log.squashCommits", "Squash Commits…", L::SquashCommits),
        ("vcs.log.fixup", "Fixup…", L::Fixup),
        ("vcs.log.squashInto", "Squash Into…", L::SquashInto),
        ("vcs.log.pushUpToHere", "Push All up to Here…", L::PushUpToHere),
        ("vcs.log.rebaseOntoCommit", "Rebase Current Branch onto Selected Commit", L::RebaseOntoCommit),
        ("vcs.log.goToChild", "Go to Child Commit", L::GoToChild),
        ("vcs.log.goToParent", "Go to Parent Commit", L::GoToParent),
        ("vcs.log.copyRevision", "Copy Revision Number", L::CopyRevision),
        ("vcs.log.copyCommitSubject", "Copy Commit Subject", L::CopyCommitSubject),
        ("vcs.log.openInBrowser", "View in Browser", L::OpenInBrowser),
    ];
    for (id, title, action) in log_specs {
        register(cx, spec(id, title, Some("vcsAvailable"), None, ShellAction::HistoryRowAction(action)));
    }
    // vcs.log.compareBranchTrees (logPaneActions.ts:135, hidden arg
    // action): the branch comparison tab's Show Branch Diff — the mounted
    // BranchComparisonEditor of the active comparison tab runs it; the
    // honest notice when no comparison tab is active.
    register(
        cx,
        ActionSpec {
            id: "vcs.log.compareBranchTrees".into(),
            title: "Show Branch Diff".into(),
            category: Some("Git Log".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::CompareBranchTrees))),
            ..Default::default()
        },
    );
    // vcs.log.refresh (historyActions.tsx:412, Meta+R preset): reload the
    // Git Log pane — the preset binding resolves now (R3).
    register(
        cx,
        spec(
            "vcs.log.refresh",
            "Refresh",
            Some("vcsAvailable || projectOpen || vcsLogFocus"),
            Some("(vcsAvailable || projectOpen) && (activeToolWindow == git || vcsLogFocus)"),
            ShellAction::RefreshGitLog,
        ),
    );
    // vcs.runCommitChecks (actions.tsx:484, arg "current" only): the
    // before-commit checks on the panel's checked rows, results land in
    // the checks strip like the commit pipeline's own run.
    register(
        cx,
        spec("vcs.runCommitChecks", "Run Commit Checks", Some("vcsAvailable"), None, ShellAction::RunCommitChecks),
    );
    // vcs.log.* depth family (slice 12, logPaneActions.ts +
    // historyActions.tsx:298-700): the option toggles, toolbar, Branches
    // pane and changed-file ids; commit-scope entries run on the history
    // pane's selected commit (the standing registration ruling — the
    // honest notice when none, the reference's palette guard).
    // vcs.log.branches.update belongs to the branch-extras lane.
    use crate::history::logdepth::LogDepthAction as D;
    let depth_specs = [
        (D::ShowBranches, "vcsAvailable"),
        (D::CollapseLinear, "vcsAvailable"),
        (D::ExpandLinear, "vcsAvailable"),
        (D::HighlightNotCherryPicked, "vcsAvailable"),
        (D::FocusTextFilter, "vcsAvailable"),
        (D::GoToRef, "vcsAvailable"),
        (D::OpenExternal, "vcsAvailable"),
        (D::RevealBookmark, "vcsAvailable"),
        (D::MaximizeCommitMessage, "vcsAvailable"),
        (D::Refresh, "vcsAvailable"),
        (D::BookmarkedCommits, "vcsAvailable"),
        (D::RecentFilters, "vcsAvailable"),
        (D::GraphOptions, "vcsAvailable"),
        (D::ViewOptions, "vcsAvailable"),
        (D::GroupByDirectory, "vcsAvailable"),
        (D::ShowOnlyAffected, "vcsAvailable"),
        (D::DiffPreview, "vcsAvailable"),
        (D::CheckoutRevision, "vcsAvailable"),
        (D::CheckoutBranch, "vcsAvailable"),
        (D::CompareWithLocal, "vcsAvailable"),
        (D::CompareVersions, "vcsAvailable"),
        (D::ShowFileAtRevision, "vcsAvailable"),
        (D::CreatePatch, "vcsAvailable"),
        (D::NewBranch, "vcsAvailable"),
        (D::NewTag, "vcsAvailable"),
        (D::ToggleBookmark, "vcsAvailable"),
        (D::ToggleBookmarkWithMnemonic, "vcsAvailable"),
        (D::BranchesNew, "vcsAvailable"),
        (D::BranchesDelete, "vcsAvailable"),
        (D::BranchesNavigate, "vcsAvailable"),
        (D::BranchesUpdateSelected, "vcsAvailable"),
        (D::BranchesRefresh, "vcsAvailable"),
        (D::BranchesExpandAll, "vcsAvailable"),
        (D::BranchesCollapseAll, "vcsAvailable"),
        (D::BranchesGroupByRepository, "vcsAvailable"),
        (D::ChangesMaximizeMessage, "vcsAvailable"),
        (D::ChangesExpandAll, "vcsAvailable"),
        (D::ChangesCollapseAll, "vcsAvailable"),
        (D::ChangesShowDiff, "vcsAvailable"),
        (D::ChangesCompareWithLocal, "vcsAvailable"),
        (D::ChangesCompareBeforeWithLocal, "vcsAvailable"),
        (D::ChangesJumpToSource, "vcsAvailable"),
        (D::ChangesOpenRepositoryVersion, "vcsAvailable"),
        (D::ChangesCreatePatch, "vcsAvailable"),
        (D::ChangesCopyPatch, "vcsAvailable"),
        (D::ChangesGetFromRevision, "vcsAvailable"),
        (D::ChangesApply, "vcsAvailable"),
        (D::ChangesExtract, "vcsAvailable"),
        (D::ChangesDrop, "vcsAvailable"),
        (D::ChangesRevert, "vcsAvailable"),
    ];
    for (action, when) in depth_specs {
        let title = action.title(cx);
        register(cx, spec(action.id(), &title, Some(when), None, ShellAction::HistoryLogDepthAction(action)));
    }
    // run.rerun's old run.is_focused gate is replaced by when; the Meta+R
    // collision with find.replaceInFile resolves by these clauses.
    register(
        cx,
        spec("run.rerun", "Rerun", Some("projectOpen && activeToolWindow == 'run'"), None, ShellAction::Rerun),
    );
    // mergeActions.ts / conflictsUi.ts resolveAtCaret + gotoConflict:
    // palette-only in TS (no preset binds them), titles verbatim from
    // actions.tsx:1653-1684. The `Rebase` variant needs no spec: no TS
    // action maps to it (resolveAtCaret hardcodes plain ours/theirs).
    register(
        cx,
        spec(
            "vcs.acceptYours",
            "Accept Yours (Conflict at Caret)",
            Some("editorTextFocus"),
            None,
            ShellAction::MergeAccept(crate::editor::merge::Resolution::Ours),
        ),
    );
    register(
        cx,
        spec(
            "vcs.acceptTheirs",
            "Accept Theirs (Conflict at Caret)",
            Some("editorTextFocus"),
            None,
            ShellAction::MergeAccept(crate::editor::merge::Resolution::Theirs),
        ),
    );
    register(
        cx,
        spec(
            "vcs.acceptBoth",
            "Accept Both (Conflict at Caret)",
            Some("editorTextFocus"),
            None,
            ShellAction::MergeAccept(crate::editor::merge::Resolution::Both),
        ),
    );
    register(
        cx,
        spec("vcs.nextConflict", "Next Conflict Marker", Some("editorTextFocus"), None, ShellAction::MergeStep(true)),
    );
    register(
        cx,
        spec(
            "vcs.prevConflict",
            "Previous Conflict Marker",
            Some("editorTextFocus"),
            None,
            ShellAction::MergeStep(false),
        ),
    );
    register(
        cx,
        spec(
            "vcs.resolveImportConflicts",
            "Resolve Conflicts in Import Statements",
            Some("editorTextFocus"),
            None,
            ShellAction::MergeResolveImports,
        ),
    );
}

/// The diff.* navigator + dialog family (compare.tsx:163-428) and the vcs
/// compare trio (actions.tsx:990-1030). The navigator rows run on the
/// focused diff view (`diffEditorFocus`, the publisher DiffView render
/// carries); the dialogs run on `projectOpen`; the vcs trio on `vcsAvailable`
/// (TS VCS macro). `enabled` gates that need live state (external tool's
/// settings, focusOppositePane's pane count) resolve at the dispatch arm —
/// the spec's `enabled` would need a Shell read this registry has no seam
/// for, so the honest port is the arm's early return.
fn install_diff(cx: &App) {
    use crate::diff::actions::{DiffAction, action_id, action_title};
    let navigator = [
        DiffAction::NextDifference,
        DiffAction::PrevDifference,
        DiffAction::NextFile,
        DiffAction::PrevFile,
        DiffAction::FocusOppositePane,
        DiffAction::CloseEditor,
        DiffAction::ShowSettings,
        DiffAction::SwapSides,
        DiffAction::ApplyLeftSide,
        DiffAction::ApplyRightSide,
        DiffAction::ShowInExternalTool,
        DiffAction::JumpToSource,
    ];
    for action in navigator {
        let title = action_title(cx, action);
        register(cx, spec(action_id(action), &title, Some("diffEditorFocus"), None, ShellAction::DiffAction(action)));
    }
    let dialogs = [
        DiffAction::CompareWith,
        DiffAction::CompareDirectories,
        DiffAction::CompareFiles,
        DiffAction::CompareFileWithEditor,
        DiffAction::CompareWithClipboard,
        DiffAction::OpenBlankDiff,
    ];
    for action in dialogs {
        let title = action_title(cx, action);
        register(cx, spec(action_id(action), &title, Some("projectOpen"), None, ShellAction::DiffAction(action)));
    }
    // diff.compareTexts (compare.tsx:424-428): parameterised hidden action,
    // { path, title?, left, right, line? } — the drain reads the argument
    // through the Replace-preview pipe, so it stays registered-inert here
    // like TS's hidden row without a palette surface.
    register(
        cx,
        ActionSpec {
            id: action_id(DiffAction::CompareTexts).into(),
            title: action_title(cx, DiffAction::CompareTexts),
            category: Some("Diff".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::DiffAction(DiffAction::CompareTexts)))),
            ..Default::default()
        },
    );
    let vcs_compare = [
        DiffAction::VcsCompareWithBranch,
        DiffAction::VcsCompareWithRevision,
        // vcs.diffWithWorkingTree (actions.tsx:1011-1020): hidden, its
        // argument ({ rev, label }) resolves at the drain.
    ];
    for action in vcs_compare {
        let title = action_title(cx, action);
        register(cx, spec(action_id(action), &title, Some("vcsAvailable"), None, ShellAction::DiffAction(action)));
    }
    register(
        cx,
        ActionSpec {
            id: action_id(DiffAction::VcsDiffWithWorkingTree).into(),
            title: action_title(cx, DiffAction::VcsDiffWithWorkingTree),
            category: Some("Git".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::DiffAction(DiffAction::VcsDiffWithWorkingTree)))),
            ..Default::default()
        },
    );
}

/// The local history rows (localHistoryActions.ts:32-52, the vcs.localHistory
/// entry actions.tsx:1136-1146): all projectOpen, none gate on repo presence
/// (KEPT_WITHOUT_GIT, actions.tsx:462 — the store records every save, git or
/// not).
fn install_local_history(cx: &App) {
    use crate::history::local::LocalHistoryAction;
    for action in [LocalHistoryAction::PutLabel, LocalHistoryAction::RecentChanges, LocalHistoryAction::ShowHistory] {
        let title = action.action_title(cx);
        register(
            cx,
            spec(action.action_id(), &title, Some("projectOpen"), None, ShellAction::LocalHistoryAction(action)),
        );
    }
}

/// file.* rows beyond the editor's save (diff-plan §1a: file.settings sits
/// in install_toolwindows with its Meta+, binding). Kept as its own group
/// for the registrations plan's symmetry; scratch's two rows
/// (scratch/index.ts:110-130, ⇧⌘N on intellij-macos) ride the preset
/// keymap's file.newScratchFile binding.
fn install_file(cx: &App) {
    register(
        cx,
        spec("file.newScratchFile", "New Scratch File…", Some("projectOpen"), None, ShellAction::OpenScratchChooser),
    );
    register(
        cx,
        spec("file.newScratchBuffer", "New Scratch Buffer", Some("projectOpen"), None, ShellAction::NewScratchBuffer),
    );
    // file.newProject (projectActions.ts:216): the New Project wizard,
    // runnable without a project (the welcome screen) like vcs.clone.
    register(cx, spec("file.newProject", "New Project…", None, None, ShellAction::OpenNewProject));
    // file.openProject (shellActions.ts:20-42): the OS folder picker,
    // runnable from the welcome screen and Ready alike (the TS row has no
    // when-clause).
    register(cx, spec("file.openProject", "Open…", None, None, ShellAction::OpenProject));
    // file.openProjectPath (windows.ts:691): hidden arg action, the
    // picked folder's open route. Registered inert like
    // vcs.pullRemoteBranch (no arg plumbing, ide-gpui actions.rs:42-46);
    // the row chains the picker fallback in the drain.
    register(
        cx,
        ActionSpec {
            id: "file.openProjectPath".into(),
            title: "Open Project Path".into(),
            category: Some("File".into()),
            hidden: true,
            run: Some(Box::new(|_| push(ShellAction::OpenProjectPath { path: String::new() }))),
            ..Default::default()
        },
    );
    // file.closeProject (shellActions.ts:70-86): closes the open project,
    // projectOpen-gated like the TS registration.
    register(cx, spec("file.closeProject", "Close Project", Some("projectOpen"), None, ShellAction::CloseProject));
    // welcome/index.ts:26-37: two palette rows, one popup. The titles are
    // the TS literals ("Recent Projects…" / "Open Recent…"), category File;
    // no default keybinding.
    register(
        cx,
        ActionSpec {
            id: "welcome.recentProjects".into(),
            title: "Recent Projects…".into(),
            category: Some("File".into()),
            keymap: true,
            run: Some(Box::new(|_| push(ShellAction::OpenRecentProjects))),
            ..Default::default()
        },
    );
    register(
        cx,
        ActionSpec {
            id: "file.openRecent".into(),
            title: "Open Recent…".into(),
            category: Some("File".into()),
            keymap: true,
            run: Some(Box::new(|_| push(ShellAction::OpenRecentProjects))),
            ..Default::default()
        },
    );
}

/// debug.* rows (features/debugger/actions.ts + tabActions.ts). Titles
/// are the catalog keys, resolved at registration like every other row;
/// the two caret rows are editor-gated (TS cursor() returns nothing
/// without one), the two removeAll rows are pane-less like TS.
fn install_debug(cx: &App) {
    register(
        cx,
        spec(
            "debug.toggleBreakpoint",
            "Toggle Line Breakpoint",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ToggleBreakpoint,
        ),
    );
    register(
        cx,
        spec(
            "debug.toggleBreakpointEnabled",
            "Toggle Breakpoint Enabled",
            Some(EDITOR_WHEN),
            None,
            ShellAction::ToggleBreakpointEnabled,
        ),
    );
    register(
        cx,
        spec("debug.removeAllBreakpoints", "Remove All Breakpoints", None, None, ShellAction::RemoveAllBreakpoints),
    );
    register(
        cx,
        spec(
            "debug.removeAllBreakpointsInFile",
            "Remove All Breakpoints In The Current File",
            None,
            None,
            ShellAction::RemoveAllBreakpointsInFile,
        ),
    );
    // The session rows (C6). `run.debug` is TS's run/index.ts:685 Debug
    // action (Ctrl+D, preset-resolved), `debug.stop` actions.ts:822,
    // `debug.resume` actions.ts:1005 (F9), `toolwindow.debug` the
    // registerToolWindow id (index.ts:107, cmd+5 in the presets).
    register(cx, spec("run.debug", "Debug", Some("projectOpen"), None, ShellAction::DebugStart));
    register(cx, spec("debug.stop", "Stop", Some("debugCanStop"), None, ShellAction::DebugStop));
    register(cx, spec("debug.resume", "Resume", Some("debugSessionPaused"), None, ShellAction::DebugResume));
    register(cx, spec("debug.stepOver", "Step Over", Some("debugSessionPaused"), None, ShellAction::DebugStepOver));
    register(cx, spec("debug.stepInto", "Step Into", Some("debugSessionPaused"), None, ShellAction::DebugStepInto));
    register(cx, spec("debug.stepOut", "Step Out", Some("debugSessionPaused"), None, ShellAction::DebugStepOut));
    register(
        cx,
        spec("debug.evaluate", "Evaluate Expression…", Some("debugSessionActive"), None, ShellAction::DebugEvaluate),
    );
    // debugger/actions.ts:1230/:1238: Attach to Process opens the pane's
    // attach popup; the unity variant is arg-driven (run config), inert
    // without an argument surface like TS's hidden row.
    register(cx, spec("debug.attachToProcess", "Attach to Process…", None, None, ShellAction::AttachToProcess));
    register(
        cx,
        spec(
            "debug.attachUnity",
            "Attach to Unity Process",
            Some("projectOpen"),
            None,
            ShellAction::AttachUnityProcess,
        ),
    );
    // The session control rows (actions.ts:1039-1295). Each chains the
    // session.rs surface the drain resolves against the paused or live
    // session; pause additionally gates on running (`debugSessionRunning`),
    // rerun on `debugCanRerun`, the when clauses verbatim from TS.
    register(cx, spec("debug.pause", "Pause Program", Some("debugSessionRunning"), None, ShellAction::DebugPause));
    register(
        cx,
        spec(
            "debug.rerun",
            "Rerun",
            Some("debugCanRerun"),
            Some("activeToolWindow == 'debug'"),
            ShellAction::DebugRerun,
        ),
    );
    register(
        cx,
        spec(
            "debug.runToCursor",
            "Run to Cursor",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugRunToCursor(false),
        ),
    );
    register(
        cx,
        spec(
            "debug.forceRunToCursor",
            "Force Run to Cursor",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugRunToCursor(true),
        ),
    );
    register(
        cx,
        spec("debug.resetFrame", "Reset Frame", Some("debugSessionPaused"), None, ShellAction::DebugResetFrame),
    );
    register(
        cx,
        spec(
            "debug.smartStepInto",
            "Smart Step Into",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugSmartStepInto,
        ),
    );
    register(
        cx,
        spec(
            "debug.forceStepOver",
            "Force Step Over",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugForceStepOver,
        ),
    );
    register(
        cx,
        spec(
            "debug.forceStepInto",
            "Force Step Into",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugForceStepInto,
        ),
    );
    register(
        cx,
        spec(
            "debug.stepOverInstruction",
            "Step Over Instruction",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugStepInstruction(StepKind::Over),
        ),
    );
    register(
        cx,
        spec(
            "debug.stepIntoInstruction",
            "Step Into Instruction",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugStepInstruction(StepKind::Into),
        ),
    );
    register(
        cx,
        spec(
            "debug.showExecutionPoint",
            "Show Execution Point",
            Some("debugSessionPaused"),
            None,
            ShellAction::DebugShowExecutionPoint,
        ),
    );
    register(
        cx,
        spec("debug.jumpToSource", "Jump to Source", Some("debugSessionPaused"), None, ShellAction::DebugJumpToSource),
    );
    // The run-life cycle rows (actions.ts:836-1069, JVM and Flutter).
    // reloadChangedClasses chains debug_redefine_classes, dumpThreads
    // debug_jvm_thread_dump, hotReload/hotRestart the Dart ops,
    // cancelHotSwap the pane's stop (TS aborts the compile the pane
    // owns here).
    register(
        cx,
        spec(
            "debug.reloadChangedClasses",
            "Reload Changed Classes",
            Some("debugCanHotSwap"),
            None,
            ShellAction::DebugReloadChangedClasses,
        ),
    );
    register(
        cx,
        spec("debug.dumpThreads", "Dump Threads", Some("debugHasJvmMemory"), None, ShellAction::DebugDumpThreads),
    );
    register(cx, spec("debug.hotReload", "Hot Reload", Some("debugSessionRunning"), None, ShellAction::DebugHotReload));
    register(
        cx,
        spec("debug.hotRestart", "Hot Restart", Some("debugSessionRunning"), None, ShellAction::DebugHotRestart),
    );
    register(
        cx,
        spec(
            "debug.cancelHotSwap",
            "Cancel Hot Swap Build",
            Some("debugHotSwapBuilding"),
            None,
            ShellAction::DebugCancelHotSwap,
        ),
    );
    // The pane surfaces (actions.ts:1394 viewBreakpoints, the toolbar's
    // dialog request; tabActions.ts:43-67 the session-tab rows over the
    // pane's strip; actions.ts:1511 showToolWindow, hidden in TS).
    register(cx, spec("debug.viewBreakpoints", "View Breakpoints…", None, None, ShellAction::DebugViewBreakpoints));
    register(cx, spec("debug.closeTab", "Close Tab", None, None, ShellAction::DebugCloseTab));
    register(cx, spec("debug.closeOtherTabs", "Close Other Tabs", None, None, ShellAction::DebugCloseOtherTabs));
    register(cx, spec("debug.closeAllTabs", "Close All Tabs", None, None, ShellAction::DebugCloseAllTabs));
    register(
        cx,
        hidden_chain("debug.showToolWindow", "Show Debug Tool Window", "projectOpen", ShellAction::DebugShowToolWindow),
    );
    // registered-inert rows. Each id exists so its preset binding and the
    // palette resolve, nothing runs: the shell has no honest surface for
    // the behavior, the group notice names the gap (the editor-inert
    // block style, actions/mod.rs:1726).
    // The five bridge ids (actions.ts:608-811): hidden agent/run-driven
    // rows invoked by features/mcp and features/run through executeAction;
    // the shell has no argument surface nor agent bridge to chain, so
    // they register inert naming the gap.
    register(cx, hidden_spec_when("debug.pluginStart", "Debug Plugin Configuration", "projectOpen"));
    register(cx, hidden_spec_when("debug.startConfig", "Debug…", "projectOpen"));
    register(cx, hidden_spec_when("debug.mcpStart", "Debug Configuration for an Agent", "projectOpen"));
    register(cx, hidden_spec_when("debug.mcpSetBreakpoint", "Set a Breakpoint for an Agent", "projectOpen"));
    register(cx, hidden_spec_when("debug.mcpRemoveBreakpoints", "Remove Breakpoints for an Agent", "projectOpen"));
    register(cx, hidden_spec_when("debug.mcpFlushBreakpoints", "Flush Agent Breakpoints", "projectOpen"));
    register(cx, hidden_spec_when("debug.attach", "Attach Debugger", "projectOpen"));
    register(cx, hidden_spec_when("debug.jvmAttachReady", "Check the JVM Debugger", "projectOpen"));
    register(cx, hidden_spec("debug.debugInBrowser", "Debug in Browser"));
    // The JVM memory / stream-trace rows (actions.ts:853-991,
    // 1450-1493): no memory view nor stream trace session exists in the
    // shell to chain; the host ops have no pane surface yet. The heap
    // trio moved out above: real host ops back them.
    register(
        cx,
        spec(
            "debug.heap.capture",
            "Capture Heap Snapshot",
            Some("debugHasJvmMemory"),
            None,
            ShellAction::DebugHeapCapture,
        ),
    );
    register(cx, spec("debug.heap.open", "Open Heap Dump…", Some("projectOpen"), None, ShellAction::DebugHeapOpen));
    register(
        cx,
        spec(
            "debug.heap.saveDump",
            "Save Heap Dump As…",
            Some("debugHeapSnapshotCaptured"),
            None,
            ShellAction::DebugHeapSaveDump,
        ),
    );
    // The JVM memory rows the Memory tab backs (actions.ts:940-991):
    // the pane owns the class table and the instances tree, so each
    // action rides a DebugPaneEvent through the shell's drain; the
    // showInstances/showReferrers rows fire from the tab's own buttons
    // with their arguments and stay unregistered here.
    register(
        cx,
        spec(
            "debug.memory.refresh",
            "Refresh Memory View",
            Some("debugHasJvmMemory"),
            None,
            ShellAction::DebugMemoryRefresh,
        ),
    );
    register(
        cx,
        spec(
            "debug.memory.jumpToSource",
            "Jump to Source",
            Some("projectOpen"),
            None,
            ShellAction::DebugMemoryJumpToSource,
        ),
    );
    register(
        cx,
        spec("debug.memory.closeInstances", "Close Instances", None, None, ShellAction::DebugMemoryCloseInstances),
    );
    for (id, title, when) in [
        ("debug.memory.showInstances", "Show Instances", Some("debugSessionPaused")),
        ("debug.memory.showReferrers", "Show Referrers", Some("debugSessionPaused")),
        ("debug.startPageProfile", "Start CPU Profile", Some("debugHasJsPage && !debugPageProfiled")),
        ("debug.stopPageProfile", "Stop CPU Profile", Some("debugPageProfiled")),
        ("debug.openDevTools", "Open Flutter DevTools in Browser", Some("debugHasVmService")),
        ("debug.refreshDevTools", "Refresh Flutter DevTools", Some("flutterDevTools")),
        ("debug.refreshWidgetPreview", "Refresh Flutter Widget Preview", Some("flutterDevTools")),
        ("debug.traceStreamChain", "Trace Stream Chain", Some("debugCanTraceStream")),
        ("debug.streamTrace.stopRecording", "Stop Recording", Some("debugAnyStreamTracing")),
        ("debug.streamTrace.abort", "Abort Operation…", Some("debugAnyStreamTracing")),
    ] {
        match when {
            Some(when) => register(cx, hidden_spec_when(id, title, when)),
            None => register(cx, hidden_spec(id, title)),
        }
    }
    // The breakpoint variants and console/evaluate rows (actions.ts:1121,
    // 1147, 1316-1405, 1435, 1493, 1504): the store has no temporary
    // flag, the disassembly page, the variables/watches focus surfaces,
    // the memory view, the focused-view history walk nor the value hint;
    // forceStepInto is a full spec above (the pane's More menu shows it).
    for (id, title, when) in [
        ("debug.showDisassembly", "Show Disassembly", Some("debugSessionActive")),
        // setValue carries TS when `paused` (actions.ts:1209:
        // `debugSessionPaused && !debugStreamTracing`; the port has no
        // stream tracing, so bare `debugSessionPaused`), setValue plus
        // keyWhen debugVariablesFocus (:1208).
        ("debug.toggleTemporaryBreakpoint", "Toggle Temporary Line Breakpoint", None),
        ("debug.toggleMethodBreakpoint", "Toggle Method Breakpoint", None),
        ("debug.toggleFieldWatchpoint", "Toggle Field Watchpoint", None),
        ("debug.muteBreakpoints", "Mute Breakpoints", None),
        ("debug.viewMemory", "View Memory", Some("debugSessionActive")),
        ("debug.browseConsoleHistory", "Browse Console History", Some("debugSessionActive")),
        ("debug.quickEvaluate", "Quick Evaluate Expression", Some("debugSessionPaused && textEditorActive")),
        ("debug.setValue", "Set Value…", Some("debugSessionPaused")),
    ] {
        match when {
            Some(when) => register(cx, hidden_spec_when(id, title, when)),
            None => register(cx, hidden_spec(id, title)),
        }
    }
    // setValue splits its gates (debugger/actions.ts:1204-1210): when
    // `paused`, keyWhen debugVariablesFocus only. The variables surface
    // never mounts in the shell, so the binding passes through; register
    // replaces the map entry, so the keyWhen must ride this one spec.
    register(
        cx,
        ActionSpec {
            key_when: Some("debugVariablesFocus".to_string()),
            ..hidden_spec_when("debug.setValue", "Set Value…", "debugSessionPaused")
        },
    );
    // The session-tab pin (tabActions.ts:67): the pane's strip has no
    // pinned state to toggle.
    register(cx, hidden_spec("debug.pinTab", "Pin / Unpin Tab"));
    register(cx, spec("toolwindow.debug", "Debug", None, None, ShellAction::ActivateDebug));
    // agents.showToolWindow (index.ts:504-511: when projectOpen, title
    // "Agents"), the right stripe's tool window.
    register(cx, spec("agents.showToolWindow", "Agents", Some("projectOpen"), None, ShellAction::ActivateAgents));
    // github.pullRequests (github/index.ts:83-88: when projectOpen, title
    // "View Pull Requests", no default keybinding). The PR window anchors
    // left (index.ts:362 order 2, stripe "onUse": no boot stripe button).
    register(
        cx,
        spec(
            "github.pullRequests",
            "View Pull Requests",
            Some("projectOpen"),
            None,
            ShellAction::ActivateGithubPullRequests,
        ),
    );
    // github/index.ts:128/:137/:239. The create row opens the New Pull
    // Request tab (open.ts:47 openCreatePullRequest); checkout runs the
    // pane's checkout on the list selection; selectOpenedPullRequest
    // selects the active timeline's tab.
    register(
        cx,
        spec(
            "github.createPullRequest",
            "Create Pull Request…",
            Some("projectOpen"),
            None,
            ShellAction::CreatePullRequest,
        ),
    );
    register(
        cx,
        spec(
            "github.checkoutPullRequest",
            "Checkout Pull Request…",
            Some("projectOpen"),
            None,
            ShellAction::CheckoutPullRequest,
        ),
    );
    register(
        cx,
        spec(
            "github.selectOpenedPullRequest",
            "Select Opened Pull Request",
            Some("projectOpen && githubConnected"),
            None,
            ShellAction::SelectOpenedPullRequest,
        ),
    );
    // db.showToolWindow (database/index.ts:381: when projectOpen, title
    // "Database", category Tools). The Database window anchors left
    // (DB_TOOL_WINDOW, store.ts:87); the preset binding lands with the
    // keymap profile regen.
    register(cx, spec("db.showToolWindow", "Database", Some("projectOpen"), None, ShellAction::ActivateDatabase));
    // The kind-tab rows. `agents.openTaskInEditor` (taskActions.ts:324-331)
    // is hidden and arg-driven: the drag-drop and row paths execute it
    // with the task id; `RunFn` carries no arg, so the drain resolves the
    // selected task from the Agents pane. `agents.findInConversation`
    // (agents/index.ts:320-326) gates on `agentSessionFocus` and opens the
    // focused session's find surface. `github.pullRequest.showTimeline`
    // (github/index.ts:220-226) is the PR timeline route, gated on the
    // connected context.
    register(
        cx,
        ActionSpec {
            id: "agents.openTaskInEditor".into(),
            title: "Open Agent Task in Editor".into(),
            category: Some("Agents".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::OpenAgentTask))),
            ..Default::default()
        },
    );
    register(
        cx,
        spec(
            "agents.findInConversation",
            "Find in Conversation",
            Some("agentSessionFocus"),
            None,
            ShellAction::FindInConversation,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.showTimeline",
            "View Timeline",
            Some("projectOpen && githubConnected"),
            None,
            ShellAction::OpenPrTimeline,
        ),
    );
    // github/index.ts:329 Github.PullRequest.Review.Submit, `when` verbatim
    // (handlerContextKey("submitReview") is the details panel's handler
    // gate; githubCurrentBranchPullRequest the branch popup in review
    // mode; unknown keys evaluate false, context.rs WhenExpr). runtime.ts:93
    // flow: the handler's popup, else showSubmitReview. The port has no
    // popup: the drain submits a comment review from the timeline's
    // composer on the target PR (active timeline tab, else the pane's
    // selection).
    register(
        cx,
        hidden_chain(
            "github.pullRequest.submitReview",
            "Submit Review…",
            "projectOpen && githubConnected && (githubSubmitReview || githubCurrentBranchPullRequest)",
            ShellAction::SubmitPrReview,
        ),
    );
    // The review-mode rows. WHEN is the TS registration's clause verbatim
    // (diff/index.ts:48 WHEN); githubReviewEditor never publishes (the
    // editor contribution is a later slice), unknown keys evaluate false
    // (context.rs WhenExpr::evaluate). showDiff (reviewMode/index.ts:150,
    // title "Show Review Diff") opens the current file's review diff; the
    // port needs a hook PR number, so the drain is a no-op without one.
    let review_when = "projectOpen && githubConnected && (githubReviewDiff || githubReviewEditor)";
    register(
        cx,
        spec(
            "github.pullRequest.diff.previousComment",
            "Previous Comment",
            Some(review_when),
            None,
            ShellAction::ReviewPreviousComment,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.diff.nextComment",
            "Next Comment",
            Some(review_when),
            None,
            ShellAction::ReviewNextComment,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.reviewMode.showDiff",
            "Show Review Diff",
            Some("projectOpen && githubConnected && githubCurrentBranchPullRequest"),
            None,
            ShellAction::ShowReviewDiff,
        ),
    );
    // github.pullRequest.diff.addComment / addMultilineComment
    // (diff/index.ts:41-53, the Code.Review.Editor.New.Comment ids):
    // the same review_when clause; the drain parks the pending draft on
    // the review hook, the diff view's inlay surface is a later slice.
    register(
        cx,
        spec(
            "github.pullRequest.diff.addComment",
            "Add Review Comment",
            Some(review_when),
            None,
            ShellAction::ReviewAddComment,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.diff.addMultilineComment",
            "Add Multiline Review Comment",
            Some(review_when),
            None,
            ShellAction::ReviewAddMultilineComment,
        ),
    );
    // github.pullRequest.diff.refreshReview (diff/index.ts:72-78).
    register(
        cx,
        spec(
            "github.pullRequest.diff.refreshReview",
            "Refresh Review Data",
            Some(review_when),
            None,
            ShellAction::ReviewRefresh,
        ),
    );
    // github.issue.show (github/index.ts:74): the Issues tool window is a
    // declared gap, so the drain shows the pane's selected PR timeline as
    // the honest surface (openIssue's description-and-comments view).
    register(
        cx,
        spec(
            "github.issue.show",
            "View Issue",
            Some("projectOpen && githubConnected"),
            None,
            ShellAction::GithubIssueShow,
        ),
    );
    // github.pullRequest.openInWorktree (github/index.ts:310, ListPanel
    // .tsx:35, runtime.ts:86): the drain builds the `{root}_PR_{n}`
    // worktree over vcs_add_worktree (data/local.ts openInWorktree).
    register(
        cx,
        spec(
            "github.pullRequest.openInWorktree",
            "Open in Worktree",
            Some("projectOpen && githubConnected"),
            None,
            ShellAction::GithubPrOpenInWorktree,
        ),
    );
    register_github_tail(cx);
}

/// The wave-11 github tail: the issue and pull-request act-on-selection
/// rows, the Actions rows and the dialogs-host seam (github/index.ts:66-394
/// minus what earlier waves already registered). When-clauses are the TS
/// registration's verbatim: CONNECTED is `projectOpen && githubConnected`
/// (index.ts:31-32), the handler-gated rows fold their `github.<name>`
/// context key in; the port publishes none of those keys yet, so unknown
/// keys evaluate false (context.rs WhenExpr::evaluate) and the rows stay
/// disabled until the review-mode slice does - the TS pattern's own
/// inertness mechanism.
fn register_github_tail(cx: &App) {
    const CONNECTED: &str = "projectOpen && githubConnected";
    // github.issue.create (index.ts:66, title "New Issue on GitHub…"):
    // openInBrowser(`${repository.url}/issues/new/choose`), no local form.
    register(
        cx,
        spec("github.issue.create", "New Issue on GitHub…", Some(CONNECTED), None, ShellAction::GithubNewIssue),
    );
    // github.issue.openInBrowser / copyUrl (index.ts:91-99): the issue
    // list lives in the unported Issues tool window, so the pane's
    // selected pull request is the honest fallback the drain documents.
    register(
        cx,
        spec(
            "github.issue.openInBrowser",
            "View Issue in Browser",
            Some(CONNECTED),
            None,
            ShellAction::GithubIssueOpenInBrowser,
        ),
    );
    register(
        cx,
        spec("github.issue.copyUrl", "Copy Issue URL", Some(CONNECTED), None, ShellAction::GithubIssueCopyUrl),
    );
    // github.issue.createBranch (IssuesToolWindow.tsx:60, "Create Branch
    // from Issue…"): the issues list is unported, so the drain opens the
    // branch form with the pane's selection as the suggested name.
    register(
        cx,
        spec(
            "github.issue.createBranch",
            "Create Branch from Issue…",
            Some(CONNECTED),
            None,
            ShellAction::GithubIssueCreateBranch,
        ),
    );
    // github.pullRequest.openInBrowser / copyUrl / checkoutBranch / show
    // (index.ts:252-301) act on a pull request: the pane's selected row,
    // else the number prompt of the github.dialogs host.
    register(
        cx,
        spec(
            "github.pullRequest.openInBrowser",
            "View Pull Request in Browser",
            Some(CONNECTED),
            None,
            ShellAction::GithubPrOpenInBrowser,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.copyUrl",
            "Copy Pull Request URL",
            Some(CONNECTED),
            None,
            ShellAction::GithubPrCopyUrl,
        ),
    );
    register(
        cx,
        spec(
            "github.pullRequest.checkoutBranch",
            "Checkout Branch",
            Some(CONNECTED),
            None,
            ShellAction::GithubPrCheckoutBranch,
        ),
    );
    register(
        cx,
        spec("github.pullRequest.show", "View Pull Request", Some(CONNECTED), None, ShellAction::GithubPrShow),
    );
    // github.pullRequest.deleteMergedBranch (index.ts:318, hidden): the
    // merged branch delete needs the head ref's node id through gh's
    // GraphQL API; the port's ide-github carries no such op, so the row
    // registers inert with the gap noted here.
    register(
        cx,
        ActionSpec {
            id: "github.pullRequest.deleteMergedBranch".into(),
            title: "Delete Branch".into(),
            category: Some("GitHub".into()),
            hidden: true,
            when: Some(CONNECTED.into()),
            ..Default::default()
        },
    );
    // github.pullRequest.showInToolWindow (index.ts:346): when-clause
    // verbatim (handlerContextKey("showCurrentBranchPullRequest") is
    // `github.showCurrentBranchPullRequest`); unpublisable until the
    // review-mode slice, like the handler rows above.
    register(
        cx,
        spec(
            "github.pullRequest.showInToolWindow",
            "Show Pull Request in the Tool Window",
            Some("projectOpen && githubConnected && github.showCurrentBranchPullRequest"),
            None,
            ShellAction::GithubPrShowInToolWindow,
        ),
    );
    // github.pullRequest.updateBranch (index.ts:355, "Update to Enable
    // Review Mode…"): handler-gated in TS.
    register(
        cx,
        spec(
            "github.pullRequest.updateBranch",
            "Update to Enable Review Mode…",
            Some("projectOpen && githubConnected && github.updateReviewBranch"),
            None,
            ShellAction::ShowReviewDiff,
        ),
    );
    // github.pullRequest.reviewMode (index.ts:364, toggled): the toggle's
    // handler pair (toggleReviewMode / isReviewModeOn) is unported; the
    // row keeps its verbatim gate and registers inert, the review-mode
    // slice wires it.
    register(
        cx,
        ActionSpec {
            id: "github.pullRequest.reviewMode".into(),
            title: "Review Mode".into(),
            category: Some("GitHub".into()),
            when: Some("projectOpen && githubConnected && github.toggleReviewMode".into()),
            ..Default::default()
        },
    );
    // github.changeRepository (index.ts:128, "Change Repository or
    // Account…", when projectOpen): connected = forget the choice and
    // re-show the selector; else open the gate's pane (runtime.ts:76).
    register(
        cx,
        spec(
            "github.changeRepository",
            "Change Repository or Account…",
            Some("projectOpen"),
            None,
            ShellAction::GithubChangeRepository,
        ),
    );
    // github.actions.* (index.ts:147-177): the rerunJob/rerunAllJobs/
    // rerunFailedJobs rows are hidden in TS (the tool window's buttons);
    // the port has no Actions tool window yet (declared gap), the rows
    // stay hidden and the drain routes through gh_api so the ids exist.
    register(
        cx,
        spec(
            "github.actions.refresh",
            "Refresh Workflow Runs",
            Some(CONNECTED),
            None,
            ShellAction::GithubActionsRefresh,
        ),
    );
    register(
        cx,
        hidden_chain(
            "github.actions.rerunFailedJobs",
            "Re-run Failed Jobs",
            CONNECTED,
            ShellAction::GithubActionsRerunFailedJobs,
        ),
    );
    register(
        cx,
        hidden_chain(
            "github.actions.rerunAllJobs",
            "Re-run All Jobs",
            CONNECTED,
            ShellAction::GithubActionsRerunAllJobs,
        ),
    );
    register(cx, hidden_chain("github.actions.rerunJob", "Re-run Job", CONNECTED, ShellAction::GithubActionsRerunJob));
    register(
        cx,
        spec(
            "github.actions.openInBrowser",
            "Open Workflow Run in Browser",
            Some(CONNECTED),
            None,
            ShellAction::GithubActionsOpenInBrowser,
        ),
    );
    // github.dialogs (index.ts:394, GithubDialogHost): the overlay id
    // itself carries no run (the host renders what other parts open);
    // the AnalysisDialogHost pattern needs one overlay row per feature,
    // so the port's shell hosts the dialogs in overlays/github_dialogs.rs
    // and the id lives here as the registry's honest marker.
    register(
        cx,
        ActionSpec {
            id: "github.dialogs".into(),
            title: "GitHub Dialogs".into(),
            category: Some("GitHub".into()),
            hidden: true,
            ..Default::default()
        },
    );
}

/// The notebook rows, inert by construction (sabertooth's wave-5 memo §3
/// fold): no notebookFocus publisher exists, so keyWhen never matches —
/// that IS the inertness mechanism. runCellInsertBelow is unbound in TS
/// (intellij-macos.ts:500) and gets no spec.
fn install_notebook(cx: &App) {
    register(
        cx,
        spec("notebook.runCell", "Run Cell", Some("projectOpen"), Some("notebookFocus"), ShellAction::NotebookRunCell),
    );
    register(
        cx,
        spec(
            "notebook.runCellSelectBelow",
            "Run Cell and Select Below",
            Some("projectOpen"),
            Some("notebookFocus"),
            ShellAction::NotebookRunCellSelectBelow,
        ),
    );
    // index.ts:84-117: the tool-window and jupyter-server rows share the
    // plain projectOpen when, none hidden in TS. The jupyter-server rows
    // keep their TS titles and the drain does nothing: the port has no
    // server dialog (JupyterServerDialog.tsx; jupyter_server_add/
    // jupyter_server_remove ops exist). remove's flow is the same dialog,
    // remove-only (jupyterServer.tsx).
    register(
        cx,
        spec(
            "notebook.variables.show",
            "Jupyter Variables",
            Some("projectOpen"),
            None,
            ShellAction::NotebookVariablesShow,
        ),
    );
    register(
        cx,
        spec(
            "notebook.connectJupyterServer",
            "Connect to Jupyter Server…",
            Some("projectOpen"),
            None,
            ShellAction::NotebookConnectJupyterServer,
        ),
    );
    register(
        cx,
        spec(
            "notebook.removeJupyterServer",
            "Remove Jupyter Server…",
            Some("projectOpen"),
            None,
            ShellAction::NotebookRemoveJupyterServer,
        ),
    );
    // index.ts:98: no keyWhen in TS (keymaps bind debugCell separately),
    // so none here either.
    register(cx, spec("notebook.debugCell", "Debug Cell", Some("projectOpen"), None, ShellAction::NotebookDebugCell));
    // convert.ts:71-87: file-context rows on the same when. The port has
    // no projectView context menu (registerMenuGroup id "notebook.convert",
    // convert.ts:92), so the pair runs on the active tab's path (target's
    // no-arg arm, convert.ts:15).
    register(
        cx,
        spec(
            "notebook.convertToPython",
            "Convert to Python File",
            Some("projectOpen"),
            None,
            ShellAction::NotebookConvertToPython,
        ),
    );
    register(
        cx,
        spec(
            "notebook.convertToNotebook",
            "Convert to Jupyter Notebook",
            Some("projectOpen"),
            None,
            ShellAction::NotebookConvertToNotebook,
        ),
    );
}

/// The agents.* task-lifecycle rows (features/agents: index.ts:386-446,
/// taskActions.ts:428-569, replyActions.ts:64/:137). Titles are the TS
/// literals; keyWhen clauses verbatim where TS has one. The drain resolves
/// the pane's selected task (`RunFn` carries no arg).
fn install_agents(cx: &App) {
    // index.ts:406, presets bind Meta+Shift+I (intellij) / Ctrl+Shift+I (vscode).
    register(cx, spec("agents.newTask", "New Agent Task", Some("projectOpen"), None, ShellAction::NewAgentTask));
    // index.ts:438 (closeActiveTask, store.ts:1582).
    register(cx, spec("agents.closeTask", "Close Agent Task", Some("projectOpen"), None, ShellAction::CloseAgentTask));
    // taskActions.ts:494, presets bind Meta+Shift+E; the port pairs it
    // with a mark-read sync like closeTask's archive+read flow.
    register(
        cx,
        spec(
            "agents.archiveTasks",
            "Archive Agent Tasks",
            None,
            Some("agentTaskListFocus"),
            ShellAction::ArchiveAgentTasks,
        ),
    );
    // taskActions.ts:446, hidden, canForkTask gate at the drain.
    register(cx, spec("agents.forkTask", "Fork Agent Task", None, None, ShellAction::ForkAgentTask));
    // replyActions.ts:137, hidden, the reply's turn + 1.
    register(cx, spec("agents.forkReply", "Fork Conversation from Here", None, None, ShellAction::ForkAgentReply));
    // taskActions.ts:516, hidden, presets bind Delete / Meta+Backspace.
    register(
        cx,
        spec(
            "agents.deleteTasks",
            "Delete Agent Tasks",
            None,
            Some("agentTaskListFocus"),
            ShellAction::DeleteAgentTasks,
        ),
    );
    // taskActions.ts:558 / :547, hidden.
    register(cx, spec("agents.markTasksRead", "Mark Agent Tasks as Read", None, None, ShellAction::MarkAgentTasksRead));
    register(
        cx,
        spec("agents.markTasksUnread", "Mark Agent Tasks as Unread", None, None, ShellAction::MarkAgentTasksUnread),
    );
    // taskActions.ts:428, hidden (promptInput dialog is the drain's).
    register(cx, spec("agents.renameTask", "Rename Agent Task", None, None, ShellAction::RenameAgentTask));
    // replyActions.ts:64, hidden (target.onJump).
    register(cx, spec("agents.jumpToLatest", "Jump to Latest", None, None, ShellAction::JumpToLatest));
    // index.ts:386, presets bind Meta+L / Ctrl+L.
    register(
        cx,
        spec("agents.focusInput", "Focus Agent Input", Some("agentInputAvailable"), None, ShellAction::FocusAgentInput),
    );
    // index.ts:397, presets bind Alt+T.
    register(
        cx,
        spec(
            "agents.cycleEffort",
            "Cycle Agent Effort",
            Some("agentEffortAvailable"),
            None,
            ShellAction::CycleAgentEffort,
        ),
    );
    // taskActions.ts:457/:469/:482 — the interrupted-task recovery rows.
    // resumeTasks is hidden and acts on the selection's interrupted or
    // network-waiting tasks; resumeAllInterrupted is palette-visible.
    register(
        cx,
        spec("agents.resumeTasks", "Resume Interrupted Agent Tasks", None, None, ShellAction::ResumeAgentTasks),
    );
    register(
        cx,
        spec(
            "agents.resumeAllInterrupted",
            "Resume All Interrupted Tasks",
            Some("projectOpen"),
            None,
            ShellAction::ResumeAllInterruptedTasks,
        ),
    );
    register(
        cx,
        spec(
            "agents.dismissInterrupted",
            "Dismiss Interrupted State",
            None,
            None,
            ShellAction::DismissInterruptedTasks,
        ),
    );
    // replyActions.ts:75, hidden: the reply target (task + turn) resolves
    // at the drain from the open session's selection.
    register(cx, spec("agents.rollBackToMessage", "Roll Back to Here", None, None, ShellAction::RollBackToMessage));
}

/// The wave-11-C agents parity rows (features/agents: index.ts:298-502,
/// taskActions.ts:319): the ids and titles are the TS registrations'
/// literals, the when-clauses verbatim. The lane's brief forbids drain
/// arms, so every run surface the shell owns through a drain stays
/// registered inert with the gap named; the coordinator owns the arms.
fn install_agents_parity(cx: &App) {
    // index.ts:411 (MCP Connections…): executeAction("file.settings",
    // MCP_PAGE). The port has the McpServer page (settings/model.rs);
    // the arm would call open_settings_page, flagged for the
    // coordinator's drain.
    register(cx, hidden_spec_when("agents.mcpServers", "MCP Connections…", "projectOpen"));
    // index.ts:420 (openAutomations): the port has the
    // agent-automations editor kind (agents/automations.rs) but no
    // open-kind arm in the drain yet, flagged.
    register(cx, hidden_spec_when("agents.automations", "Agent Automations", "projectOpen"));
    // index.ts:425 (openAutomationDialog): the AutomationDialogRequest
    // model exists (automations.rs:445), the dialog surface + arm are
    // the coordinator's, flagged.
    register(cx, hidden_spec_when("agents.newAutomation", "New Agent Automation…", "projectOpen"));
    // index.ts:430-446 (setAutomatedRunFilter), hidden rows that route
    // the automated-runs filter; the run-filter state lives in the
    // automations pane, the routing needs a drain arm, flagged.
    register(cx, hidden_spec("agents.automatedRunsAttention", "Show Latest & Active Automated Runs"));
    register(cx, hidden_spec("agents.automatedRunsAll", "Show All Automated Runs"));
    register(cx, hidden_spec("agents.automatedRunsHidden", "Hide Automated Runs"));
    // index.ts:133-145 (openSampleConversations): dev/perf-only in TS,
    // the perf harness's long conversations; no port perf harness yet,
    // registered inert like TS's hidden row.
    register(cx, hidden_spec("agents.openSampleConversations", "Open Sample Conversations"));
    // index.ts:490 (generateCommitMessage, when
    // "projectOpen && vcsAvailable" verbatim): the commit-message surface
    // needs the commit pane's composer + agent stream, no shell surface
    // exists, registered inert; the menu-slot item (index.ts:267) rides
    // the commit pane, out of this lane.
    register(
        cx,
        hidden_spec_when(
            "agents.generateCommitMessage",
            "Generate Commit Message with Agent",
            "projectOpen && vcsAvailable",
        ),
    );
    // index.ts:298 (moveToNewWindow, NEEDS-BACKEND per the census:
    // multi-window is out of the port's scope).
    register(cx, hidden_spec_when("agents.moveToNewWindow", "Open in New Window", "projectOpen"));
    // index.ts:360 (refreshModels): the model refresh lives on the
    // home pane (home.rs refresh_models); routing there needs a drain
    // arm, flagged.
    register(cx, hidden_spec_when("agents.refreshModels", "Refresh models", "projectOpen"));
    // index.ts:393 (closeAndNewTask): closeTask's tab-close surface is
    // itself registered-inert (see the CloseAgentTask arm), this row
    // chains onto it; inert until that lands.
    register(cx, hidden_spec_when("agents.closeAndNewTask", "Close and New Agent Task", "projectOpen"));
    // index.ts:474 (diagnoseTestFailure, hidden, arg-gated by
    // isTestFailure): RunFn carries no argument, so the row stays
    // inert like the other arg-gated rows (the tab-menu pattern).
    register(cx, hidden_spec_when("agents.diagnoseTestFailure", "Diagnose with Agent", "projectOpen"));
    // taskActions.ts:319 (showImportSessions): the Import Sessions dialog
    // (ImportSessionsDialog.tsx) over agent_external_sessions; the drain
    // mounts the pane's dialog.
    register(
        cx,
        spec("agents.importSessions", "Import Sessions…", Some("projectOpen"), None, ShellAction::ImportSessions),
    );
    // index.ts:403 (addAgent): executeAction("file.settings",
    // REGISTRY_PAGE); same drain-arm gap as mcpServers, flagged.
    register(cx, hidden_spec("agents.addAgent", "More Agents…"));
    // BL39 tail. Wired rows first: openTask (taskActions.ts:363, hidden)
    // opens the selected task's session tab, the same drain path the
    // pane's row click (AgentsPaneEvent::OpenTask) takes; RunFn carries
    // no arg, the Agents pane's selection stands in for the task arg.
    register(
        cx,
        ActionSpec {
            id: "agents.openTask".into(),
            title: "Open Agent Task".into(),
            category: Some("Agents".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::OpenAgentTaskTab))),
            ..Default::default()
        },
    );
    // taskActions.ts:327 (retryConversation, hidden): loadEntries on the
    // open session's task; the drain refetches the session stream.
    register(
        cx,
        ActionSpec {
            id: "agents.retryConversation".into(),
            title: "Retry Loading Conversation".into(),
            category: Some("Agents".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::RetryAgentConversation))),
            ..Default::default()
        },
    );
    // taskActions.ts:468 (unarchiveTasks, hidden): the archived-only
    // filter then unarchiveTask; the pane's unarchive_selected is that
    // filter over the selected task.
    register(
        cx,
        ActionSpec {
            id: "agents.unarchiveTasks".into(),
            title: "Unarchive Agent Tasks".into(),
            category: Some("Agents".into()),
            hidden: true,
            run: Some(Box::new(move |_| push(ShellAction::UnarchiveAgentTasks))),
            ..Default::default()
        },
    );
    // taskActions.ts:292 (chooseReplyAgent): pickItems over the installed
    // providers then updateComposer targetProvider; no provider-picker
    // shell surface exists (pickers.rs has no agents picker), inert.
    register(cx, spec_noop("agents.chooseReplyAgent", "Choose Agent for Next Message", Some("agentInputAvailable")));
    // replyActions.ts:16 (copyReplyMarkdown, hidden): writeClipboardText
    // on the reply arg; RunFn carries no arg and the open session has no
    // selected-reply notion, inert.
    register(cx, hidden_spec("agents.copyReplyMarkdown", "Copy Markdown"));
    // imageActions.ts:40 (copyImage, hidden): writeClipboardPng on the
    // image arg; same no-arg gap, inert.
    register(cx, hidden_spec("agents.copyImage", "Copy Image"));
    // taskActions.ts:377 (dockTask, hidden): dockTask moves the session
    // into the tool window; the shell keeps sessions in tabs with no
    // docked-session state, inert.
    register(cx, hidden_spec("agents.dockTask", "Open Agent Task in Tool Window"));
    // AgentCli.tsx:72 (installCli): installs the agent CLI binary
    // through the IDE MCP backend; no CLI-install op exists in
    // ide-host ops/agent.rs, inert. AgentCli.tsx:78 (removeManagedCli)
    // removes the managed prefix via agent_cli_remove_managed (ops/agent.rs,
    // registry.ts:74); the CLI banner surface itself is not ported yet,
    // so the op stays host-side until it lands.
    register(cx, spec_noop("agents.installCli", "Install CLI", None));
    // index.ts:348 (openSwarm): opens the swarm's editor input for the
    // active coordinator task (swarmTarget, index.ts:577-586).
    register(cx, spec("agents.openSwarm", "Open Swarm", None, None, ShellAction::OpenAgentSwarm));
    // taskActions.ts:489 (pinTasks, hidden) / :500 (unpinTasks, hidden):
    // pinTasks ids true/false; no pin op exists in ide-host ops/agent.rs
    // and TaskStore has no pinned fold, inert.
    register(cx, hidden_spec("agents.pinTasks", "Pin Agent Tasks"));
    register(cx, hidden_spec("agents.unpinTasks", "Unpin Agent Tasks"));
    // replyActions.ts:123 (quoteReply, hidden): quoteInComposer on the
    // reply arg; the composer has no quote seam, inert.
    register(cx, hidden_spec("agents.quoteReply", "Quote Reply"));
    // replyActions.ts:64 (readReplyAloud, hidden): toggleReadAloud, the
    // system TTS; no speech surface exists in the shell, inert.
    register(cx, hidden_spec("agents.readReplyAloud", "Read Aloud"));
    // replyActions.ts:136 (regenerateReply, hidden): rerunFrom on the
    // reply arg; no rerun op exists in ide-host ops/agent.rs, inert.
    register(cx, hidden_spec("agents.regenerateReply", "Regenerate Response"));
    // taskActions.ts:550 (removeTaskGroup, hidden): confirmRemoveGroup;
    // no task-group store or remove op exists, inert.
    register(cx, hidden_spec("agents.removeTaskGroup", "Remove Agent Task Group"));
    // taskActions.ts:541 (renameTaskGroup, hidden): promptRenameGroup;
    // same missing group surface, inert.
    register(cx, hidden_spec("agents.renameTaskGroup", "Rename Agent Task Group"));
    // taskActions.ts:533 (newTaskGroup, hidden): promptNewGroup; same
    // missing group surface, inert.
    register(cx, hidden_spec("agents.newTaskGroup", "New Agent Task Group"));
    // taskActions.ts:386 (undockTask, hidden): undockTask moves the
    // docked session back to the editor; no docked-session state, inert.
    register(cx, hidden_spec("agents.undockTask", "Open Agent Task in Editor"));
    // taskActions.ts:338 (useToolWindow) / :346 (useEditor):
    // setSessionLocation toolWindow/editor; the shell has no location
    // switcher for sessions, inert. when verbatim.
    register(cx, spec_noop("agents.useToolWindow", "Chat in Tool Window", Some("formFactor != 'phone'")));
    register(cx, spec_noop("agents.useEditor", "Chat in Editor", Some("formFactor != 'phone'")));
    // appActions.ts:128 (startDictation): macOS Dictation typing into
    // the focused field; no dictation surface exists in the shell,
    // inert. Desktop-gated in TS, the port has no phone build.
    register(
        cx,
        ActionSpec {
            id: "edit.startDictation".into(),
            title: "Start Dictation".into(),
            category: Some("Edit".into()),
            keywords: vec![
                "voice".into(),
                "speech".into(),
                "speak".into(),
                "talk".into(),
                "microphone".into(),
                "voice typing".into(),
                "speech to text".into(),
            ],
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // windows.ts:653 (openPaths, hidden): openPaths on the dropped files
    // and folders; RunFn carries no arg and the welcome pane has no
    // multi-path open seam (open_from_welcome takes one folder), inert.
    register(
        cx,
        ActionSpec {
            id: "file.openPaths".into(),
            title: "Open Paths".into(),
            category: Some("File".into()),
            hidden: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // Not registered, by class: agents.automationDialog is a
    // registerOverlay id (agents/index.ts:187), agents.send a
    // registerMenuGroup id (agents/index.ts:310), agents.mcp.server a
    // settings PageSpec id (settings/pages/mcpServer.tsx:290) - none
    // are registerActions rows.
}

/// One action per saved macro (macros/index.ts:102-131
/// registerSavedMacroActions, `macros.play.<name>`), kept in step with
/// the saved list: registering the same id replaces the row, names that
/// disappear stay as inert rows until the next restart (the port has no
/// unregister; the TS disposes its rows, the stale row's run finds no
/// macro and no-ops like TS's `if (macro)`).
pub fn register_saved_macro_actions(cx: &App) {
    for name in crate::macros::saved_names() {
        let id = format!("macros.play.{name}");
        let spec = ActionSpec {
            id: id.clone(),
            title: name,
            category: Some("Macros".to_string()),
            when: Some("!macroRecording".to_string()),
            keywords: vec!["macro".to_string(), "play".to_string()],
            run: Some(Box::new(move |_ctx: &ide_gpui::platform::actions::ActionContext| {
                crate::macros::record_action(&id);
                push(ShellAction::MacroPlaySaved);
            })),
            ..Default::default()
        };
        if let Err(e) = actions::register(cx, spec) {
            tracing::warn!("macro action registration failed: {e}");
        }
    }
}

/// The db.* family beyond db.showToolWindow (registered in
/// install_debug's github rows there for historical layout). The REAL
/// chains re-route the Database tree's menu behaviors through the
/// action id: the drain resolves the tree's selected node (or runs the
/// editor-side console execution), mirroring TS's arg-driven rows with
/// the tree's own selection standing in for the node arg. The hidden
/// inert rows keep their preset bindings resolving; each notice names
/// the surface the shell lacks.
fn install_database(cx: &App) {
    // The SQL editor rows (index.ts:453/:485/:525, when
    // `editorTextFocus && editorLangId == "sql"` verbatim; editorLangId
    // never publishes in the shell, so the clause only ever matches on
    // editorTextFocus — the drain's own bound-console gate is the honest
    // bound). db.executeScript runs the whole file; db.execute the
    // selection or the caret's statement.
    let sql_when = "editorTextFocus && editorLangId == sql";
    register(
        cx,
        spec("db.execute", "Execute SQL Statement", Some(sql_when), None, ShellAction::DbExecute { script: false }),
    );
    register(
        cx,
        spec("db.executeScript", "Execute SQL Script", Some(sql_when), None, ShellAction::DbExecute { script: true }),
    );
    register(cx, spec("db.explainPlan", "Explain Plan", Some(sql_when), None, ShellAction::DbExplainPlan));
    // db.toggleInEditorResults (index.ts:469): no TS when-clause; the
    // console toolbar's own toggle (editor/mod.rs), a no-op without a
    // bound console like TS's guarded run.
    register(
        cx,
        spec("db.toggleInEditorResults", "In-Editor Results", None, None, ShellAction::DbToggleInEditorResults),
    );
    // The tree rows the shell's Database window implements on its
    // selected node (treeActions.ts); db.showToolWindow's projectOpen
    // gate applies, the pane resolves the selection. db.new / db.new
    // ▸ Database land as db.newDatabase's own row; db.drop keeps TS's
    // database-node-only shape.
    register(cx, spec("db.refresh", "Refresh", Some("projectOpen"), None, ShellAction::DbRefresh));
    register(cx, spec("db.newDatabase", "Database…", Some("projectOpen"), None, ShellAction::DbNewDatabase));
    register(cx, spec("db.drop", "Drop…", Some("projectOpen"), None, ShellAction::DbDrop));
    register(cx, spec("db.goToDdl", "Go to DDL", Some("projectOpen"), None, ShellAction::DbGoToDdl));
    register(
        cx,
        spec(
            "db.ddlToClipboard",
            "Generate DDL to Clipboard",
            Some("projectOpen"),
            None,
            ShellAction::DbDdlToClipboard,
        ),
    );
    register(
        cx,
        spec(
            "db.ddlToConsole",
            "Generate DDL to Query Console",
            Some("projectOpen"),
            None,
            ShellAction::DbDdlToConsole,
        ),
    );
    register(cx, spec("db.expandAll", "Expand All", Some("projectOpen"), None, ShellAction::DbExpandAll));
    register(cx, spec("db.collapseAll", "Collapse All", Some("projectOpen"), None, ShellAction::DbCollapseAll));

    // The tree dialog family (treeActions.ts): the shell's Database tree
    // renders only the New/Drop Database dialogs; every other TS dialog
    // (properties, introspect picker, rename, truncate, modify table,
    // schema compare, import, dump/restore, quick doc, edit data, SQL
    // scripts) has no Rust surface. inert family per the editorfix
    // precedent.
    for (id, title) in [
        ("db.properties", "Data Source Properties…"),
        ("db.introspect", "Introspect All Databases"),
        ("db.jumpToConsole", "Jump to Query Console…"),
        ("db.editData", "Edit Data"),
        ("db.quickDoc", "Quick Documentation"),
        ("db.rename", "Rename…"),
        ("db.truncate", "Truncate…"),
        ("db.modifyTable", "Modify Table…"),
        ("db.newSchema", "Schema…"),
        ("db.newTable", "Table"),
        ("db.newColumn", "Column"),
        ("db.compareSchemas", "Compare Structure…"),
        ("db.importData", "Import Data from File…"),
        ("db.dumpWithPgDump", "Export with 'pg_dump'…"),
        ("db.dumpWithMysqldump", "Export with 'mysqldump'…"),
        ("db.restoreWithPgRestore", "Restore with 'pg_restore'/'psql'…"),
        ("db.restoreWithMysql", "Restore with 'mysql'…"),
        ("db.copyReference", "Copy Reference"),
        ("db.duplicateSource", "Duplicate"),
        ("db.runSqlScript", "Run SQL Script…"),
        ("db.sqlScript", "SQL Script Template"),
        ("db.goToReferencedTable", "Go to Referenced Table"),
        ("db.selectOpened", "Select Opened File"),
        ("db.newSourceFolder", "New Data Source Folder…"),
        ("db.renameSourceFolder", "Rename Data Source Folder…"),
        ("db.deleteSourceFolder", "Delete Data Source Folder…"),
    ] {
        // treeActions.ts:371-375's wrapper: when projectOpen, keyWhen
        // databaseViewFocus. The port's Database tree publishes
        // activeToolWindow "database" but not databaseViewFocus, so the
        // keyWhen reads false everywhere and the preset bindings
        // (db.rename Shift+F6, db.goToDdl Meta+B, …) pass through outside
        // the tree, TS parity.
        register(cx, hidden_spec_gated(id, title, "projectOpen", "databaseViewFocus"));
    }

    // The source/console chooser rows. index.ts (:421/:441/:391/:566) gives
    // openConsole/newConsole/queryWorkspace/queryHistory and newDataSource
    // when "projectOpen" (no keyWhen); treeActions.ts's wrapper gates the
    // disconnect/new/pluginConnect trio with the databaseViewFocus
    // keyWhen. These need the console-file and console-session surfaces (no
    // shell equivalent of openInput { kind: "db-workspace" } or the history
    // dialog), the source dialog or a tree-menu entry the port lacks, so
    // they stay hidden.
    for (id, title) in [
        ("db.newConsole", "New Query Console"),
        ("db.openConsole", "Query Console"),
        ("db.queryWorkspace", "Query Workspace"),
        ("db.queryHistory", "Browse Query History"),
    ] {
        register(cx, hidden_spec_when(id, title, "projectOpen"));
    }
    // db.newDataSource (index.ts:407, not hidden in TS, when
    // projectOpen): the port's New menu opens the source dialog directly
    // on the Database pane (open_new_menu, tree.rs), but the action drain
    // cannot reach the pane's dialog surface, so the row registers visible
    // yet inert — the id resolves and the palette shows it, the
    // datasource-creation surface (openSourceDialog, store.ts) has no
    // shell action path yet.
    register(
        cx,
        ActionSpec {
            id: "db.newDataSource".into(),
            title: "New Data Source…".into(),
            when: Some("projectOpen".into()),
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    for (id, title) in
        [("db.disconnect", "Deactivate"), ("db.new", "New…"), ("db.pluginConnect", "Connect Plugin Data Source")]
    {
        register(cx, hidden_spec_gated(id, title, "projectOpen", "databaseViewFocus"));
    }

    // The cell-grid rows (cellActions.ts:79-136, keyWhen dbCellGridFocus,
    // no when): the results grid renders only inside TS's DataView; the
    // shell has no focused-cell grid surface, so the keyWhen key never
    // publishes and the preset bindings pass through. A whenless row stays
    // palette-enabled while the keymap defers to keyWhen
    // (is_key_enabled_with, actions.rs).
    for (id, title) in [
        ("db.toggleBooleanCell", "Toggle Boolean Cell"),
        ("db.setCellNull", "Set NULL"),
        ("db.setCellDefault", "Set DEFAULT"),
        ("db.localFilter", "Local Filter"),
        ("db.editCell", "Edit Cell"),
        ("db.copyAggregationResult", "Copy Aggregation Result"),
        ("db.copyAsTsv", "Copy as TSV"),
        ("db.copyAsCsv", "Copy as CSV"),
        ("db.copyAsOneRow", "Copy as One-Row"),
        ("db.copyWithHeader", "Copy with Header"),
        ("db.copyRowsAsTsv", "Copy Rows as TSV"),
        ("db.copyRowsAsCsv", "Copy Rows as CSV"),
    ] {
        register(cx, ActionSpec { key_when: Some("dbCellGridFocus".to_string()), ..hidden_spec(id, title) });
    }

    // The JSON value-editor rows (valueEditorActions.ts:36-57, when
    // dbJsonValueFocus family, no keyWhen): no shell value-editor
    // surface, so the whens never publish and every gate reads false.
    register(cx, hidden_spec_when("db.reformatValue", "Reformat", "dbJsonValueFocus && dbJsonValueEditable"));
    register(cx, hidden_spec_when("db.findInValue", "Find", "dbJsonValueFocus"));
    register(cx, hidden_spec_when("db.openValueWindow", "Open in Window", "dbJsonValueCanOpenWindow"));

    // The result-tab rows (resultTabActions.ts:65-138, keyWhen
    // `dbResultsFocus && !popupOpen`, no when): ResultsModel holds the
    // tabs but no results pane renders in the shell, so dbResultsFocus
    // never publishes and the keymap passes the bindings through.
    for (id, title) in [
        ("db.closeResultTab", "Close"),
        ("db.closeOtherResultTabs", "Close Others"),
        ("db.closeAllResultTabs", "Close All"),
        ("db.closeAllButPinnedResultTabs", "Close All but Pinned"),
        ("db.pinResultTab", "Pin / Unpin Tab"),
        ("db.renameResultTab", "Rename Tab"),
        ("db.nextResultTab", "Select Next Tab"),
        ("db.previousResultTab", "Select Previous Tab"),
    ] {
        register(
            cx,
            ActionSpec { key_when: Some("dbResultsFocus && !popupOpen".to_string()), ..hidden_spec(id, title) },
        );
    }

    // The table-editor rows (index.ts:530 TABLE_COMMANDS + goToColumn/
    // submit/revert): reloadPage..revertSelected carry keyWhen
    // dbTableEditorFocus only; goToColumn when dbTableEditorFocus, submit
    // and revert when dbTableEditorFocus && dbTableEditorChanges. No
    // table-data editor surface in the shell (data.rs's TableViewState is
    // model-only), so the keys never publish and the bindings pass
    // through (db.nextPage Meta+Alt+Down, F4).
    for (id, title) in [
        ("db.reloadPage", "Reload Page"),
        ("db.firstPage", "First Page"),
        ("db.previousPage", "Previous Page"),
        ("db.nextPage", "Next Page"),
        ("db.lastPage", "Last Page"),
        ("db.addRow", "Add Row"),
        ("db.deleteRows", "Delete Rows"),
        ("db.restoreRows", "Restore Rows"),
        ("db.revertSelected", "Revert Selected"),
        ("db.exportData", "Export Data"),
    ] {
        register(cx, ActionSpec { key_when: Some("dbTableEditorFocus".to_string()), ..hidden_spec(id, title) });
    }
    register(cx, hidden_spec_when("db.goToColumn", "Go to Column", "dbTableEditorFocus"));
    register(cx, hidden_spec_when("db.submitChanges", "Submit", "dbTableEditorFocus && dbTableEditorChanges"));
    register(cx, hidden_spec_when("db.revertChanges", "Revert", "dbTableEditorFocus && dbTableEditorChanges"));

    // The diagram rows (treeActions.ts:757/:765, the projectOpen/
    // databaseViewFocus wrapper): diagram.rs holds the layout math, no
    // diagram view mounts in the shell.
    register(cx, hidden_spec_gated("db.showDiagram", "Show Diagram", "projectOpen", "databaseViewFocus"));
    register(cx, hidden_spec_gated("db.showDiagramPopup", "Show Diagram Popup", "projectOpen", "databaseViewFocus"));

    // The tree display toggles (treeActions.ts:812/:817, the wrapper's
    // projectOpen/databaseViewFocus pair): the settings keys the TS
    // toggles write exist db-side, but the shell's tree has no preference
    // surface reading them, so the toggle would flip a setting nothing
    // renders from.
    register(
        cx,
        hidden_spec_gated(
            "db.separateProceduresAndFunctions",
            "Separate Procedures and Functions",
            "projectOpen",
            "databaseViewFocus",
        ),
    );
    register(cx, hidden_spec_gated("db.showTableComments", "Show Table Comments", "projectOpen", "databaseViewFocus"));
}

/// One More (⋮) menu row (DebugToolWindow.tsx's MORE_ITEMS, :93-108): the
/// action the row queues, or a separator.
#[derive(Clone, Debug)]
pub struct DebugMoreItem {
    pub action: ShellAction,
    pub title: &'static str,
    pub separator: bool,
}

/// The debugger toolbar's More menu rows, the TS MORE_ITEMS list
/// verbatim (DebugToolWindow.tsx:93-108; the js profile rows are
/// page-scoped extras the shell has no js-page surface for).
fn debug_more_item(action: ShellAction, title: &'static str) -> DebugMoreItem {
    DebugMoreItem { action, title, separator: false }
}

fn debug_more_separator() -> DebugMoreItem {
    DebugMoreItem { action: ShellAction::DebugRerun, title: "", separator: true }
}

pub fn debug_more_items() -> Vec<DebugMoreItem> {
    vec![
        debug_more_item(ShellAction::DebugForceStepOver, "Force Step Over"),
        debug_more_item(ShellAction::DebugForceStepInto, "Force Step Into"),
        debug_more_item(ShellAction::DebugSmartStepInto, "Smart Step Into"),
        debug_more_separator(),
        debug_more_item(ShellAction::DebugRunToCursor(false), "Run to Cursor"),
        debug_more_item(ShellAction::DebugRunToCursor(true), "Force Run to Cursor"),
        debug_more_separator(),
        debug_more_item(ShellAction::DebugShowExecutionPoint, "Show Execution Point"),
        debug_more_separator(),
        debug_more_item(ShellAction::DebugEvaluate, "Evaluate Expression…"),
        debug_more_item(ShellAction::DebugResetFrame, "Reset Frame"),
        debug_more_separator(),
        debug_more_item(ShellAction::DebugDumpThreads, "Dump Threads"),
    ]
}

/// The W11-E census block: services/docker (services/index.ts:117-387),
/// remote-dev extras (:95-138), ssh (ssh/index.ts:16-45), tools
/// (tools/index.ts:46/:65/:77), logcat (logcat/index.ts:5-10), plots
/// (plots/index.ts:4-11), database console extras (database/index.ts:346-581,
/// the rows install_database leaves hidden stay there), http-client
/// actions (:237-267) and graphql actions (:50-108). Titles and when
/// clauses verbatim from the TS registrations. The rows the shell has a
/// drain arm for chain to it; the rest register inert with the gap
/// named. No main.rs drain arms in this lane: every chained row below
/// reuses an existing arm.
fn install_services_remote_data(cx: &App) {
    // services.show (services/index.ts:128, hidden in TS): shows the
    // Services tool window. Chains to the existing ActivateServices arm
    // (show, not toggle: TS's showServiceView(true) always shows).
    register(
        cx,
        ActionSpec {
            run: Some(Box::new(|_| push(ShellAction::ActivateServices))),
            ..hidden_spec_when("services.show", "Services", "projectOpen")
        },
    );
    // services.selectItem / services.addService (index.ts:138/:157):
    // selectItem drives the Services tree's selection from an arg and
    // addService opens the add-service chooser; the pane has no arg
    // intake or chooser menu, and servicesViewFocus never publishes.
    // addService keeps its F1 row (registered in install_run) unchanged.
    register(cx, hidden_spec_when("services.selectItem", "Select Service Item", "projectOpen"));

    // The docker.* family (services/index.ts:175-387, when PROJECT
    // ":69 = projectOpen" on every row): the pane's tree acts on its
    // own selection (selectionActions), while the palette rows take an
    // arg the shell has no intake for. Rows whose one-shot behavior the
    // pane already exposes stay inert-registered; a Services-tree
    // context-menu route (drain arm keyed to the pane selection) is the
    // follow-up this lane flags for the coordinator.
    //
    // Rows the pane selection can drive go live as chained ShellActions
    // (hidden rows, same ids/titles/when as the TS registrations); the
    // drain arms in main.rs resolve the pane's selection.
    register(cx, hidden_spec_when("docker.setComposeFileOverride", "Set Docker Compose File Detection", "projectOpen"));
    register(
        cx,
        hidden_spec_when_action("docker.refresh", "Refresh Docker", "projectOpen", ShellAction::DockerRefresh),
    );
    // docker.connect / docker.disconnect (index.ts:187/:194): the saved
    // connections' connect/disconnect through docker_save_settings; the
    // port's Services pane keeps the TS settings' saved set read-only, so
    // the rows stay inert (no connect chooser surface in the shell).
    register(cx, hidden_spec_when("docker.connect", "Connect to Docker", "projectOpen"));
    register(cx, hidden_spec_when("docker.disconnect", "Disconnect from Docker", "projectOpen"));
    register(cx, hidden_spec_when_action("docker.start", "Start Container", "projectOpen", ShellAction::DockerStart));
    register(cx, hidden_spec_when_action("docker.stop", "Stop Container", "projectOpen", ShellAction::DockerStop));
    register(
        cx,
        hidden_spec_when_action("docker.restart", "Restart Container", "projectOpen", ShellAction::DockerRestart),
    );
    register(
        cx,
        hidden_spec_when_action("docker.remove", "Delete Docker Object…", "projectOpen", ShellAction::DockerRemove),
    );
    // docker.showDashboard / showProcesses / showLayers / inspect
    // (index.ts:232/:267/:277/:286): the detail pane's tabs over the
    // selection. The port has no Services detail pane (the tree is the
    // whole pane), so the rows stay inert; the coordinator decides the
    // pane's detail slice.
    register(cx, hidden_spec_when("docker.showDashboard", "Show Docker Dashboard", "projectOpen"));
    // docker.showLog (index.ts:245): the Services detail pane's log tab;
    // the port has no detail pane, so the row stays inert.
    register(cx, hidden_spec_when("docker.showLog", "Show Container Log", "projectOpen"));
    register(
        cx,
        hidden_spec_when_action(
            "docker.openLogInEditor",
            "Open Container Log in Editor",
            "projectOpen",
            ShellAction::DockerOpenLogInEditor,
        ),
    );
    // docker.jumpToSource (index.ts:259): opens the Compose project's
    // compose file from the container's labels. The shell's editor
    // opening goes through host-project paths the row has no bridging
    // for yet; inert until the Services tree carries compose files.
    register(cx, hidden_spec_when("docker.jumpToSource", "Jump to Source", "projectOpen"));
    register(cx, hidden_spec_when("docker.showProcesses", "Show Container Processes", "projectOpen"));
    register(cx, hidden_spec_when("docker.showLayers", "Show Image Layers", "projectOpen"));
    register(cx, hidden_spec_when("docker.inspect", "Inspect Docker Object", "projectOpen"));
    register(
        cx,
        hidden_spec_when_action(
            "docker.toggleStoppedContainers",
            "Toggle Stopped Containers",
            "projectOpen",
            ShellAction::DockerToggleStoppedContainers,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "docker.toggleUntaggedImages",
            "Toggle Untagged Images",
            "projectOpen",
            ShellAction::DockerToggleUntaggedImages,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "docker.execShell",
            "Create Terminal in Container",
            "projectOpen",
            ShellAction::DockerExecShell,
        ),
    );
    register(
        cx,
        hidden_spec_when_action("docker.pullImage", "Pull Docker Image…", "projectOpen", ShellAction::DockerPullImage),
    );
    register(
        cx,
        hidden_spec_when_action("docker.pushImage", "Push Docker Image…", "projectOpen", ShellAction::DockerPushImage),
    );
    register(cx, hidden_spec_when_action("docker.prune", "Prune Docker…", "projectOpen", ShellAction::DockerPrune));
    register(
        cx,
        hidden_spec_when_action("docker.composeUp", "Compose Up", "projectOpen", ShellAction::DockerComposeUp),
    );

    // remote.showResources / remote.reconnect (remote-dev/index.ts:105/:126):
    // remote resources widget and the lost-connection reconnect; the
    // port's backend is in-process, projectRemote and
    // remoteConnectionLost never publish.
    register(
        cx,
        hidden_spec_when(
            "remote.showResources",
            "Show Remote Host Resources",
            "projectRemote && !remoteConnectionLost",
        ),
    );
    register(cx, hidden_spec_when("remote.reconnect", "Reconnect to Remote Host", "remoteConnectionLost"));

    // ssh.browseHost (ssh/index.ts:34): the Remote Host file browser
    // over an SSH configuration. The Remote Host pane
    // (deployment/mod.rs RemoteHostPane) lists deployment servers only;
    // it needs the chooser rows of session_items plus
    // FsConnection::Sftp { ssh: id } entries before this row can run
    // real behaviour. ssh.startSession keeps its install_run row;
    // ssh.askpass is a dialog host, not a user-invokable row (the queue
    // is IdeEvent-driven).
    register(cx, hidden_spec("ssh.browseHost", "Browse SSH Host…"));

    // tools.promptInstall / tools.install / tools.languageServers
    // (tools/index.ts:46/:77/:65): the install prompts of buildToolRecovery
    // (buildToolRecovery.ts:16) need the notification-actions surface the
    // shell lacks; the Language Servers settings page has a shell PageId
    // now but the #tool arg routing is not ported, so all three stay inert;
    // tools_install exists backend-side (ops/tools.rs:77) and is the
    // follow-up this lane flags.
    register(cx, hidden_spec("tools.promptInstall", "Install Missing Tool"));
    register(cx, hidden_spec("tools.install", "Install Language Server / Debugger"));
    register(cx, hidden_spec("tools.languageServers", "Language Servers…"));

    // logcat (logcat/index.ts:5-10): the Logcat tool window streams
    // adb logcat (desktop android_logcat command, no ide-host op in
    // the port, only src-tauri's desktop_domain). NEEDS-BACKEND for the
    // shell's stream; the window shell itself (L16) shows and focuses
    // the pane, so the row chains to the pane's activation.
    register(cx, spec("toolwindow.logcat", "Logcat", None, None, ShellAction::ActivateLogcat));
    // toolwindow.githubIssues (github/index.ts:421-431): the GitHub
    // Issues tool window (L16's pane; the issues search backend is the
    // pane's honest gap, not the row's).
    register(cx, spec("toolwindow.githubIssues", "GitHub Issues", None, None, ShellAction::ActivateGithubIssues));
    // toolwindow.githubActions (github/index.ts:433-438): the GitHub
    // Actions tool window (L16's pane).
    register(cx, spec("toolwindow.githubActions", "GitHub Actions", None, None, ShellAction::ActivateGithubActions));
    // toolwindow.nuget (dotnet/index.ts:48-56): the NuGet Packages tool
    // window (L16's pane; the package ops backend stays the pane's gap).
    register(cx, spec("toolwindow.nuget", "NuGet Packages", None, None, ShellAction::ActivateNuGet));
    // toolwindow.unitTests (run/index.ts:619-627): the Unit Tests tool
    // window (stripe "onUse", the pane from BL32).
    register(cx, spec("toolwindow.unitTests", "Unit Tests", None, None, ShellAction::ActivateUnitTests));
    // unitTests.* (run/index.ts:629-675): the window's rows. run/debug
    // start every test project's config (the no-selection branch of
    // runUnitTests, unitTests.ts:241; per-test selection needs the
    // runDotnetDiscoverTests op the host lacks, the pane's gap);
    // refresh reloads the projects (discover(true)). runWithCoverage
    // (index.ts:651) and stopDiscovery (index.ts:672) stay hidden:
    // the port has no coverage executor for dotnet-test and no
    // cancellable discovery (the same missing op owns the RequestId).
    register(
        cx,
        ActionSpec {
            description: Some("Runs the tests selected in the Unit Tests window, or all of them.".into()),
            ..spec("unitTests.run", "Run Unit Tests", Some("projectOpen"), None, ShellAction::UnitTestsRun)
        },
    );
    register(
        cx,
        ActionSpec {
            description: Some("Debugs the tests selected in the Unit Tests window, or all of them.".into()),
            ..spec("unitTests.debug", "Debug Unit Tests", Some("projectOpen"), None, ShellAction::UnitTestsDebug)
        },
    );
    register(
        cx,
        ActionSpec {
            description: Some("Builds the .NET test projects and lists their tests again.".into()),
            ..spec("unitTests.refresh", "Refresh Unit Tests", Some("projectOpen"), None, ShellAction::UnitTestsRefresh)
        },
    );
    register(
        cx,
        ActionSpec {
            description: Some(
                "Runs the tests selected in the Unit Tests window, or all of them, with coverage.".into(),
            ),
            ..hidden_spec_when("unitTests.runWithCoverage", "Run Unit Tests with Coverage", "projectOpen")
        },
    );
    register(cx, hidden_spec_when("unitTests.stopDiscovery", "Stop Test Discovery", "projectOpen"));
    // The package-manager dependency rows (BL35, the run feature's
    // npmInstall.ts / installDependencies.ts / goActions.ts /
    // swiftpmActions.ts / cocoapodsActions.ts / pubspec.ts /
    // flutterBuild.ts / xcodeClean.ts / xcodeFiles.ts / composerInstall.ts):
    // every action starts a transient RunConfig whose command is the
    // package manager CLI — the shell's PackageAction drain resolves
    // the manifest near the active file (or the project root) through
    // the host's fs ops and starts the run, so the arms are live.
    // dart.pubGet/pubUpgrade/pubOutdated (pubspec.ts:168-169) ride the
    // same drain: the bug's census id `dart.pubspec` is the editor
    // banner's id (pubspec.ts:170), not an action — the port has no
    // editor-banner surface, the id lands hidden below.
    for (id, title, when) in [
        ("npm.install", "Install Node.js Dependencies", Some("projectOpen")),
        ("python.installDependencies", "Install Python Dependencies", Some("projectOpen")),
        ("go.mod.tidy", "Go Mod Tidy", Some("projectOpen")),
        ("go.mod.download", "Download Go Modules", Some("projectOpen")),
        ("go.work.sync", "Sync Go Workspace", Some("projectOpen")),
        ("go.work.use", "Add Directory to Go Workspace…", Some("projectOpen")),
        ("swift.package.resolve", "Resolve Swift Packages", Some("projectOpen")),
        ("swift.package.update", "Update Swift Packages", Some("projectOpen")),
        ("cocoapods.install", "Pod Install", Some("projectOpen")),
        ("cocoapods.update", "Pod Update", Some("projectOpen")),
        ("dart.pubGet", "Pub Get", Some("projectOpen")),
        ("dart.pubUpgrade", "Pub Upgrade", Some("projectOpen")),
        ("dart.pubOutdated", "Pub Outdated", Some("projectOpen")),
        ("flutter.doctor", "Flutter Doctor", Some("projectOpen")),
        ("flutter.build.apk", "Build APK", Some("flutterProject")),
        ("flutter.build.aab", "Build App Bundle", Some("flutterProject")),
        ("flutter.build.ios", "Build iOS", Some("flutterProject")),
        ("flutter.build.web", "Build Web", Some("flutterProject")),
        // macOS only (flutterBuild.ts:140,152's isMacHost).
        ("flutter.xcode.open", "Open iOS/macOS Module in Xcode", Some("flutterProject")),
        ("flutter.androidstudio.open", "Open Android Module in Android Studio", Some("flutterProject")),
        ("xcode.cleanBuildFolder", "Clean Build Folder", Some("projectOpen")),
        ("xcode.deleteDerivedData", "Delete DerivedData", Some("projectOpen")),
        ("xcode.regenerateProject", "Regenerate Xcode Project", Some("projectOpen")),
        ("php.composerInstall", "Composer Install", Some("projectOpen")),
    ] {
        register(cx, spec(id, title, when, None, ShellAction::PackageAction { id: id.into() }));
    }
    // The TS menu groups that carry the rows above (`go.modules`,
    // `swift.packages`, `cocoapods`, `xcode.clean`, goActions.ts:112,
    // swiftpmActions.ts:93, cocoapodsActions.ts:253, xcodeClean.ts:142)
    // and the `dart.pubspec` editor banner (pubspec.ts:170) are not
    // action ids: the port has no menu-group registry or editor-banner
    // surface for them, their ids land inert so preset references
    // resolve, the actions themselves run through their own ids above.
    for (id, title) in [
        ("go.modules", "Go Modules"),
        ("swift.packages", "Swift Packages"),
        ("cocoapods", "CocoaPods"),
        ("xcode.clean", "Xcode Clean"),
        ("dart.pubspec", "Dart Pubspec"),
    ] {
        register(cx, hidden_spec(id, title));
    }
    // plots (plots/index.ts:4-11): the Plots tool window over
    // IdeEvent::PlotAdded (ops/plots.rs backend; the pane consumes the
    // event, W11-E). Chains to the existing ActivatePlots arm.
    register(
        cx,
        ActionSpec {
            run: Some(Box::new(|_| push(ShellAction::ActivatePlots))),
            ..hidden_spec("toolwindow.plots", "Plots")
        },
    );

    // http.copyAsCurl / http.addPublicEnvironment / http.addPrivateEnvironment
    // (http-client/index.ts:245/:254/:263, when editorLangId == http):
    // the request-at-caret curl copy and the env-file openers need the
    // editor-side slice (a known SKIP) plus file-creation prompts the
    // shell's http pane has not grown.
    register(cx, hidden_spec_when("http.copyAsCurl", "Convert to cURL and Copy", "editorLangId == http"));
    register(
        cx,
        hidden_spec_when("http.addPublicEnvironment", "Add Environment to Public File", "editorLangId == http"),
    );
    register(
        cx,
        hidden_spec_when("http.addPrivateEnvironment", "Add Environment to Private File", "editorLangId == http"),
    );

    // graphql.showToolWindow (graphql/index.ts:50): chains to the
    // existing ActivateGraphQL arm (toolWindowService().show, always
    // shows).
    register(
        cx,
        ActionSpec {
            run: Some(Box::new(|_| push(ShellAction::ActivateGraphQL))),
            ..hidden_spec_when("graphql.showToolWindow", "GraphQL", "projectOpen")
        },
    );
    // graphql.addConfiguration / editConfiguration / introspect /
    // restartDiscovery (:59/:70/:82/:100): the config-file openers and
    // discovery refresh act on the graphql pane's own state
    // (graphql.rs discover/rerunIntrospection exist); a pane-method
    // drain arm is the follow-up this lane flags. The editor
    // contribution (graphql.toolbar) and the environment dialog host
    // (graphql.environment) have no shell surface.
    register(cx, hidden_spec_when("graphql.addConfiguration", "Add Schema Configuration", "projectOpen"));
    register(cx, hidden_spec_when("graphql.editConfiguration", "Open Configuration File", "projectOpen"));
    register(cx, hidden_spec_when("graphql.introspect", "Rerun Introspection Query", "editorLangId == graphql"));
    register(cx, hidden_spec_when("graphql.restartDiscovery", "Restart Schema Discovery", "projectOpen"));
}

fn install_view(cx: &App) {
    register(cx, spec("view.zoomIn", "Zoom In IDE", None, None, ShellAction::ZoomIn));
    register(cx, spec("view.zoomOut", "Zoom Out IDE", None, None, ShellAction::ZoomOut));
    register(cx, spec("view.resetZoom", "Reset IDE Zoom", None, None, ShellAction::ResetZoom));
}

/// The menubar-completion census: backend menu-spec rows (menu.rs `spec`)
/// the menubar installs through MenuAction -> execute_action, every one
/// of which needs a registry row or the pick error-toasts. TS
/// registrations are the source of truth per id (the site cited on each
/// row): rows with a shell behavior chain via spec + ShellAction (drain
/// arm in main.rs); rows whose TS surface the port lacks register hidden
/// and inert so their preset bindings resolve without a toast.
fn install_app_chrome(cx: &App) {
    // app.quit (appActions.ts:102 quitApp).
    register(cx, spec("app.quit", "Quit OpenIDEA", None, None, ShellAction::Quit));
    // help.showLog (appActions.ts:112 showLog).
    register(cx, spec("help.showLog", "Show Log in Finder", None, None, ShellAction::ShowLog));
    // help.keymapReference (appActions.ts:104 showKeymapReference).
    register(cx, spec("help.keymapReference", "Keymap Reference", None, None, ShellAction::OpenKeymapReference));
    // app.checkForUpdates (appActions.ts:80-92, updateActions).
    register(cx, spec("app.checkForUpdates", "Check for Updates…", None, None, ShellAction::CheckForUpdates));
    // file.invalidateCaches (InvalidateCaches.tsx:127 openInvalidateCaches).
    register(cx, spec("file.invalidateCaches", "Invalidate Caches…", None, None, ShellAction::OpenInvalidateCaches));
    // app.installCli / app.uninstallCli (cliCommand.ts:70/:81).
    register(cx, spec("app.installCli", "Install 'openidea' Command", None, None, ShellAction::InstallCli));
    register(cx, spec("app.uninstallCli", "Uninstall 'openidea' Command", None, None, ShellAction::UninstallCli));
    // view.toggleTheme (shellActions.ts:98 toggleTheme).
    register(cx, spec("view.toggleTheme", "Toggle Light/Dark Theme", None, None, ShellAction::ToggleTheme));
    // view.notifications (shellActions.ts:135): the Notifications tool
    // window's activation.
    register(cx, spec("view.notifications", "Notifications", None, None, ShellAction::ActivateNotifications));
    // ssh.configurations (ssh/index.ts:32 routes to file.settings' SSH
    // page): the port's settings window has no SSH page, the drain arm
    // opens the settings window itself as the honest fallback.
    register(cx, spec("ssh.configurations", "SSH Configurations…", None, None, ShellAction::OpenSshSettings));

    // Edit menu rows macOS hands to the native roles: TS registers them
    // hidden (appActions.ts:118-123) so a second binding can attach; the
    // AppKit selector owns the key, so inert hidden rows resolve.
    for (id, title) in [
        ("edit.undo", "Undo"),
        ("edit.redo", "Redo"),
        ("edit.cut", "Cut"),
        ("edit.copy", "Copy"),
        ("edit.paste", "Paste"),
        ("edit.selectAll", "Select All"),
    ] {
        register(cx, hidden_spec(id, title));
    }

    // code.* editor motions (core/actions.ts edit/text helpers): rows
    // the port's editor kit has no surface for, gated like the TS
    // registrations so their preset chords resolve without a toast.
    // :1149/:1108-1117/:1487/:1551-1552/:1472/:1240/:1244/:1584/:1141-1145.
    for (id, title, when) in [
        ("code.duplicateLine", "Duplicate Line or Selection", EDITOR_WHEN),
        ("code.moveLineUp", "Move Line Up", EDITOR_WHEN),
        ("code.moveLineDown", "Move Line Down", EDITOR_WHEN),
        ("code.moveStatementUp", "Move Statement Up", EDITOR_WHEN),
        ("code.moveStatementDown", "Move Statement Down", EDITOR_WHEN),
        ("code.moveElementLeft", "Move Element Left", EDITOR_WHEN),
        ("code.moveElementRight", "Move Element Right", EDITOR_WHEN),
        ("code.autoIndentLines", "Auto-Indent Lines", EDITOR_WHEN),
        ("code.extendSelection", "Extend Selection", EDITOR_WHEN),
        ("code.shrinkSelection", "Shrink Selection", EDITOR_WHEN),
        ("code.cyclicExpandWord", "Cyclic Expand Word", EDITOR_WHEN),
        ("code.cyclicExpandWordBackward", "Cyclic Expand Word Backward", EDITOR_WHEN),
    ] {
        register(cx, hidden_spec_when(id, title, when));
    }
    // navigate.customRegion (core/actions.ts:1472).
    register(cx, hidden_spec_when("navigate.customRegion", "Custom Folding…", EDITOR_WHEN));
    // Fold family (core/actions.ts text helper, :1238-1256 + FOLD_LEVELS
    // :1559-1566): foldToggle :1140, foldSelection :1584.
    register(cx, hidden_spec_when("code.foldToggle", "Toggle Fold", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.foldSelection", "Fold Selection / Remove Region", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.collapseDocComments", "Collapse Doc Comments", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.expandDocComments", "Expand Doc Comments", EDITOR_WHEN));
    for (id, title) in [
        ("code.expandToLevel1", "Expand to Level 1"),
        ("code.expandToLevel2", "Expand to Level 2"),
        ("code.expandToLevel3", "Expand to Level 3"),
        ("code.expandToLevel4", "Expand to Level 4"),
        ("code.expandToLevel5", "Expand to Level 5"),
        ("code.expandAllToLevel1", "Expand All to Level 1"),
        ("code.expandAllToLevel2", "Expand All to Level 2"),
        ("code.expandAllToLevel3", "Expand All to Level 3"),
        ("code.expandAllToLevel4", "Expand All to Level 4"),
        ("code.expandAllToLevel5", "Expand All to Level 5"),
    ] {
        register(cx, hidden_spec_when(id, title, EDITOR_WHEN));
    }
    // code.commentBlock (core/actions.ts:1063).
    register(
        cx,
        hidden_spec_when(
            "code.commentBlock",
            "Comment with Block Comment",
            "editorTextFocus || textEditorActive && popupOpen && !toolWindowFocus && !suspendEditorKeys && !embeddedEditorFocus || diffEditorFocus || embeddedEditorFocus",
        ),
    );
    // code.unwrap (core/actions.ts:1575).
    register(cx, hidden_spec_when("code.unwrap", "Unwrap/Remove", EDITOR_WHEN));
    // LSP rows (lsp/actions.ts editorAction, :358/:366/:368/:439/:493/:589/:597/:605).
    register(cx, hidden_spec_when("code.smartTypeCompletion", "Smart Type", EDITOR_WHEN));
    // hover.ts quickDefinition and its typeDefinition sibling.
    register(
        cx,
        hidden_spec_when_action(
            "code.quickDefinition",
            "Quick Definition",
            EDITOR_WHEN,
            ShellAction::RequestQuickDefinition(GotoKind::Definition),
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "code.quickTypeDefinition",
            "Quick Type Definition",
            EDITOR_WHEN,
            ShellAction::RequestQuickDefinition(GotoKind::TypeDefinition),
        ),
    );
    register(cx, hidden_spec_when("code.showErrorDescription", "Error Description", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.expressionTypeInfo", "Expression Type Info", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.implementMethods", "Implement Methods…", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.overrideMethods", "Override Methods…", EDITOR_WHEN));
    // code.cleanup / code.rearrange (analysis/index.ts:80, lsp/actions.ts:439).
    // cleanup opens the Code Cleanup dialog now (dialogs.rs); rearrange
    // stays inert (lsp/actions.ts:439 needs the editor's rearrange op).
    register(cx, hidden_chain("code.cleanup", "Code Cleanup…", "projectOpen", ShellAction::OpenCodeCleanupDialog));
    register(cx, hidden_spec_when("code.rearrange", "Rearrange Code", EDITOR_WHEN));

    // navigate.* (core/actions.ts:1800/:1807, search/index.ts:642/:649,
    // navigation/index.ts:317-318, lsp/actions.ts:487/:489).
    register(cx, hidden_spec_when("navigate.lastEditLocation", "Last Edit Location", "projectOpen"));
    register(cx, hidden_spec_when("navigate.nextEditLocation", "Next Edit Location", "projectOpen"));
    register(cx, hidden_spec_when("navigate.nextBookmark", "Next Bookmark", "projectOpen"));
    register(cx, hidden_spec_when("navigate.prevBookmark", "Previous Bookmark", "projectOpen"));
    register(cx, hidden_spec_when("navigate.nextMethod", "Next Method", EDITOR_WHEN));
    register(cx, hidden_spec_when("navigate.previousMethod", "Previous Method", EDITOR_WHEN));
    register(cx, hidden_spec_when("navigate.nextError", "Next Highlighted Error", EDITOR_WHEN));
    register(cx, hidden_spec_when("navigate.prevError", "Previous Highlighted Error", EDITOR_WHEN));

    // file.* rows (windows.ts:686/:698/:709, project-tree/actions.ts:349,
    // projectActions.ts:232/:239/:246/:253/:260, settings/actions.ts:46,
    // settingsSync.ts, core/actions.ts:1617/:1679, lineSeparators
    // :569-573).
    register(cx, hidden_spec_when("file.openInNewWindow", "Open in New Window…", ""));
    register(cx, hidden_spec_when("file.openFile", "Open File…", ""));
    register(cx, hidden_spec_when("file.newUntitled", "New File", ""));
    register(cx, hidden_spec_when("file.new", "New…", "projectOpen"));
    register(cx, hidden_spec("file.exportSettings", "Export Settings…"));
    register(cx, hidden_spec("file.importSettings", "Import Settings…"));
    register(cx, hidden_spec("file.importJetBrainsSettings", "Import Settings from JetBrains IDE…"));
    register(cx, hidden_spec("file.importJetBrainsRecentProjects", "Import Recent Projects from JetBrains IDE…"));
    register(cx, hidden_spec("file.syncSettings", "Sync Settings Now"));
    register(cx, hidden_spec_when("file.renameProject", "Rename Project…", "projectOpen"));
    // file.reloadAllFromDisk (core/actions.ts:1617): the sweep needs the
    // host file-watch diff the port does not own.
    register(cx, hidden_spec_when("file.reloadAllFromDisk", "Reload All from Disk", "projectOpen"));
    register(cx, hidden_spec_when("file.toggleReadOnly", "Toggle Read-only Attribute", "textEditorActive"));
    register(cx, hidden_spec_when("file.togglePowerSave", "Power Save Mode", "projectOpen"));
    register(cx, hidden_spec("file.newProjectsSettings", "Settings for New Projects…"));
    for (id, title) in [
        ("file.lineSeparators.crLf", "CRLF - Windows (\\r\\n)"),
        ("file.lineSeparators.lf", "LF - Unix and macOS (\\n)"),
        ("file.lineSeparators.cr", "CR - Classic Mac OS (\\r)"),
    ] {
        register(cx, hidden_spec_when(id, title, EDITOR_WHEN));
    }

    // analyze.* (analysis/index.ts:61/:105) + find.structural pair
    // (:113/:122): inspectCode, locateDuplicates, cleanup and the
    // structural pair open the analysis dialogs (dialogs.rs, the TS
    // show*Dialog flow); inspectFile stays pane-direct (index.ts:78
    // runs runInspection without a dialog).
    // analysis.python-inheritance editor contribution (:29, the
    // navInheritance gutter marker over Python classes) remains a
    // declared gap: the editor-side marker machinery has no port surface.
    register(cx, hidden_chain("analyze.inspectCode", "Inspect Code…", "projectOpen", ShellAction::AnalyzeInspectCode));
    register(
        cx,
        hidden_chain(
            "analyze.locateDuplicates",
            "Locate Duplicates…",
            "projectOpen",
            ShellAction::AnalyzeLocateDuplicates,
        ),
    );
    register(
        cx,
        hidden_chain("find.structural", "Search Structurally…", "projectOpen", ShellAction::OpenStructuralSearch),
    );
    register(
        cx,
        hidden_chain(
            "find.replaceStructural",
            "Replace Structurally…",
            "projectOpen",
            ShellAction::OpenStructuralReplace,
        ),
    );

    // macro.* (macros/index.ts:171-219): the recorder lives in macros.rs;
    // the run handlers queue the shell's arms (prompt/notification
    // surfaces at the drain).
    register(
        cx,
        hidden_spec_when_action(
            "macro.startRecording",
            "Start Macro Recording",
            "!macroRecording",
            ShellAction::MacroStartRecording,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "macro.stopRecording",
            "Stop Macro Recording",
            "macroRecording",
            ShellAction::MacroStopRecording,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "macro.playBack",
            "Play Back Last Macro",
            "!macroRecording && macroLastAvailable",
            ShellAction::MacroPlayLast,
        ),
    );
    register(
        cx,
        hidden_spec_when_action(
            "macro.playSaved",
            "Play Saved Macros…",
            "!macroRecording && macrosSaved",
            ShellAction::MacroPlaySaved,
        ),
    );
    register(
        cx,
        hidden_spec_when_action("macro.edit", "Edit Macros…", "!macroRecording && macrosSaved", ShellAction::MacroEdit),
    );

    // view.* appearance toggles (appearanceRuntime.ts:217-224/:271-273)
    // and quickSwitchScheme (shellActions.ts:106); zenMode is a declared
    // non-goal, the row stays inert.
    register(cx, hidden_spec("view.toggleCompactMode", "Compact Mode"));
    register(cx, hidden_spec("view.toggleToolbar", "Toolbar"));
    register(cx, hidden_spec("view.toggleToolWindowBars", "Tool Window Bars"));
    register(cx, hidden_spec("view.toggleStatusBar", "Status Bar"));
    register(cx, hidden_spec("view.togglePresentationAssistant", "Presentation Assistant"));
    register(cx, hidden_spec("view.toggleZenMode", "Enter Zen Mode"));
    register(cx, hidden_spec("view.navigationBarTop", "Top"));
    register(cx, hidden_spec("view.navigationBarStatusBar", "Status Bar"));
    register(cx, hidden_spec("view.navigationBarHidden", "Don't Show"));
    register(cx, hidden_spec("view.quickSwitchScheme", "Quick Switch Scheme…"));
    // toolbar.customize (shellActions.ts:113): no customizable toolbar
    // surface in the port.
    register(cx, hidden_spec("toolbar.customize", "Customize Main Toolbar…"));

    // window.* (windows.ts:708/:584/:593): one OS window in the port.
    register(cx, hidden_spec("window.new", "New Window"));
    register(cx, hidden_spec_when("window.mergeAllWindows", "Merge All Project Windows", "projectOpen"));
    register(cx, hidden_spec_when("window.detachTab", "Move Tab to New Window", "windowGrouped"));
    // window.setTabColor / selectTab / closeTab / closeOtherTabs /
    // closeTabsToLeft / closeTabsToRight / reorderTabs (app/windows.ts:523-589,
    // strip UI workbench/WindowGroupTabs.tsx): all ride the window-group
    // model, which lives in the Tauri app's window_groups.rs, unreachable
    // from the shell binary (no crate edge either way; the shell's windows
    // are ide_gpui::platform::window::WindowRegistry labels, so
    // windowGrouped never publishes, the :8508 note). The ids resolve so
    // preset bindings and the parity audit pass; the rows stay inert.
    register(cx, hidden_spec_when("window.setTabColor", "Change Project Color…", "windowGrouped"));
    register(cx, hidden_spec_when("window.selectTab", "Select Project Tab", "windowGrouped"));
    register(cx, hidden_spec_when("window.closeTab", "Close Project Tab", "windowGrouped"));
    register(cx, hidden_spec_when("window.closeOtherTabs", "Close Other Project Tabs", "windowGrouped"));
    register(cx, hidden_spec_when("window.closeTabsToLeft", "Close Project Tabs to the Left", "windowGrouped"));
    register(cx, hidden_spec_when("window.closeTabsToRight", "Close Project Tabs to the Right", "windowGrouped"));
    register(cx, hidden_spec_when("window.reorderTabs", "Reorder Project Tabs", "windowGrouped"));
    // workspace.open (windows.ts:485): the OS folder picker opening the
    // picked folder as a project.
    register(cx, spec("workspace.open", "Open Workspace…", None, None, ShellAction::OpenProject));
    // project.attach (windows.ts:428-437): the OS folder picker, then
    // the attach flow (a trusted folder added to the workspace without
    // replacing the project). TS's row is visible; the port's picker
    // prompt has no default-path option (windows.ts:435's defaultPath
    // from general.defaultProjectDirectory is a gap, the file.openProject
    // picker's note covers it).
    register(
        cx,
        ActionSpec {
            id: "project.attach".into(),
            title: "Attach Project…".into(),
            category: Some("File".into()),
            when: Some("projectLocal && !projectOpenAsk".into()),
            keymap: true,
            run: Some(Box::new(|_| push(ShellAction::AttachFolder { path: String::new() }))),
            ..Default::default()
        },
    );
    // project.attachFolder (windows.ts:441): hidden arg action, the picked
    // folder's attach route. Registered inert like vcs.pullRemoteBranch
    // (no arg plumbing); the row chains the picker fallback in the drain.
    register(
        cx,
        ActionSpec {
            id: "project.attachFolder".into(),
            title: "Attach Project…".into(),
            category: Some("File".into()),
            hidden: true,
            when: Some("projectLocal".into()),
            run: Some(Box::new(|_| push(ShellAction::AttachFolder { path: String::new() }))),
            ..Default::default()
        },
    );

    // layout.* (toolwindows/actions.ts:72/:103/:115/:126): the layout
    // store has no shell surface; inert rows so the Window menu rows do
    // not toast.
    register(cx, hidden_spec_when("layout.save", "Save Current Layout as…", "projectOpen"));
    register(cx, hidden_spec_when("layout.restoreCurrent", "Restore Current Layout", "projectOpen"));
    register(cx, hidden_spec_when("layout.saveCurrent", "Save Changes in Current Layout", "projectOpen"));
    register(cx, hidden_spec_when("layout.restoreDefault", "Restore Default Layout", "projectOpen"));

    // toolwindow.* (toolwindows/actions.ts:237-278): rows the port's
    // single-slot docks do not serve; gates verbatim.
    register(cx, hidden_spec_when("toolwindow.jumpToLast", "Jump to Last Tool Window", "projectOpen"));
    register(cx, hidden_spec_when("toolwindow.hideSide", "Hide Side Tool Windows", "projectOpen && !popupOpen"));
    register(cx, hidden_spec_when("toolwindow.closeContent", "Close Tool Window Tab", "toolWindowFocus && !popupOpen"));
    register(cx, hidden_spec_when("toolwindow.focusEditor", "Focus Editor", "toolWindowFocus && !popupOpen"));
    register(cx, hidden_spec_gated("toolwindow.resizeLeft", "Stretch to Left", "toolWindowFocus", "!popupOpen"));
    register(cx, hidden_spec_gated("toolwindow.resizeRight", "Stretch to Right", "toolWindowFocus", "!popupOpen"));
    register(cx, hidden_spec_gated("toolwindow.resizeUp", "Stretch to Top", "toolWindowFocus", "!popupOpen"));
    register(cx, hidden_spec_gated("toolwindow.resizeDown", "Stretch to Bottom", "toolWindowFocus", "!popupOpen"));

    // remote-dev rows (remote-dev/index.ts:145/:161/:190/:201): the
    // in-process backend has no remote surface; remote.* gate on keys
    // the port never publishes, so they read false.
    register(cx, hidden_spec_when("remote.disconnect", "Disconnect from Remote Host", "projectRemote"));
    register(
        cx,
        hidden_spec_when("remote.stopBackend", "Stop Remote Backend", "projectRemote && !remoteConnectionLost"),
    );
    register(
        cx,
        hidden_spec_when("remote.reopenInContainer", "Reopen in Container", "projectLocal && !projectOpenAsk"),
    );
    register(cx, hidden_spec_when("remote.reloadEnvironment", "Reload Environment", "projectOpen"));

    // ssh.startSession (ssh/index.ts:22): the port host has no
    // sshOpenTerminal op (TS session.ts:66 calls sshOpenTerminal(id,
    // cwd, cols, rows, attempt); inventing it needs sshd plumbing
    // decisions), so the row stays inert.
    register(cx, hidden_spec_when("ssh.startSession", "Start SSH Session…", "projectOpen"));

    // deployment.* (deployment/actions.tsx): the transfer ops run on the
    // host (ide_host::ops::deploy); the shell drains the variants in
    // main.rs (coverage check, transfer, sync dialog, settings). The
    // menubar also carries the raw deployment.browseRemoteHost id, whose
    // drain (run_build_tool_action) opens the Remote Host tool window.
    // The hidden Remote-Host-only rows (uploadLocalInto, uploadFiles,
    // uploadFolder, downloadRemoteInto, syncWithLocal) take arg payloads
    // from RemoteHostView's menu; the shell surfaces them through the
    // pane's RemoteHostEvent drain instead, so the ids below register
    // inert — no arg-caller surface exists in the port.
    for (id, title, action) in [
        (
            "deployment.browseRemoteHost",
            "Browse Remote Host",
            ShellAction::BuildToolAction { id: "deployment.browseRemoteHost".into() },
        ),
        ("deployment.uploadToDefault", "Upload to Default Server", ShellAction::DeploymentUploadToDefault),
        ("deployment.uploadTo", "Upload to…", ShellAction::DeploymentUploadTo),
        ("deployment.downloadFromDefault", "Download from Default Server", ShellAction::DeploymentDownloadFromDefault),
        ("deployment.downloadFrom", "Download from…", ShellAction::DeploymentDownloadFrom),
        ("deployment.syncWith", "Sync with Deployed…", ShellAction::DeploymentSyncWith),
        ("deployment.syncWithDefault", "Sync with Deployed to Default Server", ShellAction::DeploymentSyncWithDefault),
        ("deployment.compareWithDefault", "Compare with Deployed Version", ShellAction::DeploymentCompareWithDefault),
        ("deployment.compareWith", "Compare with Deployed Version on…", ShellAction::DeploymentCompareWith),
        ("deployment.deleteFromServer", "Delete from Server", ShellAction::DeploymentDeleteFromServer),
        ("deployment.toggleAutoUpload", "Automatic Upload", ShellAction::DeploymentToggleAutoUpload),
        ("deployment.openInBrowser", "Open in Browser", ShellAction::DeploymentOpenInBrowser),
        ("deployment.configure", "Configuration…", ShellAction::DeploymentConfigure),
    ] {
        register(cx, hidden_spec_gated_action(id, title, "projectOpen", "projectOpen", action));
    }
    // The hidden Remote-Host-rows (actions.tsx:527-567, 594-601) carry
    // {server, path(s), target} args only RemoteHostView's menu supplies;
    // the shell's pane emits RemoteHostEvent for each instead (drained in
    // main.rs), so the ids register inert — the port has no arg-caller
    // surface for them.
    register(cx, hidden_spec("deployment.uploadLocalInto", "Upload Local Files Into Remote Folder"));
    register(cx, hidden_spec("deployment.uploadFiles", "Upload Files…"));
    register(cx, hidden_spec("deployment.syncWithLocal", "Sync with Local…"));
    register(cx, hidden_spec("deployment.uploadFolder", "Upload Folder…"));
    register(cx, hidden_spec("deployment.downloadRemoteInto", "Download Remote Files Into Folder"));

    // github.* (github/index.ts:147-177): the port's GitHub surface is
    // the Pull Requests pane; no gist/share/actions surfaces.
    register(cx, hidden_spec("github.openInBrowser", "Open on GitHub"));
    register(cx, hidden_spec("github.createGist", "Create Gist…"));
    register(cx, hidden_spec("github.shareProject", "Share Project on GitHub"));
    register(cx, hidden_spec("github.actions.show", "GitHub Actions"));

    // http.newRequest / http.showToolWindow (http-client/index.ts:300/:333):
    // no HTTP client surface in the port.
    register(cx, hidden_spec_when("http.newRequest", "New HTTP Request", "projectOpen"));
    register(cx, hidden_spec_when("http.showToolWindow", "HTTP Client", "projectOpen"));

    // profiler.openSnapshot (profiler/index.ts:77): no profiler surface.
    register(cx, hidden_spec_when("profiler.openSnapshot", "Open Snapshot…", "projectOpen"));
    // coverage.hide / coverage.show (coverage/index.ts:77/:86): the
    // pane's visible flag; the TS context keys (coverageVisible,
    // coverageSuites) never publish in the port, so the rows keep their
    // verbatim clauses and run ungated through the pane's state.
    register(cx, spec("coverage.hide", "Hide Coverage", Some("projectOpen"), None, ShellAction::CoverageHide));
    register(cx, spec("coverage.show", "Show Coverage", Some("projectOpen"), None, ShellAction::CoverageShow));

    // templates.saveFileAsTemplate (templates/index.ts:238): no template
    // engine (declared non-goal).
    register(
        cx,
        hidden_spec_when(
            "templates.saveFileAsTemplate",
            "Save File as Template…",
            "textEditorActive && (editorFocus || !toolWindowFocus)",
        ),
    );

    // diff.compareWithClipboard (compare.tsx): the tab menu already owns
    // the per-file route; the palette row chains the same arm.
    register(
        cx,
        spec(
            "diff.compareWithClipboard",
            "Compare with Clipboard",
            Some("projectOpen"),
            None,
            ShellAction::DiffAction(crate::diff::actions::DiffAction::CompareWithClipboard),
        ),
    );

    // localHistory.* (localHistoryActions.ts:35/:44) and vcs pair
    // (actions.tsx:990/:1136): the Local History pane's own rows.
    register(cx, hidden_spec_when("localHistory.putLabel", "Local History: Put Label…", "projectOpen"));
    register(cx, hidden_spec_when("localHistory.recentChanges", "Recent Changes", "projectOpen"));
    register(cx, hidden_spec_when("vcs.compareWithBranch", "Compare with Branch or Revision…", "vcsAvailable"));
    register(cx, hidden_spec_when("vcs.localHistory", "Show Local History", "projectOpen"));
}

/// W11-H (census-w11-hatchling.md lane H, rows 128-147): the language
/// and editor-support action ids the TS registers from features with no
/// shell surface yet. Every row follows the f1_registry rule: `when`
/// verbatim from the TS registration, hidden and inert when the shell
/// lacks the surface, `// GAP:` naming the missing seam. Rows flagged
/// DRAIN-ARM need a main.rs arm the lane may not add (exhaustive match,
/// no catch-all); the coordinator decides the follow-up.
fn install_lane_h(cx: &App) {
    // todo.* (todo/index.ts:31-41): the paint itself is wired
    // (editor/todo_highlight.rs, applied on open and every edit batch);
    // the two Tools rows act on the Todo tool window's scan state, which
    // lives in the tool-window entity the drain would have to reach.
    // GAP: todo.refresh / todo.showCurrentFile need a drain arm to the
    // todo tool window entity (scanProject / filter to the active file).
    register(cx, hidden_spec_when("todo.refresh", "Refresh TODO Items", "projectOpen"));
    register(cx, hidden_spec_when("todo.showCurrentFile", "Show TODO Items in Current File", "projectOpen"));
    // libraries.reload (libraries/index.ts:369, hidden): the tree's
    // external-libraries section refresh; tree/mod.rs owns the section,
    // but the reload reaches the tree entity.
    // GAP: needs a drain arm to the project tree entity's refresh.
    register(cx, hidden_spec("libraries.reload", "Reload External Libraries"));
    // django.runManageTask (django/index.ts:29): the Run Anything
    // prefill plus the manage.py locate probe (find_files_named +
    // pickManage, platform/django.ts); the "No manage.py in this
    // project" notice, else Run Anything opens on "manage.py ".
    register(
        cx,
        spec(
            "django.runManageTask",
            "Run manage.py Task…",
            Some("projectOpen"),
            None,
            ShellAction::DjangoRunManageTask,
        ),
    );
    // codeInsight.eslint (code-insight/index.ts:89): the editor popup's
    // Fix ESLint / Stylelint Problems pair, gated on the linter's
    // server coverage state the port does not track (linters live
    // behind the host's diagnostics, no server-name registry).
    // GAP: menu group needs the editor popup's contribution seam plus
    // a linterCovers lookup; the fix itself needs the server op routed
    // through a drain arm.
    register(cx, hidden_spec_when("code.fixEslintProblems", "Fix ESLint Problems", EDITOR_WHEN));
    register(cx, hidden_spec_when("code.fixStylelintProblems", "Fix Stylelint Problems", EDITOR_WHEN));
    // Editor contributions with no action id at all (registered for the
    // census, not the registry): cucumber.createStepDefinition quick-fix
    // and undefinedSteps check, django.urlNames / django.lookups
    // completions, jinja.templateNames, jni.navigation gutter,
    // pytest-fixtures completion and nav, thymeleaf.unresolved, and the
    // django.stubs editor banner. These need the editor's
    // contribution/intention seams (code actions, completion extras,
    // banner registry), which are single-mechanism gaps the coordinator
    // tracks (census-w11-hatchling.md:179), not per-row ports.
}

/// The F1 census: 94 intellij-macos-bound ids that TS registers in src/
/// but the shell registry lacked, so their preset keystrokes resolved to
/// nothing (UXB's keymap-unregistered finding). Source of truth per id is
/// the TS registration site cited on the row: `when`/`keyWhen` verbatim
/// (helper-built registrations expand their helper's template). Rows with
/// a shell behavior chain via spec + ShellAction (drain arm in main.rs);
/// the rest register hidden and inert, the notice names the surface the
/// shell lacks. Unpublished context keys evaluate false
/// (WhenExpr::evaluate), so a gate the port never publishes reads false
/// and the binding passes through instead of swallowing the key.
fn install_f1_registry(cx: &App) {
    // agents.sendToAgent (agents/index.ts:515): the @-reference pickup; no
    // agent-message surface exists in the shell to reference into.
    register(cx, hidden_spec_when("agents.sendToAgent", "Send to Agent", "projectOpen"));
    // agents.copyAgentReference (agents/index.ts, controller.ts:1061-1066):
    // the selection's path+lines reference for an agent; the same
    // missing agent-message surface, the editor menu's row runs it.
    register(cx, hidden_spec_when("agents.copyAgentReference", "Copy Agent Reference", "projectOpen"));
    // agents.taskSwitcher (taskActions.ts:379): the task-switcher overlay;
    // the port has no overlay chooser (only one agent task context).
    register(cx, hidden_spec("agents.taskSwitcher", "Task Switcher"));
    // analyze.inspectFile (analysis/index.ts:71): the current file's
    // inspection run.
    register(
        cx,
        hidden_chain(
            "analyze.inspectFile",
            "Inspect Current File",
            "projectOpen && textEditorActive",
            ShellAction::AnalyzeInspectFile,
        ),
    );
    // analyze.stackTrace (stackTrace.tsx:214): open the Analyze Stack
    // Trace dialog over the workbench; OK adds the trace as a run-pane
    // tab next to the sessions.
    register(
        cx,
        spec(
            "analyze.stackTrace",
            "Analyze Stack Trace or Thread Dump…",
            Some("projectOpen"),
            None,
            ShellAction::AnalyzeStackTrace,
        ),
    );
    // build.* (build/index.ts:81/:101/:115/:130/:143, WHEN :33): the Build
    // pane's runs, gated on the store's running key.
    for (id, title, action) in [
        ("build.buildProject", "Build Project", ShellAction::BuildProject),
        ("build.buildModule", "Build Module", ShellAction::BuildModule),
        ("build.compileFile", "Recompile", ShellAction::CompileFile),
        ("build.rebuildProject", "Rebuild Project", ShellAction::RebuildProject),
        ("build.buildArtifacts", "Build Artifacts", ShellAction::BuildArtifacts),
    ] {
        register(cx, hidden_chain(id, title, "projectOpen && !build.running", action));
    }
    // build.dotnet* (build/index.ts:160/:172/:184) and build.stop (:204):
    // the .NET task variants are deferred in the pane (build_window's
    // declared gap), and stop is the pane's own toolbar button; the ids
    // resolve so callers do not toast.
    register(cx, hidden_spec_when("build.dotnetFormat", "Run dotnet format", "projectOpen && !build.running"));
    register(cx, hidden_spec_when("build.dotnetPublish", "Run dotnet publish", "projectOpen && !build.running"));
    register(
        cx,
        hidden_spec_when("build.dotnetCommand", "Run dotnet build, clean or restore", "projectOpen && !build.running"),
    );
    register(cx, hidden_spec_when("build.stop", "Stop Build", "build.running"));
    // code.insertLiveTemplate / surroundWith / surroundWithLiveTemplate
    // (templates/index.ts:190/:201/:214, EDITOR_WHEN :36): the live-template
    // engine has no shell surface (no template registry).
    for (id, title) in [
        ("code.insertLiveTemplate", "Insert Live Template…"),
        ("code.surroundWith", "Surround With…"),
        ("code.surroundWithLiveTemplate", "Surround with Live Template…"),
    ] {
        register(
            cx,
            hidden_spec_when(id, title, "textEditorActive && !editorReadOnly && (editorFocus || !toolWindowFocus)"),
        );
    }
    // code.cycleCase (core/actions.ts:1535 via edit, diffText :909-913).
    register(
        cx,
        hidden_spec_when(
            "code.cycleCase",
            "Cycle Identifier Case",
            "editorTextFocus || textEditorActive && popupOpen && !toolWindowFocus && !suspendEditorKeys && !embeddedEditorFocus || diffEditorFocus || embeddedEditorFocus",
        ),
    );
    // code.optimizeImports (lsp/actions.ts:443 via editorAction :274-282,
    // EDITOR_WHEN lsp/actions.ts:51): the organize-imports LSP call.
    register(cx, hidden_spec_when("code.optimizeImports", "Optimize Imports", EDITOR_WHEN));
    // code.deleteLine (core/actions.ts:1066 via edit).
    register(
        cx,
        hidden_spec_when(
            "code.deleteLine",
            "Delete Line",
            "editorTextFocus || textEditorActive && popupOpen && !toolWindowFocus && !suspendEditorKeys && !embeddedEditorFocus || diffEditorFocus || embeddedEditorFocus",
        ),
    );
    // code.saveAsLiveTemplate (templates/index.ts:227).
    register(
        cx,
        hidden_spec_when(
            "code.saveAsLiveTemplate",
            "Save as Live Template…",
            "textEditorActive && editorHasSelection && (editorFocus || !toolWindowFocus)",
        ),
    );
    // code.reformat (lsp/actions.ts:382 via editorAction).
    register(cx, hidden_spec_when("code.reformat", "Reformat Code", EDITOR_WHEN));
    // code.copyAsPlainText / copyAsRichText / pasteAsPlainText (core/actions.ts
    // :1248/:1253/:1258): the clipboard/doc variants. Rich text rides the
    // kit's Copy (HTML clipboard payloads), plain strips to text.
    register(
        cx,
        spec(
            "code.copyAsPlainText",
            "Copy as Plain Text",
            Some(EDITOR_WHEN),
            None,
            ShellAction::CopySelectionAsPlainText,
        ),
    );
    register(
        cx,
        spec("code.copyAsRichText", "Copy as Rich Text", Some(EDITOR_WHEN), None, ShellAction::CopySelectionAsRichText),
    );
    register(
        cx,
        spec(
            "code.pasteAsPlainText",
            "Paste as Plain Text",
            Some(EDITOR_WHEN),
            None,
            ShellAction::PasteFromClipboardPlainText,
        ),
    );
    // code.commentLine (core/actions.ts:1062 via edit): Meta+/ re-enters
    // the kit through the gate, as the other text motions do.
    register(
        cx,
        hidden_spec_when(
            "code.commentLine",
            "Comment with Line Comment",
            "editorTextFocus || textEditorActive && popupOpen && !toolWindowFocus && !suspendEditorKeys && !embeddedEditorFocus || diffEditorFocus || embeddedEditorFocus",
        ),
    );
    // coverage.manageReports (coverage/index.ts:67): the coverage report
    // manager overlay; no coverage surface exists in the shell.
    register(cx, hidden_spec_when("coverage.manageReports", "Manage Coverage Reports…", "projectOpen"));
    // file.projectStructure (settings/index.ts:100): the Project
    // Structure dialog, the settings window's Project Structure page
    // (same overlay host as settings.projectStructure below).
    register(
        cx,
        spec(
            "file.projectStructure",
            "Project Structure…",
            Some("projectOpen"),
            None,
            ShellAction::OpenProjectStructure,
        ),
    );
    // file.saveAs (project-tree/actions.ts:505): Save All with a path pick;
    // the port has no save-as dialog, the drain chains the save sweep
    // (the same honesty as SaveActiveDoc's arm).
    register(cx, spec("file.saveAs", "Save As…", Some("textEditorActive"), None, ShellAction::SaveActiveDocAs));
    // file.reloadFromDisk (core/actions.ts:1598): the revert-from-disk
    // flow needs the host file-watch diff the port does not own.
    register(cx, hidden_spec_when("file.reloadFromDisk", "Reload from Disk", "projectOpen"));
    // find.rerun (search/index.ts:472): the Find pane's rerun button.
    register(
        cx,
        spec(
            "find.rerun",
            "Rerun Search",
            Some("projectOpen && activeToolWindow == 'find'"),
            None,
            ShellAction::RerunSearchPane(RerunPane::Find),
        ),
    );
    // find.popup.* (search/index.ts:512-523): keys of the Find in Files
    // popup; findPopupOpen never publishes in the port (no find popup),
    // so the gates read false and the chords pass through.
    for (id, title) in [
        ("find.popup.nextResult", "Next Result"),
        ("find.popup.previousResult", "Previous Result"),
        ("find.popup.openResult", "Open Result"),
        ("find.popup.recentSearches", "Recent Searches"),
    ] {
        register(cx, hidden_spec_when(id, title, "findPopupOpen"));
    }
    // find.recentUsages (code-insight/index.ts:154): the recent-usage
    // searches popup; the port's usages pane keeps no history.
    register(cx, hidden_spec_when("find.recentUsages", "Recent Find Usages", "projectOpen"));
    // find.replaceInPath (search/index.ts:500): the Replace in Files
    // popup; the port's find strip owns replace-in-file only.
    register(cx, hidden_spec_when("find.replaceInPath", "Replace in Files…", "projectOpen"));
    // github.pullRequest.toggleViewed (github/index.ts:337, CONNECTED
    // :36, handlerContextKey toolwindow/handlers.ts:30).
    register(
        cx,
        hidden_spec_when(
            "github.pullRequest.toggleViewed",
            "Toggle viewed/not viewed state",
            "projectOpen && githubConnected && (github.toggleViewed || githubReviewDiff)",
        ),
    );
    // github.pullRequest.timeline.refresh (github/index.ts:274).
    register(
        cx,
        hidden_spec_gated(
            "github.pullRequest.timeline.refresh",
            "Refresh Timeline",
            "projectOpen && githubConnected && githubTimelineActive",
            "editorAreaFocus",
        ),
    );
    // github.refresh (github/index.ts:221): the Pull Requests pane's
    // reload, the same route the pane's own activation runs.
    register(
        cx,
        spec(
            "github.refresh",
            "Refresh Pull Requests List",
            Some("projectOpen"),
            Some("activeToolWindow == 'pullRequests' && githubPrTab == 'list'"),
            ShellAction::RerunSearchPane(RerunPane::Github),
        ),
    );
    // github.pullRequest.refresh (github/index.ts:265).
    register(
        cx,
        hidden_spec_gated(
            "github.pullRequest.refresh",
            "Refresh Pull Request",
            "projectOpen && githubConnected",
            "activeToolWindow == 'pullRequests' && githubPrTab == 'pr'",
        ),
    );
    // github.issue.refresh (github/index.ts:107).
    register(
        cx,
        hidden_spec_gated(
            "github.issue.refresh",
            "Refresh Issues List",
            "projectOpen",
            "activeToolWindow == 'githubIssues'",
        ),
    );
    // graphql.runQuery (graphql/index.ts:110): the GraphQL client.
    register(cx, hidden_spec_when("graphql.runQuery", "Execute GraphQL", "editorTextFocus && editorLangId == graphql"));
    // http.runAll / http.runRequest (http-client/index.ts:272/:237): the
    // HTTP client's request runner.
    register(cx, hidden_spec_when("http.runAll", "Run All HTTP Requests in File", "editorLangId == http"));
    register(
        cx,
        hidden_spec_when("http.runRequest", "Run HTTP Request at Caret", "editorTextFocus && editorLangId == http"),
    );
    // image.* (viewers/index.ts:54-62 image helper): the ImagePane exists
    // (viewers/image.rs) but the imageViewerActive / imageViewerFocus
    // context keys are not published yet (no viewer tab routing), so the
    // chords pass through; zoom rows stay inert until the shell mounts
    // the pane and publishes the keys. toggleChessboard is process-wide
    // state (ImageViewer.tsx's store) and runs for real. copyImage
    // (index.ts:63, ImageViewer.tsx:177 writeClipboardPng) and
    // showColorPicker (index.ts:67-73, ImageViewer.tsx:188's pixel
    // sample and picker popup) ride the same gate: the clipboard path
    // (ClipboardItem::new_image, the plots_pane copy pattern) and the
    // color picker popup (overlays/color_picker, the editor swatch
    // reuse) exist in the port, they only need the mounted pane to
    // target.
    for (id, title) in [
        ("image.zoomIn", "Zoom In"),
        ("image.zoomOut", "Zoom Out"),
        ("image.actualSize", "Actual Size"),
        ("image.fitToWindow", "Fit Zoom to Window"),
        ("image.copyImage", "Copy Image"),
        ("image.showColorPicker", "Show Color Picker"),
    ] {
        register(cx, hidden_spec_gated(id, title, "imageViewerActive", "imageViewerFocus"));
    }
    register(
        cx,
        ActionSpec {
            id: "image.toggleChessboard".into(),
            title: "Show Chessboard".into(),
            when: Some("imageViewerActive".into()),
            key_when: Some("imageViewerFocus".into()),
            hidden: true,
            keywords: vec!["transparency".into(), "background".into()],
            toggled: Some(Box::new(|| crate::viewers::image::CHESSBOARD.load(std::sync::atomic::Ordering::Relaxed))),
            run: Some(Box::new(|_| {
                crate::viewers::image::toggle_chessboard();
            })),
            ..Default::default()
        },
    );
    // markdown.editorOnly / editorAndPreview / previewOnly (viewers/index.ts:101-107
    // mode helper): the markdown preview split, viewers/markdown.rs. The
    // pane mounts per markdown tab; the mode setter flips the layout
    // (layoutModes.ts set: byTab + the last-chosen fallback).
    register(
        cx,
        spec("markdown.editorOnly", "Editor Only", Some("textEditorActive"), None, ShellAction::MarkdownEditorOnly),
    );
    register(
        cx,
        spec(
            "markdown.editorAndPreview",
            "Editor and Preview",
            Some("textEditorActive"),
            None,
            ShellAction::MarkdownEditorAndPreview,
        ),
    );
    register(
        cx,
        spec("markdown.previewOnly", "Preview Only", Some("textEditorActive"), None, ShellAction::MarkdownPreviewOnly),
    );
    // markdown.extractEmbeddedImages (extractImages.ts:11, menu group
    // viewers/index.ts:212-218): base64-embedded image extraction with
    // a confirm dialog; canExtractImages gates it to real editable
    // files (the TS's isTauri/virtual/readOnly checks).
    register(
        cx,
        hidden_spec_gated_action(
            "markdown.extractEmbeddedImages",
            "Extract Embedded Images…",
            "textEditorActive && !editorReadOnly",
            "textEditorActive && !editorReadOnly",
            ShellAction::MarkdownExtractEmbeddedImages,
        ),
    );
    // markdown.preview.*FontSize (previewFontActions.ts:7-21): the
    // focused preview's zoom keys; markdownPreviewFocus publishes while
    // the markdown pane holds focus (main.rs publish_context_keys).
    register(
        cx,
        hidden_spec_gated_action(
            "markdown.preview.increaseFontSize",
            "Increase Preview Font Size",
            "markdownPreviewFocus",
            "markdownPreviewFocus",
            ShellAction::MarkdownPreviewIncreaseFontSize,
        ),
    );
    register(
        cx,
        hidden_spec_gated_action(
            "markdown.preview.decreaseFontSize",
            "Decrease Preview Font Size",
            "markdownPreviewFocus",
            "markdownPreviewFocus",
            ShellAction::MarkdownPreviewDecreaseFontSize,
        ),
    );
    // navigate.superMethod (navigation/index.ts:312 via editorAction,
    // EDITOR_WHEN navigation/index.ts:32).
    register(cx, hidden_spec_when("navigate.superMethod", "Super Method", EDITOR_WHEN));
    // navigate.headerSource (navigation/index.ts:347 via editorAction,
    // C_FAMILY :298's editorLangId chain verbatim). Live: clangd's
    // lsp_switch_source_header first, else the same-stem counterpart
    // over find_files_named (editor/header_source.rs).
    register(
        cx,
        ActionSpec {
            keywords: vec!["header".into(), "source".into(), "counterpart".into(), "clangd".into()],
            key_when: Some(
                "editorLangId == c || editorLangId == cpp || editorLangId == objective-c || editorLangId == objective-cpp".into(),
            ),
            ..spec(
                "navigate.headerSource",
                "Switch Header/Source",
                Some("projectOpen && (editorLangId == c || editorLangId == cpp || editorLangId == objective-c || editorLangId == objective-cpp)"),
                None,
                ShellAction::GotoHeaderSource,
            )
        },
    );
    // navigate.implementation (lsp/actions.ts:477 gotoAction).
    register(cx, hidden_spec_when("navigate.implementation", "Go to Implementation(s)", EDITOR_WHEN));
    // navigate.findAction (search/index.ts:399): the actions palette; the
    // drain chains SE on its All tab, which hosts the action rows.
    register(cx, spec("navigate.findAction", "Find Action…", None, None, ShellAction::OpenSearchEverywhereActions));
    // search/index.ts:356: Search Everywhere over all categories; the
    // double-Shift chord stays the shell's own opener.
    register(cx, spec("navigate.searchEverywhere", "Search Everywhere", None, None, ShellAction::OpenSearchEverywhere));
    // navigate.navigationBar (core/actions.ts:1790): the breadcrumbs popup
    // (NavBarPopup.tsx) over the editor's location chain.
    register(
        cx,
        ActionSpec {
            key_when: Some("!popupOpen".into()),
            ..spec(
                "navigate.navigationBar",
                "Jump to Navigation Bar",
                Some("projectOpen"),
                None,
                ShellAction::OpenNavBarPopup,
            )
        },
    );
    // navigate.toggleBookmark0-9 / gotoBookmark0-9 (search/index.ts:608-626,
    // the digit loop): toggleMnemonic / bookmarkByMnemonic with the row's
    // digit. TS's digit order is "0123456789"; the ids land on that digit.
    for d in "0123456789".chars() {
        register(
            cx,
            hidden_spec_when_action(
                &format!("navigate.toggleBookmark{d}"),
                &format!("Toggle Bookmark {d}"),
                "projectOpen && textEditorActive",
                ShellAction::ToggleBookmarkMnemonic(d as u8 - b'0'),
            ),
        );
        register(
            cx,
            hidden_spec_when_action(
                &format!("navigate.gotoBookmark{d}"),
                &format!("Go to Bookmark {d}"),
                "projectOpen",
                ShellAction::GotoBookmarkMnemonic(d as u8 - b'0'),
            ),
        );
    }
    // navigate.toggleBookmarkWithMnemonic (search/index.ts:596).
    register(
        cx,
        hidden_spec_when_action(
            "navigate.toggleBookmarkWithMnemonic",
            "Toggle Bookmark with Mnemonic",
            "projectOpen && textEditorActive",
            ShellAction::ToggleBookmarkWithMnemonic,
        ),
    );
    // navigate.selectIn (project-tree/actions.ts:272, OPEN :72): the
    // Select In popup over the active editor's file (actions.ts:135).
    register(cx, spec("navigate.selectIn", "Select In…", Some("projectOpen"), None, ShellAction::OpenSelectInPopup));
    // mobile.pair (mobile-pairing/index.ts:15-23): Tools category, mobile
    // icon, the pairing keywords verbatim.
    register(
        cx,
        ActionSpec {
            id: "mobile.pair".into(),
            title: "Pair Mobile Device…".into(),
            category: Some("Tools".into()),
            description: Some(
                "Shows a QR code to scan with OpenIDEA on a phone, and the phones paired with this computer.".into(),
            ),
            icon: Some("mobile".into()),
            keywords: vec![
                "phone".into(),
                "mobile".into(),
                "ios".into(),
                "android".into(),
                "pair".into(),
                "qr".into(),
                "remote".into(),
            ],
            run: Some(Box::new(|_| push(ShellAction::OpenPairDialog))),
            ..Default::default()
        },
    );
    // navigate.showFilePath (project-tree/actions.ts:520).
    register(cx, hidden_spec_when("navigate.showFilePath", "File Path", "projectOpen"));
    // navigate.searchText (search/index.ts:406): SE on the Text tab.
    register(
        cx,
        spec(
            "navigate.searchText",
            "Search Text Everywhere",
            Some("projectOpen"),
            None,
            ShellAction::OpenSearchEverywhereText,
        ),
    );
    // notebook.runCellInsertBelow (notebook/runCell.ts:98): no insert-below
    // behavior on the port's notebook runner.
    register(cx, hidden_spec("notebook.runCellInsertBelow", "Run Cell and Insert Below"));
    // python.console.executeSelection (python-console/index.ts:34): the
    // editor's Python selection runs in the console.
    register(
        cx,
        hidden_spec_gated_action(
            "python.console.executeSelection",
            "Execute Selection in Python Console",
            "editorLangId == python",
            "editorTextFocus",
            ShellAction::PythonConsoleExecuteSelection,
        ),
    );
    // python.console.show (python-console/index.ts:26) and
    // python.packages.show (python-packages/index.ts): the windows' show
    // rows, projectOpen like TS.
    register(
        cx,
        hidden_chain("python.console.show", "Python Console", "projectOpen", ShellAction::ActivatePythonConsole),
    );
    register(
        cx,
        hidden_chain("python.packages.show", "Python Packages", "projectOpen", ShellAction::ActivatePythonPackages),
    );
    // python.addInterpreter (PythonStatus.tsx:290): the Add Python
    // Interpreter dialog (AddInterpreterDialog.tsx).
    register(
        cx,
        spec(
            "python.addInterpreter",
            "Add Python Interpreter…",
            Some("python.interpreters"),
            None,
            ShellAction::OpenAddInterpreterDialog,
        ),
    );
    // python.showInterpreterPaths (PythonInterpretersPage.tsx:156's
    // paths button, InterpreterPathsDialog.tsx's overlay).
    register(
        cx,
        spec(
            "python.showInterpreterPaths",
            "Interpreter Paths…",
            Some("python.interpreters"),
            None,
            ShellAction::OpenInterpreterPathsDialog,
        ),
    );
    // python.interpreterPopup (PythonStatus.tsx:262): the widget's popup
    // owns the anchor position, so the keyboard route lands on the
    // Python settings page (the TS run's file.settings fallback).
    register(
        cx,
        spec(
            "python.interpreterPopup",
            "Python Interpreter",
            Some("projectOpen"),
            None,
            ShellAction::OpenPythonSettings,
        ),
    );
    // python.selectInterpreter (PythonStatus.tsx:272, hidden arg action):
    // the popup's rows run the same settings write directly, so the id
    // stays inert for bindings and the audit.
    register(cx, hidden_spec("python.selectInterpreter", "Select Python Interpreter"));
    // python.interpreterSettings (PythonStatus.tsx:281): Settings ›
    // Languages & Frameworks › Python.
    register(
        cx,
        spec(
            "python.interpreterSettings",
            "Interpreter Settings…",
            Some("projectOpen"),
            None,
            ShellAction::OpenPythonSettings,
        ),
    );
    // vim.toggle / vim.reloadRc / vim.settings (vim/index.ts:71-99). The
    // port has no vim emulation engine, so vim.mode stays unfed; toggle and
    // settings still run the surface state and the settings page.
    register(cx, spec("vim.toggle", "Vim", None, None, ShellAction::ToggleVim));
    // reloadRc's real work lives in the Vim settings page's Reload
    // button; no engine consumes mappings elsewhere, so the id stays inert
    // with its preset binding resolving.
    register(cx, hidden_spec("vim.reloadRc", "Reload .ideavimrc"));
    register(cx, spec("vim.settings", "Vim Settings…", None, None, ShellAction::OpenVimSettings));
    // vim.actionList (vim/index.ts:100-105): the Action List overlay
    // (:actionlist), opened with no pattern from the registry row.
    register(
        cx,
        ActionSpec {
            id: "vim.actionList".into(),
            title: "Vim Action List…".into(),
            description: Some("Browse action IDs for :action and .ideavimrc mappings".into()),
            category: Some("Tools".into()),
            keywords: vec!["vim".into(), "actionlist".into(), "ideavimrc".into(), "action id".into()],
            keymap: true,
            run: Some(Box::new(|_| {
                crate::macros::record_action("vim.actionList");
                push(ShellAction::OpenVimActionList);
            })),
            ..Default::default()
        },
    );
    // java.downloadJdk (platform/jdk.ts:11 DOWNLOAD_JDK_ACTION,
    // ServerStatus.tsx's JDK rows): the Download JDK dialog.
    register(
        cx,
        spec("java.downloadJdk", "Download JDK…", Some("java.ready"), None, ShellAction::OpenDownloadJdkDialog),
    );
    // refactor.extractVariable (lsp/actions.ts:528 via editorAction).
    register(cx, hidden_spec_when("refactor.extractVariable", "Introduce Variable…", EDITOR_WHEN));
    // services.addService (services/index.ts:157, PROJECT :69, view focus
    // ServicesTree.tsx:48): no Services view exists in the port.
    register(cx, hidden_spec_gated("services.addService", "Add Service", "projectOpen", "servicesViewFocus"));
    // settings.copyPath (settings/actions.ts:34): the settings dialog's
    // copy-path; settingsOpen publishes only while the port's settings
    // overlay is open, which has no such row.
    register(cx, hidden_spec_when("settings.copyPath", "Copy Settings Path", "settingsOpen"));
    // terminal.runHighlightedCommand (terminal/index.ts:385): the smart
    // command runner; terminalCommandRecognised never publishes.
    register(
        cx,
        hidden_spec_gated(
            "terminal.runHighlightedCommand",
            "Run Highlighted Command Using IDE",
            "terminalFocus",
            "terminalCommandRecognised",
        ),
    );
    // terminal.new (terminal/index.ts:213, "New Terminal Tab", ⌘T under
    // terminalFocus): the pane's spawn, the toolbar button's own action.
    register(
        cx,
        spec(
            "terminal.new",
            "New Terminal Tab",
            Some("projectOpen"),
            Some("terminalFocus"),
            ShellAction::TerminalNewTab,
        ),
    );
    // terminal.splitRight / terminal.splitDown (terminal/index.ts:326/334):
    // the reference splits into a second tab group (store.ts:581); the
    // shell pane is a flat list, so the action opens the new session as a
    // sibling tab, the documented honest equivalent until a GroupLayout
    // surface exists.
    register(
        cx,
        spec("terminal.splitRight", "Split Right", Some("projectOpen"), None, ShellAction::TerminalSplit(false)),
    );
    register(cx, spec("terminal.splitDown", "Split Down", Some("projectOpen"), None, ShellAction::TerminalSplit(true)));
    // terminal.moveToEditor (terminal/index.ts:192): the pane's session
    // re-parents into an editor tab (TerminalEditor adopts the PTY).
    register(
        cx,
        spec("terminal.moveToEditor", "Move to Editor", Some("projectOpen"), None, ShellAction::TerminalMoveToEditor),
    );
    // terminal.splitAndMoveRight / splitAndMoveDown (terminal/index.ts:342/349)
    // and terminal.unsplit (:356): the move and the collapse need the same
    // GroupLayout surface; inert ids so preset bindings resolve.
    register(cx, hidden_spec_when("terminal.splitAndMoveRight", "Split and Move Right", "projectOpen"));
    register(cx, hidden_spec_when("terminal.splitAndMoveDown", "Split and Move Down", "projectOpen"));
    register(cx, hidden_spec_when("terminal.unsplit", "Unsplit", "projectOpen"));
    // terminal.clear (terminal/index.ts:402, when terminalFocus): the
    // active tab's grid clear.
    register(
        cx,
        spec("terminal.clear", "Clear Terminal Buffer", Some("terminalFocus"), None, ShellAction::TerminalClear),
    );
    // terminal.closeSession (terminal/index.ts:409, when terminalFocus).
    register(
        cx,
        spec(
            "terminal.closeSession",
            "Close Terminal Session",
            Some("terminalFocus"),
            None,
            ShellAction::TerminalCloseSession,
        ),
    );
    // terminal.find (terminal/index.ts:371): the reference opens a find
    // bar over the scrollback; the port has none, so the id resolves but
    // nothing runs (the tab menu row states the same gap).
    register(
        cx,
        hidden_spec_when("terminal.find", "Find in Terminal", "terminalFocus || activeToolWindow == 'terminal'"),
    );
    // terminal.newInEditor (terminal/index.ts:224, visible, keyWhen
    // "!terminalFocus && activeToolWindow != 'terminal' && !popupOpen"):
    // the reference opens a new terminal session as an editor tab; the
    // port's single TerminalEditor slot only adopts a live pane session
    // (TerminalMoveToEditor), there is no new-session-in-editor spawn
    // seam (openNewTerminalInEditor, terminal/index.ts:234), so the row
    // stays inert while keeping its TS gate pair visible.
    register(
        cx,
        ActionSpec {
            id: "terminal.newInEditor".into(),
            title: "New Terminal Tab in Editor".into(),
            when: Some("projectOpen".into()),
            key_when: Some("!terminalFocus && activeToolWindow != 'terminal' && !popupOpen".into()),
            keymap: true,
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    // terminal.newPredefinedSession (terminal/index.ts:236, hidden): the
    // arg shell path needs a spawn seam carrying `program`/`args` (newTab's
    // options, terminal/index.ts:248); spawn_terminal
    // (terminal/session.rs:76) takes no shell, so the row stays inert.
    register(cx, hidden_spec_when("terminal.newPredefinedSession", "New Predefined Session", "projectOpen"));
    // terminal.openAt (terminal/index.ts:253, hidden): the per-directory
    // spawn seam (openNewTab(arg), terminal/index.ts:260) is missing; the
    // port's tree row (main.rs open_in_terminal) only selects the folder
    // and shows the pane.
    register(cx, hidden_spec_when("terminal.openAt", "Open in Terminal", "projectOpen"));
    // terminal.pluginSession (terminal/index.ts:262, hidden): the host op
    // exists (ide-host plugin_terminal_session_spawn), the pane has no
    // session-from-plugin seam, so the row stays inert.
    register(cx, hidden_spec_when("terminal.pluginSession", "Open Plugin Terminal Session", "projectOpen"));
    // terminal.runLines / terminal.runCommand (terminal/index.ts:275/:294,
    // hidden): both need arg-context plumbing (RunFn carries no arg,
    // ide-gpui actions.rs:59) plus a newTabRunning/newTab command session
    // seam; inert.
    register(cx, hidden_spec_when("terminal.runLines", "Run Lines in Terminal", "projectOpen"));
    register(cx, hidden_spec_when("terminal.runCommand", "Run Command in Terminal", "projectOpen"));
    // terminal.moveToToolWindow (terminal/index.ts:202, visible): the
    // reference re-parents a CLI editor tab back into the tool window
    // (moveEditorToTerminal, terminal/index.ts:211); the port's
    // TerminalEditor exposes no reverse adoption seam (editor.rs has
    // adopt/close only), so the row registers with the TS `when` and
    // stays inert.
    register(cx, spec_noop("terminal.moveToToolWindow", "Move to Terminal", Some("projectOpen")));
    // php.languageLevelPopup / php.selectLanguageLevel
    // (settings/languages/PhpStatus.tsx:168/:179, activatePhpStatus): the
    // status widget's popup and its per-level write. The port has no PHP
    // status widget popup surface (the widget's Menu over the BarButton,
    // PhpStatus.tsx:139-151); popup opens the port's PHP settings page
    // (the TS fallback without a linked project, PhpStatus.tsx:175),
    // selectLanguageLevel clears `languages.php.languageLevel` (the Auto
    // row's write; RunFn carries no arg, so a concrete level needs the
    // arg-context overlay, ide-gpui actions.rs:59).
    register(
        cx,
        spec("php.languageLevelPopup", "PHP Language Level", Some("projectOpen"), None, ShellAction::OpenPhpSettings),
    );
    register(
        cx,
        hidden_spec_when_action(
            "php.selectLanguageLevel",
            "Select PHP Language Level",
            "projectOpen",
            ShellAction::PhpSetLanguageLevelAuto,
        ),
    );
    // toolwindow.services (contributions.ts SERVICES_WINDOW, registered
    // from the tool-window table like the family in install_toolwindows,
    // toolwindows/actions.ts:193).
    register(cx, spec("toolwindow.services", "Services", None, None, ShellAction::ActivateServices));
    // toolwindow.remote.ports (the Ports tool window's registration id,
    // remote-dev/index.ts:41, the same table family).
    register(cx, spec("toolwindow.remote.ports", "Ports", None, None, ShellAction::ActivatePorts));
    register(cx, spec("toolwindow.graphql", "GraphQL", None, None, ShellAction::ActivateGraphQL));
    register(cx, spec("toolwindow.httpClient", "HTTP Client", None, None, ShellAction::ActivateHttpClient));
    // toolwindow.hideAll (toolwindows/actions.ts:230): the port's docks are
    // single-slot, hiding them all is the honest equivalent.
    register(cx, spec("toolwindow.hideAll", "Hide All Tool Windows", None, None, ShellAction::HideAllToolWindows));
    // toolwindow.hideActive (toolwindows/actions.ts:246).
    register(cx, hidden_spec_when("toolwindow.hideActive", "Hide Active Tool Window", "projectOpen && !popupOpen"));
    // toolwindow.maximize (toolwindows/actions.ts:308).
    register(cx, hidden_spec_when("toolwindow.maximize", "Maximize Tool Window", "toolWindowFocus"));
    // window.maximizeActiveView (toolwindows/actions.ts:320-329): the
    // toggling sibling over the editor area, description and keywords
    // verbatim from the TS row (the run is maximizeActiveView.ts:38-93,
    // main.rs toggle_maximize_active_view).
    register(
        cx,
        ActionSpec {
            id: "window.maximizeActiveView".into(),
            title: "Maximize Active View".into(),
            category: Some("Window".into()),
            description: Some(
                "Maximizes or restores the focused tool window, or hides all tool windows and squeezes other split editors to maximize the active editor tab.".into(),
            ),
            keywords: vec![
                "maximize".into(),
                "restore".into(),
                "editor".into(),
                "tool window".into(),
                "split".into(),
                "toggle".into(),
                "squeeze".into(),
                "pane".into(),
            ],
            run: Some(Box::new(|_| push(ShellAction::ToggleMaximizeActiveView))),
            ..Default::default()
        },
    );
    // usages.rerun (code-insight/index.ts:163): the Usages pane's rerun.
    register(
        cx,
        spec(
            "usages.rerun",
            "Rerun Find Usages",
            Some("projectOpen && activeToolWindow == 'usages'"),
            None,
            ShellAction::RerunSearchPane(RerunPane::Usages),
        ),
    );
    // web.openInBrowser (web/index.ts:101): the built-in web server. The
    // port has the server and browser launch (viewers/web.rs), but the
    // action's target is the active editor's path and the port does not
    // route editor paths through the ActionContext yet, so the run stays
    // inert; the shell's own browser surfaces (Open In menu) call
    // `open_in_browser` directly. No preview surface yet: the port's
    // web.rs has no built-in preview pane beside the editor (the TS
    // previewTab/togglePreview split, WebEditor.tsx), so web.togglePreview
    // registers visible yet inert until that slice — the id and the
    // palette row exist, nothing runs.
    register(
        cx,
        ActionSpec {
            id: "web.togglePreview".into(),
            title: "Built-in Preview".into(),
            description: Some("Show the HTML file rendered beside the editor".into()),
            category: Some("View".into()),
            icon: Some("eye".into()),
            when: Some("textEditorActive && editorLangId == html".into()),
            keywords: vec!["browser".into(), "html".into(), "preview".into(), "live".into()],
            run: Some(Box::new(|_| {})),
            ..Default::default()
        },
    );
    register(
        cx,
        hidden_spec_gated(
            "web.openInBrowser",
            "Open in Browser",
            "projectOpen",
            "textEditorActive && editorLangId == html",
        ),
    );
    // window.next / window.previous (sharedWindowActions.ts:13/:19): the
    // OS window cycler; the GPUI port owns one window, there is no cycle
    // order to walk.
    register(cx, hidden_spec("window.next", "Next Window"));
    register(cx, hidden_spec("window.previous", "Previous Window"));
    // window.nextTab / window.previousTab (app/windows.ts:672/:679,
    // windowGrouped :675-676 never publishes in the port, so the chords
    // pass through): the editor tab cycle, the same behavior the port's
    // editor.nextTab/prevTab already chain.
    register(
        cx,
        spec("window.nextTab", "Next Project Tab", Some("windowGrouped"), None, ShellAction::WindowNextTab(true)),
    );
    register(
        cx,
        spec(
            "window.previousTab",
            "Previous Project Tab",
            Some("windowGrouped"),
            None,
            ShellAction::WindowNextTab(false),
        ),
    );
    // window.toggleFullScreen (sharedWindowActions.ts:25): the OS toggle,
    // reached through GPUI's Window::toggle_fullscreen.
    register(
        cx,
        spec("window.toggleFullScreen", "Toggle Full Screen", None, None, ShellAction::WindowToggleFullScreen),
    );
    // project.* (project-tree/actions.ts, FOCUS :71, OPEN :72): the tree
    // pane's own key surface. The port's tree pane handles its keystrokes
    // directly with no action registry rows; these rows carry the TS gates
    // verbatim so the bindings resolve through the registry (gate false
    // without projectViewFocus passes the key to the focused pane).
    // Row groups by TS registration site:
    // :386 quickPreview, :390-391 gates.
    register(cx, hidden_spec_gated("project.quickPreview", "Quick Preview", "projectViewFocus", "!popupOpen"));
    // :400 openInRightSplit.
    register(cx, hidden_spec_when("project.openInRightSplit", "Open in Right Split", "projectViewFocus"));
    // :410-416 rename, :433-438 move.
    register(
        cx,
        ActionSpec {
            key_when: Some("projectViewFocus".into()),
            ..hidden_spec_when("project.rename", "Rename File…", "projectOpen")
        },
    );
    // Move/Copy chain to the shell's refactor dialogs (FileRefactorDialogs
    // wave 1); the hidden row keeps the TS gate, the run drains the action.
    register(cx, hidden_chain("project.move", "Move File…", "projectViewFocus", ShellAction::MoveSelectedFile));
    // :452-458 delete, :491-496 copyElement.
    register(cx, hidden_spec_gated("project.delete", "Delete…", "projectViewFocus", "!popupOpen"));
    register(cx, hidden_chain("project.copyElement", "Copy…", "projectOpen", ShellAction::CopySelectedFile));
    // :531-533 cut/paste/copy single-line rows.
    register(cx, hidden_spec_when("project.cut", "Cut", "projectViewFocus"));
    register(cx, hidden_spec_when("project.paste", "Paste", "projectViewFocus"));
    register(cx, hidden_spec_when("project.copy", "Copy", "projectViewFocus"));
    // :545-548 copyPath family (helper :228-236).
    register(
        cx,
        hidden_spec_gated(
            "project.copyAbsolutePath",
            "Copy Absolute Path",
            "projectOpen || textEditorActive",
            "projectViewFocus",
        ),
    );
    // :621-628 findUsages.
    register(cx, hidden_spec_when("project.findUsages", "Find Usages of File", "projectViewFocus"));
    // :632-637 reformatCode (reformatNodes: single non-dir file runs
    // reformatFile, several or directories open the Reformat Code
    // dialog), :640-644 optimizeImports, :651-657 compareWith (hidden
    // rows in TS).
    register(
        cx,
        hidden_chain("project.reformatCode", "Reformat Code", "projectViewFocus", ShellAction::OpenReformatDialog),
    );
    register(cx, hidden_spec_when("project.optimizeImports", "Optimize Imports in File", "projectViewFocus"));
    register(cx, hidden_spec_gated("project.compareWith", "Compare With…", "projectViewFocus", "projectViewFocus"));
    // :677-682 reloadFromDisk.
    register(cx, hidden_spec_gated("project.reloadFromDisk", "Reload from Disk", "projectOpen", "projectViewFocus"));
    // :687-692 expandAll, :727-732 collapseAll (keyWhen FOCUS gates the
    // shared Meta+= / Meta+- chords to the tree).
    register(cx, hidden_spec_gated("project.expandAll", "Expand All", "projectOpen", "projectViewFocus"));
    register(
        cx,
        hidden_chain_gated(
            "project.collapseAll",
            "Collapse All",
            "projectOpen",
            "projectViewFocus",
            ShellAction::TreeCollapseAll,
        ),
    );
    // :301-307 selectOpenedFile, :336-343 newInThisDirectory, :373-382 open.
    register(
        cx,
        hidden_chain(
            "project.selectOpenedFile",
            "Select Opened File",
            "projectOpen",
            ShellAction::TreeSelectOpenedFile,
        ),
    );
    // tree.scrollToCenter (toolwindows/actions.ts:282, Tree.tsx
    // centerSelection): the tree gates on treeFocus, which the port does
    // not publish (no per-tree focus key); projectViewFocus is the tree's
    // closest context, the same gate the other tree rows ride.
    register(
        cx,
        hidden_chain_gated(
            "tree.scrollToCenter",
            "Scroll Tree to Center",
            "projectViewFocus && !popupOpen",
            "projectViewFocus",
            ShellAction::TreeScrollToCenter,
        ),
    );
    register(cx, hidden_spec_when("project.newInThisDirectory", "New in This Directory…", "projectOpen"));
    // project.newModule (projectActions.ts:218): the New Module dialog,
    // the wizard's module mode over the open project; projectOpen-gated
    // like the TS registration, keywords verbatim.
    register(
        cx,
        ActionSpec {
            id: "project.newModule".into(),
            title: "New Module…".into(),
            category: Some("Project".into()),
            when: Some("projectOpen".into()),
            keywords: vec!["create module".into(), "submodule".into()],
            keymap: true,
            run: Some(Box::new(|_| push(ShellAction::NewModule))),
            ..Default::default()
        },
    );
    // actions.ts:699-706 expandSelected: the header button's action row.
    register(
        cx,
        hidden_chain("project.expandSelected", "Expand Selected", "projectOpen", ShellAction::TreeExpandSelected),
    );
    // :425-430 renameInline: beginRename through the tree.
    register(
        cx,
        hidden_chain("project.renameInline", "Rename File Inline", "projectViewFocus", ShellAction::TreeRenameInline),
    );
    // :360-372 newFolder: beginNew("dir") through the tree.
    register(cx, hidden_chain("project.newFolder", "New Directory", "projectOpen", ShellAction::TreeNewFolder));
    // :599-607 findInFolder: the Find tool window scoped to the folder.
    register(cx, hidden_chain("project.findInFolder", "Find in Folder…", "projectOpen", ShellAction::FindInFolder));
    // :441-450 undoMove: refactor_undo_file_move on the last move id.
    register(cx, hidden_chain("project.undoMove", "Undo Move / Rename", "projectOpen", ShellAction::UndoFileMove));
    // :610-616 showHistory: Local History on the row's path.
    register(
        cx,
        hidden_chain(
            "project.showHistory",
            "Local History: Show History",
            "projectOpen",
            ShellAction::ShowLocalHistoryForSelection,
        ),
    );
    // :588-596 openInTerminal: the terminal tool window on the folder.
    register(
        cx,
        hidden_chain(
            "project.openInTerminal",
            "Open in Terminal",
            "projectOpen",
            ShellAction::OpenInTerminalAtSelection,
        ),
    );
    // :550-556 copyReference: the Java qualified name to the clipboard.
    register(
        cx,
        hidden_chain("project.copyReference", "Copy Reference", "projectOpen", ShellAction::CopyReferenceOfSelection),
    );
    // :739-746 refresh (reloadAll): the whole tree rescan.
    register(
        cx,
        hidden_chain("project.refresh", "Reload Project Tree from Disk", "projectOpen", ShellAction::TreeRefresh),
    );
    // :767-772 file.editColors: Settings on the File Colors page.
    register(
        cx,
        hidden_chain("file.editColors", "Edit File Colors…", "projectOpen", ShellAction::OpenFileColorsSettings),
    );
    // :760-765 file.clearColor: hidden row, the menus route the pick
    // through the File Color submenu (set_tab_file_color None).
    register(cx, hidden_spec_when("file.clearColor", "Clear File Color", "projectOpen"));
    // :535-542 copyPath: the kind-parameterized helper row the menus
    // call directly; the visible family is copyAbsolutePath et al.
    register(cx, hidden_spec_when("project.copyPath", "Copy Path", "projectOpen"));
    // :559-565 revealInFinder: the OS file manager at the path (the
    // menus route through RevealInFileManager's drain).
    register(cx, hidden_spec_when("project.revealInFinder", "Reveal in Finder", "projectOpen"));
    // :568-576 downloadTo: remote files to a local folder. No remote
    // window exists in the shell and no in-app folder picker flow
    // reaches remote_download_into, so the row is inert.
    register(cx, hidden_spec_when("project.downloadTo", "Download to…", "projectOpen"));
    // :579-585 openWithAssociatedApp: the OS opener. The menus route
    // through open_with_associated_app's drain; a hidden row keeps the
    // binding surface for other views (the editor tab menu shape).
    register(cx, hidden_spec_when("project.openWithAssociatedApp", "Open in Associated Application", "projectOpen"));
    // :709-720 showIndividualFolders: no package-chain compaction in
    // TreeModel, so the row is inert.
    register(cx, hidden_spec_when("project.showIndividualFolders", "Show Individual Folders", "projectOpen"));
    // :664-674 addAsLibrary: no Project Structure / library write in
    // the shell, so the row is inert.
    register(cx, hidden_spec_when("project.addAsLibrary", "Add as Library…", "projectOpen"));
    // :465-483 deletePaths: other views' paths through the same
    // deleteSelection. The shell's tree owns the delete flow with no
    // cross-view arg plumbing, so the row is inert.
    register(cx, hidden_spec_when("project.deletePaths", "Delete…", "projectOpen"));
    // project.expandAll and project.expandSelected cover the TS expand
    // rows (actions.ts:687-706); the census "expand" item names them.
    // templates.new.file (templates/index.ts:88, t.id "file"): the New
    // popup's empty-file form (NewPopup's "File" row in the folder).
    register(cx, hidden_chain("templates.new.file", "New Empty File…", "projectOpen", ShellAction::NewEmptyFile));
    // actions.ts :241-249 OPTION_LABELS: every project.option.* toggle
    // (the ⋮ menu's rows through the palette; the tree's own menu runs
    // them directly).
    for (key, title) in [
        ("showHidden", "Show Hidden Files"),
        ("showExcluded", "Show Excluded Files"),
        ("showMembers", "Show Members"),
        ("showScratches", "Show Scratches and Consoles"),
        ("showRootPaths", "Show Root Paths"),
        ("showFileDetails", "File Details"),
        ("horizontalScroll", "Horizontal Scrolling"),
        ("compact", "Compact Middle Packages"),
        ("foldersFirst", "Sort Folders First"),
        ("autoscrollFromSource", "Always Select Opened File"),
        ("autoscrollToSource", "Autoscroll to Source"),
        ("singleClickOpen", "Open Files with Single Click"),
        ("singleClickExpand", "Expand Directories with Single Click"),
        ("previewTab", "Enable Preview Tab"),
    ] {
        register(cx, hidden_spec_when(&format!("project.option.{key}"), title, "projectOpen"));
    }
    // actions.ts :262-267 SORT_LABELS: the palette rows for the Sort By
    // picks.
    for (key, title) in [("name", "Sort by Name"), ("type", "Sort by Type"), ("modified", "Sort by Modification Time")]
    {
        register(cx, hidden_spec_when(&format!("project.sortBy.{key}"), title, "projectOpen"));
    }
    // actions.ts:318-334 project.newFile: with the tree focused the
    // New popup opens (showNewPopup); the shell's typed form.
    register(cx, hidden_chain("project.newFile", "New File", "projectViewFocus", ShellAction::OpenNewPopup));
    // app.about (appActions.ts:101 showAbout): the About dialog; hidden
    // from the palette until the menubar grows a Help entry, the TS
    // ships no binding for it.
    register(cx, hidden_chain("app.about", "About OpenIDEA", "", ShellAction::OpenAboutDialog));
    // workspace.create / workspace.manage (windows.ts:476/:496): the
    // workspace dialog, create and manage forms; hidden until the shell
    // grows a File menu entry, the flows also live in the palette.
    register(cx, hidden_chain("workspace.create", "New Workspace…", "", ShellAction::OpenWorkspaceCreate));
    register(
        cx,
        hidden_chain("workspace.manage", "Manage Workspace…", "workspaceContainer", ShellAction::OpenWorkspaceManage),
    );
    // remote.connect (remote-dev/index.ts:129): the Connect dialog, an
    // inert notice surface until the shell's op layer grows the flow.
    register(cx, hidden_chain("remote.connect", "Remote Development…", "", ShellAction::OpenConnectDialog));
    // app.whatsNew (whats-new/index.ts:21): the What's New dialog.
    register(cx, hidden_chain("app.whatsNew", "What's New", "", ShellAction::OpenWhatsNew));
    // gh's interactive sign-in (CliSignInDialog, the GithubConnectionGate
    // button's flow); hidden until the shell's GitHub gate mounts.
    register(cx, hidden_chain("github.ghSignIn", "Sign In to GitHub CLI", "", ShellAction::OpenGhSignIn));
    // The log filter dialogs (FilterBar.tsx's Select… entries): the
    // date range form and the paths editor, reached from the history
    // panel's filter bar; hidden until the shell's history filter bar
    // grows the anchor buttons.
    register(
        cx,
        hidden_chain("vcs.log.filterByDate", "Filter by Date…", "vcsAvailable", ShellAction::OpenDateRangeDialog),
    );
    register(
        cx,
        hidden_chain("vcs.log.filterByPaths", "Filter by Paths…", "vcsAvailable", ShellAction::OpenPathFilterDialog),
    );
    // The multi-root Push form (remoteUi.tsx MultiPushDialog): vcs.push
    // when several Git roots exist. The single-root path keeps the remote
    // overlay (OpenRemotePush); the shell picks this form when detected
    // roots are more than one.
    register(
        cx,
        hidden_chain("vcs.pushRepositories", "Push Commits…", "vcsAvailable", ShellAction::OpenMultiPushDialog),
    );
    register(
        cx,
        hidden_chain("project.newInThisDirectory", "New in This Directory…", "projectOpen", ShellAction::OpenNewPopup),
    );
    register(cx, hidden_spec_when("project.open", "Jump to Source", "projectViewFocus"));
}

/// Wave-11 lane F (census: Workbench chrome / app / settings / keymaps /
/// layouts section). The settings hosts, workbench chrome rows, app overlay
/// aliases, layout persistence rows and the perf suite. TS registrations are
/// the source of truth per id; rows whose surface the shell lacks register
/// hidden and inert with the gap named, rows with a shell behavior chain via
/// spec + ShellAction to an existing drain arm. No new drain arms live here
/// (the lane brief forbids main.rs edits); ids flagged at the end of each
/// group need one and are listed in the report.
///
/// Declared gaps (census VERBATIM-TS-REGRESSION rows with no port surface):
/// - workbench.webConnection (activate.ts:88): the port has no editor/banner
///   registry at all; TS's registerWorkbenchBanner feeds a web-session
///   guard the port's in-process host does not own. One banner registry
///   ticket covers workbench.webConnection, django.stubs,
///   profiler.cpuProfile and editor.document together.
/// - workbench.info (activate.ts:93): no transient status-message bus;
///   showStatusInfo's 8s label has no store to ride.
/// - app.lightEdit (app/index.ts:37): the port never runs in light-edit
///   mode, so the widget has no state to show; its action row registers
///   inert gated on a lightEdit key nothing publishes.
fn install_settings_chrome(cx: &App) {
    // settings.* hosts (settings/index.ts:83-127). The port's settings
    // window opens through file.settings / OpenSettings; the extra TS
    // overlays are page-targeted opens and the shortcut-assign dialog.
    // settings.dialog is TS's overlay id for the settings dialog itself:
    // the port's window is that dialog, the row chains the same arm so the
    // id resolves to the real surface.
    register(cx, spec("settings.dialog", "Settings…", None, None, ShellAction::OpenSettings));
    // settings.keymap / settings.appearance (settings/actions.ts:54/:62):
    // page-targeted opens; the port has both pages, the drain lacks a
    // page-arg arm, so the rows open the window's top (flagged).
    register(cx, spec("settings.keymap", "Keymap…", None, None, ShellAction::OpenSettings));
    register(cx, spec("settings.appearance", "Appearance…", None, None, ShellAction::OpenSettings));
    // settings.projectStructure (settings/index.ts:85): TS hosts the
    // Project Structure dialog under this overlay id; the port's
    // settings window opens its Project Structure page
    // (ProjectStructurePage.tsx modules + facets).
    register(
        cx,
        spec(
            "settings.projectStructure",
            "Project Structure…",
            Some("projectOpen"),
            None,
            ShellAction::OpenProjectStructure,
        ),
    );
    // settings.assignShortcut (settings/index.ts:120-127): hidden, arg
    // carries the action id; the port's keymap page owns shortcut editing
    // inline, no standalone assign dialog exists.
    register(cx, hidden_spec("settings.assignShortcut", "Assign Shortcut…"));
    // project.openModuleSettings (settings/index.ts:110-117): F4 on a
    // module in the tree; the Project Structure page exists but its
    // module-target argument (projectStructureModule) is not carried.
    register(cx, hidden_spec_when("project.openModuleSettings", "Open Module Settings", "projectOpen"));
    // settings.presentationAssistant is an overlay host, not an action:
    // the visible toggle is view.togglePresentationAssistant
    // (appearanceRuntime.ts:253-266), already registered inert above; the
    // port has no floating action-name popup surface.

    // workbench chrome rows (activate.ts:88-93, shellActions.ts:113/:121/
    // :128). Overlays without action rows in TS stay unregistered here
    // except where a palette row reaches them.
    // toolbar.customize: already inert (install_app_chrome); TS's
    // workbench.customizeToolbar overlay id hosts the same dialog.
    register(cx, hidden_spec("workbench.customizeToolbar", "Customize Main Toolbar…"));
    // view.backgroundTasks (shellActions.ts:128): opens the Background
    // Tasks host; the port's task feed is the status widget only, no
    // overlay host (flagged).
    register(cx, hidden_spec("view.backgroundTasks", "Background Tasks"));
    // view.toggleStatusBarWidget (shellActions.ts:118-123): hidden,
    // arg carries the widget id; the port's bar context menu toggles the
    // same map (statusbar::widget_menu_rows), the arg path needs a drain
    // arm (flagged).
    register(cx, hidden_spec("view.toggleStatusBarWidget", "Status Bar Widget"));
    // view.togglePresentationAssistant stays inert: the port has no
    // presentation assistant popup to toggle.

    // app.* overlay aliases (app/index.ts:32-53). TS's overlay ids differ
    // from the port's action ids; registering the TS ids keeps parity
    // lookups resolving to the real surface.
    register(cx, spec("app.keymapReference", "Keymap Reference", None, None, ShellAction::OpenKeymapReference));
    register(cx, spec("app.invalidateCaches", "Invalidate Caches…", None, None, ShellAction::OpenInvalidateCaches));
    register(cx, spec("app.newProject", "New Project…", None, None, ShellAction::OpenNewProject));
    register(cx, spec("app.workspace", "New Workspace…", None, None, ShellAction::OpenWorkspaceCreate));
    // app.termination (termination.tsx): the graceful-stop progress
    // dialog; the port's quit path terminates synchronously, no surface.
    register(cx, hidden_spec("app.termination", "Terminating"));
    // lightEdit.openProject (windows.ts:662): the light-edit status
    // widget's row; the port never runs in light-edit mode (a project or
    // the welcome screen owns the window), the gate reads false.
    register(cx, hidden_spec_when("lightEdit.openProject", "Open the Containing Folder as a Project", "lightEdit"));

    // layout.* persistence rows (toolwindows/actions.ts:104-172). The port
    // has no layout store (the docks are single-slot); layout.save and
    // friends are already inert in install_app_chrome, the missing three
    // join them with their TS gates so preset bindings resolve.
    register(cx, hidden_spec_when("layout.restore", "Restore Tool Window Layout", "projectOpen"));
    register(cx, hidden_spec_when("layout.rename", "Rename Tool Window Layout…", "toolWindowLayoutsSaved"));
    register(cx, hidden_spec_when("layout.delete", "Delete Tool Window Layout…", "toolWindowLayoutsSaved"));
    // toolwindow.moveMore (actions.ts:224-228): the port's stripes have no
    // moveable more button.
    register(cx, hidden_spec("toolwindow.moveMore", "Move More Tool Windows Button"));
    // workbench.stopBackgroundProcesses (shellActions.ts:96-99): the
    // preset chord (Meta+Shift+F2) resolves today to nothing; the port's
    // task store has no cancel surface the drain can reach (flagged).
    register(cx, hidden_spec("workbench.stopBackgroundProcesses", "Stop Background Processes…"));

    // perf suite (perf/index.ts:3/:12/:13, actions.ts:15-90). The status
    // widget (perf.memory) and the memory metrics ride the host_metrics
    // op the port already exposes; the actions stay inert because the
    // shell has no memory HUD surface and clearCaches is a desktop-only
    // command the in-process host does not own (flagged).
    register(cx, hidden_spec("perf.clearCaches", "Clear Caches"));
    register(cx, hidden_spec("perf.showMemory", "Show Memory Indicator Details"));
    register(cx, hidden_spec("perf.toggleMemoryIndicator", "Memory Indicator"));
    register(cx, hidden_spec("perf.toggleOverlay", "Toggle Performance Overlay (Dev)"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    // `register` routes a spec through the installed registry and catalog;
    // `install` drives it for every shell action. The catalog global rides
    // the workspace text dir, the same path boot installs.
    #[gpui_kit::test]
    fn install_registers_every_action_through_the_catalog(cx: &mut TestAppContext) {
        cx.update(|cx| {
            ide_gpui::platform::actions::init(cx);
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            install(cx);
            let reg = ide_gpui::platform::actions::registry(cx);
            assert!(reg.with_action("file.settings", |a| a.title()).is_some());
            assert!(reg.with_action("toolwindow.project", |a| a.title()).is_some());
            // The agents S1/S2 ids (TS registrations, features/agents).
            for id in [
                "agents.newTask",
                "agents.closeTask",
                "agents.archiveTasks",
                "agents.forkTask",
                "agents.forkReply",
                "agents.deleteTasks",
                "agents.markTasksRead",
                "agents.markTasksUnread",
                "agents.renameTask",
                "agents.jumpToLatest",
                "agents.focusInput",
                "agents.cycleEffort",
                "agents.resumeTasks",
                "agents.resumeAllInterrupted",
                "agents.dismissInterrupted",
                "agents.rollBackToMessage",
                "agents.openTask",
                "agents.retryConversation",
                "agents.unarchiveTasks",
                "agents.chooseReplyAgent",
                "agents.copyReplyMarkdown",
                "agents.copyImage",
                "agents.dockTask",
                "agents.installCli",
                "agents.openSwarm",
                "agents.pinTasks",
                "agents.unpinTasks",
                "agents.quoteReply",
                "agents.readReplyAloud",
                "agents.regenerateReply",
                "agents.removeTaskGroup",
                "agents.renameTaskGroup",
                "agents.newTaskGroup",
                "agents.undockTask",
                "agents.useToolWindow",
                "agents.useEditor",
                "edit.startDictation",
                "file.openPaths",
                "github.createPullRequest",
                "github.checkoutPullRequest",
                "github.selectOpenedPullRequest",
                "github.pullRequest.diff.previousComment",
                "github.pullRequest.diff.nextComment",
                "github.pullRequest.reviewMode.showDiff",
                "debug.attachToProcess",
                "debug.attachUnity",
                "debug.forceStepInto",
                "debug.forceStepOver",
                // Wave-11 lane F ids (install_settings_chrome).
                "settings.dialog",
                "settings.keymap",
                "settings.appearance",
                "settings.assignShortcut",
                "project.openModuleSettings",
                "workbench.customizeToolbar",
                "view.backgroundTasks",
                "view.toggleStatusBarWidget",
                "app.keymapReference",
                "app.invalidateCaches",
                "app.newProject",
                "app.workspace",
                "app.termination",
                "lightEdit.openProject",
                "layout.restore",
                "layout.rename",
                "layout.delete",
                "toolwindow.moveMore",
                "workbench.stopBackgroundProcesses",
                "perf.clearCaches",
                "perf.showMemory",
                "perf.toggleMemoryIndicator",
                "perf.toggleOverlay",
            ] {
                assert!(reg.with_action(id, |a| a.title()).is_some(), "missing {id}");
            }
            // Wave-11 census rows (editor-lsp parity lane): hidden
            // inert ids and the SE-chaining gotoEndpoint, registered by
            // install_editor_lsp_parity.
            for id in [
                "code.reformatFile",
                "code.cleanupFile",
                "code.optimizeImportsFile",
                "code.reformatFiles",
                "code.applyPastedImports",
                "lsp.formatOnSave",
                "lsp.rearrangeOnSave",
                "find.scrollToResults",
                "find.highlightUsages",
                "find.exportToTextFile",
                "usages.exportToTextFile",
                "navigate.gotoEndpoint",
                "bookmarks.toggleFileBookmark",
                "bookmarks.newList",
                "search.editScopes",
                "vim.jumpBack",
                "vim.jumpForward",
                "templates.newFromTemplate",
                "templates.new",
                "emmet.updateTag",
                "scratch.createFromSelection",
                "scratch.fromSelection",
                "scratch.new",
            ] {
                assert!(reg.with_action(id, |a| a.title()).is_some(), "missing {id}");
            }
            // Enough spot checks to pin the register path itself ran.
        });
    }

    #[gpui_kit::test]
    fn every_menu_spec_id_is_registered(cx: &mut TestAppContext) {
        cx.update(|cx| {
            ide_gpui::platform::actions::init(cx);
            let _ = ide_gpui::platform::i18n::init(
                cx,
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/platform/locales/text"),
                None,
                "en",
            );
            install(cx);
            let reg = ide_gpui::platform::actions::registry(cx);
            // menu.rs `spec` is the menubar's whole row list; the menubar
            // installs each row as MenuAction -> execute_action, so a row
            // id the registry does not know silently does nothing.
            let mut missing = Vec::new();
            for id in ide_host::menu::action_ids(&ide_host::menu::spec(ide_host::menu::Os::Mac)) {
                if reg.with_action(id, |a| a.title()).is_none() {
                    missing.push(id);
                }
            }
            assert!(missing.is_empty(), "unregistered menu ids: {missing:?}");
        });
    }

    #[test]
    fn debug_more_menu_mirrors_the_ts_item_list() {
        // DebugToolWindow.tsx:93-108 MORE_ITEMS, in order, separators
        // included; every non-separator row carries a title.
        let items = super::debug_more_items();
        let titles: Vec<&str> = items.iter().filter(|i| !i.separator).map(|i| i.title).collect();
        assert_eq!(
            titles,
            vec![
                "Force Step Over",
                "Force Step Into",
                "Smart Step Into",
                "Run to Cursor",
                "Force Run to Cursor",
                "Show Execution Point",
                "Evaluate Expression…",
                "Reset Frame",
                "Dump Threads",
            ]
        );
        assert_eq!(items.iter().filter(|i| i.separator).count(), 4);
    }
}
