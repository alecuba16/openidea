/**
 * The Documentation panel's header actions and find bar, tested without the
 * backend and without an open document: the header draws on the empty
 * history, which is what the disabled rules assert. The find bar opens and
 * reports no matches over the empty content. What the buttons then ask the
 * backend (`lsp_hover`, the caret) stays untested here: a real
 * `openidea-server` owns those, as the smoke tests prove.
 */
import { expect, open, test } from "nsh/test";

async function app() {
  const a = await open("../../documentationHarness.tsx", { width: 1200, height: 800 });
  await a.waitFor("id:documentation-harness-ready");
  return a;
}

test("the header offers the reference's six actions with the history's disabled rules", async () => {
  const a = await app();
  // Empty history: Back, Forward and Edit Source are all disabled, the
  // last because no entry names a position to resolve.
  expect(a.accessibility("label:Back")?.disabled).toBe(true);
  expect(a.accessibility("label:Forward")?.disabled).toBe(true);
  expect(a.accessibility("label:Edit Source")?.disabled).toBe(true);
  // Find, Pin and Auto-Update work without content.
  for (const label of ["Find in Documentation", "Keep This Documentation", "Auto-Update"]) {
    expect(a.accessibility(`label:${label}`)?.disabled).toBe(false);
  }
});

test("the find bar opens from the header, reports no matches, and closes", async () => {
  const a = await app();
  await a.press("label:Find in Documentation");
  // The count only exists with a query, as the reference's bar.
  await a.type("label:Find in Documentation", "doc");
  await a.waitFor("text:No matches");
  // Previous Match and Next Match need a match to step to.
  expect(a.accessibility("label:Previous Match")?.disabled).toBe(true);
  expect(a.accessibility("label:Next Match")?.disabled).toBe(true);
  await a.press("label:Close");
  expect(a.shows("text:No matches")).toBe(false);
});

test("pin and auto-update toggle their pressed state from the header", async () => {
  const a = await app();
  expect(a.accessibility("label:Keep This Documentation")?.pressed).toBe("false");
  await a.press("label:Keep This Documentation");
  expect(a.accessibility("label:Keep This Documentation")?.pressed).toBe("true");
  await a.press("label:Keep This Documentation");
  expect(a.accessibility("label:Keep This Documentation")?.pressed).toBe("false");

  // Auto-Update starts on, so its button shows unpressed.
  expect(a.accessibility("label:Auto-Update")?.pressed).toBe("false");
  await a.press("label:Auto-Update");
  expect(a.accessibility("label:Auto-Update")?.pressed).toBe("true");
});
