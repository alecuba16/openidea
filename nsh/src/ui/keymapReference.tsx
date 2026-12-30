/**
 * The Keymap Reference: the pure builder that groups the bound shortcuts, and
 * the `help.keymapReference` action that opens the dialog.
 *
 * The builder's rules come from the reference's `KeymapReference.tsx`: every
 * bound id, titled from the action registry, grouped by the id prefix, rows
 * sorted by title and the fallback group last.
 *
 * One difference, said plainly: the port's Action has no `category` and no
 * `hidden`, so the group always comes from the id prefix and no row is skipped.
 */
import { computed, signal, Text, Scroll, View } from "nsh";
import { Dialog, Input, Tooltip } from "nsh/base";
import { topMargin } from "./dialogPlacement";
import { getAction, registeredActions, type Action } from "../platform/actions";
import { defaultBindings } from "../platform/keymap";

export interface KeymapEntry {
  id: string;
  title: string;
  shortcuts: string[];
}

export interface KeymapGroup {
  category: string;
  entries: KeymapEntry[];
}

const CATEGORY_OF_PREFIX: Record<string, string> = {
  navigate: "Navigate",
  find: "Find",
  code: "Code",
  refactor: "Refactor",
  file: "File",
  editor: "Editor",
  project: "Project View",
  toolwindow: "Tool Windows",
  run: "Run",
  debug: "Debug",
  vcs: "Git",
};

/** macOS glyphs, the reference's `SYMBOLS` table; the order below is ⌃⌥⇧⌘. */
const SYMBOLS: Record<string, string> = {
  mod: "⌘",
  ctrl: "⌃",
  alt: "⌥",
  shift: "⇧",
  enter: "↵",
  escape: "⎋",
  tab: "⇥",
  backspace: "⌫",
  delete: "⌦",
  up: "↑",
  down: "↓",
  left: "←",
  right: "→",
  space: "Space",
  pageup: "⇞",
  pagedown: "⇟",
};

const MODIFIER_ORDER = ["ctrl", "alt", "shift", "mod"];

/** One nsh keystroke as the reference's macOS formatter draws it: `mod+shift+o` → `⇧⌘O`. */
export function formatShortcut(stroke: string): string {
  const parts = stroke.split("+");
  const key = parts.pop() ?? "";
  const mods = MODIFIER_ORDER.filter((m) => parts.includes(m))
    .map((m) => SYMBOLS[m] ?? m)
    .join("");
  const label =
    key.length === 1 ? key.toUpperCase() : /^f\d{1,2}$/.test(key) ? key.toUpperCase() : (SYMBOLS[key] ?? key);
  return mods + label;
}

/** The last segment of an id, humanised: `navigate.fooBar` → `Foo Bar`. */
function humanize(id: string): string {
  const last = id.slice(id.lastIndexOf(".") + 1);
  return last.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/^./, (c) => c.toUpperCase());
}

/**
 * The bound ids as `[[id, stroke], ...]`, one pair per keystroke, which is the
 * shape the reference's builder takes.
 */
export function boundIds(bindings: Array<{ id: string; keys: string[] }>): Array<[string, string]> {
  return bindings.flatMap(({ id, keys }) => keys.map((stroke) => [id, stroke] as [string, string]));
}

/**
 * The bindings the shell really installs: `bindDefaultKeymap` skips an id with
 * no registered action, so a row for one would advertise a key nothing answers.
 * The reference lists its keymap's ids regardless; here the list is the live set.
 */
export function boundBindings(): Array<{ id: string; keys: string[] }> {
  return defaultBindings().filter(({ id }) => !!getAction(id));
}

/**
 * Shortcuts grouped by category: every bound id, titled from the action
 * registry (a keymap id without a registered action uses a humanised id),
 * grouped by the id prefix, rows sorted by title, the fallback group last.
 */
export function keymapReference(
  actions: Array<Pick<Action, "id" | "title">>,
  bindings: Array<{ id: string; keys: string[] }>,
  filter = "",
  other = "Other",
): KeymapGroup[] {
  const byId = new Map<string, string[]>();
  for (const [id, stroke] of boundIds(bindings)) {
    const list = byId.get(id) ?? [];
    if (!list.includes(stroke)) list.push(stroke);
    byId.set(id, list);
  }
  const titles = new Map(actions.map((a) => [a.id, a.title]));
  const q = filter.trim().toLowerCase();
  const groups = new Map<string, KeymapEntry[]>();
  for (const [id, strokes] of byId) {
    const title = titles.get(id) || humanize(id);
    const shortcuts = strokes.map(formatShortcut);
    if (q) {
      const hay = [title, id, ...shortcuts, ...strokes].join(" ").toLowerCase();
      if (!hay.includes(q)) continue;
    }
    const category = CATEGORY_OF_PREFIX[id.split(".")[0] ?? ""] ?? other;
    const list = groups.get(category) ?? [];
    list.push({ id, title, shortcuts });
    groups.set(category, list);
  }
  return [...groups.entries()]
    .sort(([a], [b]) => (a === other ? 1 : b === other ? -1 : a.localeCompare(b)))
    .map(([category, entries]) => ({ category, entries: entries.sort((a, b) => a.title.localeCompare(b.title)) }));
}

const open = signal(false);
const filter = signal("");

const groups = computed(() =>
  keymapReference(
    registeredActions().map(({ id, title }) => ({ id, title })),
    boundBindings(),
    filter(),
  ),
);

/** The shortcut count, the builder's rows over all groups. */
export function keymapCount(list: KeymapGroup[]): number {
  return list.reduce((n, g) => n + g.entries.length, 0);
}

/** Opens the Keymap Reference, as the reference's `showKeymapReference` does. */
export function openKeymapReference(): void {
  filter.set("");
  open.set(true);
}

/** The name the port's keymap module gives its one preset; the reference's macOS keymap, whose `Meta` is nsh's `mod`. */
export const KEYMAP_PRESET = "IntelliJ IDEA (macOS)";

/** The shortcut count as the reference's plural string writes it. */
export function shortcutCount(count: number): string {
  return count === 1 ? "1 shortcut" : `${count} shortcuts`;
}

/** One shortcut, drawn as the reference's `Kbd`. */
function Key(props: { label: string }) {
  return (
    <Text class="rounded-sm border border-border bg-bg-control px-1 py-0.5 text-[11px] text-fg">{props.label}</Text>
  );
}

/** One action row: the title on the left, the shortcuts on the right, the id as its tooltip. */
function Row(props: { entry: KeymapEntry }) {
  return (
    <View
      class="flex-row items-center justify-between gap-2 rounded-sm px-2 py-1 hover:bg-bg-tree-hover"
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.entry.id}</Text>
        </Tooltip>
      }
    >
      <Text class="text-[12px] text-fg truncate">{props.entry.title}</Text>
      <View class="flex-row items-center gap-1">
        <Each of={props.entry.shortcuts} key={(s: string) => s}>
          {(s: () => string) => <Key label={s()} />}
        </Each>
      </View>
    </View>
  );
}

/** Mounted once by the shell; draws the dialog whenever it was asked for. */
export function KeymapReferenceDialog() {
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) open.set(false);
      }}
      accessibilityLabel="Keymap Reference"
      class="bg-popover rounded-md border border-border"
      style={{ width: 720, height: 520, ...topMargin(720) }}
    >
      <View class="gap-2 p-3" style={{ width: 700, height: 500 }}>
        <Text class="text-[13px] font-semibold text-fg">Keymap Reference</Text>
        <View class="flex-row items-center gap-2">
          <Input
            autoFocus
            value={filter()}
            placeholder="Filter by action or shortcut"
            accessibilityLabel="Filter by action or shortcut"
            onChange={(e: { value: string }) => filter.set(e.value)}
            class="flex-1 rounded-sm border border-border px-2 py-1 text-[12px] text-fg"
          />
          <Text class="text-[11px] text-fg-secondary shrink-0">
            {`Keymap: ${KEYMAP_PRESET}`} · {shortcutCount(keymapCount(groups()))}
          </Text>
        </View>
        <Scroll class="flex-1">
          <View class="gap-2">
            <If
              when={groups().length > 0}
              else={<Text class="py-2 text-[12px] text-fg-secondary">No matching shortcuts</Text>}
            >
              <Each of={groups()} key={(g: KeymapGroup) => g.category}>
                {(g: () => KeymapGroup) => (
                  <View class="gap-0.5">
                    <Text class="pt-1 pb-1 text-[11px] font-semibold text-fg-secondary">{g().category}</Text>
                    <Each of={g().entries} key={(e: KeymapEntry) => e.id}>
                      {(e: () => KeymapEntry) => <Row entry={e()} />}
                    </Each>
                  </View>
                )}
              </Each>
            </If>
          </View>
        </Scroll>
      </View>
    </Dialog>
  );
}
