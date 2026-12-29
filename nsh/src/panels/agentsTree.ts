/**
 * The session tree's grouping, ported from the reference AgentsView's
 * `GROUPS` / `groupStatus`: one folder per status group, in its attention
 * order (what waits for the user first), each session under its group.
 */
import type { TreeItem } from "nsh/base";
import type { AgentStatus, AgentTask } from "./agentsModel";

/** The reference's `GROUPS`, in its attention order: what waits for the user first. */
export const GROUPS: ReadonlyArray<{ status: string; label: string; statuses: AgentStatus[] }> = [
  { status: "needsInput", label: "Needs Input", statuses: ["needsInput"] },
  { status: "failed", label: "Failed", statuses: ["failed"] },
  { status: "limited", label: "Usage Limit", statuses: ["limited"] },
  { status: "running", label: "Running", statuses: ["running", "starting"] },
  { status: "ready", label: "Ready to Review", statuses: ["ready"] },
  { status: "archived", label: "Archived", statuses: ["archived"] },
];

/** The group a task shows in, as the reference's `groupStatus` picks it (`starting` runs). */
export function groupOf(status: AgentStatus): string {
  return GROUPS.find((g) => g.statuses.includes(status))?.label ?? "Ready to Review";
}

/** The tasks as the reference's task tree: a group per status, its sessions under it; a group with no session does not show. */
export function buildSessionTree(tasks: readonly AgentTask[]): TreeItem[] {
  return GROUPS.flatMap((group) => {
    const children = tasks
      .filter((t) => groupOf(t.status) === group.label)
      .map((t) => ({ id: t.id, label: t.title || "New task" }));
    return children.length > 0 ? [{ id: `g:${group.status}`, label: group.label, children }] : [];
  });
}
