/**
 * Test-only entry for `src/ui/keymapReferenceDialog.test.tsx`: the app-side
 * half of the driven keymap reference tests. The point is the dialog's first
 * open: the groups must reflect the actions that registered before the open,
 * not the empty registry the module loaded with, so the actions register
 * after the dialog module has been imported, the way the real shell does it.
 */
import { mount, View } from "nsh";
import { Button } from "nsh/base";
import { registerAction } from "./src/platform/actions";
import { registerKeymapReferenceActions } from "./src/actions/keymapReference";
import { KeymapReferenceDialog, openKeymapReference } from "./src/ui/keymapReference";

// One action with a default binding, registered after the dialog module
// loaded, as the real shell registers its actions at startup.
registerKeymapReferenceActions();
registerAction({ id: "navigate.gotoFile", title: "Go to File", run: () => {} });

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <KeymapReferenceDialog />
      <Button
        accessibilityLabel="open-keymap-reference"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => openKeymapReference()}
      >
        open
      </Button>
    </View>
  );
}

mount(Harness);
