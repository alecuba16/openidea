/**
 * OpenIDEA's nsh shell.
 *
 * Accounts for the two entry states the desktop app has: a workbench when the
 * backend has a project, and a welcome screen when it does not. The connection
 * to `openidea-server` starts on mount; the shell renders before the command
 * answers, as the Tauri window does.
 */
import { computed, effect, mount, signal, Text, View } from "nsh";
import { connect, invoke, status, call } from "./src/platform/ipc";
import { NotificationStack } from "./src/platform/notifications";
import { PickDialog } from "./src/ui/pickOne";
import { SettingsDialog } from "./src/ui/settingsDialog";
import { RunConfigDialog } from "./src/ui/runConfigDialog";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerNavigateActions } from "./src/actions/navigate";
import { registerProjectActions } from "./src/actions/project";
import { registerShellMenuActions } from "./src/actions/shell";
import { registerTaskActions } from "./src/actions/tasks";
import { registerEditorActions2 } from "./src/actions/editor";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { registerDebugActions } from "./src/actions/debug";
import { registerCodeActions } from "./src/actions/code";
import { registerDebugExtraActions } from "./src/actions/debugExtra";
import { registerEditorSurfaceActions } from "./src/actions/editorSurface";
import { registerFindActions } from "./src/editor/findBar";
import { bindDefaultKeymap } from "./src/platform/keymap";
import { installMenu } from "./src/workbench/MenuBar";
import "./src/panels";
import { projectRoot } from "./src/panels/project";
import { Shell } from "./src/workbench/Shell";

const project = signal<string | null>(null);
const branch = signal("");
const error = signal("");
const ready = signal(false);

type Launch = { project?: string | null };

async function boot() {
  try {
    registerDocumentActions();
    registerEditorActions();
    registerNavigateActions();
    registerProjectActions();
    registerShellMenuActions();
    registerTaskActions();
    registerEditorActions2();
    registerEditorTabActions();
    registerDebugActions();
    registerCodeActions();
    registerDebugExtraActions();
    registerEditorSurfaceActions();
    registerFindActions();
    // The default keymap skips ids no one has registered, so a shortcut
    // never lands on a dead action while a panel's actions are still landing.
    bindDefaultKeymap();
    await connect("main");
    const launch = await call(invoke<Launch>("window_take_launch"));
    if (launch.project) {
      project.set(launch.project);
      projectRoot.set(launch.project);
      await call(invoke("open_project", { path: launch.project }));
    }
    await installMenu();
    ready.set(true);
  } catch (e) {
    error.set(e instanceof Error ? e.message : String(e));
    ready.set(true);
  }
}

const projectName = computed(() => {
  const path = project();
  if (!path) return "";
  return path.split("/").filter(Boolean).pop() ?? path;
});

function Welcome() {
  return (
    <View class="flex-1 items-center justify-center gap-3 bg-background">
      <Text class="text-[22px] font-semibold text-fg">OpenIDEA</Text>
      <Text class="text-[13px] text-fg-secondary">
        {ready() ? "No project open" : "Connecting to openidea-server…"}
      </Text>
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
  return (
    <View class="flex-1 bg-background">
      <If when={!!project()} else={<Welcome />}>
        <Shell project={projectName()} branch={branch() || "main"} info={status()} />
      </If>
      <NotificationStack />
      <PickDialog />
      <SettingsDialog />
      <RunConfigDialog />
      <ContextMenuHost />
    </View>
  );
}

void boot();
mount(App);
