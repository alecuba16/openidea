/**
 * The context menu: what a caller most needs pinned is the release rule
 * (replaced menus must not strand their callers) and that a disabled row
 * refuses the pick, which the native `MenuItem` owns.
 *
 * Picking, a disabled row and dismissal are driven through the harness app
 * (`contextMenuHarness.tsx`), because `open()` runs a bundle of its own: a
 * `showContextMenu` call in the test process would open a menu no engine
 * draws, as `notifications.test.tsx` records for `notify`. The promise rules
 * are checked directly, as `pickOne` does.
 */
import { expect, open, test } from "nsh/test";
import { showContextMenu } from "./contextMenu";

const items = [
  { value: "pick", label: "Pick me" },
  { value: "off", label: "Off limits", disabled: true },
  { kind: "separator" as const },
  { value: "checked", label: "Checked thing", checked: true },
];

test("a replaced menu releases its caller with null", async () => {
  let settled: string = "pending";
  const first = showContextMenu({ x: 10, y: 10, items });
  void first.then((picked) => (settled = picked === null ? "null" : "value"));
  // No user can press anything here, so only the replacement can release it.
  showContextMenu({ x: 20, y: 20, items });
  await new Promise((r) => setTimeout(r, 50));
  expect(settled).toBe("null");
});

test("the menu resolves the picked item, refuses disabled rows and dismisses with null", async () => {
  const app = await open("../../contextMenuHarness.tsx", { width: 600, height: 400 });

  // A disabled native item refuses the press, so the menu stays open.
  await app.press("Open menu");
  await app.waitFor("text:Pick me");
  await expect(app.press("text:Off limits")).rejects.toMatchObject({ code: "ERR_NSH_TEST_DISABLED" });
  await app.waitFor("text:Pick me");

  // The enabled item resolves the caller with its value.
  await app.press("text:Pick me");
  await app.waitFor("text:picked:pick");

  // A press outside the popup dismisses it and resolves the caller with null.
  await app.press("Open menu");
  await app.waitFor("text:Pick me");
  await app.press("label:Harness area");
  await app.waitFor("text:dismissed");
});
