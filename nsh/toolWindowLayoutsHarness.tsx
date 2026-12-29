/**
 * Test-only entry for the layout save ids: the app-side half of the prompt
 * tests. `open()` runs a bundle of its own and only the app's own dialogs are
 * driven by `app.onDialog`, so `layout.save` must run inside this entry. The
 * buttons set the three layout states and run the three ids; the report
 * carries the store state with the signals and the first saved snapshot's
 * size, so one read checks the names, the active layout and the saved sizes.
 */
import { effect, mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { registerEditorActions2 } from "./src/actions/editor";
import { runAction } from "./src/platform/actions";
import { notifications } from "./src/platform/notifications";
import { saveLayout, toolWindowLayouts } from "./src/workbench/toolWindowLayouts";
import { active, shown, sizes } from "./src/workbench/Workbench";

registerEditorActions2();

const report = signal("");

effect(() => {
  const state = toolWindowLayouts();
  const size = sizes().bottom;
  const left = active().left;
  const show = shown().left;
  const note = notifications()[0]?.text ?? "-";
  const saved = state.layouts[0]?.layout.sizes.bottom ?? "-";
  report.set(
    `${state.layouts.map((l) => l.name).join(",") || "-"}|${state.active ?? "-"}|${left ?? "-"}|${show ? 1 : 0}|${size}|${note}|${saved}`,
  );
});

function Harness() {
  return (
    <View class="flex-1 items-center justify-center gap-2 bg-background">
      <Text testID="harness-ready">ready</Text>
      <Text testID="layout-report" class="text-[13px] text-fg-secondary">
        {report()}
      </Text>
      <Button
        accessibilityLabel="Seeded state"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => {
          active.update((a) => ({ ...a, left: "terminal" }));
          shown.update((s) => ({ ...s, bottom: true }));
          sizes.update((s) => ({ ...s, bottom: 460 }));
        }}
      >
        Seeded state
      </Button>
      <Button
        accessibilityLabel="Default state"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => {
          active.update((a) => ({ ...a, left: "project" }));
          shown.update((s) => ({ ...s, bottom: false }));
          sizes.update((s) => ({ ...s, bottom: 280 }));
        }}
      >
        Default state
      </Button>
      <Button
        accessibilityLabel="Save as Debugging"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => void saveLayout("Debugging")}
      >
        Save as Debugging
      </Button>
      <Button
        accessibilityLabel="Save layout"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => void runAction("layout.save")}
      >
        Save layout
      </Button>
      <Button
        accessibilityLabel="Save changes"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => void runAction("layout.saveCurrent")}
      >
        Save changes
      </Button>
      <Button
        accessibilityLabel="Restore current"
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover"
        onPress={() => void runAction("layout.restoreCurrent")}
      >
        Restore current
      </Button>
    </View>
  );
}

mount(Harness);
