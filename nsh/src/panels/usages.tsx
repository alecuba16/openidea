/**
 * The Find Usages tool window: references of the symbol at the caret.
 *
 * `lsp_references(request, doc, pos, includeDeclaration, projectWide, libraries)`
 * streams the references found so far on its `onPartial` channel and answers
 * with them all; each frame carries the whole list so far, so the last one
 * wins. The panel allocates the `RequestId` itself, so a re-run cancels the
 * previous search through `cancel_request`, as the protocol intends.
 *
 * Results are grouped by file with a count, drawn as the reference's tree
 * (a "Found usages" summary root whose children are the files, whose children
 * are the usages), and a row opens its file at the line. The reference's
 * search options are ported where they map onto the
 * command's real flags: Include Declaration (`includeDeclaration`), Whole
 * Project (`projectWide`) and Search in Libraries (`libraries`, Java). A
 * re-run keeps the previous result on screen while the new one is in flight.
 *
 * Export writes the report to the scratches directory, asking for the file
 * name: no save-dialog command exists for this client, and the desktop's
 * `plugin_web_save_file` is desktop-only, so the reference's arbitrary-path
 * export cannot be reproduced here. `lsp_references` answers locations, not
 * the searched symbol's name, so the report's label is scope-only rather than
 * the reference's `Usages of 'x'`. Not ported, deliberately rather than
 * faked: occurrence highlighting in the editor and a preview pane.
 */
import { effect, signal, computed, Clipboard, Text, View } from "nsh";
import { Button, Checkbox, Tooltip, Tree, type TreeEntry } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { TabStrip } from "./panelTabs";
import { metrics } from "../ui/metrics";
import {
  DEFAULT_OPTIONS,
  referenceArgs,
  usagesReportText,
  exportFileName,
  keepsHandedUsages,
  type Location,
  type References,
  type SearchOptions,
} from "./usagesView";
import { SUMMARY_ID, groupByFile, usageId, usageItems } from "./usagesTree";
import { createUsagesTabs, usageTabLabel, type UsagesTabSearch } from "./usagesTabs";
import type { Panel } from "./types";

/*
 * The window's per-search tabs, one per search as the reference's UsagesTabs
 * draws from its store: a new search replaces the selected tab unless it is
 * pinned, and each tab keeps the results it found.
 */
const tabs = createUsagesTabs();

/** Monotonic tab ids, as the reference's `searchSeq`. */
let nextTabId = 1;

/** The active tab's search, the only one the body reads. */
const current = tabs.active;
const locations = computed(() => current()?.locations ?? []);
const incomplete = computed(() => current()?.incomplete ?? null);
/** A search has finished for the tab shown, so an empty list means "none found". */
const searched = computed(() => {
  const t = current();
  return !!t && !t.loading;
});
/** A list an action computed for one document, shown until that document changes. */
let handed: string | null = null;
const loading = computed(() => current()?.loading ?? false);
const failure = computed(() => current()?.failure ?? "");
const options = computed<SearchOptions>(() => current()?.options ?? { ...DEFAULT_OPTIONS });

/** Monotonic request ids: the backend keys cancellation and replies by them. */
let request: number | null = null;

/** Shows `usages` for the open document in its own tab, as the reference's `find.showUsageResults` reveals its own list. */
export function showUsages(results: readonly Location[], why: string | null) {
  // A search the panel started for the caret would answer over this list.
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  tabs.openTab(nextTabId++, {
    locations: results,
    incomplete: why,
    loading: false,
    failure: "",
    options: { ...DEFAULT_OPTIONS },
  });
  handed = openDocument()?.path ?? null;
}

async function load(replace = false) {
  handed = null;
  const doc = openDocument();
  if (!doc) return;
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = nextRequestId();
  request = id;
  // The previous result stays on screen while the new one is in flight, as
  // the reference's rerun does, rather than blanking the list.
  const searchOptions = options();
  const start = { locations: [], incomplete: null, loading: true, failure: "", options: searchOptions };
  const tabId = replace ? (current()?.id ?? 0) : 0;
  if (replace && tabId && tabs.replaceTab(tabId, start)) {
    // A rerun keeps its tab, as the reference's `replaceUsageTab` does.
  } else {
    tabs.openTab(nextTabId++, start);
  }
  try {
    const pos = await caretPosition();
    const result = await invokeStream<References>(
      "lsp_references",
      { request: id, doc: doc.id, pos, ...referenceArgs(searchOptions) },
      "onPartial",
      (frame) => {
        if (request !== id) return;
        const refs = frame as References;
        patchActive({ locations: refs.locations });
      },
    );
    if (request !== id) return;
    if (result.status === "error") {
      patchActive({ loading: false, failure: result.error.message, locations: [] });
    } else {
      patchActive({ loading: false, locations: result.data.locations, incomplete: result.data.incomplete });
    }
  } catch (e) {
    if (request !== id) return;
    patchActive({ loading: false, failure: e instanceof Error ? e.message : String(e), locations: [] });
  } finally {
    if (request === id) request = null;
  }
}

/** Writes `patch` into the tab the running search owns, if it is still shown. */
function patchActive(patch: Partial<UsagesTabSearch>) {
  const t = current();
  if (!t) return;
  tabs.replaceTab(t.id, { ...t, ...patch });
}

/** Sets an option for the tab shown and reruns its search, as the reference's options menu does. */
function setOption(key: keyof SearchOptions, value: boolean) {
  const t = current();
  if (!t) return;
  patchActive({ options: { ...t.options, [key]: value } });
  void load(true);
}

/** The files the current locations group into, the tree's middle level. */
const groups = computed(() => groupByFile(locations()));
const items = computed(() => usageItems(groups(), locations().length));

const fileName = (path: string) => path.split("/").pop() ?? path;

async function openUsage(location: Location) {
  const { uri, path } = location;
  if (uri && !uri.startsWith("file:")) {
    // A library class or a virtual document: no file to open in this client.
    notify({ kind: "error", text: `This usage lives outside the project (${uri})` });
    return;
  }
  if (openDocument()?.path !== path) await openFile(path);
  revealLine(location.range.start.line);
}

function Summary() {
  const text = () => {
    if (loading()) return "Finding usages…";
    if (!searched()) return "";
    const list = locations();
    if (list.length === 0) return "";
    const files = new Set(list.map((l) => l.path)).size;
    const usages = list.length === 1 ? "1 usage" : `${list.length} usages`;
    const inFiles = files === 1 ? "1 file" : `${files} files`;
    return `${usages} in ${inFiles}${incomplete() ? " (may be incomplete)" : ""}`;
  };
  return <Text class="text-[11px] text-fg-secondary truncate">{text()}</Text>;
}

/** The rows the user collapsed: every file group starts open, as the reference's expanded set does. */
const collapsed = signal<ReadonlySet<string>>(new Set());
const expandedIds = computed(() => [SUMMARY_ID, ...groups().map((g) => g.path)].filter((id) => !collapsed().has(id)));

/** The selected row of the tree, owned here and set as the keyboard moves. */
const selected = signal<string | null>(null);

/*
 * A row's menu, as the reference's usages view has. Exclude is left out:
 * this port keeps no excluded-usage marks to toggle. The summary row copies
 * nothing: it has no source of its own.
 */
function showUsageMenu(id: string, at: { x: number; y: number }) {
  const group = groups().find((g) => g.path === id);
  const entry = usageEntries().find((e) => usageId(e.path, e.u) === id);
  const path = group ? group.path : entry?.path;
  if (!path) return;
  const jump = entry ? () => void openUsage(entry.u) : () => void openFile(path);
  const items: Array<ContextMenuItem<"jump" | "copy-path">> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") jump();
    else void Clipboard.writeText(path);
  });
}

/** Every usage with its file, flattened for id lookups. */
const usageEntries = computed(() => groups().flatMap((g) => g.usages.map((u) => ({ path: g.path, u }))));

function RowView(props: { row: TreeEntry }) {
  const id = () => props.row.id;
  const group = () => groups().find((g) => g.path === id());
  const entry = () => usageEntries().find((e) => usageId(e.path, e.u) === id());
  if (id() === SUMMARY_ID) {
    return (
      <View class="flex-row items-center gap-2" style={{ paddingLeft: 4 + 12 * props.row.depth }}>
        <Text class="text-[12px] font-medium text-fg">Found usages</Text>
        <Text class="text-[11px] text-fg-secondary">{String(locations().length)}</Text>
      </View>
    );
  }
  const g = group();
  if (g) {
    return (
      <View
        class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
        onContextMenu={(e) => showUsageMenu(g.path, e.pagePosition)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{fileName(g.path)}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(g.usages.length)}</Text>
      </View>
    );
  }
  const e = entry();
  const at = () => e!.u.range.start;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 4 + 12 * props.row.depth }}
      onPress={() => e && void openUsage(e.u)}
      onContextMenu={(ev) => e && showUsageMenu(id(), ev.pagePosition)}
    >
      <Text class="text-[11px] text-fg-secondary" style={{ width: 44 }}>
        {`${at().line + 1}:${at().col + 1}`}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{e ? fileName(e.path) : ""}</Text>
    </View>
  );
}

function EmptyUsages() {
  const text = () => {
    if (loading()) return "Finding usages…";
    if (!openDocument()) return "No file is open, so there is no symbol to find usages of";
    if (failure()) return "The search failed; the message above says why";
    return searched() ? "No usages of the symbol at the caret" : "";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

/**
 * The reference's Export to Text File: no save dialog exists for this client,
 * so the report goes to the scratches directory under the name the user types.
 * `lsp_references` answers locations, not the searched symbol's name, so the
 * label is scope-only rather than a file name posing as a symbol.
 */
async function exportToFile() {
  const name = await askFileName(exportFileName("", options()));
  if (!name) return;
  try {
    const dir = await call(invoke<string>("fs_scratches_dir", {}));
    const path = `${dir.replace(/\/$/, "")}/${name.replace(/^\/+/, "").replace(/[/\\:*?"<>|]/g, "_")}`;
    const text = usagesReportText("", locations(), options());
    await call(invoke("fs_delete", { path, permanently: true })).catch(() => {});
    await call(invoke("fs_create_file_bytes", { path, data: toBase64(text) }));
    notify({ kind: "info", text: `Usages exported to ${path}` });
  } catch (e) {
    notify({ kind: "error", text: `Cannot export the usages: ${e instanceof Error ? e.message : String(e)}` });
  }
}

const toBase64 = (text: string) => {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
};

/** One line of text through the same alert the VCS actions use; null on cancel or empty. */
async function askFileName(defaultName: string): Promise<string | null> {
  const { promptText } = await import("../editor/promptText");
  const result = await promptText({
    title: "Export to Text File",
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder: "file name", required: true, selectTextOnFocus: true, defaultValue: defaultName },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

function HeaderButton(props: { label: string; title: string; disabled?: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={props.disabled}
      onPress={props.onPress}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.title}</Text>
        </Tooltip>
      }
      class="h-6 rounded-md px-2 text-[11px] text-fg-secondary hover:bg-bg-hover disabled:text-fg-secondary"
    >
      {props.label}
    </Button>
  );
}

/** The reference's search options, each mapped onto a real `lsp_references` flag. */
function OptionToggle(props: { label: string; hint: string; on: boolean; onChange: (next: boolean) => void }) {
  return (
    <Checkbox
      checked={props.on}
      accessibilityLabel={props.label}
      accessibilityHint={props.hint}
      onChange={(e) => props.onChange(e.checked)}
      class="gap-1"
      indicatorClass="border border-border rounded-sm"
    >
      <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
    </Checkbox>
  );
}

function UsagesHeader() {
  return (
    <>
      <HeaderButton label="Rerun" title="Rerun Find Usages" disabled={!current()} onPress={() => void load(true)} />
      <HeaderButton
        label="Export"
        title="Export to Text File…"
        disabled={loading() || locations().length === 0}
        onPress={() => void exportToFile()}
      />
    </>
  );
}

/** The strip row, hidden while no tab is open, as the reference's `UsagesTabs` returns null. */
function UsagesTabs() {
  // The items are read inside JSX: a component body runs once, so a list taken
  // in the body would freeze at whatever searches existed when it rendered.
  return (
    <TabStrip
      accessibilityLabel="Usage searches"
      items={tabs.state().tabs.map((t) => ({ id: String(t.id), label: usageTabLabel(t), pinned: t.pinned }))}
      activeId={tabs.state().active === null ? null : String(tabs.state().active)}
      onSelect={(id) => tabs.selectTab(Number(id))}
      onClose={(id) => tabs.closeTab(Number(id))}
      onTogglePin={(id) => {
        const t = tabs.state().tabs.find((x) => x.id === Number(id));
        if (t) tabs.pinTab(t.id, !t.pinned);
      }}
    />
  );
}

function UsagesPanel() {
  // Follows the editor: another document shown means another symbol at the caret.
  // A list an action handed over belongs to the document it was computed for, so
  // arriving on that same document keeps it and any other switch searches again.
  effect(() => {
    const path = openDocument()?.path ?? null;
    if (keepsHandedUsages(handed, path)) return;
    void load();
  });
  return (
    <View class="flex-1">
      <UsagesTabs />
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Summary />
      </View>
      <View class="flex-row items-center gap-3 px-2" style={{ height: metrics.row }}>
        <OptionToggle
          label="Include Declaration"
          hint="The declaration itself counts as a usage"
          on={options().includeDeclaration}
          onChange={(next) => setOption("includeDeclaration", next)}
        />
        <OptionToggle
          label="Whole Project"
          hint="Also search project files outside the language server's analysis scope"
          on={options().projectWide}
          onChange={(next) => setOption("projectWide", next)}
        />
        <OptionToggle
          label="Search in Libraries"
          hint="Also search the dependencies and the JDK"
          on={options().libraries}
          onChange={(next) => setOption("libraries", next)}
        />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <Tree
        class="flex-1"
        items={items()}
        expanded={expandedIds()}
        selected={selected()}
        onSelectedChange={(e) => selected.set(e.selected)}
        onExpandedChange={(e) =>
          collapsed.set(new Set([SUMMARY_ID, ...groups().map((g) => g.path)].filter((id) => !e.expanded.includes(id))))
        }
        // A file opens its first usage, as the reference's onActivate does; the
        // summary has no source of its own.
        onAction={(e) => {
          if (e.id === SUMMARY_ID) return;
          const group = groups().find((g) => g.path === e.id);
          if (group) {
            if (group.usages[0]) void openUsage(group.usages[0]);
            else void openFile(group.path);
            return;
          }
          const entry = usageEntries().find((x) => usageId(x.path, x.u) === e.id);
          if (entry) void openUsage(entry.u);
        }}
        accessibilityLabel="Usages"
        itemClass="rounded-md hover:bg-bg-hover selected:bg-bg-selected"
        renderItem={(row) => <RowView row={row} />}
        empty={<EmptyUsages />}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "usages",
  render: () => <UsagesPanel />,
  header: () => <UsagesHeader />,
};
