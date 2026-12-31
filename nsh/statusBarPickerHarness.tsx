/**
 * Test-only entry for `src/workbench/statusBarPicker.test.tsx`: the workbench
 * with a document whose separator is known, the separator actions registered
 * and a context-menu host mounted, so the status bar's Line Separator item can
 * be pressed and its menu read the way the app draws it.
 */
import { mount, Text, View } from "nsh";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerShellMenuActions } from "./src/actions/shell";
import { setStatusDocument } from "./src/workbench/statusBar";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { Workbench } from "./src/workbench/Workbench";
import { focusedIndex, openDocuments } from "./src/editor/tabs";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerShellMenuActions();

openDocuments.set([
  {
    id: 3,
    path: "/fixture/src/main.rs",
    text: "fn main() {}\n",
    version: 1,
    language: "rust",
    dirty: false,
    readOnly: false,
    lineEnding: "lf",
  },
]);
focusedIndex.set(0);
setStatusDocument({ lineEnding: "lf" });

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <ContextMenuHost />
      <Text testID="picker-ready">ready</Text>
    </View>
  );
}

mount(Harness);
