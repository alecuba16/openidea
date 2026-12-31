/**
 * OpenIDEA's nsh shell.
 *
 * Accounts for the two entry states the desktop app has: a workbench when the
 * backend has a project, and a welcome screen when it does not. The connection
 * to `openidea-server` starts on mount; the shell renders before the command
 * answers, as the Tauri window does.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { connect, invoke, status, call, onEvent } from "./src/platform/ipc";
import { ensureBundledServer, newestRecentPath, welcomeText, within, type RecentEntry } from "./src/platform/boot";
import { NotificationStack, refreshMuted } from "./src/platform/notifications";
import { PickDialog } from "./src/ui/pickOne";
import { SettingsDialog } from "./src/ui/settingsDialog";
import { RunConfigDialog } from "./src/ui/runConfigDialog";
import { MainToolbarDialog } from "./src/ui/mainToolbarDialog";
import { PairMobileDialog } from "./src/ui/pairMobileDialog";
import { WorkspaceDialog } from "./src/ui/workspaceDialog";
import { FolderPickerDialog, FilePickerDialog, pickFiles } from "./src/ui/folderPicker";
import { CloneDialogs } from "./src/ui/cloneDialog";
import { SvnDialogs } from "./src/ui/svnDialog";
import { DataSourceDialogs } from "./src/ui/dataSourceDialog";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerNavigateActions } from "./src/actions/navigate";
import { registerProjectActions } from "./src/actions/project";
import { registerWorkspaceActions } from "./src/actions/workspace";
import { registerOpenProjectActions } from "./src/actions/openProject";
import { registerOpenFileActions } from "./src/actions/openFile";
import { registerApplyPatchActions } from "./src/actions/applyPatch";
import { registerCloneActions } from "./src/actions/clone";
import { registerAttachProjectActions } from "./src/actions/attachProject";
import { pickFolder } from "./src/ui/folderPicker";
import { registerProfilerActions } from "./src/actions/profiler";
import { registerStructuralActions } from "./src/actions/structural";
import { registerDiffActions } from "./src/actions/diff";
import { registerShellMenuActions } from "./src/actions/shell";
import { registerTaskActions } from "./src/actions/tasks";
import { registerEditorActions2 } from "./src/actions/editor";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { registerEditorSplitActions } from "./src/actions/editorSplits";
import { registerDebugActions } from "./src/actions/debug";
import { registerCodeActions } from "./src/actions/code";
import { registerShowBytecode } from "./src/actions/bytecode";
import { registerWelcomeActions } from "./src/actions/welcome";
import { registerRunUpdateActions } from "./src/actions/applicationUpdate";
import { registerDebugExtraActions } from "./src/actions/debugExtra";
import { registerEditorSurfaceActions } from "./src/actions/editorSurface";
import { registerFoldingActions } from "./src/actions/folding";
import { registerViewerActions } from "./src/actions/viewers";
import { registerViewActions } from "./src/actions/view";
import { registerLocalAppearanceActions } from "./src/actions/localAppearance";
import { registerNavigationBarActions } from "./src/actions/navigationBar";
import { registerAppWindowActions } from "./src/actions/appWindow";
import { registerKeymapReferenceActions } from "./src/actions/keymapReference";
import { registerFindActions } from "./src/editor/findBar";
import { bindDefaultKeymap } from "./src/platform/keymap";
import { installMenu } from "./src/workbench/MenuBar";
import { installToolWindowAvailability } from "./src/workbench/availability";
import { installThemeSync } from "./src/workbench/theme";
import { installRunConfigs, installRunCount } from "./src/workbench/runWidget";
import { installToolbarSync } from "./src/workbench/mainToolbar";
import { installAppearanceSync } from "./src/workbench/appearance";
import { installPresentationAssistant } from "./src/platform/presentationAssistant";
import { installNavigationBarSync } from "./src/workbench/navigationBar";
import { installPowerSaveSync } from "./src/actions/appWindow";
import { KeymapReferenceDialog } from "./src/ui/keymapReference";
import { installAgentProviders } from "./src/panels/agents";
import { openProject, projectName } from "./src/platform/session";
import "./src/panels";
import { Shell } from "./src/workbench/Shell";

const branch = signal("");
const ahead = signal(0);
const behind = signal(0);
const error = signal("");
const ready = signal(false);

type Launch = { project?: string | null };

/** How long boot waits on a command before it lets the window paint. */
const BOOT_MS = 5000;

/**
 * Reopens the last project when this launch named none, as the desktop app's
 * `reopen_last_project` does. Only for the server this app started: a server
 * someone else runs serves its own `--project`.
 */
async function reopenLastProject() {
  try {
    const recent = await call(invoke<RecentEntry[]>("recent_projects"));
    const path = newestRecentPath(recent);
    if (path) await openProject(path, false);
  } catch {
    // A welcome screen is the honest state: the list is best-effort.
  }
}

/** The project's git branch and its ahead / behind counts, as the backend reports them. */
async function refreshBranch() {
  try {
    const info = await call(
      invoke<{ head: string | null; ahead?: number; behind?: number }>("vcs_branch_info", { repo: null }),
    );
    branch.set(info.head ?? "");
    ahead.set(info.ahead ?? 0);
    behind.set(info.behind ?? 0);
  } catch {
    branch.set("");
    ahead.set(0);
    behind.set(0);
  }
}

/** Opens the launch project, or the last recent one for a server this app started. */
async function restoreProject(ownServer: boolean): Promise<void> {
  const launch = await call(invoke<Launch | null>("window_take_launch"));
  if (launch?.project) {
    // The launch switch is the shell's first paint, not a user action, so
    // no notification comes with it.
    await openProject(launch.project, false);
  } else if (ownServer) {
    await reopenLastProject();
  } else {
    return;
  }
  await refreshBranch();
}

async function boot() {
  try {
    registerDocumentActions();
    registerEditorActions();
    registerNavigateActions();
    registerProjectActions();
    registerWorkspaceActions();
    registerOpenProjectActions();
    registerOpenFileActions(pickFiles);
    registerApplyPatchActions();
    registerAttachProjectActions(pickFolder);
    registerCloneActions();
    registerShellMenuActions();
    registerTaskActions();
    registerProfilerActions();
    registerStructuralActions();
    registerDiffActions();
    registerEditorActions2();
    registerEditorTabActions();
    registerEditorSplitActions();
    registerDebugActions();
    registerCodeActions();
    registerShowBytecode();
    registerWelcomeActions();
    registerRunUpdateActions();
    registerDebugExtraActions();
    registerEditorSurfaceActions();
    registerFoldingActions();
    registerViewerActions();
    registerViewActions();
    registerLocalAppearanceActions();
    registerNavigationBarActions();
    registerAppWindowActions();
    registerKeymapReferenceActions();
    registerFindActions();
    // The default keymap skips ids no one has registered, so a shortcut
    // never lands on a dead action while a panel's actions are still landing.
    bindDefaultKeymap();
    const launchOwned = await ensureBundledServer();
    await connect("main");
    // After connect: the gates ask the backend which windows the project has.
    installToolWindowAvailability();
    installThemeSync();
    installRunCount();
    installRunConfigs();
    installAgentProviders();
    installToolbarSync();
    installAppearanceSync();
    installPresentationAssistant();
    installNavigationBarSync();
    installPowerSaveSync();
    // The notification store's muted list, kept current with the settings: the
    // app-wide Don't Show Again writes them, this shell reads them back.
    void refreshMuted();
    onEvent("settingsChanged", () => void refreshMuted());
    onEvent("vcsChanged", () => void refreshBranch());
    // Bounded: a command the backend never answers (macOS holds the project read
    // behind its Documents prompt) must not keep the window on its welcome screen.
    await within(Promise.all([restoreProject(launchOwned), installMenu()]), BOOT_MS);
    ready.set(true);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
    ready.set(true);
  }
}

const project = projectName;

function Welcome() {
  return (
    <View class="flex-1 items-center justify-center gap-3 bg-background">
      <Text class="text-[22px] font-semibold text-fg">OpenIDEA</Text>
      <Text class="text-[13px] text-fg-secondary">{welcomeText(status(), !!error())}</Text>
      <If when={!!error()}>
        <Text class="text-[12px] text-destructive">{error()}</Text>
      </If>
    </View>
  );
}

function App() {
  effect(() => {
    if (!ready()) return;
  });
  // A project switch through the menu sends no `vcsChanged`, so the branch is
  // read again whenever the open project changes.
  effect(() => {
    if (ready() && project()) void refreshBranch();
  });
  return (
    <View class="flex-1 bg-background">
      <If when={!!project()} else={<Welcome />}>
        <Shell project={projectName()} branch={branch()} ahead={ahead()} behind={behind()} info={status()} />
      </If>
      <NotificationStack />
      <PickDialog />
      <SettingsDialog />
      <KeymapReferenceDialog />
      <RunConfigDialog />
      <MainToolbarDialog />
      <PairMobileDialog />
      <WorkspaceDialog />
      <FolderPickerDialog />
      <FilePickerDialog />
      <CloneDialogs />
      <SvnDialogs />
      <DataSourceDialogs />
      <ContextMenuHost />
    </View>
  );
}

void boot();
mount(App);
