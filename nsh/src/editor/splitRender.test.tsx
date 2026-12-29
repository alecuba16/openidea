/**
 * The split render, driven through the harness app: the ids run as buttons
 * run them, and the test reads the surfaces they draw. The pane ids come off
 * the status line, never hardcoded, since the model mints them.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 900;
const HEIGHT = 600;

/** The pane ids and the active pane off the harness's status line. */
function state(app: { texts: (selector?: string | null) => string[] }) {
  const line = app.texts("id:split-status")[0] ?? "";
  const [ids, active] = line.split("|");
  return { paneIds: ids ? ids.split(",") : [], active: active ?? "" };
}

test("one group draws one strip, Split Right lays two side by side", async () => {
  const app = await open("../../splitEditorHarness.tsx", { width: WIDTH, height: HEIGHT });
  await app.waitFor("text:main.rs");

  const one = state(app);
  expect(one.paneIds.length).toBe(1);
  const main = one.paneIds[0]!;
  expect(app.layout(`id:tab-strip-${main}`)).toBeNull();
  expect(app.layout("id:tab-strip")).not.toBeNull();

  await app.press("label:editor.splitRight");
  const two = state(app);
  expect(two.paneIds.length).toBe(2);
  // The copy keeps the source's name, so both groups show it.
  expect(app.texts()).toContain("main.rs");
  const a = app.layout(`id:editor-group-${two.paneIds[0]!}`)!;
  const b = app.layout(`id:editor-group-${two.paneIds[1]!}`)!;
  // A row split: the first group ends where the second begins.
  expect(Math.round(a.x)).toBeLessThan(Math.round(b.x));
  expect(Math.round(a.y)).toBe(Math.round(b.y));
  // The active group keeps the strip testID; the other one is named by pane.
  expect(app.layout("id:tab-strip")).not.toBeNull();

  await app.press("label:editor.unsplitAll");
  expect(state(app).paneIds.length).toBe(1);
});

test("Split Down stacks the groups and Change Orientation flips them", async () => {
  const app = await open("../../splitEditorHarness.tsx", { width: WIDTH, height: HEIGHT });
  await app.waitFor("text:main.rs");

  await app.press("label:editor.splitDown");
  const two = state(app);
  expect(two.paneIds.length).toBe(2);
  const a = app.layout(`id:editor-group-${two.paneIds[0]!}`)!;
  const b = app.layout(`id:editor-group-${two.paneIds[1]!}`)!;
  // A column split: the first group ends where the second begins, at one x.
  expect(Math.round(a.y)).toBeLessThan(Math.round(b.y));
  expect(Math.round(a.x)).toBe(Math.round(b.x));

  await app.press("label:editor.changeSplitOrientation");
  const flipped = app.layout(`id:editor-group-${two.paneIds[0]!}`)!;
  const flippedB = app.layout(`id:editor-group-${two.paneIds[1]!}`)!;
  expect(Math.round(flipped.x)).toBeLessThan(Math.round(flippedB.x));
  expect(Math.round(flipped.y)).toBe(Math.round(flippedB.y));
});

test("Maximize collapses the other group, a second press restores it", async () => {
  const app = await open("../../splitEditorHarness.tsx", { width: WIDTH, height: HEIGHT });
  await app.waitFor("text:main.rs");

  await app.press("label:editor.splitRight");
  const two = state(app);
  const active = two.active;
  const other = two.paneIds[0]! === active ? two.paneIds[1]! : two.paneIds[0]!;
  const before = app.layout(`id:editor-group-${other}`)!;

  await app.press("label:editor.maximizeInSplit");
  // The collapsed pane goes to zero width, so the inspector loses it, while
  // the active pane takes the whole split.
  const collapsed = app.layout(`id:editor-group-${other}`);
  const grown = app.layout(`id:editor-group-${active}`)!;
  expect(collapsed === null || Math.round(collapsed.width) < 10).toBe(true);
  expect(Math.round(grown.width)).toBeGreaterThan(Math.round(before.width));

  await app.press("label:editor.maximizeInSplit");
  const restored = app.layout(`id:editor-group-${other}`)!;
  expect(Math.round(restored.width)).toBe(Math.round(before.width));
});

test("a nested split keeps its parent's halves: Split Right then Split Down stays half and half", async () => {
  const app = await open("../../splitEditorHarness.tsx", { width: WIDTH, height: HEIGHT });
  await app.waitFor("text:main.rs");

  await app.press("label:editor.splitRight");
  const two = state(app);
  const left = app.layout(`id:editor-group-${two.paneIds[0]!}`)!;
  const right = app.layout(`id:editor-group-${two.paneIds[1]!}`)!;
  // Split the pane on the right downwards: it becomes a column of two.
  await app.press("label:editor.splitDown");
  const three = state(app);
  expect(three.paneIds.length).toBe(3);
  const after = three.paneIds.map((id) => app.layout(`id:editor-group-${id}`)!);
  const solos = after.filter((r) => r.clipped === false);
  // The row split's halves survive: the pane left alone keeps its width, and
  // the column's two share the right half rather than collapsing to a sliver.
  expect(Math.round(solos[0]!.width)).toBe(Math.round(left.width));
  for (const r of solos.slice(1)) expect(Math.round(r.width)).toBe(Math.round(right.width));
});

test("Move to Opposite Group moves the tab and the focus follows", async () => {
  const app = await open("../../splitEditorHarness.tsx", { width: WIDTH, height: HEIGHT });
  await app.waitFor("text:main.rs");

  await app.press("label:editor.splitRight");
  const two = state(app);
  expect(two.active).toBe(two.paneIds[1]);
  await app.press("label:editor.moveToOppositeGroup");
  const moved = state(app);
  expect(moved.active).toBe(moved.paneIds[0]);
  // The moved tab is the active pane's strip content now.
  expect(app.texts()).toContain("main.rs");
});
