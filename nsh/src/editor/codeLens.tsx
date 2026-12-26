/**
 * Code lens for the open document, as the editor's blocks: a block is "room
 * between lines holding the app's content" rendered by `renderBlock` when it
 * comes into view, and with it "presses ... are its content's and never move
 * the caret", which is exactly a lens row (text over a line, pressable to run
 * its command) - the primitive that stands in for the reference's `codeLens`
 * widget layer.
 *
 * A press runs the lens's command through `lsp_execute_command`, the same
 * command the reference's own lens press uses. A lens the server could not
 * name a command for keeps its text, pressless, as the reference's does.
 */
import { signal } from "nsh";
import { Text, View } from "nsh";
import type { EditorBlock } from "nsh/base";
import { call, invoke } from "../platform/ipc";

type Pos = { line: number; col: number };
export type BackendCommand = { title: string; command: string; arguments: string[] };
type BackendLens = { range: { start: Pos; end: Pos }; command: BackendCommand | null };

/** One lens as the block layer wants it: its line, its title and its command. */
export type LensRow = { id: string; line: number; title: string; command: BackendCommand | null };

/** The blocks the focused document's lenses take, the `blocks` prop. */
export const lensBlocks = signal<EditorBlock[]>([]);
/** The lens each block id names, looked up by `renderBlock`. */
export const lensRows = signal<ReadonlyMap<string, LensRow>>(new Map());

/** Later asks drop earlier answers: the document switched in between. */
let generation = 0;

/**
 * Maps a lens to the row above its line. A lens without a command title is
 * nothing to press and nothing to show, so it is dropped.
 */
export function toLensRow(lens: BackendLens, index: number): LensRow | null {
  const { command } = lens;
  if (!command?.title) return null;
  return {
    id: `lens-${index}`,
    line: lens.range.start.line,
    title: command.title,
    command: command.command ? command : null,
  };
}

/** The room a lens row takes above its line: one small text row. */
export function toLensBlock(row: LensRow): EditorBlock {
  return { id: row.id, line: row.line, placement: "above", height: 16 };
}

/** Runs a lens's command on the server, as the reference's lens press does. */
export async function runLens(doc: number, command: BackendCommand): Promise<void> {
  try {
    await call(invoke<null>("lsp_execute_command", { doc, command }));
  } catch {
    // A command the server refused (its lens is stale) leaves the row; the
    // next refresh's lenses replace it.
  }
}

/** Asks the server for the lenses of `doc` and lays them out as blocks. */
export async function refreshCodeLens(doc: { id: number }): Promise<void> {
  const current = ++generation;
  try {
    const lenses = await call(invoke<BackendLens[]>("lsp_code_lens", { doc: doc.id }));
    if (current !== generation) return;
    const rows = lenses.map(toLensRow).filter((row): row is LensRow => row !== null);
    lensRows.set(new Map(rows.map((row) => [row.id, row])));
    lensBlocks.set(rows.map(toLensBlock));
  } catch {
    // The server without code lens support keeps the rows as they are.
  }
}

/** Drops the lenses of a document that closed or lost focus. */
export function clearCodeLens() {
  generation += 1;
  lensRows.set(new Map());
  lensBlocks.set([]);
}

/** Draws one lens row: its title, muted and small, pressable when it has a command. */
export function LensBlockView(props: { doc: number | null; value: EditorBlock }) {
  const row = () => lensRows().get(props.value.id);
  return (
    <If when={!!row()}>
      <View
        class="flex-1 justify-center px-1"
        role={row()?.command ? "button" : undefined}
        accessibilityLabel={row()?.title}
        onPress={() => {
          const current = row();
          if (current?.command && props.doc !== null) void runLens(props.doc, current.command);
        }}
      >
        <Text class="text-[11px] text-fg-secondary">{row()?.title}</Text>
      </View>
    </If>
  );
}
