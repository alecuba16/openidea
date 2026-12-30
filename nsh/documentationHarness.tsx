/**
 * Test-only entry for `src/panels/documentation.test.tsx`: `open()` runs a
 * bundle of its own, so the Documentation panel must be shown from inside
 * this entry. No backend and no open document: the header's buttons draw on
 * the empty history, which is what the driven tests assert.
 */
import { mount, Text, View } from "nsh";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

active.update((a) => ({ ...a, right: "documentation" }));
shown.update((s) => ({ ...s, right: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="documentation-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
