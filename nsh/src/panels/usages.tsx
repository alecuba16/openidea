/**
 * The Find Usages tool window: references of the symbol at the caret.
 *
 * `lsp_references(request, doc, pos, includeDeclaration, projectWide, libraries)`
 * streams the references found so far on its `onPartial` channel and answers
 * with them all; each frame carries the whole list so far, so the last one
 * wins. The panel allocates the `RequestId` itself, so a re-run cancels the
 * previous search through `cancel_request`, as the protocol intends.
 *
 * Results are grouped by file with a count, and a row opens its file at the
 * line. The reference's search options are ported where they map onto the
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
import { effect, signal, Clipboard, List, Text, View } from "nsh";
import { Button, Checkbox, Tooltip } from "nsh/base";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument, openFile, revealLine } from "../editor/EditorArea";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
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
import type { Panel } from "./types";

/** One result row: a file header, or one usage inside it. */
type Row = { kind: "file"; path: string; count: number } | { kind: "usage"; path: string; location: Location };

const locations = signal<readonly Location[]>([]);
const incomplete = signal<string | null>(null);
/** The panel starts with the focused document's own search. */
const searched = signal(false);
/** A list an action computed for one document, shown until that document changes. */
let handed: string | null = null;
const loading = signal(false);
const failure = signal("");
const options = signal<SearchOptions>({ ...DEFAULT_OPTIONS });

/** Monotonic request ids: the backend keys cancellation and replies by them. */
let request: number | null = null;

/** Shows `usages` for the open document, as the reference's `find.showUsageResults` reveals its own list. */
export function showUsages(results: readonly Location[], why: string | null) {
  // A search the panel started for the caret would answer over this list.
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  locations.set(results);
  incomplete.set(why);
  searched.set(true);
  loading.set(false);
  failure.set("");
  handed = openDocument()?.path ?? null;
}

async function load() {
  handed = null;
  const doc = openDocument();
  if (!doc) {
    locations.set([]);
    incomplete.set(null);
    searched.set(false);
    return;
  }
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = nextRequestId();
  request = id;
  // The previous result stays on screen while the new one is in flight, as
  // the reference's rerun does, rather than blanking the list.
  loading.set(true);
  failure.set("");
  try {
    const pos = await caretPosition();
    const result = await invokeStream<References>(
      "lsp_references",
      { request: id, doc: doc.id, pos, ...referenceArgs(options()) },
      "onPartial",
      (frame) => {
        if (request !== id) return;
        const refs = frame as References;
        locations.set(refs.locations);
      },
    );
    if (request !== id) return;
    if (result.status === "error") {
      failure.set(result.error.message);
      locations.set([]);
      searched.set(true);
    } else {
      locations.set(result.data.locations);
      incomplete.set(result.data.incomplete);
      searched.set(true);
    }
  } catch (e) {
    if (request !== id) return;
    failure.set(e instanceof Error ? e.message : String(e));
    locations.set([]);
    searched.set(true);
  } finally {
    if (request === id) {
      request = null;
      loading.set(false);
    }
  }
}

/** Rows in display order: each file header followed by its usages. */
function rows(): Row[] {
  const out: Row[] = [];
  const byFile = new Map<string, Location[]>();
  for (const location of locations()) {
    const list = byFile.get(location.path);
    if (list) list.push(location);
    else byFile.set(location.path, [location]);
  }
  for (const [path, list] of byFile) {
    out.push({ kind: "file", path, count: list.length });
    for (const location of list) out.push({ kind: "usage", path, location });
  }
  return out;
}

const fileName = (path: string) => path.split("/").pop() ?? path;

async function openUsage(row: Extract<Row, { kind: "usage" }>) {
  const { uri, path } = row.location;
  if (uri && !uri.startsWith("file:")) {
    // A library class or a virtual document: no file to open in this client.
    failure.set(`This usage lives outside the project (${uri})`);
    return;
  }
  if (openDocument()?.path !== path) await openFile(path);
  revealLine(row.location.range.start.line);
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

/*
 * The row's menu, as the reference's usages view has. Exclude is left out:
 * this port keeps no excluded-usage marks to toggle.
 */
function showUsageMenu(row: Row, at: { x: number; y: number }) {
  const jump = row.kind === "file" ? () => void openFile(row.path) : () => void openUsage(row);
  const items: Array<ContextMenuItem<"jump" | "copy-path">> = [
    { value: "jump", label: "Jump to Source" },
    { kind: "separator" },
    { value: "copy-path", label: "Copy Path" },
  ];
  void showContextMenu({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked === null) return;
    if (picked === "jump") jump();
    else void Clipboard.writeText(row.path);
  });
}

function RowView(props: { row: Row }) {
  if (props.row.kind === "file") {
    return (
      <View
        class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
        style={{ height: metrics.row }}
        onPress={() => void openFile(props.row.path)}
        onContextMenu={(e) => showUsageMenu(props.row, e.pagePosition)}
      >
        <Text class="text-[12px] font-medium text-fg truncate">{fileName(props.row.path)}</Text>
        <Text class="text-[11px] text-fg-secondary">{String(props.row.count)}</Text>
      </View>
    );
  }
  const at = props.row.location.range.start;
  return (
    <View
      class="flex-row items-center gap-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row, paddingLeft: 20 }}
      onPress={() => props.row.kind === "usage" && void openUsage(props.row)}
      onContextMenu={(e) => showUsageMenu(props.row, e.pagePosition)}
    >
      <Text class="text-[11px] text-fg-secondary" style={{ width: 44 }}>
        {`${at.line + 1}:${at.col + 1}`}
      </Text>
      <Text class="flex-1 text-[12px] text-fg truncate">{props.row.path}</Text>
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
      <HeaderButton label="Rerun" title="Rerun Find Usages" disabled={!openDocument()} onPress={() => void load()} />
      <HeaderButton
        label="Export"
        title="Export to Text File…"
        disabled={loading() || locations().length === 0}
        onPress={() => void exportToFile()}
      />
    </>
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
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.row }}>
        <Summary />
      </View>
      <View class="flex-row items-center gap-3 px-2" style={{ height: metrics.row }}>
        <OptionToggle
          label="Include Declaration"
          hint="The declaration itself counts as a usage"
          on={options().includeDeclaration}
          onChange={(next) => {
            options.update((o) => ({ ...o, includeDeclaration: next }));
            void load();
          }}
        />
        <OptionToggle
          label="Whole Project"
          hint="Also search project files outside the language server's analysis scope"
          on={options().projectWide}
          onChange={(next) => {
            options.update((o) => ({ ...o, projectWide: next }));
            void load();
          }}
        />
        <OptionToggle
          label="Search in Libraries"
          hint="Also search the dependencies and the JDK"
          on={options().libraries}
          onChange={(next) => {
            options.update((o) => ({ ...o, libraries: next }));
            void load();
          }}
        />
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={rows()}
        keyExtractor={(row) =>
          row.kind === "file"
            ? `f:${row.path}`
            : `u:${row.location.path}:${row.location.range.start.line}:${row.location.range.start.col}`
        }
        empty={<EmptyUsages />}
        accessibilityLabel="Usages"
      >
        {(row) => <RowView row={row()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "usages",
  render: () => <UsagesPanel />,
  header: () => <UsagesHeader />,
};
