/**
 * Test-only entry for `src/panels/project.test.tsx`: the app-side half of the
 * driven tests. `open()` runs a bundle of its own, so the Project header's
 * buttons and the Problems scope tabs must be reached from inside this entry.
 * No project root and no backend: the header draws on the summary the panels
 * already hold, which is what the tests assert.
 */
import { mount, Text, View } from "nsh";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import "./src/panels";

// Left stays Project (its header row); the bottom hosts Problems, whose scope
// tabs the driven tests press.
active.update((a) => ({ ...a, bottom: "problems" }));
shown.update((s) => ({ ...s, bottom: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Text testID="panels-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
