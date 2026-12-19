/**
 * Tool windows, as the desktop app declares them: id, title, anchor and the
 * stripe they belong to. The list mirrors `registerToolWindow` call sites in
 * `src/features/*` (49 windows); this module is the shell's own copy so the
 * native UI can draw stripes before the panels are ported.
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
  { id: "logcat", title: "Logcat", anchor: "bottom" },
];

export const byId = (id: string) => toolWindows.find((w) => w.id === id);

/** Windows of one anchor, in stripe order (primary before the split group). */
export function stripe(anchor: Anchor): ToolWindow[] {
  return toolWindows.filter((w) => w.anchor === anchor);
}
