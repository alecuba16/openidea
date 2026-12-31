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
  /**
   * Its place within its stripe group, as the reference's `registerToolWindow`
   * sets it: a group draws by ascending order, then by title. Ported so the
   * button order matches (Notifications, Agents, Endpoints, not alphabetical).
   */
  order?: number;
  /**
   * Only some projects use this window, so its button waits for the backend to
   * say the open project has it. The reference registers these windows at all
   * only while the project matches: Maven, Gradle and sbt while `build_model`
   * reports that build system, Unity Project while `project_current.unity` is
   * set, the Flutter windows while the root `pubspec.yaml` depends on Flutter.
   */
  appliesToProject?: boolean;
};

export const toolWindows: ToolWindow[] = [
  { id: "project", title: "Project", anchor: "left", order: 0 },
  { id: "commit", title: "Commit", anchor: "left", order: 1 },
  // `onUse` because the tool compares two files: the reference hides it until
  // something is comparable, so it has no button in a fresh project.
  { id: "compare", title: "Compare", anchor: "left", stripe: "onUse", order: 2 },
  { id: "structure", title: "Structure", anchor: "left", secondary: true, order: 20 },
  { id: "bookmarks", title: "Bookmarks", anchor: "left", secondary: true, stripe: "onUse", order: 30 },
  { id: "pullRequests", title: "Pull Requests", anchor: "left", stripe: "onUse", order: 2 },
  { id: "githubIssues", title: "GitHub Issues", anchor: "left", stripe: "onUse", order: 3 },

  { id: "database", title: "Database", anchor: "right", stripe: "onUse", order: 20 },
  { id: "endpoints", title: "Endpoints", anchor: "right", order: 45 },
  { id: "coverage", title: "Coverage", anchor: "right", stripe: "onUse", order: 30 },
  { id: "notifications", title: "Notifications", anchor: "right", order: 0 },
  { id: "agents", title: "Agents", anchor: "right", order: 0.5 },
  { id: "plots", title: "Plots", anchor: "right", stripe: "onUse", order: 100 },
  { id: "remoteHost", title: "Remote Host", anchor: "right", stripe: "onUse", order: 30 },
  { id: "hierarchy", title: "Hierarchy", anchor: "right", stripe: "onUse", order: 40 },
  { id: "documentation", title: "Documentation", anchor: "right", secondary: true, stripe: "onUse", order: 90 },

  { id: "terminal", title: "Terminal", anchor: "bottom", order: 10 },
  { id: "run", title: "Run", anchor: "bottom", stripe: "onUse", order: 5 },
  { id: "unitTests", title: "Unit Tests", anchor: "bottom", stripe: "onUse", order: 7 },
  { id: "pythonConsole", title: "Python Console", anchor: "bottom", stripe: "onUse", order: 27 },
  { id: "pythonPackages", title: "Python Packages", anchor: "bottom", stripe: "onUse", order: 28 },
  { id: "debug", title: "Debug", anchor: "bottom", stripe: "onUse", order: 20 },
  { id: "build", title: "Build", anchor: "bottom", stripe: "onUse", order: 6 },
  { id: "problems", title: "Problems", anchor: "bottom", order: 30 },
  { id: "usages", title: "Find Usages", anchor: "bottom", stripe: "onUse", order: 35 },
  { id: "find", title: "Find", anchor: "bottom", stripe: "onUse", order: 5 },
  { id: "git", title: "Git", anchor: "bottom", order: 50 },
  { id: "todo", title: "TODO", anchor: "bottom", stripe: "onUse", order: 40 },
  { id: "services", title: "Services", anchor: "bottom", stripe: "onUse", order: 8 },
  { id: "databaseOutput", title: "Database Output", anchor: "bottom", stripe: "onUse", order: 9 },
  { id: "profiler", title: "Profiler", anchor: "bottom", stripe: "onUse", order: 25 },
  { id: "inspection", title: "Inspection Results", anchor: "bottom", stripe: "onUse", order: 36 },
  { id: "duplicates", title: "Duplicates", anchor: "bottom", stripe: "onUse", order: 37 },
  { id: "remote.ports", title: "Ports", anchor: "bottom", stripe: "onUse", order: 40 },
  { id: "maven", title: "Maven", anchor: "right", appliesToProject: true, order: 10 },
  { id: "gradle", title: "Gradle", anchor: "right", appliesToProject: true, order: 11 },
  { id: "sbt", title: "sbt", anchor: "right", appliesToProject: true, order: 12 },
  { id: "unityProject", title: "Unity Project", anchor: "right", appliesToProject: true, order: 32 },
  {
    id: "flutter-widget-preview",
    title: "Flutter Widget Preview",
    anchor: "right",
    stripe: "onUse",
    appliesToProject: true,
    order: 45,
  },
  {
    id: "flutter-deep-links",
    title: "Flutter Deep Links",
    anchor: "right",
    stripe: "onUse",
    appliesToProject: true,
    order: 40,
  },
  {
    id: "flutter-devtools",
    title: "Flutter DevTools",
    anchor: "right",
    stripe: "onUse",
    appliesToProject: true,
    order: 41,
  },
  {
    id: "flutter-devtools-extensions",
    title: "Flutter DevTools Extensions",
    anchor: "right",
    stripe: "onUse",
    appliesToProject: true,
    order: 42,
  },
  { id: "flutter-inspector", title: "Flutter Inspector", anchor: "right", appliesToProject: true, order: 43 },
  {
    id: "flutter-property-editor",
    title: "Flutter Property Editor",
    anchor: "right",
    stripe: "onUse",
    appliesToProject: true,
    order: 44,
  },
  { id: "jupyterVariables", title: "Jupyter Variables", anchor: "bottom", stripe: "onUse", order: 28 },
  { id: "nuget", title: "NuGet Packages", anchor: "bottom", stripe: "onUse", order: 29 },
  { id: "logcat", title: "Logcat", anchor: "bottom", stripe: "onUse", order: 26 },
  { id: "githubActions", title: "GitHub Actions", anchor: "bottom", stripe: "onUse", order: 38 },
  { id: "graphql", title: "GraphQL", anchor: "bottom", stripe: "onUse", order: 49 },
  { id: "notebook", title: "Notebook", anchor: "right", stripe: "onUse", order: 100 },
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
 * Project-gated windows the open project does not have, as the backend reports
 * it. They get no stripe button and no place under the "…": the reference does
 * not register them at all in that project.
 */
export const unavailable = signal<ReadonlySet<string>>(new Set());

/** Whether `window` belongs in the stripe or the "…" for the open project. */
export function appliesToProject(window: ToolWindow): boolean {
  return !unavailable().has(window.id);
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
    toolWindows
      .filter((w) => w.anchor === anchor && !!w.secondary === secondary && appliesToProject(w) && hasStripeButton(w))
      .sort((a, b) => (a.order ?? 100) - (b.order ?? 100) || a.title.localeCompare(b.title));
  return side === "left"
    ? [...at("left", false), ...at("left", true), ...at("bottom", false)]
    : [...at("right", false), ...at("right", true), ...at("bottom", true)];
}

/** The windows with no button right now, for the stripe's "…" menu. */
export function hiddenWindows(): ToolWindow[] {
  return toolWindows
    .filter((w) => appliesToProject(w) && !hasStripeButton(w))
    .sort((a, b) => a.title.localeCompare(b.title));
}
