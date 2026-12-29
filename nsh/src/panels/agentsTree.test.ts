/**
 * The session tree's grouping, as the reference's status-grouped task list
 * builds it: `GROUPS`' attention order, sessions under their group, empty
 * groups not shown.
 */
import { expect, test } from "nsh/test";
import { buildSessionTree, GROUPS, groupOf } from "./agentsTree";
import type { AgentTask } from "./agentsModel";

function task(id: string, status: AgentTask["status"], title = `${id} title`): AgentTask {
  return {
    id,
    title,
    provider: "test",
    model: null,
    status,
    isolation: "local",
    branch: null,
    error: null,
    usage: null,
    config: [],
  };
}

test("GROUPS keeps the reference's attention order", () => {
  expect(GROUPS.map((g) => g.label)).toEqual([
    "Needs Input",
    "Failed",
    "Usage Limit",
    "Running",
    "Ready to Review",
    "Archived",
  ]);
});

test("groupOf sorts starting into Running, as the reference's groupStatus", () => {
  expect(groupOf("starting")).toBe("Running");
  expect(groupOf("running")).toBe("Running");
  expect(groupOf("needsInput")).toBe("Needs Input");
  expect(groupOf("archived")).toBe("Archived");
});

test("buildSessionTree nests each session under its status group, in attention order", () => {
  const tree = buildSessionTree([
    task("t3", "ready"),
    task("t1", "needsInput"),
    task("t2", "starting"),
    task("t4", "archived"),
    task("t5", "failed"),
  ]);
  expect(tree.map((g) => g.id)).toEqual(["g:needsInput", "g:failed", "g:running", "g:ready", "g:archived"]);
  const [needsInput, failed, running, ready, archived] = tree;
  expect(needsInput.children?.map((t) => t.id)).toEqual(["t1"]);
  expect(failed.children?.map((t) => t.id)).toEqual(["t5"]);
  expect(running.children?.map((t) => t.id)).toEqual(["t2"]);
  expect(ready.children?.map((t) => t.id)).toEqual(["t3"]);
  expect(archived.children?.map((t) => t.id)).toEqual(["t4"]);
});

test("buildSessionTree drops a group with no session", () => {
  const tree = buildSessionTree([task("t1", "ready")]);
  expect(tree.map((g) => g.id)).toEqual(["g:ready"]);
});

test("buildSessionTree labels a session without a title New task, as the reference does", () => {
  const tree = buildSessionTree([task("t1", "ready", "")]);
  expect(tree[0]?.children?.[0]?.label).toBe("New task");
});
