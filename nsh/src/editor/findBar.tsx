/**
 * Find in the open buffer: the in-flow bar under the tab strip, as the
 * reference's `find.inFile` lays it (`FindPanel`, `EditorArea.module.css`
 * `.findContainer`): full editor width, `bg-elev` with a border-bottom, 6px 8px
 * padding, its rows a grid of the mode toggle, the search field and the action
 * buttons, so the bar pushes the buffer down rather than floating over it.
 *
 * nsh's `Editor` takes the search itself (`search`: query, match case, whole
 * word, regex) and reports the match count and the one the caret sits on, so
 * the bar is only the controls and the position readout; the matching,
 * highlighting and wrapping are the editor's. Replace drives the editor's own
 * `replace` / `replaceAll`, which keeps undo and the selections right.
 *
 * The reference's FindBar extras this bar does not draw, each because nothing
 * backs it: Recent Searches and New Line (no search history store and no
 * multi-line `Input` in nsh), Filter Search Results (no selection-scope search
 * in the editor's `search`), and the More menu (no multi-cursor actions).
 */
import { cleanup, computed, keymap, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import type { EditorRef, EditorSearch, EditorSearchResult } from "nsh/base";
import { registerActions, type Action } from "../platform/actions";
import { showToolWindowById } from "../workbench/Workbench";
import { enterReplaceMode } from "../panels/find";
import { metrics } from "../ui/metrics";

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
  showToolWindowById(id);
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

/** One 20x20 icon button of the bar, as the reference's `IconButton size="small"` draws. */
function FindIconButton(props: {
  label: string;
  text: string;
  pressed?: boolean;
  disabled?: boolean;
  onPress: () => void;
}) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      accessibilityState={{ pressed: props.pressed ?? false }}
      onPress={props.disabled ? undefined : props.onPress}
      class={
        props.pressed
          ? "items-center justify-center rounded-sm bg-accent-soft"
          : "items-center justify-center rounded-sm hover:bg-bg-tree-hover"
      }
      style={{ width: 20, height: 20 }}
    >
      <Text class="text-[11px] text-fg">{props.text}</Text>
    </View>
  );
}

/** A text button of the replace row, the reference's small `Button` (24 tall,
 * 0 10px padding, --fs-ui label, src/ui/Button.module.css .small). */
function FindTextButton(props: { label: string; onPress: () => void }) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      onPress={props.onPress}
      class="flex-row items-center justify-center rounded-sm bg-bg-button hover:bg-bg-hover border border-border"
      style={{ height: metrics.control, paddingLeft: 10, paddingRight: 10 }}
    >
      <Text class="text-[13px] text-fg">{props.label}</Text>
    </View>
  );
}

/**
 * The bar itself, drawn by the editor area in flow under the tab strip. The
 * caller places it; the bar owns only its rows, which follow the reference's
 * grid: the Show Replace toggle, the search field, the count and the buttons.
 */
export function FindBar() {
  const s = () => state();
  const set = (patch: Partial<FindState>) => state.set({ ...s(), ...patch });
  // The bar is in flow, so Escape needs a binding of its own: the Overlay that
  // used to hold it took the key natively. The focused field consumes Escape by
  // itself, so `when: "always"` takes it inside text inputs as well.
  const unbind = keymap.bind(
    "escape",
    () => {
      if (state().open) close();
    },
    { overFocused: true, when: "always" },
  );
  cleanup(() => unbind());
  return (
    <If when={s().open}>
      <View
        role="search"
        accessibilityLabel={s().replace ? "Replace in file" : "Find in file"}
        class="bg-bg-elev border-b border-border"
        style={{ paddingTop: 6, paddingLeft: 8, paddingRight: 8, paddingBottom: 6 }}
      >
        <View class="flex-row items-center gap-2" style={{ minHeight: metrics.field }}>
          <FindIconButton
            label={s().replace ? "Hide Replace" : "Show Replace"}
            text={s().replace ? "▾" : "▸"}
            pressed={s().replace}
            onPress={() => set({ replace: !s().replace })}
          />
          <Input
            autoFocus
            value={s().query}
            placeholder="Find"
            accessibilityLabel="Find"
            submitBehavior="submit"
            selectTextOnFocus
            onChange={(e: { value: string }) => set({ query: e.value })}
            onSubmit={() => run("findNext")}
            class="rounded-sm border border-border px-2 text-[12px] text-fg"
            style={{ width: 242, height: 20 }}
          />
          <Text class="text-[11px] text-fg-secondary">{findStatusText(s())}</Text>
          <View class="flex-1" />
          <View class="flex-row items-center gap-1">
            <FindIconButton
              label="Match Case"
              text="Aa"
              pressed={s().caseSensitive}
              onPress={() => set({ caseSensitive: !s().caseSensitive })}
            />
            <FindIconButton
              label="Words"
              text="ab"
              pressed={s().wholeWord}
              onPress={() => set({ wholeWord: !s().wholeWord })}
            />
            <FindIconButton label="Regex" text=".*" pressed={s().regex} onPress={() => set({ regex: !s().regex })} />
            <FindIconButton label="Previous Occurrence" text="↑" onPress={() => run("findPrevious")} />
            <FindIconButton label="Next Occurrence" text="↓" onPress={() => run("findNext")} />
            <FindIconButton label="Close" text="✕" onPress={close} />
          </View>
        </View>
        <If when={s().replace}>
          <View class="flex-row items-center gap-2" style={{ minHeight: metrics.field }}>
            <View style={{ width: 20, height: 20 }} />
            <Input
              value={s().replacement}
              placeholder="Replace"
              accessibilityLabel="Replace"
              submitBehavior="submit"
              onChange={(e: { value: string }) => set({ replacement: e.value })}
              onSubmit={() => replaceOne()}
              class="rounded-sm border border-border px-2 text-[12px] text-fg"
              style={{ width: 242, height: 20 }}
            />
            <View class="flex-1" />
            <View class="flex-row items-center gap-1">
              <FindTextButton label="Replace" onPress={() => replaceOne()} />
              <FindTextButton label="Replace All" onPress={() => void replaceEvery()} />
            </View>
          </View>
        </If>
      </View>
    </If>
  );
}
