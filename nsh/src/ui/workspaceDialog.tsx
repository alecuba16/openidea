/**
 * The New Workspace dialog, this port's form over `editor/workspaceForm`:
 * name and location, the linked project list, Add Projects discovering real
 * folders under a picked root, and the stored-workspace question the wire
 * reports. Ported from the reference's `WorkspaceDialog.tsx` create mode.
 *
 * Both browse rows use `folderPicker.tsx`'s `pickFolder`, the in-app browser
 * this port has for the reference's OS directory chooser, and the location
 * stays editable by hand, as the reference's Input also is. The reference's
 * remote-window browsing (a remote window browses the machine its commands
 * run on) and its multi-folder Add Projects stay out: this shell has one
 * window, and the picker takes one folder per press.
 *
 * Mount next to the other dialogs (App.tsx); `openWorkspaceDialog` is what
 * the `workspace.create` action calls.
 */
import { signal, Text, View, Scroll, Image, token } from "nsh";
import { Button, Checkbox, Dialog, Input, Tooltip } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { notify } from "../platform/notifications";
import { iconFor } from "../workbench/icons";
import {
  addProject,
  applyDiscovery,
  defaultDraft,
  discoverProjects,
  discoverySelection,
  existsSummary,
  includedProjects,
  pathBasename,
  saveWorkspace,
  type Discovery,
  type Draft,
  type ExistsChoice,
  type ProjectDiscovery,
  type Workspace,
} from "../editor/workspaceForm";
import { promptText } from "../editor/promptText";
import { pickFolder } from "./folderPicker";
import { openProject } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";
import { bindDialogEscape } from "./dialogEscape";
import { fieldStyle } from "./fieldStyle";

const open = signal(false);
const draft = signal<Draft>(defaultDraft(null));
const discovery = signal<Discovery | null>(null);
const scanning = signal(false);
const failure = signal("");
const saving = signal(false);

// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the dialog holds it itself while it is open (dialogEscape.ts says why).
// A save in flight keeps the dialog open, as its own close guard does.
bindDialogEscape(
  () => open(),
  () => {
    if (!saving()) open.set(false);
  },
);

/** Opens the dialog on a fresh form, defaults from the open project. */
export function openWorkspaceDialog(): void {
  draft.set(defaultDraft(projectRoot()));
  discovery.set(null);
  scanning.set(false);
  failure.set("");
  saving.set(false);
  open.set(true);
}

/** The picker the browse rows call: the real one, scriptable by a harness. */
let pickFolderFn: typeof pickFolder = pickFolder;

/** Test-only: the scripted picker a harness installs. */
export function setFolderPickerForTests(fn: typeof pickFolder): void {
  pickFolderFn = fn;
}

/** The form as it stands, for the tests that read what a browse wrote. */
export function currentDraft(): Draft {
  return draft();
}

/**
 * Add Projects: the picker names a root folder and the scan reads it, the
 * reference's browse("project") with one folder per press (its chooser
 * takes many; this port's picker takes one).
 */
async function scanProjects(): Promise<void> {
  const root = await pickFolderFn("Add Projects");
  if (!root) return;
  scanning.set(true);
  failure.set("");
  try {
    const found: ProjectDiscovery = await discoverProjects([root]);
    const linked = includedProjects(draft());
    discovery.set({ found, linked, selected: discoverySelection(found, linked) });
  } catch (e) {
    failure.set(e instanceof Error ? e.message : String(e));
  } finally {
    scanning.set(false);
  }
}

/** The Location row's Browse: the picker names the workspace's folder, as the reference's chooser does. */
async function browseLocation(): Promise<void> {
  const picked = await pickFolderFn("Workspace Location", draft().path || undefined);
  if (!picked) return;
  draft.set({ ...draft(), path: picked });
}

/** The exists question, the reference's `askExisting`: Open, or Replace when free. */
async function chooseExists(root: string, workspace: Workspace, isOpen: boolean): Promise<ExistsChoice> {
  const replacing = isOpen
    ? "It is open in a window. To change its projects, use Manage Workspace there."
    : "Replacing it changes its name and project list. Project folders stay in place.";
  const result = await promptText({
    title: "Workspace Already Exists",
    description: `${root} already contains the workspace "${workspace.name}". ${existsSummary(workspace)}\n\n${replacing}`,
    actions: [
      ...(isOpen ? [] : [{ id: "replace", label: "Replace" }]),
      { id: "open", label: "Open Existing", role: "default" },
      { id: "back", label: "Back", role: "cancel" },
    ],
  });
  if (result.action === "replace") return { kind: "replace" };
  if (result.action === "open") return { kind: "open", root };
  return { kind: "back" };
}

/** Create: the wire writes it, a stored one is resolved, then it opens. */
async function create(): Promise<void> {
  if (saving() || discovery()) return;
  saving.set(true);
  failure.set("");
  try {
    const root = await saveWorkspace(draft(), chooseExists);
    if (root === null) return;
    open.set(false);
    await openProject(root);
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    failure.set(message);
    notify({ kind: "error", text: message });
  } finally {
    saving.set(false);
  }
}

/** One linked project row, with its Remove icon button, as the reference lists them. */
function ProjectRow(props: { path: string; busy: boolean }) {
  const remove = () => draft.set({ ...draft(), projects: draft().projects.filter((p) => p !== props.path) });
  return (
    <View class="flex-row items-center gap-2 rounded-sm px-2 py-1">
      <Image src={iconFor("folder")} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
      <View class="flex-1">
        <Text class="text-[12px] text-fg">{pathBasename(props.path)}</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{props.path}</Text>
      </View>
      <View
        role="button"
        accessibilityLabel={`Remove ${pathBasename(props.path)}`}
        accessibilityState={{ disabled: props.busy }}
        onPress={props.busy ? undefined : remove}
        tooltip={
          <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
            <Text class="text-[11px] text-fg-tooltip">{`Remove ${pathBasename(props.path)}`}</Text>
          </Tooltip>
        }
        class="flex items-center justify-center rounded-sm hover:bg-bg-hover"
        style={{ width: 24, height: 24 }}
      >
        <Image src={iconFor("close")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
      </View>
    </View>
  );
}

/** The discovery view over the found projects, the reference's Choose Projects. */
function DiscoveryView(props: { current: Discovery }) {
  const toggle = (path: string, checked: boolean) => {
    const selected = new Set(props.current.selected);
    if (checked) selected.add(path);
    else selected.delete(path);
    discovery.set({ ...props.current, selected });
  };
  return (
    <View class="flex-1 gap-2" style={{ maxHeight: 260 }}>
      <View class="flex-row items-baseline justify-between">
        <Text class="text-[12px] text-fg">Projects found</Text>
        <Button accessibilityLabel="Back" onPress={() => discovery.set(null)} class="h-7 rounded-md bg-bg-control px-4">
          <Text class="text-[13px] text-fg">Back</Text>
        </Button>
      </View>
      <Text class="text-[11px] text-fg-secondary">Choose the projects to link to this workspace.</Text>
      <Scroll class="flex-1">
        <View class="gap-0.5">
          <Each of={props.current.found.projects} key={(p) => p.path}>
            {(found: () => { path: string; root: string; relative_path: string }) => {
              const linked = () => props.current.linked.includes(found().path);
              return (
                <View class="flex-row items-center gap-2 rounded-sm px-2 py-1">
                  <Checkbox
                    checked={props.current.selected.has(found().path)}
                    disabled={linked()}
                    accessibilityLabel={found().relative_path}
                    onChange={(e: { checked: boolean }) => toggle(found().path, e.checked)}
                  />
                  <View class="flex-1">
                    <Text class="text-[12px] text-fg">{found().relative_path}</Text>
                    <If when={linked()}>
                      <Text class="text-[11px] text-fg-secondary">Already linked</Text>
                    </If>
                    <If when={!linked()}>
                      <Text class="text-[11px] text-fg-secondary">{pathBasename(found().root)}</Text>
                    </If>
                  </View>
                </View>
              );
            }}
          </Each>
        </View>
      </Scroll>
      <If when={props.current.found.truncated}>
        <Text class="text-[11px] text-fg-secondary">
          Search stopped at the entry limit. More projects may exist; choose a smaller folder to search again.
        </Text>
      </If>
      <View class="flex-row gap-2 justify-end">
        <Button
          accessibilityLabel="Add Selected"
          disabled={props.current.selected.size === 0}
          onPress={() => {
            const next = applyDiscovery(draft(), props.current);
            draft.set(next.draft);
            discovery.set(next.discovery);
          }}
          class="h-7 rounded-md bg-accent px-4"
        >
          <Text class="text-[13px] text-fg-on-accent">Add Selected</Text>
        </Button>
      </View>
    </View>
  );
}

export function WorkspaceDialog() {
  const busy = () => saving() || scanning();
  const current = () => discovery();
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open && !saving()) open.set(false);
      }}
      accessibilityLabel="New Workspace"
      class="bg-popover rounded-md border border-border"
      style={{ width: 640, height: 476, ...centreMargin(640, 476) }}
    >
      <View class="gap-2 p-3" style={{ width: 620, height: 456 }}>
        <Text class="text-[13px] font-semibold text-fg">New Workspace</Text>
        <If when={!!current()} else={<View class="flex-1" />}>
          <DiscoveryView current={current()!} />
        </If>
        <If when={!current()}>
          <View class="gap-1">
            <Text class="text-[11px] text-fg-secondary">Name</Text>
            <Input
              value={draft().name}
              accessibilityLabel="Workspace name"
              disabled={busy()}
              style={fieldStyle}
              onChange={(e: { value: string }) => draft.set({ ...draft(), name: e.value })}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[11px] text-fg-secondary">Location</Text>
            <View class="flex-row items-center gap-2">
              <Input
                value={draft().path}
                placeholder="/absolute/path/to/workspace"
                accessibilityLabel="Workspace location"
                disabled={busy()}
                style={fieldStyle}
                onChange={(e: { value: string }) => draft.set({ ...draft(), path: e.value })}
                class="flex-1"
              />
              <View
                role="button"
                accessibilityLabel="Choose workspace location"
                accessibilityState={{ disabled: busy() }}
                onPress={busy() ? undefined : () => void browseLocation()}
                tooltip={
                  <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
                    <Text class="text-[11px] text-fg-tooltip">Choose workspace location</Text>
                  </Tooltip>
                }
                class="flex items-center justify-center rounded-sm hover:bg-bg-hover"
                style={{ width: 24, height: 24 }}
              >
                <Image src={iconFor("folder")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
              </View>
            </View>
          </View>
          <View class="flex-row items-baseline justify-between">
            <Text class="text-[11px] text-fg-secondary">Linked projects</Text>
            <Button
              accessibilityLabel="Add Projects"
              disabled={busy()}
              onPress={() => void scanProjects()}
              class="h-6 rounded-md bg-bg-control px-2.5"
            >
              <Image src={iconFor("plus")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
              <Text class="text-[12px] text-fg">Add Projects…</Text>
            </Button>
          </View>
          <Scroll class="flex-1">
            <View class="gap-0.5">
              <Each of={draft().projects} key={(p) => p}>
                {(path: () => string) => <ProjectRow path={path()} busy={busy()} />}
              </Each>
              <If when={draft().projects.length === 0}>
                <Text class="text-[11px] text-fg-secondary">Add the projects you want to work on together.</Text>
              </If>
            </View>
          </Scroll>
          <View class="flex-row gap-2">
            <Input
              value={draft().adding}
              placeholder="Project folder path"
              accessibilityLabel="Project folder path"
              disabled={busy()}
              style={fieldStyle}
              onChange={(e: { value: string }) => draft.set({ ...draft(), adding: e.value })}
              onSubmit={() => draft.set(addProject(draft()))}
              class="flex-1"
            />
            <Button
              accessibilityLabel="Add"
              disabled={busy() || !draft().adding.trim()}
              onPress={() => draft.set(addProject(draft()))}
              class="h-7 rounded-md bg-bg-control px-4"
            >
              <Text class="text-[13px] text-fg">Add</Text>
            </Button>
          </View>
          <Text class="text-[11px] text-fg-secondary">
            Project folders stay in place. Removing a project here keeps its files.
          </Text>
          <If when={scanning()}>
            <Text class="text-[11px] text-fg-secondary">Searching for projects…</Text>
          </If>
        </If>
        <If when={!!failure()}>
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </If>
        <If when={!current()}>
          <View class="flex-row gap-2 justify-end">
            <Button
              accessibilityLabel="Cancel"
              disabled={saving()}
              onPress={() => open.set(false)}
              class="h-7 rounded-md bg-bg-control px-4"
            >
              <Text class="text-[13px] text-fg">Cancel</Text>
            </Button>
            <Button
              accessibilityLabel="Create workspace"
              disabled={busy() || !draft().name.trim() || !draft().path.trim()}
              onPress={() => void create()}
              class="h-7 rounded-md bg-accent px-4"
            >
              <Text class="text-[13px] text-fg-on-accent">Create</Text>
            </Button>
          </View>
        </If>
      </View>
    </Dialog>
  );
}
