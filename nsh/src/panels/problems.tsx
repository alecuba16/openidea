/**
 * The Problems tool window: the project's diagnostics, grouped by file.
 *
 * The backend sends a full replacement per (file, producer) as a `diagnostics`
 * event, so the panel keeps one list per source and merges them per file, as
 * the desktop app's `problemsStore` does. No command returns the current
 * snapshot; `lsp_resend_diagnostics` makes the language servers re-emit theirs,
 * which covers the panel opening after they first arrived.
 */
import { cleanup, computed, effect, signal, Clipboard, Text, View } from "nsh";
import { Button, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { openFile, openDocument, revealLine } from "../editor/EditorArea";
import { call, invoke, onEvent, status } from "../platform/ipc";
import { runAction } from "../platform/actions";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Severity = "error" | "warning" | "info" | "hint";
type Diagnostic = {
  range: { start: Pos; end: Pos };
  severity: Severity;
  message: string;
  source: string | null;
};
type DiagnosticsEvent = { type: "diagnostics"; path: string; source: string; items: Diagnostic[] };

/** path → source → diagnostics, replaced per (file, producer) event. */
const sources = signal<ReadonlyMap<string, ReadonlyMap<string, readonly Diagnostic[]>>>(new Map());

const SEVERITY_ORDER: Record<Severity, number> = { error: 0, warning: 1, info: 2, hint: 3 };

function apply(event: unknown) {
  const e = event as DiagnosticsEvent;
  if (typeof e.path !== "string" || typeof e.source !== "string" || !Array.isArray(e.items)) return;
  sources.update((map) => {
    const perSource = new Map(map.get(e.path) ?? []);
    if (e.items.length) perSource.set(e.source, e.items);
    else perSource.delete(e.source);
    const next = new Map(map);
    if (perSource.size) next.set(e.path, perSource);
    else next.delete(e.path);
    return next;
  });
}

type FileProblems = { path: string; items: readonly Diagnostic[] };

/** One entry per file, its diagnostics deduped across sources, worst severity first. */
export const files = computed((): readonly FileProblems[] => {
  const out: FileProblems[] = [];
  for (const [path, perSource] of sources()) {
    const seen = new Map<string, Diagnostic>();
    for (const items of perSource.values()) {
      for (const d of items) {
        const key = `${d.range.start.line}:${d.range.start.col}:${d.severity}:${d.message}`;
        if (!seen.has(key)) seen.set(key, d);
      }
    }
    const items = [...seen.values()].sort(
      (a, b) =>
        SEVERITY_ORDER[a.severity] - SEVERITY_ORDER[b.severity] ||
        a.range.start.line - b.range.start.line ||
        a.range.start.col - b.range.start.col,
    );
    if (items.length) out.push({ path, items });
  }
  const worst = (f: FileProblems) => Math.min(...f.items.map((d) => SEVERITY_ORDER[d.severity]));
  return out.sort((a, b) => worst(a) - worst(b) || a.path.localeCompare(b.path));
});

/** Which severities the tree shows; all three are on, as the reference's are. */
const showSeverity = signal<Record<Severity, boolean>>({ error: true, warning: true, info: true, hint: true });
const shownFiles = computed(() =>
  files()
    .map((f) => ({ ...f, items: f.items.filter((d) => showSeverity()[d.severity]) }))
    .filter((f) => f.items.length),
);

const items = computed((): TreeItem[] =>
  shownFiles().map((file) => ({
    id: file.path,
    label: file.path.split("/").pop() ?? file.path,
    children: file.items.map((d, i) => ({
      id: `${file.path}#${i}`,
      label: `${d.severity}: ${d.message.split("\n")[0]} ${d.range.start.line + 1}:${d.range.start.col + 1}`,
    })),
  })),
);

type RowEntry = { file: FileProblems; d?: Diagnostic };

const byId = computed(() => {
  const rows = new Map<string, RowEntry>();
  for (const file of shownFiles()) {
    rows.set(file.path, { file });
    file.items.forEach((d, i) => rows.set(`${file.path}#${i}`, { file, d }));
  }
  return rows;
});

/** The files the user collapsed; every other file group starts open. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() =>
  files()
    .filter((f) => !collapsed().has(f.path))
    .map((f) => f.path),
);

/** Collapses or expands every file group, as the reference's toolbar does. */
export function setAllCollapsed(value: boolean) {
  collapsed.set(value ? new Set(files().map((f) => f.path)) : new Set());
}

function SeverityDot(props: { severity: Severity }) {
  switch (props.severity) {
    case "error":
      return <View class="w-2 h-2 rounded-full bg-danger" />;
    case "warning":
      return <View class="w-2 h-2 rounded-full bg-warning" />;
    case "info":
      return <View class="w-2 h-2 rounded-full bg-info" />;
    default:
      return <View class="w-2 h-2 rounded-full bg-fg-muted" />;
  }
}

function FileName(props: { file: FileProblems }) {
  const name = props.file.path.split("/").pop() ?? props.file.path;
  const hasError = props.file.items.some((d) => d.severity === "error");
  return (
    <>
      <Text class={hasError ? "text-[12px] font-medium text-danger" : "text-[12px] font-medium text-fg"}>{name}</Text>
      <Text class="text-[11px] text-fg-secondary">{String(props.file.items.length)}</Text>
    </>
  );
}

/** A problem's text as the reference copies it, source and code included. */
function problemText(d: Diagnostic): string {
  return `${d.message}${d.source ? ` (${d.source}${(d as { code?: number | string }).code ? `(${(d as { code?: number | string }).code})` : ""})` : ""}`;
}

/**
 * The row's context menu, as the reference's problems view has, reduced to
 * what this port can run. Show Quick Fixes opens the file and reveals the
 * diagnostic's line, then runs the registered `code.showIntentions`: the
 * caret starts the line after `revealLine`, and intentions are the fixes
 * the servers offer there.
 */
function showRowMenu(entry: RowEntry, at: { x: number; y: number }) {
  const d = entry.d ?? entry.file.items[0];
  if (!d) return;
  const path = entry.file.path;
  const items: Array<ContextMenuItem<"fixes" | "jump" | "copy">> = [
    { value: "fixes", label: "Show Quick Fixes" },
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy", label: "Copy Problem Description", disabled: !entry.d },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then(async (picked) => {
    if (picked === null) return;
    if (picked === "copy") {
      void Clipboard.writeText(problemText(entry.d!));
      return;
    }
    if (openDocument()?.path !== path) await openFile(path);
    revealLine(d.range.start.line);
    if (picked === "fixes") void runAction("code.showIntentions");
  });
}

function Row(props: { row: TreeEntry }) {
  const entry = () => byId().get(props.row.id);
  return (
    <View
      class="flex-row items-center gap-2"
      style={{ paddingLeft: 4 + 12 * props.row.depth }}
      onContextMenu={(e) => {
        const current = entry();
        if (current) showRowMenu(current, e.pagePosition);
      }}
    >
      <If when={entry()?.file}>{(file) => <FileName file={file()} />}</If>
      <If when={entry()?.d}>
        {(d) => (
          <>
            <SeverityDot severity={d().severity} />
            <Text class="flex-1 text-[12px] text-fg">{d().message.split("\n")[0]}</Text>
            <Text class="text-[11px] text-fg-secondary">
              {`${d().range.start.line + 1}:${d().range.start.col + 1}`}
            </Text>
          </>
        )}
      </If>
    </View>
  );
}

function EmptyProblems() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">No problems in the project</Text>
    </View>
  );
}

function ProblemsPanel() {
  effect(() => {
    cleanup(onEvent("diagnostics", apply));
  });
  effect(() => {
    if (status() !== "connected") return;
    void call(invoke<null>("lsp_resend_diagnostics")).catch(() => {});
  });
  return (
    <View class="flex-1">
      <View class="flex-1">
        <Tree
          class="flex-1"
          items={items()}
          expanded={expandedIds()}
          onExpandedChange={(e) =>
            collapsed.set(
              new Set(
                files()
                  .map((f) => f.path)
                  .filter((p) => !e.expanded.includes(p)),
              ),
            )
          }
          // EditorArea keeps its editor ref private, so the caret cannot be placed
          // from here; opening the file is all `onAction` can do. The row's own
          // context menu does the rest.
          onAction={(e) => {
            const entry = byId().get(e.id);
            if (entry) void openFile(entry.file.path);
          }}
          accessibilityLabel="Problems"
          itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
          renderItem={(row) => <Row row={row} />}
          empty={<EmptyProblems />}
        />
      </View>
      {/*
       * The reference's Problems actions bar, on the panel's own surface:
       * collapse/expand every group and the three severity filters. The
       * reference's prev/next occurrence buttons are left out: those action
       * ids are registered nowhere in this shell, and the wire has no
       * command that would implement them.
       */}
      <View
        class="flex-row items-center gap-2 px-2 border-t border-border"
        style={{ height: metrics.toolwindowHeader }}
      >
        <Button
          accessibilityLabel="Collapse All"
          disabled={shownFiles().length === 0}
          onPress={() => setAllCollapsed(true)}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Collapse</Text>
        </Button>
        <Button
          accessibilityLabel="Expand All"
          disabled={shownFiles().length === 0}
          onPress={() => setAllCollapsed(false)}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class="text-[11px] text-fg-secondary">Expand</Text>
        </Button>
        <View class="flex-1" />
        <Each of={["error", "warning", "info"] as const} key={(s) => s}>
          {(severity) => {
            const name = () => (severity() === "info" ? "Infos and Hints" : `${severity()}s`);
            return (
              <Button
                accessibilityLabel={`Show ${name()}`}
                selected={showSeverity()[severity()]}
                onPress={() => showSeverity.update((s) => ({ ...s, [severity()]: !s[severity()] }))}
                class="px-2 rounded-md hover:bg-bg-hover selected:bg-bg-selected"
              >
                <SeverityDot severity={severity()} />
              </Button>
            );
          }}
        </Each>
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "problems",
  render: () => <ProblemsPanel />,
};
