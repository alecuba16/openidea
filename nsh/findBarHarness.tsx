/**
 * Test-only entry for `src/editor/findBar.test.tsx`: the app-side half of the
 * driven find-bar tests. `open()` runs a bundle of its own, so the editor and
 * the bar must be mounted from inside this entry. No project root and no
 * backend: one document is seeded straight into the tab signals, as the split
 * harness does, and the chords the test presses are the ones the real shell
 * binds, because the point is that they reach the bar with the editor focused.
 */
import { mount, View } from "nsh";
import { registerDocumentActions, registerEditorActions } from "./src/platform/actions";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { registerFindActions } from "./src/editor/findBar";
import { bindDefaultKeymap } from "./src/platform/keymap";
import { Workbench } from "./src/workbench/Workbench";
import { focusedIndex, openDocuments, type DocumentInfo } from "./src/editor/tabs";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerEditorTabActions();
registerFindActions();
bindDefaultKeymap();

const doc: DocumentInfo = {
  id: 1,
  path: "/p/main.rs",
  text: 'fn main() {\\n  println!(\\"hello\\", \\"hello again\\");\\n}\\n',
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
};
openDocuments.set([doc]);
focusedIndex.set(0);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
    </View>
  );
}

mount(Harness);
