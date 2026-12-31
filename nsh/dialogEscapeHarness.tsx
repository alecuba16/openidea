/**
 * Test-only entry for `src/ui/dialogEscape.test.tsx`: three dialogs against
 * the real keymap with the default bindings in place, which is the state the
 * shell runs in (`registerEditorActions2` registers `toolwindow.focusEditor`,
 * then `bindDefaultKeymap` binds `escape` to it, keymap.ts:466). The headless
 * engine has no editor, so the action itself is a no-op: what matters is that
 * the key is bound the way the real shell binds it, the state that used to
 * shadow every dialog's own Escape.
 */
import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { registerActions } from "./src/platform/actions";
import { bindDefaultKeymap } from "./src/platform/keymap";
import { PairMobileDialog, openPairMobileDialog } from "./src/ui/pairMobileDialog";
import { WorkspaceDialog, openWorkspaceDialog } from "./src/ui/workspaceDialog";
import { DataSourceDialogs, openNewDataSourceDialog } from "./src/ui/dataSourceDialog";
import { FolderPickerDialog } from "./src/ui/folderPicker";

registerActions([{ id: "toolwindow.focusEditor", title: "Focus Editor", run: () => {} }]);
bindDefaultKeymap();

function Harness() {
  return (
    <View class="flex-1 bg-background gap-2 p-2">
      <Button
        accessibilityLabel="Open Pair Mobile"
        onPress={openPairMobileDialog}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">Pair</Text>
      </Button>
      <Button
        accessibilityLabel="Open Workspace"
        onPress={openWorkspaceDialog}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">Workspace</Text>
      </Button>
      <Button
        accessibilityLabel="Open Data Source"
        onPress={openNewDataSourceDialog}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[12px] text-fg">Data Source</Text>
      </Button>
      <PairMobileDialog />
      <WorkspaceDialog />
      <DataSourceDialogs />
      <FolderPickerDialog />
      <Text testID="dialog-escape-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
