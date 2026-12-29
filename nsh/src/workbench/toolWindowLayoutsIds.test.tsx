/**
 * The two layout save ids through their real ask, as the harness entry
 * `toolWindowLayoutsHarness.tsx` runs them. The headless engine answers an
 * alert dialog without drawing its text field, so the ask is proven by what
 * the engine and the ids do with the value it reports: `layout.save`'s Save
 * stays disabled while the name is empty (the reference's "Enter a layout
 * name" gate), and `layout.saveCurrent` overwrites the active layout that a
 * seeded save made, which `layout.restoreCurrent` then brings back.
 */
import { expect, open, test } from "nsh/test";

type Report = {
  layouts: string[];
  active: string | null;
  left: string | null;
  leftShown: boolean;
  bottomSize: number;
  note: string;
  savedBottom: number;
};

/** The report the harness draws, as `texts` reads a Text (not an input). */
const reportOf = (a: Awaited<ReturnType<typeof open>>): string => a.texts("id:layout-report")[0] ?? "";

const read = (raw: string): Report => {
  const [names, active, left, shownLeft, bottom, note, saved] = raw.split("|");
  return {
    layouts: !names || names === "-" ? [] : names.split(","),
    active: !active || active === "-" ? null : active,
    left: !left || left === "-" ? null : left,
    leftShown: shownLeft === "1",
    bottomSize: Number(bottom),
    note,
    savedBottom: Number(saved),
  };
};

async function app() {
  const a = await open("../../toolWindowLayoutsHarness.tsx", { width: 800, height: 600 });
  await a.waitFor("id:harness-ready");
  return a;
}

test("Save Current Layout as asks, and its Save stays disabled while the name is empty", async () => {
  const a = await app();
  // The dialog's `required` input is the empty-name gate: the engine refuses
  // to press Save for an empty field, so nothing is saved.
  a.onDialog(() => "Save");
  try {
    await a.press("label:Save layout");
    await a.wait(50);
  } catch {
    // The refusal is the proof; the state below says nothing was saved.
  }
  expect(read(reportOf(a)).layouts).toEqual([]);
  expect(a.dialogs()[0]?.title).toBe("Save Current Layout as");
});

test("a cancel in the ask saves nothing", async () => {
  const a = await app();
  const before = reportOf(a);
  a.onDialog(() => "Cancel");
  await a.press("label:Save layout");
  await a.wait(50);
  expect(reportOf(a)).toBe(before);
  expect(read(reportOf(a)).layouts).toEqual([]);
});

test("Save Changes in Current Layout overwrites the active layout, and Restore Current Layout brings it back", async () => {
  const a = await app();
  await a.press("label:Seeded state");
  await a.press("label:Save as Debugging");
  await a.waitUntil(() => reportOf(a).includes("Debugging|Debugging|terminal"));
  expect(read(reportOf(a)).savedBottom).toBe(460);
  // A different layout state, saved over the active one.
  await a.press("label:Default state");
  await a.waitUntil(() => reportOf(a).includes("project|1|280"));
  await a.press("label:Save changes");
  await a.waitUntil(() => read(reportOf(a)).savedBottom === 280);
  // Back to the seeded state, so the restore proves the overwrite: the saved
  // layout is now the default one, not the 460px terminal state.
  await a.press("label:Seeded state");
  await a.waitUntil(() => reportOf(a).includes("terminal|1|460"));
  await a.press("label:Restore current");
  await a.waitUntil(() => reportOf(a).includes("project|1|280"));
  expect(read(reportOf(a)).active).toBe("Debugging");
});
