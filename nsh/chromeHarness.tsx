/**
 * Test-only entry for `src/workbench/chrome.test.tsx`: the app-side half of the
 * chrome measurement. `open()` runs a bundle of its own, so the workbench is
 * mounted here and the test reads nsh's own layout and style trees off it.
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
import { MainToolbarDialog } from "./src/ui/mainToolbarDialog";
import { PairMobileDialog } from "./src/ui/pairMobileDialog";
import { Workbench } from "./src/workbench/Workbench";
import { openDocuments } from "./src/editor/tabs";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerNavigateActions();
registerShellMenuActions();
registerTaskActions();
registerEditorActions2();
registerEditorTabActions();

// One open document, so the editor draws its tab strip: the height of that
// band is one of the numbers the test checks, and it only exists with a tab.
openDocuments.set([
  {
    id: 1,
    path: "/fixture/src/main.rs",
    text: "fn main() {}\n",
    version: 1,
    language: "rust",
    dirty: false,
    readOnly: false,
  },
]);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" ahead={1} behind={0} info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <MainToolbarDialog />
      <PairMobileDialog />
      <Text testID="harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
