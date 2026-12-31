/**
 * Settings: the dialog the reference opens at Settings… (⌘,), reduced to a
 * schema-driven editor over the settings tree the backend already has.
 *
 * The port has no hand-written page per settings group, and writing 27 of them
 * by hand would be 27 chances to drift from the backend's own defaults. Instead
 * the tree from `settings_get` is the schema: every leaf renders as a control
 * suited to its value, and a change goes back through `settings_set` with the
 * dotted key the backend resolves. A group is a page, a leaf is a field, which
 * is the same shape the reference uses, generated rather than copied.
 *
 * What this cannot do, said plainly: a leaf whose value is a list of objects
 * (servers, mappings, deployment targets, toolchains) has no generic control and
 * is shown read-only with a note. Those pages are the ones the reference writes
 * by hand, and they stay unported until each gets a real editor.
 *
 * Depth beyond a flat key list, as the reference's pages have it: each nested
 * object of a group draws as a section under its own header, and every leaf
 * carries a Reset to Default, which is `settings_set` with JSON `null` (the
 * backend removes the key, so the layer below answers again). No reset
 * command exists to invent; this is the same lever the reference pulls.
 *
 * The dialog also draws no dimmed backdrop: `nsh/base`'s Dialog has
 * `backdropClass`, but no dialog in this host renders one (an AlertDialog does
 * not either), so the frame is the only thing that says it is modal.
 */
import { computed, signal, Text, Scroll, View } from "nsh";
import { Window } from "nsh/desktop";
import { Button, Checkbox, Dialog, Input, Select } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";
import { fieldStyle } from "./fieldStyle";
import { call, invoke } from "../platform/ipc";
import { refreshTheme } from "../workbench/theme";
import { notify } from "../platform/notifications";
import { emptyArrayNote, hasRows, isEnrichedPage, loadPages, PageRows } from "./settingsPages";

export type SettingsScope = "global" | "project";

type Group = { name: string; sections: Section[]; opaque: string[] };

/** One section of a page, as the reference's pages lay theirs out. */
export type Section = { name: string; leaves: SettingField[]; opaque: string[] };

/**
 * A group's sections: each nested object is a section of its own, with its
 * leaves at dotted paths (the backend's key spelling), and the group's own
 * scalars land under the first section so a page of flat values shows no
 * header it does not need. Opaque values report as before, under their section.
 */
export function sectionsOf(node: Record<string, unknown>): Section[] {
  const own: Section = { name: "", leaves: [], opaque: [] };
  const out: Section[] = [own];
  for (const [key, value] of Object.entries(node)) {
    if (typeof value === "object" && value !== null && !Array.isArray(value)) {
      const sub = flatLeaves(key, value as Record<string, unknown>);
      if (sub.leaves.length || sub.opaque.length)
        out.push({
          name: key,
          leaves: sub.leaves.map((l) => ({ ...l, path: `${key}.${l.path}` })),
          opaque: sub.opaque,
        });
    } else {
      const sub = flatLeaves("", { [key]: value });
      own.leaves.push(...sub.leaves);
      own.opaque.push(...sub.opaque);
    }
  }
  return out.filter((s) => s.name !== "" || s.leaves.length || s.opaque.length);
}

const open = signal(false);

// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the fallback dialog holds the key itself while it is open (dialogEscape.ts
// says why); the window path needs no binding, a window the OS dresses takes
// Escape natively.
bindDialogEscape(
  () => open(),
  () => open.set(false),
);

const scope = signal<SettingsScope>("project");
const settings = signal<Record<string, unknown> | null>(null);
const page = signal<string>("");
const filter = signal("");
const failure = signal("");

/** A dotted path into the settings tree, as the backend resolves a key. */
export function at(tree: Record<string, unknown>, path: string): unknown {
  let node: unknown = tree;
  for (const part of path.split(".")) {
    if (typeof node !== "object" || node === null) return undefined;
    node = (node as Record<string, unknown>)[part];
  }
  return node;
}

/** How a leaf is edited, which decides its control and its JSON literal. */
export type SettingField = {
  path: string;
  value: unknown;
  kind: "boolean" | "number" | "text" | "list";
  /** The JSON the backend parses for this value, from the text the user typed. */
  literal: (raw: string) => string;
};

/** The control and the literal for one leaf, from its value's type. */
export function describeField(leaf: { path: string; value: unknown }): SettingField {
  const value = leaf.value;
  const list = Array.isArray(value);
  const kind: SettingField["kind"] =
    typeof value === "boolean" ? "boolean" : typeof value === "number" ? "number" : list ? "list" : "text";
  return {
    ...leaf,
    kind,
    literal: (raw: string) => {
      if (kind === "number") return raw.trim() || "0";
      if (kind === "boolean") return raw === "false" ? "false" : "true";
      if (kind === "list") {
        return JSON.stringify(
          raw
            .split(",")
            .map((part) => part.trim())
            .filter(Boolean),
        );
      }
      return JSON.stringify(raw);
    },
  };
}

/**
 * A group's leaves, flattened to the keys this dialog can edit, plus the names
 * of the values it cannot (a list of objects, a nested object with no page).
 */
export function flatLeaves(
  _prefix: string,
  node: Record<string, unknown>,
): { leaves: SettingField[]; opaque: string[] } {
  const leaves: SettingField[] = [];
  const opaque: string[] = [];
  for (const [key, value] of Object.entries(node)) {
    if (value === null || ["string", "number", "boolean"].includes(typeof value)) {
      leaves.push(describeField({ path: key, value }));
    } else if (Array.isArray(value)) {
      // A list of scalars edits as text; a list of objects has no generic control.
      if (value.every((v) => typeof v !== "object" || v === null)) leaves.push(describeField({ path: key, value }));
      else opaque.push(`${key} (${value.length} entries)`);
    } else if (typeof value === "object") {
      opaque.push(`${key} (nested)`);
    }
  }
  return { leaves, opaque };
}

const pages = computed<Group[]>(() => {
  const tree = settings();
  if (!tree) return [];
  const needle = filter().trim().toLowerCase();
  const out: Group[] = [];
  for (const [name, value] of Object.entries(tree)) {
    if (name === "keymapOverrides" || name === "customKeymaps") continue;
    if (typeof value !== "object" || value === null || Array.isArray(value)) {
      out.push({ name, sections: sectionsOf({ [name]: value }), opaque: [] });
      continue;
    }
    const group = { name, sections: sectionsOf(value as Record<string, unknown>), opaque: [] as string[] };
    if (!needle) {
      out.push(group);
      continue;
    }
    // The search narrows each section's leaves; a section with nothing left is
    // dropped, and a group whose name matches keeps everything, as the
    // reference's Search Settings opens a matched page whole.
    if (name.toLowerCase().includes(needle)) {
      out.push(group);
      continue;
    }
    const sections = group.sections
      .map((s) => ({ ...s, leaves: s.leaves.filter((l) => l.path.toLowerCase().includes(needle)) }))
      .filter((s) => s.leaves.length > 0);
    if (sections.length) out.push({ ...group, sections });
  }
  return out;
});

const current = computed(
  () => pages().find((g) => g.name === page()) ?? pages()[0] ?? { name: "", sections: [], opaque: [] },
);

const label = (path: string) =>
  path
    .split(".")
    .pop()!
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/^./, (c) => c.toUpperCase());

async function load(which: SettingsScope) {
  scope.set(which);
  failure.set("");
  try {
    const tree = await call(
      invoke<Record<string, unknown>>(which === "global" ? "settings_get_global" : "settings_get"),
    );
    settings.set(tree);
    if (!page() || !tree[page()]) page.set(Object.keys(tree)[0] ?? "");
    // The enriched pages read their own commands; a refusal falls back to the tree.
    void loadPages();
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/** Writes one leaf back; `value` is already a JSON literal. */
async function write(path: string, value: string) {
  await writeLeaf(path, value);
  notify({ kind: "info", text: `${label(path)} saved` });
}

/** The write itself, so a caller can report its own outcome: one write, one notification. */
async function writeLeaf(path: string, value: string) {
  try {
    const tree = await call(invoke<Record<string, unknown>>("settings_set", { scope: scope(), key: path, value }));
    settings.set(tree);
    // `appearance.theme` is one of these leaves: re-read it so the choice shows.
    void refreshTheme();
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  }
}

/**
 * Restores one leaf's default: the backend's `settings_set` removes the key
 * when the value is JSON `null` (`SettingsStore::set`), which is the same
 * lever the reference's per-page Reset pulls, without inventing a command.
 */
async function resetLeaf(path: string) {
  await writeLeaf(path, "null");
  notify({ kind: "info", text: `${label(path)} reset to default` });
}

/**
 * The dotted key a leaf is written under. A scalar top-level group's leaf is
 * already the whole key (`keymap`), so it is not prefixed twice; the backend
 * rejects `keymap.keymap` as an unknown setting.
 */
export function leafWritePath(group: string, leaf: { path: string }): string {
  return !group || leaf.path === group ? leaf.path : `${group}.${leaf.path}`;
}

/**
 * Settings this shell stores but does not apply. The keymap preset is fixed at
 * the reference's macOS bindings (`src/platform/keymap.ts`), so a written
 * value changes nothing here.
 */
export function notAppliedNote(group: string, leaf: { path: string }): string | null {
  if (group === "keymap" && leaf.path === "keymap") return "Stored only: this shell binds the macOS preset";
  return null;
}

/**
 * What a page with no editable row says. A search that matched nothing is not
 * the same thing as a page that has no settings here, and the reference's
 * Plugins page reads `No local plugin packages.` because the backend's
 * `plugin_list` answers an empty list.
 */
export function emptyPageText(page: string, searching: boolean): string {
  if (searching) return "No setting matches the search";
  return page === "plugins" ? "No local plugin packages" : "No settings on this page";
}

/** The control for one leaf's value, chosen by its type. */
function Field(props: { leaf: SettingField; prefix: string }) {
  const path = () => leafWritePath(props.prefix, props.leaf);
  const kind = () => props.leaf.kind;
  const note = () => notAppliedNote(props.prefix, props.leaf);
  return (
    <View class="flex-row items-center gap-2 py-1">
      <View class="flex-1">
        <Text class="text-[12px] text-fg">{label(props.leaf.path)}</Text>
        <Text class="text-[10px] text-fg-secondary">{path()}</Text>
        <If when={!!note()}>
          <Text class="text-[10px] text-fg-secondary">{note()}</Text>
        </If>
      </View>
      <If when={kind() === "boolean"}>
        <Checkbox
          checked={!!props.leaf.value}
          accessibilityLabel={label(props.leaf.path)}
          onChange={(e: { checked: boolean }) => void write(path(), JSON.stringify(e.checked))}
        />
      </If>
      <If when={kind() !== "boolean"}>
        <Input
          class="w-[160px]"
          style={fieldStyle}
          value={Array.isArray(props.leaf.value) ? props.leaf.value.join(", ") : String(props.leaf.value ?? "")}
          accessibilityLabel={label(props.leaf.path)}
          onSubmit={(e: { text: string }) => void write(path(), props.leaf.literal(e.text))}
        />
      </If>
      <Button
        accessibilityLabel={`Reset ${label(props.leaf.path)} to default`}
        onPress={() => void resetLeaf(path())}
        class="rounded-sm px-1"
      >
        <Text class="text-[11px] text-fg-secondary">Reset</Text>
      </Button>
    </View>
  );
}

/** The Settings content, shared by the window and the in-page fallback. */
function SettingsBody(props: { width?: number; height?: number }) {
  return (
    <View
      class="flex-1 flex-row gap-2 p-3"
      style={props.width ? { width: props.width, height: props.height } : undefined}
    >
      <View class="gap-1" style={{ width: 220 }}>
        <Select
          value={scope()}
          accessibilityLabel="Settings scope"
          items={[
            { value: "project", title: "Project" },
            { value: "global", title: "Global" },
          ]}
          onChange={(e: { value: string | null }) => void load((e.value ?? "project") as SettingsScope)}
        />
        <Input
          value={filter()}
          placeholder="Search"
          accessibilityLabel="Search settings"
          style={fieldStyle}
          onChange={(e: { value: string }) => filter.set(e.value)}
        />
        <Scroll class="flex-1">
          <View class="gap-0.5">
            <Each of={pages()} key={(g: Group) => g.name}>
              {(g: () => Group) => (
                <Button
                  accessibilityLabel={g().name}
                  onPress={() => page.set(g().name)}
                  class={g().name === current().name ? "rounded-sm bg-accent-soft px-2 py-1" : "rounded-sm px-2 py-1"}
                >
                  <Text class="text-[12px] text-fg">{label(g().name)}</Text>
                </Button>
              )}
            </Each>
          </View>
        </Scroll>
      </View>
      <View class="flex-1 gap-1">
        <Text class="text-[13px] font-semibold text-fg">{label(current().name)}</Text>
        <Text class="text-[11px] text-fg-secondary">{scope() === "project" ? "This project" : "All projects"}</Text>
        <If when={!!failure()}>
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </If>
        <Scroll class="flex-1">
          <View class="gap-1">
            <If when={isEnrichedPage(current().name) && hasRows(current().name)}>
              <PageRows
                page={current().name}
                valueAt={(path: string) => at(settings() ?? {}, path)}
                write={(path: string, value: string) => write(path, value)}
              />
            </If>
            <Each of={current().sections} key={(section: Section) => section.name}>
              {(section: () => Section) => (
                <View class="gap-0.5">
                  <If when={!!section().name}>
                    <Text class="pt-2 pb-1 text-[11px] font-semibold text-fg-secondary">{label(section().name)}</Text>
                  </If>
                  <Each of={section().leaves} key={(leaf: SettingField) => leaf.path}>
                    {(leaf: () => SettingField) => <Field leaf={leaf()} prefix={current().name} />}
                  </Each>
                  <Each of={section().opaque} key={(name: string) => name}>
                    {(name: () => string) => (
                      <Text class="py-1 text-[11px] text-fg-secondary">
                        {name()} (edited per page in the reference, not ported yet)
                      </Text>
                    )}
                  </Each>
                </View>
              )}
            </Each>
            <If when={emptyArrayNote(current().name, at(settings() ?? {}, current().name))}>
              {(note: () => string) => <Text class="py-2 text-[11px] text-fg-secondary">{note()}</Text>}
            </If>
            <If when={current().sections.length === 0 && !(isEnrichedPage(current().name) && hasRows(current().name))}>
              <Text class="py-2 text-[11px] text-fg-secondary">
                {emptyPageText(current().name, filter().trim().length > 0)}
              </Text>
            </If>
          </View>
        </Scroll>
      </View>
    </View>
  );
}

/**
 * Settings as the reference opens it: a window of its own (`settings-<parent>`
 * there, `settings` here), 980x720 with a 900x700 minimum, kept where the user
 * left it. The in-page dialog below stays as the fallback for a platform that
 * cannot open a window or an app whose capabilities do not grant one.
 */
export const SETTINGS_SIZE = { width: 980, height: 720 } as const;

/** The reference's window minimum, `SETTINGS_MIN` in `src-tauri/src/windows.rs`. */
export const SETTINGS_MIN_SIZE = { width: 900, height: 700 } as const;

const SETTINGS_WINDOW_ID = "settings";

function SettingsWindow() {
  return (
    <View testID="settings-window-body" class="flex-1 bg-popover">
      <SettingsBody />
    </View>
  );
}

/** The Settings dialog, the fallback surface; opened by the `file.settings` action. */
export function SettingsDialog() {
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) open.set(false);
      }}
      class="bg-popover rounded-md border border-border"
      style={{ width: 760, height: 560, ...centreMargin(760, 560) }}
    >
      <SettingsBody width={740} height={540} />
    </Dialog>
  );
}

/**
 * Opens Settings (⌘,) at `initial` when given. `newProjects` reads the
 * global layer instead of the current scope, which is what the reference's
 * `file.newProjectsSettings` (newProjects=true) edits.
 */
export async function openSettings(initial?: string, options?: { newProjects?: boolean }) {
  if (initial) page.set(initial);
  const which = options?.newProjects ? "global" : scope();
  // The tree is read either way: the window shows what the dialog shows.
  if (windowed && openSettingsWindow()) {
    open.set(false);
    await load(which);
    return;
  }
  open.set(true);
  await load(which);
}

/** Dropped when the platform cannot open a window (the web build). */
let windowed = true;

/** Forces the in-page dialog; the fallback path, and the one tests drive. */
export function forceInPageSettings(on: boolean) {
  windowed = !on;
}

function openSettingsWindow(): boolean {
  try {
    Window.open(SettingsWindow, {
      id: SETTINGS_WINDOW_ID,
      // A dialog window, as the reference's auxiliary windows are: no OS title
      // bar, so macOS draws no tab strip for it.
      kind: "dialog",
      defaultSize: { ...SETTINGS_SIZE },
      minSize: { ...SETTINGS_MIN_SIZE },
      defaultPosition: "center",
      restoreBounds: true,
    });
    return true;
  } catch (e) {
    // No windows capability (ERR_ACCESS_DENIED) or no desktop window kind
    // (ERR_FEATURE_UNAVAILABLE_ON_PLATFORM): the dialog still works.
    console.warn(`settings: window unavailable (${e instanceof Error ? e.message : String(e)}), using the dialog`);
    return false;
  }
}
