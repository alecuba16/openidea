/**
 * Test-only entry for `src/panels/headerTabs.test.tsx`: the app-side half of the
 * driven tests. `open()` runs a bundle of its own, so the three tool window
 * header tab strips must be reached from inside this entry. No project root
 * and no backend: each strip draws on the state its panel module already
 * holds, which the harness seeds where the wire would fill it.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { TabStrip } from "./src/panels/panelTabs";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { testSeedBuildResult, testStartSyncRun } from "./src/panels/build";
import { forTests as findForTests } from "./src/panels/find";
import { forTests as todoForTests } from "./src/panels/todo";
import { forTests as terminalForTests } from "./src/panels/terminal";
import "./src/panels";

// Bottom anchor: one anchor's header at a time, as the workbench draws one
// panel per anchor. Build and TODO both start there; the tests switch `id`
// by activating the window before pressing its strip.
active.update((a) => ({ ...a, bottom: "build" }));
shown.update((s) => ({ ...s, bottom: true }));

// The Build strip's Sync tab shows once a sync ran, and its Build Output tab
// once a build did: the harness seeds both without a backend, as the tests
// assert the strip and the switch, not the sync or the build itself.
effect(() => {
  testStartSyncRun("fixture");
  testSeedBuildResult();
  todoForTests.setTodoTab("project");
  terminalForTests.seedSessions([
    { title: "Local", cwd: "/tmp/rust-app" },
    { title: "Local", cwd: "/tmp/rust-app" },
  ]);
});

const closed = signal<string | null>(null);

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      {/*
       * A closable strip of its own, so the shared `TabStrip`'s `onClose` is
       * measured without a window whose tabs close to drive it. `closed` is
       * the row below the strip, so a press that fires the handler shows.
       */}
      <TabStrip
        testID="panel-tabs-close"
        items={[{ id: "one", label: "one" }]}
        activeId="one"
        onSelect={() => {}}
        onClose={(id) => closed.set(`closed ${id}`)}
      />
      <Text testID="panel-tabs-closed">{closed() || "none"}</Text>
      {/*
       * A search seeded after mount, as the live window gets one when the user
       * searches: a strip that bailed out while its list was empty must still
       * appear once the first search lands.
       */}
      <Button accessibilityLabel="Seed find search" onPress={() => findForTests.seedSearch("parse")}>
        <Text>seed</Text>
      </Button>
      <Text testID="header-tabs-harness-ready">ready</Text>
    </View>
  );
}

mount(Harness);
