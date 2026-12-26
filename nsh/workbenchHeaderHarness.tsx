/**
 * Test-only entry for `src/workbench/Workbench.test.tsx`: the app-side half of
 * the driven tests. `open()` runs a bundle of its own, so the header row and
 * the kebab menu must be reached from inside this entry, not from the test.
 * The shell's action registration chain is mirrored here so `runAction` finds
 * the toolwindow ids the header's menu runs.
 */
import { mount, Text, View } from "nsh";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerNavigateActions } from "./src/actions/navigate";
import { registerShellMenuActions } from "./src/actions/shell";
import { registerTaskActions } from "./src/actions/tasks";
import { registerEditorActions2 } from "./src/actions/editor";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerNavigateActions();
registerShellMenuActions();
registerTaskActions();
registerEditorActions2();
registerEditorTabActions();
// No project root: panels stay idle without a backend, as the welcome test
// runs; the git header's buttons work without one.
active.update((a) => ({ ...a, left: "git" }));
shown.update((s) => ({ ...s, left: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
