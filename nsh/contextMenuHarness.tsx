/**
 * Test-only entry for `src/ui/contextMenu.test.tsx`: the app-side half of the
 * driven tests. `open()` runs a bundle of its own, so the menu has to be
 * raised from inside this entry, not from the test. The button is what a real
 * caller (a tree row, a tab) is, and the result row is how the test reads what
 * the promise resolved with.
 */
import { mount, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { ContextMenuHost, showContextMenu } from "./src/ui/contextMenu";

const items = [
  { value: "pick", label: "Pick me" },
  { value: "off", label: "Off limits", disabled: true },
  { kind: "separator" as const },
  { value: "checked", label: "Checked thing", checked: true },
];

function Harness() {
  const result = signal("");
  return (
    <View class="flex-1 gap-2 bg-background">
      <View class="flex-1 items-center justify-center" accessibilityLabel="Harness area" onPress={() => undefined}>
        <Text class="text-[13px] text-fg">Harness</Text>
      </View>
      <Button
        accessibilityLabel="Open menu"
        onPress={() => {
          void showContextMenu({ x: 40, y: 60, items }).then((picked) =>
            result.set(picked === null ? "dismissed" : `picked:${picked}`),
          );
        }}
        class="m-2 rounded-md bg-bg-button-primary px-3"
      >
        <Text class="text-[12px] text-fg-button-primary">Open menu</Text>
      </Button>
      <If when={!!result()}>
        <Text class="text-[12px] text-fg-secondary">{result()}</Text>
      </If>
      <ContextMenuHost />
    </View>
  );
}

mount(Harness);
