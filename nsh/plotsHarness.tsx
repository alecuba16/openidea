/**
 * Test-only entry for `src/panels/plots.test.tsx`: `open()` runs a bundle of
 * its own, so the Plots panel must be shown from inside this entry. No
 * backend: the button seeds a figure the way the `plotAdded` event does, so
 * the header's buttons and the viewer draw without a server.
 */
import { mount, Text, View } from "nsh";
import { Button } from "nsh/base";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { addPlot, plots, selected } from "./src/panels/plots";
import "./src/panels";

active.update((a) => ({ ...a, right: "plots" }));
shown.update((s) => ({ ...s, right: true }));

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Add a plot"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => void addPlot("/tmp/plots/figure-1.png")}
      >
        Add a plot
      </Button>
      <Text testID="plots-harness-ready">{selected() || `${plots().length}` || "ready"}</Text>
    </View>
  );
}

mount(Harness);
