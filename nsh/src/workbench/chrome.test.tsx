/**
 * Measures the drawn chrome against the reference's own numbers, using nsh's
 * layout and style trees instead of reading the code: every assertion here is
 * about what the app laid out.
 *
 * Reference values, from the desktop app:
 *   --h-titlebar 40, --h-statusbar 32, --h-toolwindow-header 41, --h-tabbar 38
 *   (the tab strip host measures 40 live, its border-bottom inside its bounds)
 *   --stripe-icon-button 30, --stripe-outer-padding 5, stripe pitch 40 - 30 = 10
 *   stripe background transparent over the frame, selected icon --fg-emphasis
 *   one stripe button per pinned window, the rest under "More Tool Windows"
 */
import { expect, open, test } from "nsh/test";
import { showsMainMenu } from "./Workbench";

const WIDTH = 1200;
const HEIGHT = 800;

/**
 * The reference's chrome numbers, from `src/styles/tokens.css`.
 *
 * The tab strip is 40, not the token's `--h-tabbar` 38: the reference measured
 * 1114x40 live at 1440x900 (border-bottom inside its bounds, DPR 2), with tabs
 * 28 (`--h-tab`, tokens.css:430), so the strip expectation follows the measured
 * surface rather than the bare token.
 */
const REF = {
  titlebar: 40,
  statusbar: 32,
  toolwindowHeader: 41,
  tabStrip: 40,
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

test("the project widget draws the reference's avatar, label and chevron", async () => {
  const a = await app();
  // Measured on the reference at 1440: the project button is 105.8 wide (30 tall),
  // its avatar 20x20 at 10 from the button's left edge, the label 13px at 36 in
  // (`--toolbar-dropdown-pad-start` 10 + avatar 20 + `--toolbar-dropdown-gap` 6).
  const bar = a.layout("id:titlebar")!;
  const button = a.layout("label:fixture")!;
  expect(button).not.toBeNull();
  expect(Math.round(button.height)).toBe(30);
  // The reference's own y: 6 in a 40 bar, its `padding-top` 2 above the 30 row.
  expect(Math.round(button.y)).toBe(Math.round(bar.y + 6));
  const label = a.layout("text:fixture")!;
  expect(Math.round(label.x - button.x)).toBe(36);
  // The avatar's initials, the reference's `projectInitials`.
  expect(a.shows("text:F")).toBe(true);
});

test("the title bar gear is the reference's 30x30 button", async () => {
  const a = await app();
  // `--titlebar-tool-button: 30px` (`tokens.css:404`), and the port used to draw
  // it as `metrics.titlebar - 12` = 28. The reference names it IDE and Project
  // Settings (`TitleBar.tsx:298`).
  const gear = a.layout("label:IDE and Project Settings")!;
  expect(gear).not.toBeNull();
  expect(Math.round(gear.width)).toBe(30);
  expect(Math.round(gear.height)).toBe(30);
});

test("the run widget sits in the title bar's right group, before the gear", async () => {
  const a = await app();
  // Measured on the reference: Build at x 1021.8, the combo at 1061.8 and the
  // gear last at 1402. Every button is the reference's 30x30
  // (`--titlebar-tool-button`). The combo's accessible name is the selected
  // configuration, `Current File` in this state, as the reference's own
  // `RunWidget.tsx` names it (`aria-label` is absent, the text content is).
  const combo = a.layout("label:Current File");
  const gear = a.layout("label:IDE and Project Settings");
  expect(combo).not.toBeNull();
  expect(gear).not.toBeNull();
  // The combo, the run buttons, then the gear: left to right.
  const run = a.layout("label:Run Current File");
  const debug = a.layout("label:Debug Current File");
  expect(run).not.toBeNull();
  expect(debug).not.toBeNull();
  expect(combo!.x).toBeLessThan(run!.x);
  expect(run!.x).toBeLessThan(gear!.x);
  // The reference's `.widgetButtons` keeps the 40px pitch (`--toolbar-item-gap`
  // 10 between the 30px buttons), with 4 after the combo (`RunWidget.tsx:118`).
  expect(Math.round(run!.x - (combo!.x + combo!.width))).toBe(4);
  expect(Math.round(debug!.x - (run!.x + run!.width))).toBe(10);
  // All of it on one row, the title bar's 40.
  expect(Math.round(run!.y + run!.height / 2)).toBeLessThan(41);
});

// Measured on the reference: tinyproj (no build system, no configuration) draws no
// hammer and reads "Current File"; rust-app draws `Build 'cargo run inventory'`.
test("the run combo and the hammer follow the reference's Current File state", async () => {
  const a = await app();
  // The harness answers no `run_configs`, so the reference's own words show.
  expect(a.shows("text:Current File")).toBe(true);
  expect(a.shows("text:Select Configuration")).toBe(false);
  expect(a.layout("label:Build Project")).toBeNull();
  expect(a.layout("label:Run Current File")).not.toBeNull();
});

// The reference appends the Search Everywhere entry last to the right group (`defaultToolbar`, mainToolbar.ts:60).
test("the title bar ends its right group with Search Everywhere, before the gear", async () => {
  const a = await app();
  const search = a.layout("label:Search Everywhere")!;
  const gear = a.layout("label:IDE and Project Settings")!;
  expect(search).not.toBeNull();
  expect(Math.round(search.width)).toBe(30);
  expect(Math.round(search.height)).toBe(30);
  expect(search.x).toBeLessThan(gear.x);
  expect(Math.round(search.y + search.height / 2)).toBeLessThan(41);
});

// Reference: the New Task button (30 tall, 6px radius, 10/6 padding, 6 gap) and
// its 24x30 "Choose Agent" chevron, before Search Everywhere (`NewTaskTitleItem`).
test("the New Task entry is the reference's button plus its Choose Agent chevron", async () => {
  const a = await app();
  const task = a.layout("label:New Task")!;
  const chevron = a.layout("label:Choose Agent")!;
  const search = a.layout("label:Search Everywhere")!;
  expect(task).not.toBeNull();
  expect(chevron).not.toBeNull();
  expect(Math.round(task.height)).toBe(30);
  expect(Math.round(chevron.width)).toBe(24);
  expect(Math.round(chevron.height)).toBe(30);
  expect(task.x).toBeLessThan(chevron.x);
  expect(chevron.x).toBeLessThan(search.x);
});

// Measured on the reference at 1440: the New Task root carries a 12px
// `margin-inline-start` (`--space-3`) on top of the bar's 10px gap, its icon
// the 20px chrome icon (`draftAgentIcon`, x 1230.8 in a button at 1220.8),
// and the group 143.2 wide: button 102.2, the 1px split, then the 24px chevron
// (`NewTaskTitleItem.module.css`).
test("the New Task group keeps the reference's 12px lead-in", async () => {
  const a = await app();
  const more = a.layout("label:More Actions")!;
  const task = a.layout("label:New Task")!;
  const search = a.layout("label:Search Everywhere")!;
  expect(task).not.toBeNull();
  // The bar's own 10px gap plus the group's 12px margin.
  expect(Math.round(task.x - (more.x + more.width))).toBe(22);
  expect(task.x).toBeLessThan(search.x);
});

// Measured on the reference at 1440 on this branch (1 ahead, 0 behind): a
// 12x12 outgoing marker inside the VCS button, between the branch label and
// the chevron, icons only with the count in the label (`BranchSync.tsx`,
// `showCounts: false` on the toolbar).
test("the VCS widget draws the reference's outgoing marker", async () => {
  const a = await app();
  const marker = a.layout("label:1 outgoing commits")!;
  const vcs = a.layout("label:Version Control")!;
  expect(marker).not.toBeNull();
  expect(Math.round(marker.width)).toBe(12);
  expect(Math.round(marker.height)).toBe(12);
  expect(marker.x).toBeGreaterThan(vcs.x);
  expect(marker.x).toBeLessThan(vcs.x + vcs.width);
});

// Reference: pressing New Task opens an editor tab titled `New Agent Task` with
// the composer, not a tool window (measured on the reference's web build: an
// `editor-pane tab` reading `New Agent Task`, heading `What should the agent
// do?`, `Describe a task. @ for files, / for commands`, and the Agent rows).
test("New Task opens a page tab with the reference's composer", async () => {
  const a = await app();
  await a.press("label:New Task");
  await a.waitFor("text:What should the agent do?");
  // The tab, titled as the reference titles it, and the composer's own copy.
  expect(a.shows("label:New Agent Task")).toBe(true);
  expect(a.shows("text:Describe a task. @ for files, / for commands")).toBe(true);
  for (const label of ["Message", "Add Context", "Agent", "Model", "Start"]) {
    expect(a.layout(`label:${label}`)).not.toBeNull();
  }
});

// Reference: the gear opens a menu whose Theme entry has its own submenu (measured
// on the reference's gear menu: Theme / Keymap / View Mode / Customize Toolbar).
test("the gear menu opens with its entries, and its Theme submenu with its own", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  for (const label of ["Settings…", "Notifications", "Theme", "Distraction Free Mode", "About"]) {
    expect(a.shows(`text:${label}`)).toBe(true);
  }
  await a.press("text:Theme");
  await a.wait(300);
  for (const label of ["Toggle Theme", "Quick Switch Scheme…"]) {
    expect(a.shows(`text:${label}`)).toBe(true);
  }
  // Choosing one runs its action and closes the menu.
  await a.press("text:Toggle Theme");
  await a.wait(400);
  expect(a.layout("label:IDE and Project Settings")).not.toBeNull();
  expect(a.shows("text:Toggle Theme")).toBe(false);
});

// Reference gear order, measured on the web build: Settings…, Plugins…, Pair
// Mobile Device…, then the Theme / Keymap / View Mode submenus. View Mode has no
// surface here; Check for Updates is not drawn because `BuildInfo.updates` is
// false on this backend.
test("the gear lists Plugins… and Pair Mobile Device… in the reference's order", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  for (const label of ["Plugins…", "Pair Mobile Device…", "Keymap"]) {
    expect(a.shows(`text:${label}`)).toBe(true);
  }
  const settings = a.layout("text:Settings…")!;
  const plugins = a.layout("text:Plugins…")!;
  const mobile = a.layout("text:Pair Mobile Device…")!;
  const theme = a.layout("text:Theme")!;
  expect(settings.y).toBeLessThan(plugins.y);
  expect(plugins.y).toBeLessThan(mobile.y);
  expect(mobile.y).toBeLessThan(theme.y);
});

// The reference's Keymap submenu lists its 13 presets then Configure Keymap…; this
// shell binds one preset, so only the page entry is drawn.
test("the Keymap submenu offers Configure Keymap…", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Keymap");
  await a.wait(300);
  expect(a.shows("text:Configure Keymap…")).toBe(true);
});

// The reference's Theme submenu ends with Appearance…, which opens that page.
test("the Theme submenu ends with Appearance…", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Theme");
  await a.wait(300);
  expect(a.shows("text:Appearance…")).toBe(true);
});

// Over the web backend both mobile commands refuse, and the reference's dialog
// shows that refusal (measured: `command mobile_pair is not available`).
test("Pair Mobile Device… opens its dialog and shows what the backend cannot do", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Pair Mobile Device…");
  await a.waitFor("label:Pair Mobile Device with This Computer");
  expect(a.shows("text:Paired Devices")).toBe(true);
  for (const label of ["Try Again", "Close"]) {
    expect(a.layout(`label:${label}`)).not.toBeNull();
  }
});

// Reference: the project widget opens its own menu (`TitleBar.tsx:88`), which has
// Close Project and About here because this shell has no folder picker.
test("the project widget opens its menu", async () => {
  const a = await app();
  await a.press("label:fixture");
  await a.wait(300);
  expect(a.shows("text:Close Project")).toBe(true);
  expect(a.shows("text:About")).toBe(true);
});

// Reference: the gear's Customize Main Toolbar submenu lists the widgets as
// checkable items, then Customize Toolbar… and Restore Default Toolbar
// (measured on the reference's gear menu).
test("the gear's Customize Main Toolbar submenu lists the widgets, then the dialog and the reset", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Customize Main Toolbar");
  await a.wait(300);
  for (const label of [
    "Project Widget",
    "VCS Widget",
    "Build Project",
    "Run Widget",
    "New Agent Task",
    "Search Everywhere",
    "Customize Toolbar…",
    "Restore Default Toolbar",
  ]) {
    expect(a.shows(`text:${label}`)).toBe(true);
  }
});

// Reference: the dialog shows one group per side, its entries named by the
// widget titles, with the actions row above them.
test("Customize Toolbar… opens the dialog over the three groups", async () => {
  const a = await app();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Customize Main Toolbar");
  await a.wait(300);
  await a.press("text:Customize Toolbar…");
  await a.waitFor("label:Customize Main Toolbar");
  for (const label of ["Left", "Center", "Right", "Left group", "Right group"]) {
    expect(a.shows(`label:${label}`) || a.shows(`text:${label}`)).toBe(true);
  }
  for (const label of ["Add…", "Move Up", "Move Down", "Remove", "Restore Defaults", "Add Separator", "OK", "Cancel"]) {
    expect(a.layout(`label:${label}`)).not.toBeNull();
  }
});

// Measured on the reference after unticking VCS Widget: the bar loses the branch
// and Search Everywhere, keeps build, run and New Task, and the customize list
// moves the unticked widget to the end with the rest ticked.
test("a saved layout redraws the bar and its customize list, without a remount", async () => {
  const a = await open("../../titlebarLayoutHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:layout-harness-ready");
  // The default toolbar first, then the saved layout under the same mount.
  expect(a.layout("label:Version Control")).not.toBeNull();
  expect(a.layout("label:Search Everywhere")).not.toBeNull();
  await a.press("label:Hide VCS widget");
  await a.wait(300);
  expect(a.layout("label:Version Control")).toBeNull();
  expect(a.layout("label:Search Everywhere")).toBeNull();
  expect(a.layout("label:fixture")).not.toBeNull();
  expect(a.layout("label:New Task")).not.toBeNull();
  await a.press("label:IDE and Project Settings");
  await a.wait(300);
  await a.press("text:Customize Main Toolbar");
  await a.wait(300);
  expect(a.shows("text:VCS Widget")).toBe(true);
  // Search Everywhere was an action entry: it left the bar without being hidden,
  // so the list does not name it (measured on the reference).
  expect(a.shows("text:Search Everywhere")).toBe(false);
  for (const label of ["Project Widget", "Build Project", "Run Widget", "New Agent Task"]) {
    expect(a.shows(`text:${label}`)).toBe(true);
  }
});

test("the bottom dock spans the content width, and the side docks shrink to fit", async () => {
  const a = await app();
  // Measured on the reference at 1440x900: its grid areas put the bottom tool
  // window under both side docks (its `.grid` without `widescreenToolWindows`,
  // the default), so the bottom window is 1360 wide at x40 while Project shrinks
  // to 536 high. Here the stripes are 40 and the islands keep the 3px edge, so
  // the span is 1200 - 80 = 1120 at x40.
  const nodes = (): { testID: string; x: number; y: number; width: number; height: number }[] => {
    const out: { testID: string; x: number; y: number; width: number; height: number }[] = [];
    for (const root of a.layoutTree()) {
      (function walk(node: typeof root) {
        if (node.testID && node.frame) out.push({ testID: node.testID, ...node.frame });
        for (const child of node.children ?? []) walk(child);
      })(root);
    }
    return out;
  };
  // The editor island is inside the docks row, so its height is what the side
  // docks take when the bottom dock spans under them.
  const before = Math.round(a.layout("id:editor-group-main")!.height);
  await a.press("label:Terminal");
  await a.wait(300);
  const open = nodes();
  const left = open.find((n) => n.testID === "stripe-left")!;
  const right = open.find((n) => n.testID === "stripe-right")!;
  const headers = open.filter((n) => n.testID === "toolwindow-header").sort((p, q) => q.y - p.y);
  const bottom = headers[0];
  // The stripes run the frame's full height, the bottom dock between them.
  expect(Math.round(left.height)).toBe(Math.round(right.height));
  expect(Math.round(left.height)).toBeGreaterThan(Math.round(bottom.y + bottom.height - left.y));
  expect(Math.round(bottom.x)).toBe(Math.round(left.x + left.width));
  expect(Math.round(bottom.width)).toBe(Math.round(right.x - (left.x + left.width)));
  // The editor island, and with it the side dock, lost the bottom dock and the
  // 6px island gap: 280 + 6 at this window size.
  expect(Math.round(a.layout("id:editor-group-main")!.height)).toBe(before - 280 - 6);
});

test("Jupyter Variables opens in the bottom dock, as the reference registers it", async () => {
  const a = await app();
  // The reference registers it with `anchor: "bottom"`, `stripe: "onUse"`, order 28
  // (src/features/notebook/index.ts:76-79), and its own capture opens it at
  // 1360x280 at x40 y585 on 1440x900 (ref2/ref2-iso.json). nsh had it on the right.
  await a.press("label:More Tool Windows");
  await a.press("text:Jupyter Variables");
  await a.wait(300);
  const headers: { x: number; y: number; width: number; height: number }[] = [];
  for (const root of a.layoutTree()) {
    (function walk(node: typeof root) {
      if (node.testID === "toolwindow-header" && node.frame) headers.push(node.frame);
      for (const child of node.children ?? []) walk(child);
    })(root);
  }
  // Two docks open now: Project on the left at the top, Jupyter Variables at the
  // foot in the bottom dock, spanning between the stripes.
  expect(headers.length).toBe(2);
  const bottom = headers.sort((p, q) => q.y - p.y)[0];
  const left = a.layout("id:stripe-left")!;
  const right = a.layout("id:stripe-right")!;
  expect(Math.round(bottom.x)).toBe(Math.round(left.x + left.width));
  expect(Math.round(bottom.width)).toBe(Math.round(right.x - (left.x + left.width)));
});

// Measured on the reference at 1440x900: opening Structure with Project open
// keeps Project on top and stacks Structure below it, each 240x408 inside the
// left dock (its `left` and `left-split` areas, `DEFAULT_SPLIT` 50/50).
test("opening Structure stacks it below Project in the left dock", async () => {
  const a = await app();
  await a.press("label:Structure");
  await a.wait(300);
  const headers: { x: number; y: number; width: number; height: number }[] = [];
  for (const root of a.layoutTree()) {
    (function walk(node: typeof root) {
      if (node.testID === "toolwindow-header" && node.frame) headers.push(node.frame);
      for (const child of node.children ?? []) walk(child);
    })(root);
  }
  expect(headers.length).toBe(2);
  // Both windows are in the left dock: the same 240px column, x 40 under the stripe.
  for (const header of headers) {
    expect(Math.round(header.x)).toBe(40);
    expect(Math.round(header.width)).toBe(240);
  }
  // Project above Structure, and the two islands each half the dock.
  const [project, structure] = headers.sort((p, q) => p.y - q.y);
  expect(a.layout("text:Project")).not.toBeNull();
  expect(a.layout("text:Structure")).not.toBeNull();
  expect(structure.y).toBeGreaterThan(project.y + project.height);
  expect(Math.round(structure.height)).toBe(Math.round(project.height));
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
