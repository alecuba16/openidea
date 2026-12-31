/**
 * `welcome.recentProjects` ("Manage Projects…"), the wave's lane 4: the
 * reference's File › Open Recent chooser over `recent_projects`
 * (`src/features/welcome/index.ts:28-36`, the popup at
 * `RecentProjectsPopup.tsx:19-43` with its "Recent Projects" header and the
 * current project excluded), reduced to this port's chooser-plus-open shape:
 * `pickOne` offers the rows, `openProject` switches through `open_project`.
 *
 * Registration and row building are unit tests; the chooser's own walk (the
 * picker, the pick, the wire's `open_project`) runs through the harness
 * `welcomeHarness.tsx`, as `shellMenus.test.ts` drives its menu ids: a picker
 * cannot be driven from a unit test, and the harness can type and submit.
 */
import { expect, open, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { registerWelcomeActions, recentRows, type RecentProject } from "./welcome";

const recents: RecentProject[] = [
  { path: "/p/app", name: "app", openedAtMs: 30, branch: "main", missing: false },
  { path: "/p/current", name: "current", openedAtMs: 20, branch: null, missing: false },
  { path: "/p/gone", name: "gone", openedAtMs: 10, branch: null, missing: true },
];

test("registers welcome.recentProjects with the reference's title", () => {
  const undo = registerWelcomeActions();
  expect(getAction("welcome.recentProjects")?.id).toBe("welcome.recentProjects");
  expect(getAction("welcome.recentProjects")?.title).toBe("Manage Projects…");
  undo();
  expect(getAction("welcome.recentProjects")).toBeUndefined();
});

test("recentRows keeps the server's newest-first order and hides the open project", () => {
  // A trailing slash is the same folder, as `sameRoot` reads pickers' paths.
  const rows = recentRows(recents, "/p/current/");
  expect(rows.map((r) => r.label)).toEqual(["app", "gone"]);
  expect(rows.map((r) => r.value)).toEqual(["/p/app", "/p/gone"]);
  // Nothing open hides nothing: the welcome screen's own case.
  expect(recentRows(recents, null)).toHaveLength(3);
});

test("a row carries the path and branch, and a missing project says so", () => {
  const rows = recentRows(recents, "/p/current");
  expect(rows[0]?.detail).toBe("/p/app (main)");
  // The reference's own unavailable wording, from its `unavailableTitle`.
  expect(rows[1]?.detail).toBe("/p/gone (unavailable)");
});

/** The harness run: the app world, where the picker and notifications draw. */
async function app() {
  const a = await open("../../welcomeHarness.tsx", { width: 1000, height: 700 });
  await a.waitFor("id:welcome-harness-ready");
  return a;
}

test("the chooser offers the recent projects and opens the picked one", async () => {
  const a = await app();
  await a.press("label:Run welcome.recentProjects");
  await a.waitFor("text:Recent Projects");
  // The open project is not offered; the other two rows are.
  expect(a.shows("text:app")).toBe(true);
  expect(a.shows("text:gone")).toBe(true);
  expect(a.shows("text:current")).toBe(false);
  // The query narrows, Enter picks, and the switch goes over the wire.
  await a.type("label:Recent Projects", "app");
  await a.submit("label:Recent Projects");
  await a.waitUntil(() => a.texts().some((t) => t.startsWith("open_project:")));
  expect(a.texts().some((t) => t === 'open_project:{"path":"/p/app"}')).toBe(true);
  await a.waitFor("text:Project switched");
});

test("an empty list says so instead of opening a picker", async () => {
  const a = await app();
  await a.press("label:Recents empty");
  await a.press("label:Run welcome.recentProjects");
  await a.waitFor("text:No recent projects");
  expect(a.shows("text:Recent Projects")).toBe(false);
});

test("a refused recent_projects reports the error, not a picker", async () => {
  const a = await app();
  await a.press("label:Recents refuse");
  await a.press("label:Run welcome.recentProjects");
  await a.waitFor("text:the recent list was refused");
  expect(a.shows("text:Recent Projects")).toBe(false);
});
