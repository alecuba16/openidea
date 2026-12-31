/** The session list's pure rules: naming, adding, closing, focus and kill set. */
import { expect, test } from "nsh/test";
import {
  addSession,
  nextSessionName,
  reconcilePlan,
  removeSessionAt,
  resetSessions,
  selectionAfterClose,
  sessions,
  type TerminalSession,
} from "./terminalSessions";

const session = (id: number | null, title: string, cwd = "/repo", key = 1): TerminalSession => ({
  id,
  title,
  cwd,
  key,
});

test("nextSessionName numbers the second and third of one base", () => {
  expect(nextSessionName([], "Local")).toBe("Local");
  expect(nextSessionName(["Local"], "Local")).toBe("Local (2)");
  expect(nextSessionName(["Local", "Local (2)"], "Local")).toBe("Local (3)");
  expect(nextSessionName(["Local"], "bash")).toBe("bash");
});

test("addSession numbers the title and hands out fresh keys", () => {
  const first = addSession([], { id: null, title: "Local", cwd: "/repo" });
  expect(first.title).toBe("Local");
  const second = addSession([first], { id: null, title: "Local", cwd: "/repo" });
  expect(second.title).toBe("Local (2)");
  expect(second.key).not.toBe(first.key);
});

test("selectionAfterClose lands on the neighbour, null after the last one", () => {
  const list = [session(1, "a", "/repo", 1), session(2, "b", "/repo", 2), session(3, "c", "/repo", 3)];
  expect(selectionAfterClose(list, 0)?.key).toBe(2);
  expect(selectionAfterClose(list, 1)?.key).toBe(3);
  expect(selectionAfterClose(list, 2)?.key).toBe(2);
  expect(selectionAfterClose([session(1, "a")], 0)).toBe(null);
});

test("removeSessionAt drops the session and picks the neighbour", () => {
  const list = [session(1, "a", "/repo", 1), session(2, "b", "/repo", 2), session(3, "c", "/repo", 3)];
  const middle = removeSessionAt(list, 1);
  expect(middle.removed?.id).toBe(2);
  expect(middle.list.map((s) => s.id)).toEqual([1, 3]);
  expect(middle.selected?.key).toBe(3);

  const first = removeSessionAt(list, 0);
  expect(first.selected?.key).toBe(2);

  const last = removeSessionAt(list, 2);
  expect(last.selected?.key).toBe(2);

  const miss = removeSessionAt(list, 5);
  expect(miss.removed).toBe(null);
  expect(miss.list).toHaveLength(3);
  expect(miss.selected).toBe(null);
});

test("removeSessionAt returns no selection when the last session closes", () => {
  const only = removeSessionAt([session(1, "a")], 0);
  expect(only.list).toEqual([]);
  expect(only.selected).toBe(null);
  expect(only.removed?.id).toBe(1);
});

test("reconcilePlan binds the ids the strip lists and attaches only the rest", () => {
  const listed = [session(1, "Local", "/repo", 1), session(2, "Local (2)", "/repo", 2)];
  const plan = reconcilePlan(listed, [{ id: 2 }, { id: 5 }]);
  expect(plan.ops).toEqual([
    { kind: "bind", session: listed[1] },
    { kind: "attach", info: { id: 5 } },
  ]);
  expect(plan.stale).toEqual([listed[0]]);
});

test("reconcilePlan with every id already in the strip adds no tab and nothing goes stale", () => {
  const listed = [session(1, "Local", "/repo", 1), session(2, "Local (2)", "/repo", 2)];
  const plan = reconcilePlan(listed, [{ id: 1 }, { id: 2 }]);
  expect(plan.ops.every((op) => op.kind === "bind")).toBe(true);
  expect(plan.stale).toEqual([]);
});

test("reconcilePlan leaves a spawn still in flight and a fresh strip alone", () => {
  const pending = session(null, "Local (3)", "/repo", 3);
  const plan = reconcilePlan([pending], []);
  expect(plan.ops).toEqual([]);
  expect(plan.stale).toEqual([]);
});

test("reconcilePlan over an empty strip attaches every wire session", () => {
  const plan = reconcilePlan([], [{ id: 9 }]);
  expect(plan.ops).toEqual([{ kind: "attach", info: { id: 9 } }]);
});

test("resetSessions empties the strip and its selection", () => {
  sessions.set([session(1, "a")]);
  resetSessions();
  expect(sessions()).toEqual([]);
});
