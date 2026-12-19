/**
 * The editor surface: one open document, rendered by nsh's native `Editor`.
 *
 * The document comes from the backend (`doc_open` / `doc_save`), so the buffer
 * stays authoritative there and this view is a client of it, as the desktop
 * app's CodeMirror editor is. Only the visible text is held here.
 */
import { Editor, type EditorRef } from "nsh/base";
import { signal, Text, View } from "nsh";
import { call, invoke } from "../platform/ipc";
import { metrics } from "../ui/metrics";

type DocumentInfo = {
  path: string;
  text: string;
  language: string;
  dirty: boolean;
  readOnly: boolean;
};

/** The document shown in the editor area, or null when none is open. */
export const openDocument = signal<DocumentInfo | null>(null);
/** The title bar's tab text. */
const status = signal("");

/** The editor's ref, used to reveal a position when a panel opens a file. */
const editor = signal<EditorRef | null>(null);

/** Scrolls the open document to `line` (0-based) and puts the caret there. */
export function revealLine(line: number) {
  editor()?.goToLine(line);
}

export async function openFile(path: string) {
  status.set("opening");
  try {
    const doc = await call(invoke<DocumentInfo>("doc_open", { path }));
    openDocument.set(doc);
    status.set("");
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

export function closeFile() {
  openDocument.set(null);
}

export async function saveFile(text: string) {
  const doc = openDocument();
  if (!doc) return;
  try {
    await call(invoke("doc_edit", { id: doc.path, text }));
    await call(invoke("doc_save", { id: doc.path }));
  } catch (e) {
    status.set(e instanceof Error ? e.message : String(e));
  }
}

const title = () => {
  const path = openDocument()?.path;
  return path ? (path.split("/").pop() ?? path) : "";
};

function TabStrip() {
  return (
    <View class="flex-row items-center gap-2 px-2 bg-background" style={{ height: metrics.tabStrip }}>
      <Text class="text-[12px] text-fg">{title()}</Text>
      <If when={openDocument()?.dirty}>
        <Text class="text-[11px] text-fg-secondary">modified</Text>
      </If>
    </View>
  );
}

export function EditorArea() {
  const doc = () => openDocument();
  return (
    <View class="flex-1 bg-card rounded-lg">
      <If when={!!doc()} else={<EmptyEditor status={status()} />}>
        <View class="flex-1">
          <TabStrip />
          <View class="flex-1">
            <Editor
              ref={(node) => editor.set(node)}
              value={doc()?.text ?? ""}
              language={doc()?.language}
              readOnly={doc()?.readOnly}
              lineNumbers
              softWrap={false}
              style={{ flex: 1 }}
              onChange={(e) => {
                const current = doc();
                if (current) openDocument.set({ ...current, text: e.value, dirty: true });
              }}
            />
          </View>
        </View>
      </If>
    </View>
  );
}

function EmptyEditor(props: { status: string }) {
  return (
    <View class="flex-1 items-center justify-center gap-2">
      <Text class="text-[13px] text-fg-secondary">No file open</Text>
      <If when={!!props.status}>
        <Text class="text-[12px] text-fg-secondary">{props.status}</Text>
      </If>
    </View>
  );
}
