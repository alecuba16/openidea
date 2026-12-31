/**
 * The Problems tool window: the project's diagnostics, grouped by file.
 *
 * The backend sends a full replacement per (file, producer) as a `diagnostics`
 * event, so the panel keeps one list per source and merges them per file, as
 * the desktop app's `problemsStore` does. No command returns the current
 * snapshot; `lsp_resend_diagnostics` makes the language servers re-emit theirs,
 * which covers the panel opening after they first arrived.
 *
 * The depth the audit asked for, in the reference's own shape: a row's quick
 * fix asks the servers for the code actions of the problem's own position
 * (`problemsFixes`, reached from the row's button and its context menu),
 * severity toggles and a text filter above the tree, and the reference's copy
 * gestures. The reference's alt+enter on a row is left out: this shell's
 * keymap has no contexts and Tree reports no focus, so binding it would
 * steal the editor's Show Context Actions key while the panel is on screen.
 * Left out, with the reason: Analyze Stack Trace
 * and the reference's other menus need a dialog surface and menu-group
 * commands (`menuGroupItems`, inspections) this shell has no wire for, and
 * the grouping switches (by inspection, by scope tabs) sit on the same.
 */
import { cleanup, computed, effect, signal, Text, View } from "nsh";
import { Button, Input, Tooltip, Tree, type TreeEntry, type TreeItem } from "nsh/base";
import { openFile, openDocument, revealLine } from "../editor/EditorArea";
import { call, invoke, onEvent, status } from "../platform/ipc";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import {
  FILTER_LABELS,
  problemsEmptyText,
  SEVERITY_ORDER,
  scopedFiles,
  visibleRows,
  type Diagnostic,
  type ProblemsTab,
  type Severity,
  type ShowSeverities,
} from "./problemsFilters";
import { copyProblem, copyProblemWithLocation, quickFix } from "./problemsFixes";
import {
  applyProfile,
  diagnosticInspection,
  disableInspection,
  INSPECTION_LEVELS,
  refreshInspectionSettings,
  setInspectionSeverity,
  activeProfile,
  type InspectionSettingsValid,
  inspectionSettingsOf,
} from "./inspectionProfiles";
import type { Panel } from "./types";

type DiagnosticsEvent = { type: "diagnostics"; path: string; source: string; items: Diagnostic[] };

/** path → source → diagnostics, replaced per (file, producer) event. */
const sources = signal<ReadonlyMap<string, ReadonlyMap<string, readonly Diagnostic[]>>>(new Map());

/** The inspections settings of the last read, for the row menu's writes. */
function currentSettings(): InspectionSettingsValid {
  return inspectionSettingsOf();
}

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
    const profile = activeProfile().overrides;
    for (const [source, reported] of perSource) {
      // The profile in effect filters a producer's problems, the reference's `applyProfile`.
      for (const d of applyProfile(profile, source, reported)) {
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

/** The severity groups shown, as the reference's toolbar toggles keep them. */
const showSeverity = signal<ShowSeverities>({ error: true, warning: true, info: true });
/** The text filter, matching a row's message or its path. */
const query = signal("");

/** The scope tab, as the reference's header tabs read: File (the focused document) then Project Errors. */
const tab = signal<ProblemsTab>("file");

/** Sets the scope tab, as the reference's `setTab` does. */
export function setProblemsTab(next: ProblemsTab) {
  tab.set(next);
}

/** The focused document's path, read live so a tab switch or editor change re-filters. */
export function currentFile(): string | null {
  return openDocument()?.path ?? null;
}

const shownFiles = computed(() =>
  scopedFiles(files(), tab(), openDocument()?.path ?? null)
    .map((f) => ({
      ...f,
      items: visibleRows([f], showSeverity(), query()).map((r) => r.d),
    }))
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

/** The selected row of the tree, owned here and set as the keyboard moves. */
const selected = signal<string | null>(null);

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

/**
 * The row's context menu: the reference's entries, as far as this shell can run
 * them. The quick fix asks the servers for the problem's own position
 * (`problemsFixes`), jump opens the file at the problem's line, and copy writes
 * the description, or it with the location. "Copy Problem with Location" is
 * this port's own label; the reference has only "Copy Problem Description".
 * The inspection rows write to the profile in effect over the settings wire
 * (`disableInspection`, `setInspectionSeverity`); the suppressed-rule submenus
 * need the workbench prompt and are left out.
 */
function showRowMenu(entry: RowEntry, at: { x: number; y: number }) {
  const d = entry.d ?? entry.file.items[0];
  if (!d) return;
  const path = entry.file.path;
  const s = currentSettings();
  const inspection = diagnosticInspection(d.source ?? "", { code: d.code ?? null });
  const current = inspection ? activeProfile().overrides[inspection.id]?.severity : undefined;
  const items: Array<
    ContextMenuItem<"fixes" | "jump" | "copy" | "copyLocation" | "disable" | "severity" | `severity.${string}`>
  > = [
    { value: "fixes", label: "Show Quick Fixes" },
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy", label: "Copy Problem Description", disabled: !entry.d },
    { value: "copyLocation", label: "Copy Problem with Location", disabled: !entry.d },
  ];
  if (inspection && s) {
    items.push({ kind: "separator" });
    items.push({ value: "disable", label: `Disable Inspection '${inspection.name}'` });
    items.push({
      value: "severity",
      label: "Change Severity",
      submenu: [
        { value: "severity.default", label: "Default", checked: current === undefined },
        ...INSPECTION_LEVELS.map((l) => ({
          value: `severity.${l.value}` as const,
          label: l.label,
          checked: current === l.value,
        })),
      ],
    });
  }
  void showContextMenu({ x: at.x, y: at.y, items }).then(async (picked) => {
    if (picked === null) return;
    if (picked === "copy") return copyProblem(path, d);
    if (picked === "copyLocation") return copyProblemWithLocation(path, d);
    if (picked === "fixes") return void quickFix(path, d);
    if (picked === "disable" && s && inspection) {
      try {
        await disableInspection(s, inspection.id);
        await refreshInspectionSettings();
      } catch {
        // The profile is unchanged; the next settingsChanged re-reads it.
      }
      return;
    }
    if (picked.startsWith("severity.") && s && inspection) {
      const level = picked.slice("severity.".length);
      try {
        await setInspectionSeverity(s, inspection.id, level === "default" ? undefined : (level as never));
        await refreshInspectionSettings();
      } catch {
        // Same as above.
      }
      return;
    }
    // Jump: open the file if it is not the focused one, then reveal the line.
    if (openDocument()?.path !== path) await openFile(path);
    revealLine(d.range.start.line);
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
            <Button
              accessibilityLabel="Show Quick Fixes"
              tooltip={
                <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                  <Text class="text-[11px] text-fg-tooltip">Show Quick Fixes</Text>
                </Tooltip>
              }
              onPress={() => {
                const current = entry();
                if (current?.d) void quickFix(current.file.path, current.d);
                else if (current) void openFile(current.file.path);
              }}
              class="rounded-sm hover:bg-bg-hover"
              style={{ height: 18, padding: 0 }}
            >
              <Text class="text-[11px] text-fg-secondary">Fix</Text>
            </Button>
          </>
        )}
      </If>
    </View>
  );
}

/** The tree's empty text per scope, as the reference's `EmptyState` titles read. */
function emptyText(): string {
  return problemsEmptyText(tab(), currentFile());
}

function EmptyProblems() {
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{emptyText()}</Text>
    </View>
  );
}

/** A scope tab's trailing count, as the reference's `tabCount` shows: File errors + warnings, Project errors only. */
function tabCount(scope: ProblemsTab): number {
  const scoped = scopedFiles(files(), scope, currentFile());
  return scoped.reduce((n, f) => n + f.items.length, 0);
}

/** The scope tabs, in the reference's order: File (with its name) then Project Errors, each with its count. */
function ScopeTabs() {
  const fileTabLabel = () => {
    const current = currentFile();
    return current ? `File ${current.split("/").pop() ?? current}` : "File";
  };
  const count = (scope: ProblemsTab) => {
    const n = tabCount(scope);
    return n > 0 ? String(n) : "";
  };
  return (
    <View class="flex-row items-center gap-1 px-2 py-1 border-b border-border">
      <Button
        accessibilityLabel="File"
        selected={tab() === "file"}
        onPress={() => setProblemsTab("file")}
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover selected:bg-bg-selected"
      >
        <Text class="text-[11px] text-fg-secondary">{fileTabLabel()}</Text>
        <If when={!!count("file")}>
          <Text class="text-[11px] text-fg-muted">{count("file")}</Text>
        </If>
      </Button>
      <Button
        accessibilityLabel="Project Errors"
        selected={tab() === "project"}
        onPress={() => setProblemsTab("project")}
        class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover selected:bg-bg-selected"
      >
        <Text class="text-[11px] text-fg-secondary">Project Errors</Text>
        <If when={!!count("project")}>
          <Text class="text-[11px] text-fg-muted">{count("project")}</Text>
        </If>
      </Button>
    </View>
  );
}

function ProblemsPanel() {
  effect(() => {
    cleanup(onEvent("diagnostics", apply));
    // A settings write from anywhere re-reads the profile the panel filters through.
    cleanup(onEvent("settingsChanged", () => void refreshInspectionSettings()));
  });
  effect(() => {
    if (status() !== "connected") return;
    void call(invoke<null>("lsp_resend_diagnostics")).catch(() => {});
    void refreshInspectionSettings();
  });
  const filterInput = () =>
    query() ? (
      <Button
        accessibilityLabel="Clear Filter"
        onPress={() => query.set("")}
        class="rounded-md px-2 hover:bg-bg-hover"
        style={{ height: metrics.row }}
      >
        <Text class="text-[11px] text-fg-secondary">Clear</Text>
      </Button>
    ) : null;
  return (
    <View class="flex-1">
      <ScopeTabs />
      <View class="flex-row items-center gap-2 px-2 py-1 border-b border-border">
        <Input
          value={query()}
          placeholder="Filter problems"
          accessibilityLabel="Filter problems"
          onChange={(e: { value: string }) => query.set(e.value)}
          class="flex-1 bg-bg-field border border-border rounded-md px-2 text-[11px] text-fg"
          style={{ height: 22 }}
        />
        {filterInput()}
      </View>
      <View class="flex-1">
        <Tree
          class="flex-1"
          items={items()}
          expanded={expandedIds()}
          selected={selected()}
          onSelectedChange={(e) => selected.set(e.selected)}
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
          // context menu and fix button do the rest.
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
       * collapse/expand every group and the three severity filters, the
       * reference's own set. Its prev/next occurrence buttons are left out:
       * those action ids are registered nowhere in this shell, and the wire has
       * no command that would implement them.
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
            const label = () => FILTER_LABELS[severity()];
            return (
              <Button
                accessibilityLabel={label()}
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
