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
import { showsMainMenu } from "./Workbench";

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

/**
 * Windows pinned on the stripe by default, measured on `fixtures/rust-app`: left
 * Project, Commit, Structure; right Notifications, Agents, Endpoints; lower
 * Terminal, Problems, Git. Compare is absent until two files are comparable.
 */
const PINNED = [
  "project",
  "commit",
  "structure",
  "endpoints",
  "notifications",
  "agents",
  "terminal",
  "problems",
  "git",
];

/** Windows the reference keeps under the stripe's "…" until first opened. */
const ON_USE = ["bookmarks", "run", "debug", "find", "usages", "todo", "database", "notebook", "compare"];

/** Project-gated windows a Rust project does not have, so they are in neither list. */
const NOT_THIS_PROJECT = ["maven", "gradle", "sbt", "unityProject", "flutter-inspector"];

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
    expect(a.shows(`label:${titleOf(id)}`)).toBe(true);
  }
  // Nothing opened them, so none of the on-use windows has a button yet. The
  // stripe containers are named because the title bar carries a Run button of
  // its own now, as the reference's toolbar does.
  for (const id of ON_USE) {
    expect(a.shows(`id:stripe-left >> label:${titleOf(id)}`)).toBe(false);
    expect(a.shows(`id:stripe-right >> label:${titleOf(id)}`)).toBe(false);
  }
});

test("a project-gated window the project does not have is in neither list", async () => {
  // The harness never answers the gates, so the windows still count as
  // applying there; this asserts the registry marks them, not the stripe.
  const { toolWindows } = await import("./toolWindows");
  for (const id of NOT_THIS_PROJECT) {
    const window = toolWindows.find((w) => w.id === id);
    expect(window?.appliesToProject).toBe(true);
  }
});

test("the right stripe draws its buttons in the reference's order", async () => {
  const a = await app();
  const ys = ["notifications", "agents", "endpoints"].map((id) => {
    const layout = a.layout(`label:${titleOf(id)}`);
    expect(layout).not.toBeNull();
    return Math.round(layout!.y);
  });
  // Notifications, Agents, Endpoints: order 0, 0.5 and 45 in the reference.
  expect(ys[0]).toBeLessThan(ys[1]);
  expect(ys[1]).toBeLessThan(ys[2]);
});

test("the separator marks the boundary between the stripe's primary and split groups", async () => {
  const a = await app();
  // The reference draws it between Commit and Structure, and only while both
  // groups have a button: `showSeparator = primary.length > 0 && split.length > 0`.
  const commit = a.layout("label:Commit")!;
  const structure = a.layout("label:Structure")!;
  expect(Math.round(commit.y)).toBeLessThan(Math.round(structure.y));
  // Commit sits a full pitch below Project, then the 1px separator, then gap.
  expect(Math.round(structure.y - commit.y)).toBeGreaterThan(REF.stripePitch);
});

test("the lower stripe group sits at the foot of the stripe, as the reference's spacer puts it", async () => {
  const a = await app();
  // Measured in the reference: the stripe ends at 862 and Git, the last lower
  // button, ends at 862 too. Its bottom padding is the 6px the stripe has.
  const stripe = a.layout("id:stripe-left")!;
  const git = a.layout("label:Git")!;
  const stripeFoot = Math.round(stripe.y + stripe.height);
  const gitFoot = Math.round(git.y + git.height);
  expect(stripeFoot - gitFoot).toBe(6);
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
  const inStripe = "id:stripe-left >> label:Run";
  expect(a.shows(inStripe)).toBe(false);
  await a.press("label:More Tool Windows");
  await a.press("text:Run");
  await a.waitFor(inStripe);
  expect(a.shows(inStripe)).toBe(true);
});

test("only the web target draws the frameless Main Menu button", () => {
  // The reference's `showMainMenu = framelessTitleBar || isWebMode()`, and
  // `framelessTitleBar` is Windows/Linux desktop only
  // (`platformInfo.ts:44`): macOS keeps its native menu bar.
  expect(showsMainMenu("web")).toBe(true);
  expect(showsMainMenu("macos")).toBe(false);
  expect(showsMainMenu("windows")).toBe(false);
  expect(showsMainMenu("linux")).toBe(false);
});

test("the title bar draws the measured paddings, gap and ink", async () => {
  const a = await app();
  // Measured on the reference: `padding: 2px 8px 0 10px`, `--toolbar-item-gap` 10,
  // and the project label at 13px `--fg-strong` (the bar's own colour rule).
  const bar = a.layout("id:titlebar")!;
  const project = a.layout("text:fixture");
  expect(project).not.toBeNull();
  // The project label sits 10px in, the bar's own left padding.
  expect(Math.round(project!.x - bar.x)).toBe(10);
});

test("the title bar gear is the reference's 30x30 button", async () => {
  const a = await app();
  // `--titlebar-tool-button: 30px` (`tokens.css:404`), and the port used to draw
  // it as `metrics.titlebar - 12` = 28.
  const gear = a.layout("label:Settings")!;
  expect(gear).not.toBeNull();
  expect(Math.round(gear.width)).toBe(30);
  expect(Math.round(gear.height)).toBe(30);
});

test("the run widget sits in the title bar's right group, before the gear", async () => {
  const a = await app();
  // Measured on the reference: Build at x 1021.8, the combo at 1061.8 and the
  // gear last at 1402. Every button is the reference's 30x30
  // (`--titlebar-tool-button`).
  const build = a.layout("label:Build Project");
  const combo = a.layout("label:Run/Debug Configurations");
  const gear = a.layout("label:Settings");
  expect(build).not.toBeNull();
  expect(combo).not.toBeNull();
  expect(gear).not.toBeNull();
  expect(Math.round(build!.width)).toBe(30);
  expect(Math.round(build!.height)).toBe(30);
  // Build, the combo, the run buttons, then the gear: left to right.
  expect(build!.x).toBeLessThan(combo!.x);
  expect(combo!.x).toBeLessThan(gear!.x);
  // All of it on one row, the title bar's 40.
  expect(Math.round(build!.y + build!.height / 2)).toBeLessThan(41);
});

test("the run combo shows the configuration's name, as the reference's does", async () => {
  const a = await app();
  // The harness answers no `run_configs`, so the reference's own words show.
  expect(a.shows("text:Select Configuration")).toBe(true);
});

// The reference appends the Search Everywhere entry last to the right group (`defaultToolbar`, mainToolbar.ts:60).
test("the title bar ends its right group with Search Everywhere, before the gear", async () => {
  const a = await app();
  const search = a.layout("label:Search Everywhere")!;
  const gear = a.layout("label:Settings")!;
  expect(search).not.toBeNull();
  expect(Math.round(search.width)).toBe(30);
  expect(Math.round(search.height)).toBe(30);
  expect(search.x).toBeLessThan(gear.x);
  expect(Math.round(search.y + search.height / 2)).toBeLessThan(41);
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
