/**
 * Test-only entry for `src/panels/buildToolToggles.test.tsx`: `open()` runs a
 * bundle of its own, so the Gradle and Maven toolbars' toggles must be
 * reached from inside this entry. No backend: `build_model` answers nothing
 * (the trees stay empty), which is what the toggles, their pressed state and
 * the shaped args assert. The Show Maven button swaps the right tool window
 * to Maven, since the reference's two toolbars share their labels and are
 * never both on screen.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { ContextMenuHost } from "./src/ui/contextMenu";
import { NotificationStack } from "./src/platform/notifications";
import { active, shown, Workbench } from "./src/workbench/Workbench";
import { projectRoot } from "./src/panels/projectRoot";
import { gradleArgs, gradleOptions } from "./src/panels/buildToolSettings";
import "./src/panels";

// The settings persist per project; without a backend nothing sets the root.
projectRoot.set("/fixture");
active.update((a) => ({ ...a, right: "gradle" }));
shown.update((s) => ({ ...s, right: true }));

const which = signal("gradle");

/** The build `taskConfig` shapes the args of; `test` present, as a JVM build's is. */
const sampleBuild = {
  projects: [
    {
      path: ":",
      name: "root",
      tasks: [
        { name: "build", group: "other" },
        { name: "test", group: "other" },
      ],
    },
  ],
};

function Harness() {
  return (
    <View class="flex-1 bg-background">
      <Workbench project="fixture" branch="main" info="connected" />
      <NotificationStack />
      <ContextMenuHost />
      <Button
        accessibilityLabel="Show Maven"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => {
          const next = which() === "gradle" ? "maven" : "gradle";
          which.set(next);
          active.update((a) => ({ ...a, right: next }));
        }}
      >
        {which() === "gradle" ? "Show Maven" : "Show Gradle"}
      </Button>
      <Text testID="sample-args">{gradleArgs(["build"], sampleBuild, gradleOptions()).join(" ")}</Text>
      <Text testID="build-tool-toggles-ready">ready</Text>
    </View>
  );
}

mount(Harness);
