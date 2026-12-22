/**
 * Find in the open buffer: the bar that drops over the editor's top-right
 * corner, as the reference's `find.inFile` opens.
 *
 * nsh's `Editor` takes the search itself (`search`: query, match case, whole
 * word, regex) and reports the match count and the one the caret sits on, so
 * the bar is only the controls and the position readout; the matching,
 * highlighting and wrapping are the editor's. Replace drives the editor's own
 * `replace` / `replaceAll`, which keeps undo and the selections right.
 */
import { computed, Overlay, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import type { EditorRef, EditorSearch, EditorSearchResult } from "nsh/base";
import { registerActions, type Action } from "../platform/actions";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";
import { enterReplaceMode } from "../panels/find";

/** What the bar holds. It outlives the bar being closed, so a repeated search is one keystroke. */
type FindState = {
  /** The bar is on screen and holds the focus. */
  open: boolean;
  /** The replace row shows too (`find.replaceInFile`). */
  replace: boolean;
  query: string;
  replacement: string;
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
  /** The last count the editor reported, for the "3 of 17" readout. */
  count: number;
  current: number | null;
  error: string | null;
};

/** A fresh bar: closed, with nothing searched yet. */
const initial: FindState = {
  open: false,
  replace: false,
  query: "",
  replacement: "",
  caseSensitive: false,
  wholeWord: false,
  regex: false,
  count: 0,
  current: null,
  error: null,
};

const state = signal<FindState>(initial);
/** The editor the bar drives; set by the editor area, null when none is open. */
const target = signal<EditorRef | null>(null);

/** The search the editor should run: null while the bar is closed, so it clears its highlights. */
export const editorSearch = computed<EditorSearch | null>(() => {
  const s = state();
  if (!s.open || !s.query) return null;
  return {
    query: s.query,
    caseSensitive: s.caseSensitive,
    wholeWord: s.wholeWord,
    regex: s.regex,
  };
});

/** Tells the bar which editor it drives (the editor area's ref, as it mounts and unmounts). */
export function setFindTarget(ref: EditorRef | null) {
  target.set(ref);
  // A bar whose editor went away has nothing to search: close it rather than
  // leave controls that silently do nothing.
  if (!ref && state().open) close();
}

/** The editor's report of what the current search found. */
export function reportSearchResult(result: EditorSearchResult) {
  const s = state();
  if (!s.open) return;
  state.set({ ...s, count: result.count, current: result.current ?? null, error: result.error ?? null });
}

function open(replace: boolean) {
  const s = state();
  // Kept from the last search: reopening with the previous query selected is
  // what the reference does, and it makes a repeated search one keystroke.
  state.set({ ...s, open: true, replace });
}

function close() {
  // The query, the replacement and the toggles stay, so reopening with the last
  // query selected is the reference's behaviour.
  state.set({ ...state(), open: false, replace: false, count: 0, current: null, error: null });
  target()?.focus();
}

function run(command: "findNext" | "findPrevious") {
  if (!state().open || !state().query) return;
  target()?.run(command);
}

function replaceOne() {
  const s = state();
  if (!s.open || !s.query) return;
  // The editor replaces the match the selection is on and moves to the next,
  // so the bar only has to hand it the text.
  target()?.replace(s.replacement);
}

async function replaceEvery() {
  const s = state();
  if (!s.open || !s.query) return;
  await target()?.replaceAll(s.replacement);
}

/** Reveals a tool window, as `navigate.ts` does for its own entries. */
function showWindow(id: string) {
  const window = byId(id);
  if (!window) return;
  const anchor = window.anchor;
  active.update((a) => ({ ...a, [anchor]: id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
}

const actions: Action[] = [
  { id: "find.inFile", title: "Find in File", run: () => open(false) },
  { id: "find.replaceInFile", title: "Replace in File", run: () => open(true) },
  {
    id: "find.replaceInPath",
    title: "Replace in Path",
    run: () => {
      showWindow("find");
      enterReplaceMode();
    },
  },
  { id: "find.next", title: "Find Next", run: () => run("findNext") },
  { id: "find.previous", title: "Find Previous", run: () => run("findPrevious") },
];

export function registerFindActions(): () => void {
  return registerActions(actions);
}

/** The readout: "3 of 17", "No results", or the reason a regex did not compile. */
export function findStatusText(s: FindState): string {
  if (s.error) return s.error;
  if (!s.query) return "";
  if (!s.count) return "No results";
  return `${(s.current ?? 0) + 1} of ${s.count}`;
}

function Toggle(props: { label: string; on: boolean; onPress: () => void }) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{ pressed: props.on }}
      onMouseUp={props.onPress}
      class={
        props.on
          ? "rounded-sm bg-accent-soft px-1 py-0.5 text-[11px] text-fg"
          : "rounded-sm px-1 py-0.5 text-[11px] text-fg-secondary hover:bg-bg-tree-hover"
      }
    >
      <Text class={props.on ? "text-[11px] text-fg" : "text-[11px] text-fg-secondary"}>{props.label}</Text>
    </View>
  );
}

/**
 * Mounted by the editor area; draws nothing while the bar is closed.
 *
 * An `Overlay` anchored to the editor's own view, top-right: Escape reaches it
 * natively and is taken from the focused editor, which a `keymap.bind` did not
 * manage here (the bar stayed open on Escape, proven live).
 */
export function FindBar() {
  const s = () => state();
  const set = (patch: Partial<FindState>) => state.set({ ...s(), ...patch });
  return (
    <If when={s().open}>
      <Overlay anchor={target()?.node ?? null} placement="top" align="end" offset={8} margin={8} onCancel={close}>
        <View
          class="gap-1 rounded-md border border-border bg-popover px-2 py-1"
          style={{ width: 420 }}
          accessibilityLabel="Find in file"
        >
          <View class="flex-row items-center gap-1">
            <Input
              autoFocus
              value={s().query}
              placeholder="Find"
              accessibilityLabel="Find"
              submitBehavior="submit"
              selectTextOnFocus
              onChange={(e: { value: string }) => set({ query: e.value })}
              onSubmit={() => run("findNext")}
              class="flex-1 rounded-sm border border-border px-2 py-1 text-[12px] text-fg"
            />
            <Text class="text-[11px] text-fg-secondary">{findStatusText(s())}</Text>
            <Toggle label="Aa" on={s().caseSensitive} onPress={() => set({ caseSensitive: !s().caseSensitive })} />
            <Toggle label="ab|" on={s().wholeWord} onPress={() => set({ wholeWord: !s().wholeWord })} />
            <Toggle label=".*" on={s().regex} onPress={() => set({ regex: !s().regex })} />
            <Toggle label="Previous" on={false} onPress={() => run("findPrevious")} />
            <Toggle label="Next" on={false} onPress={() => run("findNext")} />
          </View>
          <If when={s().replace}>
            <View class="flex-row items-center gap-1">
              <Input
                value={s().replacement}
                placeholder="Replace with"
                accessibilityLabel="Replace with"
                submitBehavior="submit"
                onChange={(e: { value: string }) => set({ replacement: e.value })}
                onSubmit={() => replaceOne()}
                class="flex-1 rounded-sm border border-border px-2 py-1 text-[12px] text-fg"
              />
              <Toggle label="Replace" on={false} onPress={() => replaceOne()} />
              <Toggle label="Replace all" on={false} onPress={() => void replaceEvery()} />
            </View>
          </If>
          <View class="flex-row justify-end">
            <Toggle label="Close" on={false} onPress={close} />
          </View>
        </View>
      </Overlay>
    </If>
  );
}
