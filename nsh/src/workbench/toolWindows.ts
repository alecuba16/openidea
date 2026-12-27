import { signal } from "nsh";

/**
 * Tool windows, as the desktop app declares them: id, title, anchor and the
 * stripe they belong to. The list mirrors the `registerToolWindow` calls in
 * `src/features/*` and `src/workbench/activate.ts` (43 distinct windows, ids
 * taken from the call blocks so constants like `DB_TOOL_WINDOW` resolve); this
 * module is the shell's own copy so the native UI can draw stripes before the
 * panels are ported.
 *
 * Port order: a window keeps its id and title here, so its action id
 * (`toolwindow.<id>`) and layout key stay the same as in the reference.
 */
export type Anchor = "left" | "right" | "bottom";

/**
 * Whether the window has a stripe button before anything opened it.
 *
 * `onUse` is the reference's default for the windows most projects never open:
 * they live under the stripe's "…" and get a button the first time one is
 * opened, then stay there. The rest are pinned from the start.
 */
export type StripeDefault = "onUse" | "shown";

export type ToolWindow = {
  id: string;
  title: string;
  anchor: Anchor;
  secondary?: boolean;
  stripe?: StripeDefault;
};

export const toolWindows: ToolWindow[] = [
  { id: "project", title: "Project", anchor: "left" },
  { id: "commit", title: "Commit", anchor: "left" },
  { id: "compare", title: "Compare", anchor: "left" },
  { id: "structure", title: "Structure", anchor: "left", secondary: true },
  { id: "bookmarks", title: "Bookmarks", anchor: "left", secondary: true, stripe: "onUse" },
  { id: "pullRequests", title: "Pull Requests", anchor: "left", stripe: "onUse" },
  { id: "githubIssues", title: "GitHub Issues", anchor: "left", stripe: "onUse" },

  { id: "database", title: "Database", anchor: "right", stripe: "onUse" },
  { id: "endpoints", title: "Endpoints", anchor: "right" },
  { id: "coverage", title: "Coverage", anchor: "right", stripe: "onUse" },
  { id: "notifications", title: "Notifications", anchor: "right" },
  { id: "agents", title: "Agents", anchor: "right" },
  { id: "plots", title: "Plots", anchor: "right", stripe: "onUse" },
  { id: "remoteHost", title: "Remote Host", anchor: "right", stripe: "onUse" },
  { id: "hierarchy", title: "Hierarchy", anchor: "right", stripe: "onUse" },
  { id: "documentation", title: "Documentation", anchor: "right", secondary: true, stripe: "onUse" },

  { id: "terminal", title: "Terminal", anchor: "bottom" },
  { id: "run", title: "Run", anchor: "bottom", stripe: "onUse" },
  { id: "unitTests", title: "Unit Tests", anchor: "bottom", stripe: "onUse" },
  { id: "pythonConsole", title: "Python Console", anchor: "bottom", stripe: "onUse" },
  { id: "pythonPackages", title: "Python Packages", anchor: "bottom", stripe: "onUse" },
  { id: "debug", title: "Debug", anchor: "bottom", stripe: "onUse" },
  { id: "build", title: "Build", anchor: "bottom", stripe: "onUse" },
  { id: "problems", title: "Problems", anchor: "bottom" },
  { id: "usages", title: "Find Usages", anchor: "bottom", stripe: "onUse" },
  { id: "find", title: "Find", anchor: "bottom", stripe: "onUse" },
  { id: "git", title: "Git", anchor: "bottom" },
  { id: "todo", title: "TODO", anchor: "bottom", stripe: "onUse" },
  { id: "services", title: "Services", anchor: "bottom", stripe: "onUse" },
  { id: "databaseOutput", title: "Database Output", anchor: "bottom", stripe: "onUse" },
  { id: "profiler", title: "Profiler", anchor: "bottom", stripe: "onUse" },
  { id: "inspection", title: "Inspection Results", anchor: "bottom", stripe: "onUse" },
  { id: "duplicates", title: "Duplicates", anchor: "bottom", stripe: "onUse" },
  { id: "remote.ports", title: "Ports", anchor: "bottom", stripe: "onUse" },
  { id: "maven", title: "Maven", anchor: "right" },
  { id: "gradle", title: "Gradle", anchor: "right" },
  { id: "sbt", title: "sbt", anchor: "right" },
  { id: "unityProject", title: "Unity Project", anchor: "right" },
  { id: "flutter-widget-preview", title: "Flutter Widget Preview", anchor: "right", stripe: "onUse" },
  { id: "flutter-deep-links", title: "Flutter Deep Links", anchor: "right", stripe: "onUse" },
  { id: "flutter-devtools", title: "Flutter DevTools", anchor: "right", stripe: "onUse" },
  { id: "flutter-devtools-extensions", title: "Flutter DevTools Extensions", anchor: "right", stripe: "onUse" },
  { id: "flutter-inspector", title: "Flutter Inspector", anchor: "right" },
  { id: "flutter-property-editor", title: "Flutter Property Editor", anchor: "right", stripe: "onUse" },
  { id: "jupyterVariables", title: "Jupyter Variables", anchor: "right", stripe: "onUse" },
  { id: "nuget", title: "NuGet Packages", anchor: "bottom", stripe: "onUse" },
  { id: "logcat", title: "Logcat", anchor: "bottom", stripe: "onUse" },
  { id: "githubActions", title: "GitHub Actions", anchor: "bottom", stripe: "onUse" },
  { id: "graphql", title: "GraphQL", anchor: "bottom", stripe: "onUse" },
  { id: "notebook", title: "Notebook", anchor: "right", stripe: "onUse" },
];

export const byId = (id: string) => toolWindows.find((w) => w.id === id);

/**
 * The user's stripe choices, by window id: `true` keeps a button the window did
 * not have by default, `false` removes one it had. Unset falls back to the
 * window's own default.
 */
export const stripeButtons = signal<Readonly<Record<string, boolean>>>({});

/** Whether `window` has a stripe button: the user's choice, else its default. */
export function hasStripeButton(window: ToolWindow): boolean {
  return stripeButtons()[window.id] ?? window.stripe !== "onUse";
}

/**
 * Which stripe carries the "…". The reference puts it on the left and lets the
 * user move it with `toolwindow.moveMore`; one button, never both.
 */
export const moreSide = signal<"left" | "right">("left");

export function toggleMoreSide() {
  moreSide.update((s) => (s === "left" ? "right" : "left"));
}

/** Puts the window's button on the stripe, as opening it does in the reference. */
export function pinStripeButton(id: string) {
  if (stripeButtons()[id] === true) return;
  stripeButtons.update((s) => ({ ...s, [id]: true }));
}

/** Takes the button off the stripe; the window moves back under the "…". */
export function unpinStripeButton(id: string) {
  if (stripeButtons()[id] === false) return;
  stripeButtons.update((s) => ({ ...s, [id]: false }));
}

/**
 * The buttons one vertical stripe carries, in the reference's two groups.
 *
 * IDEA's New UI has no horizontal stripe: a bottom window's button lives at the
 * foot of BOTH vertical stripes (`lowerSlot`, below the spacer), and a
 * `secondary` bottom window is the right stripe's half of that group. So the
 * left stripe is the left windows then the bottom ones, and the right stripe is
 * the right windows then the secondary bottom ones.
 *
 * Only windows with a button take part: the rest wait under the "…", so this
 * returns what a stripe draws rather than the whole catalogue.
 */
export function stripe(side: "left" | "right"): ToolWindow[] {
  // The reference's three slots per stripe: the side's own windows, the split
  // group (its `secondary` ones) and the bottom windows (`bottom`, or
  // `bottom-split` on the right stripe). Dropping the split group loses real
  // entry points (Structure, Bookmarks, Documentation), so it is not optional.
  const at = (anchor: Anchor, secondary: boolean) =>
    toolWindows.filter((w) => w.anchor === anchor && !!w.secondary === secondary && hasStripeButton(w));
  return side === "left"
    ? [...at("left", false), ...at("left", true), ...at("bottom", false)]
    : [...at("right", false), ...at("right", true), ...at("bottom", true)];
}

/** The windows with no button right now, for the stripe's "…" menu. */
export function hiddenWindows(): ToolWindow[] {
  return toolWindows.filter((w) => !hasStripeButton(w));
}
