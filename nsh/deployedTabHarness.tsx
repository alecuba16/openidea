/**
 * Test-only entry for `src/panels/deployedTab.test.tsx`: `open()` runs a bundle
 * of its own, so the deployed comparison tab must be opened from inside this
 * entry, the way `tasks.ts` opens it. No backend: the two texts come from the
 * button, and the diff rows are seeded here, so the pane's labels and counts
 * draw without a server.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { showDeployedComparison, testHooks as compareTestHooks } from "./src/panels/compare";
import "./src/panels";

active.update((a) => ({ ...a, left: "compare" }));
shown.update((s) => ({ ...s, left: true }));

const opened = signal("");

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Open deployed comparison"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => {
          showDeployedComparison({
            local: "let a = 1;\nlet b = 2;\n",
            remote: "let a = 1;\nlet b = 3;\nlet c = 4;\n",
            localLabel: "Local: src/lib.rs",
            remoteLabel: "Deploy: /srv/app/src/lib.rs",
            title: "src/lib.rs",
          });
          opened.set("opened");
        }}
      >
        Open deployed comparison
      </Button>
      <Text testID="deployed-harness-ready">{opened() || "ready"}</Text>
      <Text testID="deployed-harness-rows">
        {compareTestHooks
          .diffRows()
          .map((r) => `${r.left ?? "x"}:${r.leftText}|${r.right ?? "x"}:${r.rightText}:${r.kind}`)
          .join(" ")}
      </Text>
    </View>
  );
}

mount(Harness);
