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

export type ToolWindow = {
  id: string;
  title: string;
  anchor: Anchor;
  secondary?: boolean;
};

export const toolWindows: ToolWindow[] = [
  { id: "project", title: "Project", anchor: "left" },
  { id: "commit", title: "Commit", anchor: "left" },
  { id: "compare", title: "Compare", anchor: "left" },
  { id: "structure", title: "Structure", anchor: "left", secondary: true },
  { id: "bookmarks", title: "Bookmarks", anchor: "left", secondary: true },
  { id: "pullRequests", title: "Pull Requests", anchor: "left" },
  { id: "githubIssues", title: "GitHub Issues", anchor: "left" },

  { id: "database", title: "Database", anchor: "right" },
  { id: "endpoints", title: "Endpoints", anchor: "right" },
  { id: "coverage", title: "Coverage", anchor: "right" },
  { id: "notifications", title: "Notifications", anchor: "right" },
  { id: "agents", title: "Agents", anchor: "right" },
  { id: "plots", title: "Plots", anchor: "right" },
  { id: "remoteHost", title: "Remote Host", anchor: "right" },
  { id: "hierarchy", title: "Hierarchy", anchor: "right" },
  { id: "documentation", title: "Documentation", anchor: "right", secondary: true },

  { id: "terminal", title: "Terminal", anchor: "bottom" },
  { id: "run", title: "Run", anchor: "bottom" },
  { id: "unitTests", title: "Unit Tests", anchor: "bottom" },
  { id: "pythonConsole", title: "Python Console", anchor: "bottom" },
  { id: "pythonPackages", title: "Python Packages", anchor: "bottom" },
  { id: "debug", title: "Debug", anchor: "bottom" },
  { id: "build", title: "Build", anchor: "bottom" },
  { id: "problems", title: "Problems", anchor: "bottom" },
  { id: "usages", title: "Find Usages", anchor: "bottom" },
  { id: "find", title: "Find", anchor: "bottom" },
  { id: "git", title: "Git", anchor: "bottom" },
  { id: "todo", title: "TODO", anchor: "bottom" },
  { id: "services", title: "Services", anchor: "bottom" },
  { id: "databaseOutput", title: "Database Output", anchor: "bottom" },
  { id: "profiler", title: "Profiler", anchor: "bottom" },
  { id: "inspection", title: "Inspection Results", anchor: "bottom" },
  { id: "duplicates", title: "Duplicates", anchor: "bottom" },
  { id: "remote.ports", title: "Ports", anchor: "bottom" },
  { id: "maven", title: "Maven", anchor: "right" },
  { id: "gradle", title: "Gradle", anchor: "right" },
  { id: "sbt", title: "sbt", anchor: "right" },
  { id: "unityProject", title: "Unity Project", anchor: "right" },
  { id: "flutter-widget-preview", title: "Flutter Widget Preview", anchor: "right" },
  { id: "flutter-deep-links", title: "Flutter Deep Links", anchor: "right" },
  { id: "flutter-devtools", title: "Flutter DevTools", anchor: "right" },
  { id: "flutter-devtools-extensions", title: "Flutter DevTools Extensions", anchor: "right" },
  { id: "flutter-inspector", title: "Flutter Inspector", anchor: "right" },
  { id: "flutter-property-editor", title: "Flutter Property Editor", anchor: "right" },
  { id: "jupyterVariables", title: "Jupyter Variables", anchor: "right" },
  { id: "nuget", title: "NuGet Packages", anchor: "bottom" },
  { id: "logcat", title: "Logcat", anchor: "bottom" },
  { id: "githubActions", title: "GitHub Actions", anchor: "bottom" },
  { id: "graphql", title: "GraphQL", anchor: "bottom" },
  { id: "notebook", title: "Notebook", anchor: "right" },
];

export const byId = (id: string) => toolWindows.find((w) => w.id === id);

/**
 * The buttons one vertical stripe carries, in the reference's two groups.
 *
 * IDEA's New UI has no horizontal stripe: a bottom window's button lives at the
 * foot of BOTH vertical stripes (`lowerSlot`, below the spacer), and a
 * `secondary` bottom window is the right stripe's half of that group. So the
 * left stripe is the left windows then the bottom ones, and the right stripe is
 * the right windows then the secondary bottom ones.
 */
export function stripe(side: "left" | "right"): ToolWindow[] {
  // The reference's three slots per stripe: the side's own windows, the split
  // group (its `secondary` ones) and the bottom windows (`bottom`, or
  // `bottom-split` on the right stripe). Dropping the split group loses real
  // entry points (Structure, Bookmarks, Documentation), so it is not optional.
  const at = (anchor: Anchor, secondary: boolean) =>
    toolWindows.filter((w) => w.anchor === anchor && !!w.secondary === secondary);
  return side === "left"
    ? [...at("left", false), ...at("left", true), ...at("bottom", false)]
    : [...at("right", false), ...at("right", true), ...at("bottom", true)];
}
