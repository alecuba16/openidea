/**
 * The Hierarchy tool window: callers and callees of the symbol at the caret.
 *
 * `lsp_call_hierarchy(request, doc, pos, direction)` returns the prepared root
 * and every item the server found, each with the call sites (`fromRanges`) that
 * put it there. The `RequestId` is the caller's, so the request can be cancelled
 * through `cancel_request` as the protocol intends.
 *
 * The reference exposes this as two windows (Call Hierarchy and Type Hierarchy)
 * driven by the same view; this port covers call hierarchy in both directions
 * (callers / callees). Not ported yet: type hierarchy (`lsp_type_hierarchy`
 * returns a flatter list this view would need to restructure) and expanding an
 * item further, which needs a second request per item.
 */
import { effect, signal, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { caretPosition, openDocument, revealLine } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Range = { start: Pos; end: Pos };

type HierarchyDirection = "incoming" | "outgoing";

type HierarchyItem = {
  name: string;
  kind: string;
  detail: string | null;
  /** File path, or the URI of a virtual document when `uri` is set. */
  path: string;
  uri?: string | null;
  range: Range;
  selectionRange: Range;
  /** Call sites, for call hierarchy. */
  fromRanges: Range[];
  fromPath?: string | null;
};

type CallHierarchy = {
  /** The symbol the hierarchy is for. */
  root?: HierarchyItem | null;
  items: HierarchyItem[];
  incomplete: unknown;
};

const direction = signal<HierarchyDirection>("incoming");
const items = signal<readonly HierarchyItem[]>([]);
const root = signal<HierarchyItem | null>(null);
const loading = signal(false);
const failure = signal("");

/** Monotonic request ids: the backend keys cancellation and replies by them. */
let requestSeq = 1;
let request: number | null = null;

async function load() {
  const doc = openDocument();
  if (!doc) {
    items.set([]);
    root.set(null);
    return;
  }
  if (request !== null) {
    const stale = request;
    request = null;
    void call(invoke<null>("cancel_request", { id: stale })).catch(() => {});
  }
  const id = requestSeq++;
  request = id;
  loading.set(true);
  failure.set("");
  try {
    const pos = await caretPosition();
    const result = await call(
      invoke<CallHierarchy>("lsp_call_hierarchy", { request: id, doc: doc.id, pos, direction: direction() }),
    );
    if (request !== id) return;
    root.set(result.root ?? null);
    items.set(result.items);
  } catch (e) {
    if (request !== id) return;
    failure.set(e instanceof Error ? e.message : String(e));
    items.set([]);
    root.set(null);
  } finally {
    if (request === id) {
      request = null;
      loading.set(false);
    }
  }
}

function RowView(props: { item: HierarchyItem }) {
  const name = () => props.item.path.split("/").pop() ?? props.item.path;
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover"
      style={{ height: metrics.row }}
      onPress={() => void openHierarchyItem(props.item)}
    >
      <Text class="text-[11px] text-fg-icon" style={{ width: 12 }}>
        {props.item.kind === "function" || props.item.kind === "method" ? "ƒ" : "•"}
      </Text>
      <Text class="text-[12px] text-fg truncate" style={{ width: 200 }}>
        {props.item.name}
      </Text>
      <If when={!!props.item.detail}>
        <Text class="text-[11px] text-fg-secondary truncate" style={{ width: 140 }}>
          {props.item.detail ?? ""}
        </Text>
      </If>
      <Text class="flex-1 text-[11px] text-fg-secondary truncate">{name()}</Text>
      <Text class="text-[10px] text-fg-secondary" style={{ width: 60 }}>
        {`${props.item.selectionRange.start.line + 1}:${props.item.selectionRange.start.col + 1}`}
      </Text>
      <If when={props.item.fromRanges.length > 0}>
        <Text class="text-[10px] text-fg-secondary" style={{ width: 44 }}>
          {`×${props.item.fromRanges.length}`}
        </Text>
      </If>
    </View>
  );
}

/** Opens the item's file and lands the caret on its identifier. */
async function openHierarchyItem(item: HierarchyItem) {
  const { openFile } = await import("../editor/EditorArea");
  if (item.uri && !item.uri.startsWith("file:")) {
    // A library class or a virtual document: there is no file to open in this
    // client, and pretending otherwise would be a lie about what happened.
    failure.set(`${item.name} lives outside the project (${item.uri})`);
    return;
  }
  if (openDocument()?.path !== item.path) await openFile(item.path);
  revealLine(item.selectionRange.start.line);
}

function EmptyHierarchy() {
  const text = () => {
    if (loading()) return "Asking the language server…";
    if (!openDocument()) return "No file is open";
    return direction() === "incoming"
      ? "No callers of the symbol at the caret"
      : "No callees of the symbol at the caret";
  };
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">{text()}</Text>
    </View>
  );
}

function HierarchyPanel() {
  // Follows the editor: a different file or direction asks again.
  effect(() => {
    const doc = openDocument();
    void doc;
    void direction();
    void load();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button
          accessibilityLabel="Callers"
          selected={direction() === "incoming"}
          onPress={() => direction.set("incoming")}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class={direction() === "incoming" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
            Callers
          </Text>
        </Button>
        <Button
          accessibilityLabel="Callees"
          selected={direction() === "outgoing"}
          onPress={() => direction.set("outgoing")}
          class="px-2 rounded-md hover:bg-bg-hover"
        >
          <Text class={direction() === "outgoing" ? "text-[11px] text-accent" : "text-[11px] text-fg-secondary"}>
            Callees
          </Text>
        </Button>
        <View class="flex-1" />
        <Text class="text-[11px] text-fg-secondary truncate">{root()?.name ?? ""}</Text>
      </View>
      <If when={!!failure()}>
        <View class="px-2">
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </View>
      </If>
      <List
        class="flex-1"
        each={items()}
        keyExtractor={(item) => `${item.path}:${item.name}:${item.selectionRange.start.line}`}
        empty={<EmptyHierarchy />}
        accessibilityLabel="Call hierarchy"
      >
        {(item) => <RowView item={item()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "hierarchy",
  render: () => <HierarchyPanel />,
};
