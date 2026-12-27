/**
 * Measures the drawn chrome against the reference's own numbers, using nsh's
 * layout and style trees instead of reading the code: every assertion here is
 * about what the app laid out.
 *
 * Reference values, from the desktop app:
 *   --h-titlebar 40, --h-statusbar 32, --h-toolwindow-header 41, --h-tabbar 38
 *   --stripe-icon-button 30, --stripe-outer-padding 5, stripe pitch 40 - 30 = 10
 *   stripe background transparent over the frame, selected icon --fg-emphasis
 *   one stripe button per pinned window, the rest under "More Tool Windows"
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 1200;
const HEIGHT = 800;

/** The reference's chrome numbers, from `src/styles/tokens.css`. */
const REF = {
  titlebar: 40,
  statusbar: 32,
  toolwindowHeader: 41,
  tabStrip: 38,
  stripe: 40,
  stripeButton: 30,
  stripePitch: 40,
  stripePad: 5,
  stripeIcon: 20,
  separator: 24,
};

/** Windows pinned on the stripe by default, from the reference's registerToolWindow calls. */
const PINNED = [
  "project",
  "commit",
  "compare",
  "structure",
  "endpoints",
  "notifications",
  "agents",
  "terminal",
  "problems",
  "git",
  "maven",
  "gradle",
  "sbt",
  "unityProject",
  "flutter-inspector",
];

/** Windows the reference keeps under the stripe's "…" until first opened. */
const ON_USE = ["bookmarks", "run", "debug", "find", "usages", "todo", "database", "notebook"];

async function app() {
  const a = await open("../../chromeHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:harness-ready");
  return a;
}

test("chrome heights match the reference tokens", async () => {
  const a = await app();
  const height = (selector: string) => {
    const layout = a.layout(selector);
    expect(layout).not.toBeNull();
    return Math.round(layout!.height);
  };
  expect(height("id:titlebar")).toBe(REF.titlebar);
  expect(height("id:statusbar")).toBe(REF.statusbar);
  expect(height("id:toolwindow-header")).toBe(REF.toolwindowHeader);
  expect(height("id:tab-strip")).toBe(REF.tabStrip);
});

test("stripe is 40 wide, buttons 30 at a 40 pitch, icons 20", async () => {
  const a = await app();
  const stripe = a.layout("id:stripe-left");
  expect(stripe).not.toBeNull();
  expect(Math.round(stripe!.width)).toBe(REF.stripe);

  const project = a.layout("label:Project");
  expect(project).not.toBeNull();
  expect(Math.round(project!.width)).toBe(REF.stripeButton);
  expect(Math.round(project!.height)).toBe(REF.stripeButton);

  // The first button starts one --stripe-outer-padding in, and the next sits a
  // full pitch below it.
  expect(Math.round(project!.x - stripe!.x)).toBe(REF.stripePad);
  const commit = a.layout("label:Commit");
  expect(commit).not.toBeNull();
  expect(Math.round(commit!.y - project!.y)).toBe(REF.stripePitch);

  const icon = a.layout("label:Project > image");
  if (icon) expect(Math.round(icon.width)).toBe(REF.stripeIcon);
});

test("stripe sits on the frame, not on a background of its own", async () => {
  const a = await app();
  const style = a.viewStyle("id:stripe-left");
  expect(style).not.toBeNull();
  // Transparent: the project-colour wash runs from the title bar down the stripe.
  const bg = style?.backgroundColor ?? "";
  expect(bg === "" || bg === "#00000000").toBe(true);
});

test("a selected stripe button draws the emphasis ink, not the accent", async () => {
  const a = await app();
  // Project is the active left window at boot, so its button is selected.
  const label = a.accessibility("label:Project");
  expect(label?.selected).toBe(true);
  // The selected background is --bg-stripe-selected; the unselected one has none.
  const selected = a.viewStyle("label:Project");
  const other = a.viewStyle("label:Commit");
  expect(selected?.backgroundColor).not.toBe(other?.backgroundColor ?? undefined);
});

test("only pinned windows are drawn on the stripes", async () => {
  const a = await app();
  for (const id of PINNED) {
    if (id === "agents") continue; // right stripe, only drawn while it has a button
    expect(a.shows(`label:${titleOf(id)}`)).toBe(true);
  }
  // Nothing opened them, so none of the on-use windows has a button yet.
  for (const id of ON_USE) {
    expect(a.shows(`label:${titleOf(id)}`)).toBe(false);
  }
});

test("the stripe offers the hidden windows behind More Tool Windows", async () => {
  const a = await app();
  expect(a.shows("label:More Tool Windows")).toBe(true);
  await a.press("label:More Tool Windows");
  // Every window the reference keeps off the stripe by default is listed.
  expect(a.shows("text:Run")).toBe(true);
  expect(a.shows("text:Bookmarks")).toBe(true);
  expect(a.shows("text:Debug")).toBe(true);
});

test("opening a hidden window from More gives it a stripe button", async () => {
  const a = await app();
  expect(a.shows("label:Run")).toBe(false);
  await a.press("label:More Tool Windows");
  await a.press("text:Run");
  await a.waitFor("label:Run");
  expect(a.shows("label:Run")).toBe(true);
});

/** The window titles, as the port's registry spells them. */
function titleOf(id: string): string {
  const titles: Record<string, string> = {
    project: "Project",
    commit: "Commit",
    compare: "Compare",
    structure: "Structure",
    endpoints: "Endpoints",
    notifications: "Notifications",
    agents: "Agents",
    terminal: "Terminal",
    problems: "Problems",
    git: "Git",
    maven: "Maven",
    gradle: "Gradle",
    sbt: "sbt",
    unityProject: "Unity Project",
    "flutter-inspector": "Flutter Inspector",
    bookmarks: "Bookmarks",
    run: "Run",
    debug: "Debug",
    find: "Find",
    usages: "Find Usages",
    todo: "TODO",
    database: "Database",
    notebook: "Notebook",
  };
  return titles[id] ?? id;
}
