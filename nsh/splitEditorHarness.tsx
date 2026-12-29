/**
 * Test-only entry for `src/editor/splitRender.test.tsx`: the app-side half of
 * the driven split tests. `open()` runs a bundle of its own, so EditorArea and
 * the split ids must be mounted from inside this entry. No project root and no
 * backend: the tab list is seeded straight into the signals, as `openFile`
 * fills them on a real run, and the buttons run the ids the test drives.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { registerDocumentActions, registerEditorActions, runAction } from "./src/platform/actions";
import { registerEditorTabActions } from "./src/actions/editorTabs";
import { registerEditorSplitActions } from "./src/actions/editorSplits";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { Workbench } from "./src/workbench/Workbench";
import { editorSplitView } from "./src/editor/EditorArea";
import { focusedIndex, openDocuments, type DocumentInfo } from "./src/editor/tabs";
import "./src/panels";

registerDocumentActions();
registerEditorActions();
registerEditorTabActions();
registerEditorSplitActions();

const doc = (id: number, path: string): DocumentInfo => ({
  id,
  path,
  text: `text of ${path}`,
  version: 1,
  language: "rust",
  dirty: false,
  readOnly: false,
});

// One open document, so the editor area draws its tab strip and the split
// tests have a buffer to copy into the groups they make.
openDocuments.set([doc(1, "/p/main.rs")]);
focusedIndex.set(0);

// The pane ids and the active pane, read out for the test, which never
// hardcodes the ids the model mints.
const status = signal("");

const SPLIT_IDS = [
  "editor.splitRight",
  "editor.splitDown",
  "editor.unsplit",
  "editor.unsplitAll",
  "editor.changeSplitOrientation",
  "editor.maximizeInSplit",
  "editor.nextSplitter",
  "editor.prevSplitter",
  "editor.moveToOppositeGroup",
  "editor.openInOppositeGroup",
];

function Harness() {
  effect(() => {
    const view = editorSplitView();
    const sizes = view.layout.kind === "split" ? `|${view.layout.sizes.join(",")}` : "";
    status.set(`${view.paneIds.join(",")}|${view.activePane}${sizes}`);
  });
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="split-status">{status()}</Text>
      {SPLIT_IDS.map((id) => (
        <Button
          accessibilityLabel={id}
          class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
          onPress={() => void runAction(id)}
        >
          {id}
        </Button>
      ))}
    </View>
  );
}

mount(Harness);
