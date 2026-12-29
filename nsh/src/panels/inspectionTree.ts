/**
 * The Inspection Results tree's pure shape: severity > inspection > file >
 * problem, the reference's `buildInspectionNodes` nesting with severity
 * groups on (its default). Separate so the grouping is testable without a
 * backend.
 */
import type { TreeItem } from "nsh/base";

export type Severity = "error" | "warning" | "info" | "hint";
export type Pos = { line: number; col: number };
export type Diagnostic = {
  range: { start: Pos; end: Pos };
  severity: Severity;
  message: string;
  source: string | null;
  code: string | null;
};

/** A file's problems, in the order the run reported them. */
export type InspectedFile = { path: string; relPath: string; diagnostics: Diagnostic[] };

export const SEVERITY_LABEL: Record<Exclude<Severity, "hint">, string> = {
  error: "Errors",
  warning: "Warnings",
  info: "Weak warnings and hints",
};

/** The dot each severity draws, as the Problems window's dots do. */
export const SEVERITY_DOT: Record<Severity, string> = {
  error: "bg-danger",
  warning: "bg-warning",
  info: "bg-info",
  hint: "bg-fg-muted",
};

/** Hint rides with info, as the reference's `severityKey` folds it. */
export function severityKey(d: Diagnostic): "error" | "warning" | "info" {
  return d.severity === "hint" ? "info" : d.severity;
}

/** `source` or `source(code)`, the reference's `kindOf`: what check reported it. */
export function kindOf(d: Diagnostic): string {
  const source = d.source || "Language server";
  return d.code ? `${source}(${d.code})` : source;
}

export type InspectionNode = {
  id: string;
  kind: "severity" | "inspection" | "file" | "problem";
  label: string;
  severity: "error" | "warning" | "info";
  count: number;
  path: string | null;
  d: Diagnostic | null;
  children: InspectionNode[];
};

/**
 * The reference's three-level tree under severity groups: severity >
 * inspection > file > problem, severities worst first, kinds by count then
 * name, files and problems by position.
 */
export function inspectionNodes(files: readonly InspectedFile[]): InspectionNode[] {
  const tree = new Map<"error" | "warning" | "info", Map<string, Map<string, Diagnostic[]>>>();
  for (const file of files) {
    for (const d of file.diagnostics) {
      const sev = severityKey(d);
      let kinds = tree.get(sev);
      if (!kinds) tree.set(sev, (kinds = new Map()));
      const kind = kindOf(d);
      let byFile = kinds.get(kind);
      if (!byFile) kinds.set(kind, (byFile = new Map()));
      const list = byFile.get(file.path);
      if (list) list.push(d);
      else byFile.set(file.path, [d]);
    }
  }
  const order: Array<"error" | "warning" | "info"> = ["error", "warning", "info"];
  const pos = (d: Diagnostic) => d.range.start.line * 1e6 + d.range.start.col;
  const out: InspectionNode[] = [];
  for (const severity of order) {
    const kinds = tree.get(severity);
    if (!kinds) continue;
    const inspectionNodes: InspectionNode[] = [...kinds.entries()]
      .map(([kind, byFile], i) => {
        const fileNodes: InspectionNode[] = [...byFile.entries()]
          .map(([path, list]) => ({
            id: `k${i}\u0000${path}`,
            kind: "file" as const,
            label: path.split("/").pop() ?? path,
            severity,
            count: list.length,
            path,
            d: null,
            children: list
              .sort((a, b) => pos(a) - pos(b))
              .map((d, j) => ({
                id: `k${i}\u0000${path}\u0000${j}`,
                kind: "problem" as const,
                label: d.message.split("\n")[0],
                severity,
                count: 1,
                path,
                d,
                children: [],
              })),
          }))
          .sort((a, b) => a.label.localeCompare(b.label));
        return {
          id: `k${i}`,
          kind: "inspection" as const,
          label: kind,
          severity,
          count: fileNodes.reduce((n, f) => n + f.count, 0),
          path: null,
          d: null,
          children: fileNodes,
        };
      })
      .sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
    out.push({
      id: `s:${severity}`,
      kind: "severity",
      label: SEVERITY_LABEL[severity],
      severity,
      count: inspectionNodes.reduce((n, k) => n + k.count, 0),
      path: null,
      d: null,
      children: inspectionNodes,
    });
  }
  return out;
}

/** The tree items the panel draws, from the nodes above. */
export function inspectionItems(nodes: readonly InspectionNode[]): TreeItem[] {
  return nodes.map((n) => ({
    id: n.id,
    label: n.label,
    children: n.children.length ? inspectionItems(n.children) : undefined,
  }));
}

/** The ids the tree starts expanded, the reference's first three depths. */
export function initiallyExpanded(nodes: readonly InspectionNode[], depth = 0, openTo = 2): string[] {
  const out: string[] = [];
  for (const n of nodes) {
    if (!n.children.length) continue;
    if (depth < openTo) out.push(n.id, ...initiallyExpanded(n.children, depth + 1, openTo));
  }
  return out;
}
