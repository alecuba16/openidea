import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { schemeChoiceItems, registerShellMenuActions } from "./shell";

test("schemeChoiceItems marks only the effective appearance as current", () => {
  for (const effective of ["light", "dark"] as const) {
    const items = schemeChoiceItems(effective);
    expect(items.map((i) => i.value)).toEqual(["light", "dark", "system"]);
    expect(items.map((i) => i.label)).toEqual(["Light", "Dark", "Follow System"]);
    // `colorScheme()` reads the effective look only, so Follow System can never
    // be told apart from a matching fixed scheme and stays unmarked.
    for (const item of items) {
      expect(item.detail).toBe(item.value === effective ? "Current" : undefined);
    }
  }
});

test("registers view.quickSwitchScheme with the reference's title", () => {
  const off = registerShellMenuActions();
  expect(getAction("view.quickSwitchScheme")?.title).toBe("Quick Switch Scheme…");
  expect(getAction("view.toggleTheme")?.id).toBe("view.toggleTheme");
  off();
  expect(getAction("view.quickSwitchScheme")).toBeUndefined();
});
