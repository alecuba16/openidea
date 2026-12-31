/**
 * A list picker: the dialog the reference opens whenever an action needs one of
 * several things chosen before it can run (a branch, a commit, a configuration,
 * a data source, a server).
 *
 * Most of the menu ids this port leaves unregistered are blocked on exactly
 * this, not on a missing command: the backend already answers the list, and the
 * action only needs the user's pick.
 *
 * It is an `Overlay` rather than a `Dialog` for two reasons the reference
 * shares: a picker is a floating list with a query field that narrows as you
 * type, and its keyboard belongs to the field, so Enter submits the query
 * instead of pressing a dialog button. `Dialog` would also place it at the
 * window's top-left on the web host (a native panel primitive) and give Enter
 * to its first button.
 *
 * Keys: typing filters, Up/Down move the highlight, Enter picks the highlighted
 * row, Escape closes with `null`. The rows stay pressable for a pointer.
 *
 * A picker whose list is a server query (`search`) asks again as the query
 * changes rather than filtering rows it was handed, which is what Go to File
 * and the symbol pickers need: the index ranks the matches, so narrowing here
 * would only hide that ranking. A picker with `scopes` draws the reference's
 * scope tab row (its Search Everywhere tabs) and re-asks the current query in
 * the scope the user picked.
 */
import { cleanup, computed, keymap, signal, Text, View, Overlay, windowSize } from "nsh";
import { Input } from "nsh/base";

/** How wide the overlay is drawn; its height follows the rows it has. */
const WIDTH = 700;
/** The reference's top anchor: 10vh of the backdrop's `.top` plus the dialog's
 * own 9vh margin (SearchEverywhere.module.css `.dialog`), measured y152 at 800. */
const TOP_VH = 19;
/** The reference's scope tab height (measured 26 live, 13px labels). */
const SCOPE_TAB_HEIGHT = 26;

/** One scope a picker can search, as the reference's Search Everywhere tabs. */
export type PickScope = {
  /** Stable key, the tab's identity while the picker is open. */
  id: string;
  label: string;
  /** Rows for a query in this scope; without it the scope is not offered. */
  search: (query: string) => Promise<Array<PickItem<unknown>>>;
};

export type PickItem<T> = {
  /** Stable key for the list. */
  key: string;
  /** The row's own text: a branch name, a commit subject, a configuration name. */
  label: string;
  /** A second line, when the picker has something more to say (an author, a date). */
  detail?: string;
  value: T;
};

type Pending<T> = {
  title: string;
  items: Array<PickItem<T>>;
  /** What the user typed: the rows drawn are the ones it matches. */
  query: string;
  /** The row the keyboard is on, within the filtered rows. */
  cursor: number;
  /** Asks the source for the rows of a query, for a list too big to hold. */
  search?: (query: string) => Promise<Array<PickItem<T>>>;
  /** The scopes this picker can search, as the reference's tab row; absent for a plain one-of-many choice. */
  scopes?: Array<PickScope>;
  /** Which of `scopes` is selected; the first when the picker opens. */
  scope: string | null;
  /** A search is in flight: the rows drawn are the previous query's. */
  busy?: boolean;
  /** Empty-state text, for a list that turns out to have nothing in it. */
  empty: string;
  resolve: (picked: T | null) => void;
};

/**
 * The picker currently open, if any. One at a time: a second `pickOne` while a
 * picker is open replaces it, which is what the reference does too (its pickers
 * are single overlays, not a stack).
 */
const pending = signal<Pending<unknown> | null>(null);

/**
 * Asks the user to choose one of `items`.
 *
 * Resolves with the chosen value, or `null` when the picker is dismissed
 * (Escape, a press outside, or an empty list); it never rejects, so a caller can
 * write `const picked = await pickOne(...); if (!picked) return;` without a try.
 *
 * `scopes`, when the caller has several things to search, draws the reference's
 * scope tab row over the field (its Search Everywhere labels); a tab switches
 * the search to its own source and re-asks the query. A picker without scopes is
 * the plain one-of-many choice the reference opens for a branch or a commit.
 */
export function pickOne<T>(options: {
  title: string;
  items: Array<PickItem<T>>;
  search?: (query: string) => Promise<Array<PickItem<T>>>;
  scopes?: Array<PickScope>;
  /** Which of `scopes` opens selected; the first when absent. */
  initialScope?: string;
  empty?: string;
}): Promise<T | null> {
  const previous = pending();
  const scopes = options.scopes && options.scopes.length > 0 ? options.scopes : undefined;
  const first = scopes?.find((s) => s.id === options.initialScope) ?? scopes?.[0];
  const next = new Promise<T | null>((resolve) => {
    pending.set({
      title: options.title,
      items: options.items,
      query: "",
      cursor: 0,
      search: scopes ? (query) => searchInScope(scopes, first!.id, query) : options.search,
      scopes,
      scope: scopes ? first!.id : null,
      empty: options.empty ?? "Nothing to choose from",
      resolve: (picked) => resolve(picked as T | null),
    });
  });
  // Release the picker this one replaced after the swap, so a caller awaiting it
  // never waits for an overlay that is no longer on screen.
  if (previous) queueMicrotask(() => previous.resolve(null));
  return next;
}

/** The rows of `query` in the scope `id`, narrowed to its own source. */
function searchInScope(scopes: Array<PickScope>, id: string, query: string): Promise<Array<PickItem<unknown>>> {
  const scope = scopes.find((s) => s.id === id);
  return scope ? scope.search(query) : Promise.resolve([]);
}

/** Switches the picker to another scope: the query keeps its rows from the new scope. */
function selectScope(id: string) {
  const current = pending();
  if (!current?.scopes || current.scope === id) return;
  pending.set({
    ...current,
    scope: id,
    search: (query) => searchInScope(current.scopes!, id, query),
    items: [],
    cursor: 0,
    busy: true,
  });
  void searchFor(current.query);
}

function close(picked: unknown) {
  const current = pending();
  pending.set(null);
  current?.resolve(picked);
}

/** Bumped per search, so an answer for an older query never lands on a newer one. */
let searchToken = 0;

/** Re-asks the source for `query`'s rows; only the newest query's answer is kept. */
async function searchFor(query: string) {
  const current = pending();
  if (!current?.search) return;
  const token = ++searchToken;
  pending.set({ ...current, busy: true });
  let items: Array<PickItem<unknown>>;
  try {
    items = (await current.search(query)) as Array<PickItem<unknown>>;
  } catch {
    items = [];
  }
  const latest = pending();
  // The picker may have closed, or the user typed on: only the newest answer lands.
  if (token !== searchToken || !latest) return;
  pending.set({ ...latest, items, busy: false, cursor: 0 });
}

/**
 * The rows the query matches: every word of it has to occur in the label or the
 * detail, in any order, which is how the reference's own pickers narrow.
 */
export function matchingRows<T>(items: Array<PickItem<T>>, query: string): Array<PickItem<T>> {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return items;
  return items.filter((item) => {
    const haystack = `${item.label} ${item.detail ?? ""}`.toLowerCase();
    return words.every((word) => haystack.includes(word));
  });
}

/**
 * The rows on screen: a server-backed picker was asked for exactly this query,
 * so its answer is already the match set; a held list narrows here.
 */
function visibleRows<T>(current: Pending<T>): Array<PickItem<T>> {
  return current.search ? current.items : matchingRows(current.items, current.query);
}

/** Moves the keyboard cursor, keeping it on a row. */
function moveCursor(delta: number) {
  const current = pending();
  if (!current) return;
  const count = visibleRows(current).length;
  if (!count) return;
  const next = Math.min(Math.max(current.cursor + delta, 0), count - 1);
  pending.set({ ...current, cursor: next });
}

/** Picks the row under the keyboard cursor, if any. */
function pickCursor() {
  const current = pending();
  if (!current) return;
  const item = visibleRows(current)[current.cursor];
  if (item) close(item.value);
}

/** Mounted once by the shell; draws whatever `pickOne` was asked for. */
export function PickDialog() {
  const view = () => pending();
  // An Overlay without an anchor lays out at the root's top-left, so the picker
  // anchors itself where the reference's Search Everywhere dialog sits: centred
  // across, and its top at 10vh + 9vh of the window's height, the reference's own
  // `.top` backdrop padding plus the dialog's margin-top.
  const anchor = () => {
    const size = windowSize();
    return { x: Math.max(0, (size.width - WIDTH) / 2), y: Math.max(0, (size.height * TOP_VH) / 100) };
  };
  // The room the picker has: down to the window's bottom, as the reference's
  // `min(var(--se-max-height), 80vh)` keeps its own list inside the window.
  const pickerMaxHeight = computed(() => {
    const size = windowSize();
    return Math.max(120, size.height - (size.height * TOP_VH) / 100 - 24);
  });
  // Rows narrowed by the query, and kept in step by the cursor's own clamp so a
  // query that shrinks the list never leaves the highlight past its end.
  const rows = computed(() => {
    const current = pending();
    return current ? visibleRows(current) : [];
  });
  const unbinds = [
    keymap.bind("up", () => moveCursor(-1), { overFocused: true }),
    keymap.bind("down", () => moveCursor(1), { overFocused: true }),
    keymap.bind("enter", () => pickCursor()),
  ];
  cleanup(() => unbinds.forEach((unbind) => unbind()));
  return (
    <If when={!!view()}>
      <Overlay
        anchor={anchor()}
        placement="bottom"
        align="start"
        onPressOutside={() => close(null)}
        onCancel={() => close(null)}
      >
        <View
          class="gap-2 rounded-md bg-popover border border-border px-2 py-2"
          style={{ width: WIDTH, maxHeight: pickerMaxHeight() }}
        >
          {/* The scope tab row, only for a picker with several sources, as the
              reference's Search Everywhere draws its tabs over the field; a
              plain choice keeps its title, which is the reference's own dialog
              title line for those. */}
          <If when={!!view()?.scopes}>
            <View role="tablist" accessibilityLabel="Search scope" class="flex-row gap-1">
              <Each of={view()?.scopes ?? []}>
                {(scope: () => PickScope) => (
                  <View
                    role="tab"
                    accessibilityLabel={scope().label}
                    accessibilityState={{ selected: view()?.scope === scope().id }}
                    onPress={() => selectScope(scope().id)}
                    class={
                      view()?.scope === scope().id
                        ? "items-center justify-center rounded-md bg-bg-stripe-selected px-2"
                        : "items-center justify-center rounded-md px-2 hover:bg-bg-tree-hover"
                    }
                    style={{ height: SCOPE_TAB_HEIGHT }}
                  >
                    <Text class="text-[13px] text-fg">{scope().label}</Text>
                  </View>
                )}
              </Each>
            </View>
          </If>
          <If when={!view()?.scopes}>
            <Text class="text-[12px] font-medium text-fg">{view()?.title ?? ""}</Text>
          </If>
          <Input
            autoFocus
            value={view()?.query ?? ""}
            placeholder="Type to search"
            accessibilityLabel={view()?.title ?? "Choose"}
            submitBehavior="submit"
            onChange={(e: { value: string }) => {
              pending.set({ ...view()!, query: e.value, cursor: 0 });
              if (view()?.search) void searchFor(e.value);
            }}
            onSubmit={() => pickCursor()}
            class="rounded-sm border border-border px-2 py-1 text-[12px] text-fg"
          />
          <View class="flex-1" style={{ maxHeight: 320 }}>
            <If
              when={rows().length > 0}
              else={
                <Text class="py-2 text-[12px] text-fg-secondary">
                  {view()?.busy ? "Searching…" : (view()?.empty ?? "")}
                </Text>
              }
            >
              <Each of={rows()}>
                {(item: () => PickItem<unknown>) => {
                  const selected = () => rows()[view()?.cursor ?? 0]?.key === item().key;
                  return (
                    <View
                      role="button"
                      accessibilityLabel={item().label}
                      onMouseUp={() => close(item().value)}
                      class={
                        selected()
                          ? "flex-row items-baseline gap-2 rounded-sm bg-accent-soft px-2 py-1"
                          : "flex-row items-baseline gap-2 rounded-sm px-2 py-1 hover:bg-bg-tree-hover"
                      }
                    >
                      <Text class="text-[12px] text-fg">{item().label}</Text>
                      <If when={!!item().detail}>
                        <Text class="text-[11px] text-fg-secondary truncate">{item().detail ?? ""}</Text>
                      </If>
                    </View>
                  );
                }}
              </Each>
            </If>
          </View>
        </View>
      </Overlay>
    </If>
  );
}
