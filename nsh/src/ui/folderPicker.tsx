/**
 * The folder picker: the in-app browser the ids that need a directory share
 * (`file.openProject`, `workspace.open`, `svn.export`, `vcs.clone`,
 * `vcs.cloneProject`, `project.attach`), and the file picker beside it: the
 * same shell browsing `fs_read_dir`, with directory rows navigating and file
 * rows selecting (`pickFile` single, `pickFiles` multi), the interface the ids
 * that need files share (`file.openFile`, `vcs.applyPatch`).
 *
 * The reference asks the OS (`open({directory: true})` in
 * `src/workbench/shellActions.ts:32`, `pickFiles` in
 * `src/features/app/windows.ts:356`); nsh 0.11.1's `Picker` is no substitute:
 * `pickFiles` and `pickFolder` hand back the files' bytes with paths relative
 * to the picked folder (`PickedFile.relativePath`, from the folder's own name),
 * never the absolute directory a caller here needs, and `pickFolder` reads at
 * most 100 files, so a big folder rejects outright (nsh's
 * `platform/.nsh/types/nsh/index.d.ts:445`). This port therefore browses the
 * file system itself over `fs_read_dir`, which lists any absolute path
 * measured (`crates/ide-host/src/ops/fs.rs:281`, honest `No such
 * file or directory`). The folder rows are directories only with the
 * reference's `hidden` option as a checkbox; the file rows list directories
 * and files together, directories first, narrowed to the caller's extensions
 * when given; the breadcrumb, the Up button and the path field walk the tree,
 * and the confirm returns what the rows selected as absolute paths.
 *
 * The rules live in `folderBrowse.ts`, pure; the views and the openers are
 * here. `pickFolder`, `pickFile` and `pickFiles` never reject: each resolves
 * the user's choice, or nothing (`null`, `[]`) on cancel or when a newer
 * picker replaced the awaiting one, as `pickOne` does.
 */
import { signal, Text, View, Scroll } from "nsh";
import { Button, Checkbox, Dialog, Input } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";
import { fieldStyle } from "./fieldStyle";
import { call, invoke } from "../platform/ipc";
import { projectRoot } from "../panels/projectRoot";
import {
  breadcrumb,
  browserError,
  joinPath,
  parentOf,
  visibleEntries,
  visibleFolders,
  type FolderEntry,
} from "./folderBrowse";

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

// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// each picker holds the key itself while it is open (dialogEscape.ts says
// why). Escape is a cancel, the answer the Cancel button gives.
bindDialogEscape(
  () => open(),
  () => close(null),
);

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

type FilePending = {
  title: string;
  extensions?: string[];
  multiple: boolean;
  resolve: (picked: string | null | string[]) => void;
};

/**
 * The file picker currently open, if any. One at a time, and separate from the
 * folder one: the two dialogs are mounted side by side, so an id that asked
 * for a folder cannot have its caller released by an id asking for a file.
 */
const filePending = signal<FilePending | null>(null);
const fileOpen = signal(false);
const fileCurrentPath = signal("/");
const fileEntries = signal<FolderEntry[]>([]);
const fileShowHidden = signal(false);
const fileLoading = signal(false);
const fileFailure = signal("");
const fileChosen = signal<string | null>(null);
const fileChosenMany = signal<string[]>([]);

function closeFilePicker(picked: string | null | string[]) {
  const current = filePending();
  filePending.set(null);
  fileOpen.set(false);
  current?.resolve(picked);
}

// As above, for the file picker: a cancel on a multi pick answers no files.
bindDialogEscape(
  () => fileOpen(),
  () => closeFilePicker(filePending()?.multiple === true ? [] : null),
);

/** Reads `path`'s listing into the file dialog, or its honest refusal. */
async function loadFiles(path: string) {
  fileLoading.set(true);
  fileFailure.set("");
  try {
    fileEntries.set(await call(invoke<FolderEntry[]>("fs_read_dir", { path })));
  } catch (e) {
    fileEntries.set([]);
    fileFailure.set(browserError(e));
  } finally {
    fileLoading.set(false);
  }
}

/** Walks the file dialog to `path`: the current listing is replaced. */
function goToFile(path: string) {
  if (fileLoading()) return;
  fileCurrentPath.set(path);
  fileChosen.set(null);
  fileChosenMany.set([]);
  void loadFiles(path);
}

function beginFilePick(
  title: string,
  start: string | undefined,
  extensions: string[] | undefined,
  multiple: boolean,
  resolve: (picked: string | null | string[]) => void,
): Promise<void> {
  const previous = filePending();
  // Release the caller this picker replaced after the swap, so a caller
  // awaiting it never waits for a dialog that is no longer on screen.
  if (previous) queueMicrotask(() => previous.resolve(previous.multiple ? [] : null));
  filePending.set({ title, extensions, multiple, resolve });
  fileEntries.set([]);
  fileShowHidden.set(false);
  fileFailure.set("");
  fileChosen.set(null);
  fileChosenMany.set([]);
  const at = startAt(start);
  fileCurrentPath.set(at);
  fileOpen.set(true);
  void loadFiles(at);
  return Promise.resolve();
}

/**
 * Asks for one file. Resolves with the absolute path the user chose, or
 * `null` when the dialog is cancelled or replaced; it never rejects.
 */
export function pickFile(title: string, start?: string, extensions?: string[]): Promise<string | null> {
  return new Promise<string | null>((resolve) => {
    void beginFilePick(title, start, extensions, false, (picked) => resolve(picked as string | null));
  });
}

/**
 * Asks for files. Resolves with the absolute paths the user chose, in the
 * order the rows were picked, or `[]` when the dialog is cancelled or
 * replaced; it never rejects.
 */
export function pickFiles(title: string, start?: string, extensions?: string[]): Promise<string[]> {
  return new Promise<string[]>((resolve) => {
    void beginFilePick(title, start, extensions, true, (picked) => resolve((picked as string[]) ?? []));
  });
}

/** The file dialog's own rows: `visibleEntries`' rule over the listing. */
function fileRows(): FolderEntry[] {
  return visibleEntries(fileEntries(), fileShowHidden(), filePending()?.extensions);
}

/** Toggles `path` in the multi selection, as a native panel toggles its rows. */
function toggleChosen(path: string) {
  if (filePending()?.multiple !== true) {
    fileChosen.set(path);
    return;
  }
  const current = fileChosenMany();
  fileChosenMany.set(current.includes(path) ? current.filter((p) => p !== path) : [...current, path]);
}

/** Mounted once by the shell; draws whatever `pickFile` or `pickFiles` asked for. */
export function FilePickerDialog() {
  // The component body runs once, so the rows are recomputed in JSX: reading
  // `fileRows()` there is what keeps the list in step with every signal it reads.
  const multiple = () => filePending()?.multiple === true;
  const chosenMany = () => fileChosenMany();
  return (
    <Dialog
      open={fileOpen()}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open) closeFilePicker(multiple() ? [] : null);
      }}
      accessibilityLabel="Choose a File"
      class="bg-popover rounded-md border border-border"
      style={{ ...centreMargin(560, 480) }}
    >
      <View class="gap-2 p-3" style={{ width: 560, height: 480 }}>
        <Text class="text-[13px] font-semibold text-fg">{filePending()?.title ?? ""}</Text>
        <Input
          value={fileCurrentPath()}
          accessibilityLabel="File path"
          style={fieldStyle}
          disabled={fileLoading()}
          onChange={(e: { value: string }) => fileCurrentPath.set(e.value)}
          onSubmit={() => goToFile(fileCurrentPath())}
        />
        <View class="flex-row items-center gap-1">
          <Button
            accessibilityLabel="Up"
            disabled={fileLoading() || fileCurrentPath() === "/"}
            onPress={() => goToFile(parentOf(fileCurrentPath()))}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Up</Text>
          </Button>
          <Each of={breadcrumb(fileCurrentPath())} key={(segment) => segment.path}>
            {(segment: () => { label: string; path: string }) => (
              <Button
                accessibilityLabel={`Breadcrumb ${segment().path}`}
                disabled={fileLoading() || segment().path === fileCurrentPath()}
                onPress={() => goToFile(segment().path)}
                class="px-1 py-0.5 rounded-sm hover:bg-bg-tree-hover"
              >
                <Text class="text-[11px] text-fg-secondary truncate">{segment().label}</Text>
              </Button>
            )}
          </Each>
        </View>
        <Scroll class="flex-1">
          <View class="gap-0.5">
            <Each of={fileRows()} key={(entry) => entry.path}>
              {(entry: () => FolderEntry) => {
                const selected = () =>
                  multiple()
                    ? chosenMany().includes(joinPath(fileCurrentPath(), entry().name))
                    : fileChosen() === joinPath(fileCurrentPath(), entry().name);
                return (
                  <Button
                    accessibilityLabel={`File row ${entry().name}`}
                    disabled={fileLoading()}
                    onPress={() => {
                      if (entry().kind === "dir") goToFile(joinPath(fileCurrentPath(), entry().name));
                      else toggleChosen(joinPath(fileCurrentPath(), entry().name));
                    }}
                    class={
                      selected()
                        ? "flex-row items-center rounded-sm bg-accent-soft px-2 py-1"
                        : "flex-row items-center rounded-sm px-2 py-1 hover:bg-bg-tree-hover"
                    }
                  >
                    <Text class="text-[12px] text-fg truncate">{entry().name}</Text>
                  </Button>
                );
              }}
            </Each>
            <If when={!fileLoading() && fileRows().length === 0 && !fileFailure()}>
              <Text class="text-[11px] text-fg-secondary px-2 py-1">No files here</Text>
            </If>
          </View>
        </Scroll>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={fileShowHidden()}
            class="h-4 w-4"
            accessibilityLabel="Show hidden files"
            onChange={(e: { checked: boolean }) => fileShowHidden.set(e.checked)}
          />
          <Text class="text-[11px] text-fg">Show hidden files</Text>
        </View>
        <If when={fileLoading()}>
          <Text class="text-[11px] text-fg-secondary">Reading…</Text>
        </If>
        <If when={!!fileFailure()}>
          <Text class="text-[11px] text-destructive">{fileFailure()}</Text>
        </If>
        <View class="flex-row gap-2 justify-end">
          <Button
            accessibilityLabel="Cancel file picker"
            disabled={fileLoading()}
            onPress={() => closeFilePicker(multiple() ? [] : null)}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[11px] text-fg">Cancel</Text>
          </Button>
          <Button
            accessibilityLabel={multiple() ? "Open chosen files" : "Choose file"}
            disabled={fileLoading() || (multiple() ? chosenMany().length === 0 : fileChosen() === null)}
            onPress={() => closeFilePicker(multiple() ? chosenMany() : fileChosen())}
            class="px-2 py-1 rounded-md bg-accent"
          >
            <Text class="text-[11px] text-fg-on-accent">{multiple() ? "Open" : "Choose"}</Text>
          </Button>
        </View>
      </View>
    </Dialog>
  );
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
      style={{ ...centreMargin(560, 480) }}
    >
      <View class="gap-2 p-3" style={{ width: 560, height: 480 }}>
        <Text class="text-[13px] font-semibold text-fg">{pending()?.title ?? ""}</Text>
        <Input
          value={currentPath()}
          accessibilityLabel="Folder path"
          style={fieldStyle}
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
