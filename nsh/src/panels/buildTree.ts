/**
 * The Build tree's pure shape: the build's root, its files with messages
 * (errors first) and the messages about the build itself, as the reference's
 * `rootChildren` nesting reads. Separate so the grouping is testable without
 * a backend.
 */
import type { TreeItem } from "nsh/base";

export type Severity = "error" | "warning" | "info" | "hint";

export type BuildMessage = {
  severity: Severity;
  text: string;
  path: string | null;
  range: { start: { line: number; col: number }; end: { line: number; col: number } } | null;
  code: string | null;
};

/** The root row's id, as the reference's `ROOT_KEY`. */
export const ROOT_ID = "build:root";

const RANK: Record<Severity, number> = { error: 0, warning: 1, info: 2, hint: 3 };

/**
 * The files the messages group into, worst file first, then the messages about
 * the build itself. The reference sorts a file's messages by position, worst
 * severity last; so does this.
 */
export function fileGroups(messages: readonly BuildMessage[]): { path: string; messages: BuildMessage[] }[] {
  const byFile = new Map<string, BuildMessage[]>();
  for (const m of messages) {
    if (!m.path) continue;
    const list = byFile.get(m.path);
    if (list) list.push(m);
    else byFile.set(m.path, [m]);
  }
  const files = [...byFile.entries()].map(([path, list]) => {
    const sorted = [...list].sort(
      (a, b) =>
        (a.range?.start.line ?? 0) - (b.range?.start.line ?? 0) ||
        (a.range?.start.col ?? 0) - (b.range?.start.col ?? 0) ||
        RANK[a.severity] - RANK[b.severity],
    );
    return { path, messages: sorted };
  });
  const worst = (f: { messages: BuildMessage[] }) => Math.min(...f.messages.map((m) => RANK[m.severity]));
  return files.sort((a, b) => worst(a) - worst(b) || a.path.localeCompare(b.path));
}

/** One message row's id: its file and place in it, so repeats stay two rows. */
export function messageId(path: string | null, at: number): string {
  return `b:${path ?? ""}:${at}`;
}

/**
 * The tree the panel draws: root > file > message, the build's own messages
 * as the root's direct children, as the reference's tree nests.
 */
export function buildItems(title: string, messages: readonly BuildMessage[]): TreeItem[] {
  const general: TreeItem[] = [];
  let generalAt = 0;
  const files = fileGroups(messages).map((group) => ({
    id: `b:file:${group.path}`,
    label: group.path.split("/").pop() ?? group.path,
    children: group.messages.map((m, at) => ({
      id: messageId(group.path, at),
      label: m.text,
    })),
  }));
  for (const m of messages) {
    if (m.path) continue;
    general.push({ id: messageId(null, generalAt++), label: m.text });
  }
  return [{ id: ROOT_ID, label: title, children: [...files, ...general] }];
}
