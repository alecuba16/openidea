/**
 * The New Workspace dialog, this port's form over `editor/workspaceForm`:
 * name and location typed, the linked project list, Add Projects discovering
 * real folders under a typed root, and the stored-workspace question the wire
 * reports. Ported from the reference's `WorkspaceDialog.tsx` create mode;
 * its browse buttons have no folder picker here, so their rows are typed.
 *
 * Mount next to the other dialogs (App.tsx); `openWorkspaceDialog` is what
 * the `workspace.create` action calls.
 */
import { signal, Text, View, Scroll } from "nsh";
import { Button, Checkbox, Dialog, Input } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { notify } from "../platform/notifications";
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
import { openProject } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";

const open = signal(false);
const draft = signal<Draft>(defaultDraft(null));
const discovery = signal<Discovery | null>(null);
const scanning = signal(false);
const failure = signal("");
const saving = signal(false);

/** Opens the dialog on a fresh form, defaults from the open project. */
export function openWorkspaceDialog(): void {
  draft.set(defaultDraft(projectRoot()));
  discovery.set(null);
  scanning.set(false);
  failure.set("");
  saving.set(false);
  open.set(true);
}

/** Asks for one line of text; resolves null on cancel or empty. */
async function askText(title: string, placeholder: string): Promise<string | null> {
  const result = await promptText({
    title,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: true, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  return result.value?.trim() || null;
}

/**
 * Add Projects: asks for a root folder and scans it, the reference's
 * browse("project") with the typed path this port has instead of a picker.
 */
async function scanProjects(): Promise<void> {
  const root = await askText("Add Projects", "Folder to search");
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

/** One linked project row, with its Remove button, as the reference lists them. */
function ProjectRow(props: { path: string; busy: boolean }) {
  return (
    <View class="flex-row items-center gap-2 rounded-sm px-2 py-1">
      <View class="flex-1">
        <Text class="text-[12px] text-fg">{pathBasename(props.path)}</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{props.path}</Text>
      </View>
      <Button
        accessibilityLabel={`Remove ${pathBasename(props.path)}`}
        disabled={props.busy}
        onPress={() => draft.set({ ...draft(), projects: draft().projects.filter((p) => p !== props.path) })}
        class="px-2 py-1 rounded-md bg-bg-control"
      >
        <Text class="text-[11px] text-fg">Remove</Text>
      </Button>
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
        <Button
          accessibilityLabel="Back"
          onPress={() => discovery.set(null)}
          class="px-2 py-1 rounded-md bg-bg-control"
        >
          <Text class="text-[11px] text-fg">Back</Text>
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
          class="px-2 py-1 rounded-md bg-accent"
        >
          <Text class="text-[11px] text-fg-on-accent">Add Selected</Text>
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
      style={{ width: 640, height: 520, ...centreMargin(640, 520) }}
    >
      <View class="gap-2 p-3" style={{ width: 620, height: 500 }}>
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
              onChange={(e: { value: string }) => draft.set({ ...draft(), name: e.value })}
            />
          </View>
          <View class="gap-1">
            <Text class="text-[11px] text-fg-secondary">Location</Text>
            <Input
              value={draft().path}
              placeholder="/absolute/path/to/workspace"
              accessibilityLabel="Workspace location"
              disabled={busy()}
              onChange={(e: { value: string }) => draft.set({ ...draft(), path: e.value })}
            />
          </View>
          <View class="flex-row items-baseline justify-between">
            <Text class="text-[11px] text-fg-secondary">Linked projects</Text>
            <Button
              accessibilityLabel="Add Projects"
              disabled={busy()}
              onPress={() => void scanProjects()}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Add Projects…</Text>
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
              onChange={(e: { value: string }) => draft.set({ ...draft(), adding: e.value })}
              onSubmit={() => draft.set(addProject(draft()))}
              class="flex-1"
            />
            <Button
              accessibilityLabel="Add"
              disabled={busy() || !draft().adding.trim()}
              onPress={() => draft.set(addProject(draft()))}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Add</Text>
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
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Cancel</Text>
            </Button>
            <Button
              accessibilityLabel="Create workspace"
              disabled={busy() || !draft().name.trim() || !draft().path.trim()}
              onPress={() => void create()}
              class="px-2 py-1 rounded-md bg-accent"
            >
              <Text class="text-[11px] text-fg-on-accent">Create</Text>
            </Button>
          </View>
        </If>
      </View>
    </Dialog>
  );
}
