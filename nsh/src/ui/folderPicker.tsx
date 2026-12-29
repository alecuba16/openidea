/**
 * The folder picker: the in-app browser the ids that need a directory share
 * (`file.openProject`, `workspace.open`, `svn.export`, `vcs.clone`,
 * `vcs.cloneProject`, `project.attach`).
 *
 * The reference asks the OS for a directory (`open({directory: true})`,
 * `src/workbench/shellActions.ts:32` and `pickFolder` in
 * `src/features/app/windows.ts:349`); nsh 0.11.1 has no such native picker
 * (`Picker` only picks files and images), so this port browses the file system
 * itself over `fs_read_dir`, which lists any absolute path measured
 * (`crates/ide-host/src/ops/fs.rs:281`, honest `No such file or directory`).
 * The rows are directories only with the reference's `hidden` option as a
 * checkbox; the breadcrumb, the Up button and the path field walk the tree,
 * and `Choose` returns the current directory as an absolute path.
 *
 * The rules live in `folderBrowse.ts`, pure; the view and the opener are here.
 * `pickFolder` never rejects: it resolves the chosen path, or `null` on cancel
 * or when a newer picker replaced this one, as `pickOne` does.
 */
import { signal, Text, View, Scroll } from "nsh";
import { Button, Checkbox, Dialog, Input } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "../panels/projectRoot";
import { breadcrumb, browserError, joinPath, parentOf, visibleFolders, type FolderEntry } from "./folderBrowse";

type Pending = {
  title: string;
  resolve: (picked: string | null) => void;
};

/**
 * The picker currently open, if any. One at a time: a second `pickFolder` while
 * one is open replaces it, which is what the reference's single dialog does.
 */
const pending = signal<Pending | null>(null);
const open = signal(false);
const currentPath = signal("/");
const entries = signal<FolderEntry[]>([]);
const showHidden = signal(false);
const loading = signal(false);
const failure = signal("");

function close(picked: string | null) {
  const current = pending();
  pending.set(null);
  open.set(false);
  current?.resolve(picked);
}

/** Reads `path`'s listing into the dialog, or its honest refusal. */
async function load(path: string) {
  loading.set(true);
  failure.set("");
  try {
    entries.set(await call(invoke<FolderEntry[]>("fs_read_dir", { path })));
  } catch (e) {
    entries.set([]);
    failure.set(browserError(e));
  } finally {
    loading.set(false);
  }
}

/** Walks to `path`: the current listing is replaced by what it answers. */
function goTo(path: string) {
  if (loading()) return;
  currentPath.set(path);
  void load(path);
}

/** The start the picker opens at: the caller's, the project root, or home. */
function startAt(start?: string): string {
  return start ?? projectRoot() ?? homeDirectory();
}

/** The server's home, as the reference's `defaultPath` default stands for here. */
function homeDirectory(): string {
  const env: Record<string, string> = process.env ?? {};
  return env.HOME || env.USERPROFILE || "/";
}

/**
 * Asks for a directory. Resolves with the absolute path the user chose, or
 * `null` when the dialog is cancelled or replaced; it never rejects.
 */
export function pickFolder(title: string, start?: string): Promise<string | null> {
  const previous = pending();
  const next = new Promise<string | null>((resolve) => {
    pending.set({ title, resolve });
  });
  // Release the caller this picker replaced after the swap, so a caller
  // awaiting it never waits for a dialog that is no longer on screen.
  if (previous) queueMicrotask(() => previous.resolve(null));
  entries.set([]);
  showHidden.set(false);
  failure.set("");
  const at = startAt(start);
  currentPath.set(at);
  open.set(true);
  void load(at);
  return next;
}

/** The dialog's own rows: `visibleFolders`' rule over the current listing. */
function rows(): FolderEntry[] {
  return visibleFolders(entries(), showHidden());
}

/** Mounted once by the shell; draws whatever `pickFolder` was asked for. */
export function FolderPickerDialog() {
  // The component body runs once, so the rows are recomputed in JSX: reading
  // `rows()` there is what keeps the list in step with every signal it reads.
  return (
    <Dialog
      open={open()}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open) close(null);
      }}
      accessibilityLabel="Choose a Folder"
      class="bg-popover rounded-md border border-border"
    >
      <View class="gap-2 p-3" style={{ width: 560, height: 480 }}>
        <Text class="text-[13px] font-semibold text-fg">{pending()?.title ?? ""}</Text>
        <Input
          value={currentPath()}
          accessibilityLabel="Folder path"
          disabled={loading()}
          onChange={(e: { value: string }) => currentPath.set(e.value)}
          onSubmit={() => goTo(currentPath())}
        />
        <View class="flex-row items-center gap-1">
          <Button
            accessibilityLabel="Up"
            disabled={loading() || currentPath() === "/"}
            onPress={() => goTo(parentOf(currentPath()))}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Up</Text>
          </Button>
          <Each of={breadcrumb(currentPath())} key={(segment) => segment.path}>
            {(segment: () => { label: string; path: string }) => (
              <Button
                accessibilityLabel={`Breadcrumb ${segment().path}`}
                disabled={loading() || segment().path === currentPath()}
                onPress={() => goTo(segment().path)}
                class="px-1 py-0.5 rounded-sm hover:bg-bg-tree-hover"
              >
                <Text class="text-[11px] text-fg-secondary truncate">{segment().label}</Text>
              </Button>
            )}
          </Each>
        </View>
        <Scroll class="flex-1">
          <View class="gap-0.5">
            <Each of={rows()} key={(entry) => entry.path}>
              {(entry: () => FolderEntry) => (
                <Button
                  accessibilityLabel={`Folder row ${entry().name}`}
                  disabled={loading()}
                  onPress={() => goTo(joinPath(currentPath(), entry().name))}
                  class="flex-row items-center rounded-sm px-2 py-1 hover:bg-bg-tree-hover"
                >
                  <Text class="text-[12px] text-fg truncate">{entry().name}</Text>
                </Button>
              )}
            </Each>
            <If when={!loading() && rows().length === 0 && !failure()}>
              <Text class="text-[11px] text-fg-secondary px-2 py-1">No folders here</Text>
            </If>
          </View>
        </Scroll>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={showHidden()}
            class="h-4 w-4"
            accessibilityLabel="Show hidden folders"
            onChange={(e: { checked: boolean }) => showHidden.set(e.checked)}
          />
          <Text class="text-[11px] text-fg">Show hidden folders</Text>
        </View>
        <If when={loading()}>
          <Text class="text-[11px] text-fg-secondary">Reading…</Text>
        </If>
        <If when={!!failure()}>
          <Text class="text-[11px] text-destructive">{failure()}</Text>
        </If>
        <View class="flex-row gap-2 justify-end">
          <Button
            accessibilityLabel="Cancel folder picker"
            disabled={loading()}
            onPress={() => close(null)}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Cancel</Text>
          </Button>
          <Button
            accessibilityLabel="Choose folder"
            disabled={loading()}
            onPress={() => close(currentPath())}
            class="px-2 py-1 rounded-md bg-accent"
          >
            <Text class="text-[11px] text-fg-on-accent">Choose</Text>
          </Button>
        </View>
      </View>
    </Dialog>
  );
}
