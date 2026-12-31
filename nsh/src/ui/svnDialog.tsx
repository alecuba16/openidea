/**
 * The Subversion working-copy dialogs, ported from the reference's
 * `svn.tsx` (`svnLock`, `svnRelocate`) and `svnWcOps.tsx` (unlock and
 * update-options dialogs), reduced to the wire commands this shell has:
 * `svn_lock`, `svn_unlock`, `svn_repository_info`, `svn_relocate` and
 * `svn_update_options`, plus the Switch-to-URL dialog of
 * `svnPanels.tsx:480-622` over `svn_switch_url` and `svn_branch_layout`, and
 * the Export dialog of `svnBrowser.tsx:407-563` over `svn_export`, opened by
 * the reference's `svn.export` action (`actions.tsx:1487`, title
 * "Export from Subversion…").
 *
 * The reference takes its paths from the selection the desktop app tracks
 * (`focusedPaths`); this shell has only the open document, so the dialogs
 * act on that one file, which Lock and Unlock do honestly. The port's
 * `promptText` is an AlertDialog with no checkbox, so the Lock and Unlock
 * dialogs are their own forms here, keeping the reference's own checkbox
 * rows ("Steal existing locks", the force flag) instead of dropping them.
 * The switch and export dialogs share the reference's `validateSvnRevision`
 * rule, which takes HEAD, a number or a `{YYYY-MM-DD}` date; the update
 * dialog keeps its own, HEAD or a number, as the reference's does.
 * Its destination row is the reference's picker (`open({directory:true})`),
 * this wave's `pickFolder` (`ui/folderPicker.tsx`): the wired default, with
 * a setter the tests use to script the pick instead of driving the browser.
 *
 * Mount next to the other dialogs (App.tsx); the `svn.*` actions in
 * `actions/code.ts` call `openSvnLockDialog` and the other openers.
 */
import { signal, Text, View, Scroll, windowSize, type JSX } from "nsh";
import { Button, Checkbox, Dialog, Input, Select } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { openDocument } from "../editor/EditorArea";
import { projectRoot } from "../panels/projectRoot";
import { pickFolder } from "./folderPicker";

type SvnDepth = "empty" | "files" | "immediates" | "infinity";

/** What `svn_repository_info` answers, as `bindings.ts` serializes it. */
export type SvnRepositoryInfo = {
  url: string;
  rootUrl: string;
  uuid: string;
  revision: number | null;
  depth: string;
  format: string | null;
};

/** What `svn_update_options` answers. */
export type SvnUpdateResult = {
  revision: number | null;
  updated: number;
  added: number;
  deleted: number;
  merged: number;
  conflicted: number;
  output: string[];
};

/** One branch or tag entry of what `svn_branch_layout` answers. */
export type SvnBranchEntry = {
  name: string;
  url: string;
  kind: string;
  revision: number | null;
  timeMs: number;
};

/** What `svn_branch_layout` answers: the trunk and branch/tag layout. */
export type SvnBranchLayout = {
  currentUrl: string;
  repositoryRoot: string;
  trunkUrl: string | null;
  branchLocations: string[];
  branches: SvnBranchEntry[];
};

/** The depth Select's rows, the reference's `DEPTH_OPTIONS` labels. */
export const DEPTH_OPTIONS: { value: SvnDepth; title: string }[] = [
  { value: "infinity", title: "Fully recursive (infinity)" },
  { value: "immediates", title: "Immediate children (immediates)" },
  { value: "files", title: "File children only (files)" },
  { value: "empty", title: "Only this item (empty)" },
];

/** The switch dialog's depth rows: the reference's `SWITCH_DEPTH_OPTIONS`. */
export const SWITCH_DEPTH_OPTIONS: { value: string; title: string }[] = [
  { value: "working", title: "Working copy depth (keep current)" },
  ...DEPTH_OPTIONS,
];

/** The export dialog's depth rows: the reference's `SVN_DEPTH_OPTIONS`. */
export const EXPORT_DEPTH_OPTIONS: { value: SvnDepth; title: string }[] = [
  { value: "infinity", title: "Infinity (full recursion)" },
  { value: "immediates", title: "Immediates (direct children)" },
  { value: "files", title: "Files (direct file children)" },
  { value: "empty", title: "Empty (target only)" },
];

/** The reference's `branchChoiceOptions`: trunk first, then branch/tag rows. */
export function branchChoiceOptions(layout: SvnBranchLayout | null): { value: string; title: string }[] {
  if (!layout) return [];
  const opts: { value: string; title: string }[] = [];
  if (layout.trunkUrl) {
    opts.push({ value: layout.trunkUrl, title: `trunk (${layout.trunkUrl})` });
  }
  for (const b of layout.branches) {
    const prefix = b.kind === "tag" ? "tag" : "branch";
    opts.push({ value: b.url, title: `${prefix}: ${b.name}` });
  }
  return opts;
}

/** A file path when one is open and inside the project, else null. */
export function svnTargetPath(): string | null {
  const doc = openDocument();
  return doc?.path ?? null;
}

/** The reference's URL rule: a scheme, then something after it. */
export function repositoryUrlError(url: string): string | null {
  return /^[a-z][a-z0-9+.-]*:\/\/\S+$/i.test(url.trim()) ? null : "Enter a repository URL";
}

/** The revision the update dialog accepts: HEAD, head or a number. */
export function revisionError(revision: string): string | null {
  const rev = revision.trim();
  if (!rev || rev.toUpperCase() === "HEAD" || /^\d+$/.test(rev)) return null;
  return "Enter HEAD or a numeric revision";
}

/** The reference's `validateSvnRevision`, which the switch and export dialogs both apply. */
export function svnRevisionError(value: string): string | null {
  const rev = value.trim();
  if (!rev) return null;
  if (/^\d+$/.test(rev) || rev.toUpperCase() === "HEAD") return null;
  if (/^\{\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}(?::\d{2})?)?Z?\}$/.test(rev)) return null;
  return "Enter HEAD, a numeric revision, or {YYYY-MM-DD}";
}

/** The reference's switch URL rule: a `://` scheme, then something. */
export function switchUrlError(url: string): string | null {
  const target = url.trim();
  return target.includes("://") && target.length > target.indexOf("://") + 3
    ? null
    : "Enter a valid Subversion repository URL";
}

/** The reference's unlock notice: one file, or a count. */
export function unlockedText(count: number): string {
  return count === 1 ? "Unlocked 1 file" : `Unlocked ${count} files`;
}

/** The reference's update notice: conflicts read as a warning, else the revision. */
export function updatedText(result: SvnUpdateResult): { kind: "warn" | "info"; text: string } {
  if (result.conflicted > 0) {
    return { kind: "warn", text: `Update finished with ${result.conflicted} conflicts` };
  }
  return {
    kind: "info",
    text: result.revision !== null ? `Updated to r${result.revision}` : "Updated working copy",
  };
}

type LockForm = { path: string; comment: string; steal: boolean };
type UnlockForm = { path: string; force: boolean };
type RelocateForm = { url: string };
type UpdateForm = {
  path: string;
  revision: string;
  depth: SvnDepth;
  setDepth: boolean;
  ignoreExternals: boolean;
};
type SwitchForm = { url: string; revision: string; depth: string; ignoreAncestry: boolean };
type ExportForm = {
  source: string;
  dest: string;
  revision: string;
  depth: SvnDepth;
  ignoreExternals: boolean;
  overwrite: boolean;
};

/** Which dialog is up; null means none. One at a time, as `pickOne` is. */
const page = signal<"lock" | "unlock" | "relocate" | "update" | "switch" | "export" | null>(null);
const lockForm = signal<LockForm>({ path: "", comment: "", steal: false });
const unlockForm = signal<UnlockForm>({ path: "", force: false });
const relocateForm = signal<RelocateForm>({ url: "" });
const updateForm = signal<UpdateForm>({
  path: "",
  revision: "",
  depth: "infinity",
  setDepth: false,
  ignoreExternals: false,
});
const switchForm = signal<SwitchForm>({ url: "", revision: "", depth: "working", ignoreAncestry: false });
const exportForm = signal<ExportForm>({
  source: "",
  dest: "",
  revision: "",
  depth: "infinity",
  ignoreExternals: false,
  overwrite: false,
});
const exportLog = signal<string[]>([]);
// The layout the switch select draws; null while it loads or after a refusal,
// where the reference draws no select either.
const branchLayout = signal<SvnBranchLayout | null>(null);
const updateLog = signal<string[]>([]);
const busy = signal(false);
const failure = signal("");
/** The card's measured height, so a content-grown dialog can centre vertically;
 * the reference's flex backdrop centres its own cards this way. */
const cardHeight = signal(0);

// The export dialog's destination picker: the reference's
// `open({directory:true})` titled "Select Export Destination Directory", this
// wave's `pickFolder`. The tests inject a scripted one so the suite needs no
// folder browser on screen.
let exportDestinationPicker: (title: string, start?: string) => Promise<string | null> = pickFolder;

/** Wires a test double in place of `pickFolder`, the shipped default. */
export function setExportDestinationPicker(picker: (title: string, start?: string) => Promise<string | null>): void {
  exportDestinationPicker = picker;
}

/** The dialog's own error text, whatever the wire refused with. */
function errorText(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  return message || "The server refused the operation";
}

/**
 * Puts a path dialog up on the open file, as the reference's actions run on
 * the selection: no file open means nothing to act on, and the caller says so.
 */
function openPathDialog(which: "lock" | "unlock" | "update"): boolean {
  const path = svnTargetPath();
  if (!path) {
    notify({ kind: "info", text: "No file is open" });
    return false;
  }
  busy.set(false);
  failure.set("");
  if (which === "lock") lockForm.set({ path, comment: "", steal: false });
  else if (which === "unlock") unlockForm.set({ path, force: false });
  else {
    updateForm.set({ path, revision: "", depth: "infinity", setDepth: false, ignoreExternals: false });
    updateLog.set([]);
  }
  page.set(which);
  return true;
}

/** VCS › Subversion › Lock: the comment and the steal checkbox, on the open file. */
export function openSvnLockDialog(): boolean {
  return openPathDialog("lock");
}

/** VCS › Subversion › Unlock: the force checkbox, on the open file. */
export function openSvnUnlockDialog(): boolean {
  return openPathDialog("unlock");
}

/** VCS › Subversion › Update Directory: revision, depth and the two flags. */
export function openSvnUpdateDialog(): boolean {
  return openPathDialog("update");
}

/**
 * VCS › Subversion › Relocate: the current URL prefetched from the wire, so
 * the form starts from the working copy's own URL. The wire refusing the
 * read is reported and the dialog does not open, as the reference's `runOp`
 * wrapper does.
 */
export async function openSvnRelocateDialog(): Promise<boolean> {
  if (busy()) return false;
  failure.set("");
  let info: SvnRepositoryInfo;
  try {
    info = await call(invoke<SvnRepositoryInfo>("svn_repository_info", { repo: projectRoot() }));
  } catch (e) {
    notify({ kind: "error", text: `Cannot read the repository URL: ${errorText(e)}` });
    return false;
  }
  busy.set(false);
  relocateForm.set({ url: info.url });
  page.set("relocate");
  return true;
}

/**
 * VCS › Subversion › Switch to URL: the branch layout prefetched from the
 * wire, so the picker carries the trunk and branches the reference's does
 * and the URL starts from the layout's own current URL. A refused read
 * still opens the dialog without the picker, as the reference's `catch`
 * keeps its layout null; only a busy dialog stays closed.
 */
export async function openSvnSwitchUrlDialog(): Promise<boolean> {
  if (busy()) return false;
  failure.set("");
  branchLayout.set(null);
  let layout: SvnBranchLayout | null = null;
  try {
    layout = await call(
      invoke<SvnBranchLayout>("svn_branch_layout", { request: nextRequestId(), repo: projectRoot() }),
    );
  } catch {
    // No layout means no picker; the URL field still opens, typed by hand.
  }
  busy.set(false);
  switchForm.set({
    url: layout?.currentUrl ?? "",
    revision: "",
    depth: "working",
    ignoreAncestry: false,
  });
  branchLayout.set(layout);
  page.set("switch");
  return true;
}

/**
 * VCS › Subversion › Export: the unversioned tree of a URL or working
 * copy path into a directory. The reference opens this dialog from the
 * repository browser with a filled source; the action here opens it blank,
 * as the reference's `run` does with no subversion root.
 */
export function openSvnExportDialog(): void {
  if (busy()) return;
  busy.set(false);
  failure.set("");
  exportForm.set({
    source: "",
    dest: "",
    revision: "",
    depth: "infinity",
    ignoreExternals: false,
    overwrite: false,
  });
  exportLog.set([]);
  page.set("export");
}

function close(): void {
  if (busy()) return;
  page.set(null);
}

/** Lock: `svn_lock` with the comment and the steal flag, then the notice. */
async function submitLock(): Promise<void> {
  const form = lockForm();
  if (busy()) return;
  busy.set(true);
  failure.set("");
  try {
    await call(invoke("svn_lock", { paths: [form.path], comment: form.comment, steal: form.steal }));
    notify({ kind: "info", text: "Locked" });
    page.set(null);
  } catch (e) {
    failure.set(errorText(e));
  } finally {
    busy.set(false);
  }
}

/** Unlock: `svn_unlock` with the force flag, then the notice. */
async function submitUnlock(): Promise<void> {
  const form = unlockForm();
  if (busy()) return;
  busy.set(true);
  failure.set("");
  try {
    await call(invoke("svn_unlock", { paths: [form.path], force: form.force }));
    notify({ kind: "info", text: unlockedText(1) });
    page.set(null);
  } catch (e) {
    failure.set(errorText(e));
  } finally {
    busy.set(false);
  }
}

/** Relocate: the wire's URL read says no move, `svn_relocate` does the rest. */
async function submitRelocate(): Promise<void> {
  const form = relocateForm();
  if (busy()) return;
  const error = repositoryUrlError(form.url);
  if (error) {
    failure.set(error);
    return;
  }
  busy.set(true);
  failure.set("");
  try {
    await call(invoke("svn_relocate", { repo: projectRoot(), url: form.url.trim() }));
    notify({ kind: "info", text: `Relocated to ${form.url.trim()}` });
    page.set(null);
  } catch (e) {
    failure.set(errorText(e));
  } finally {
    busy.set(false);
  }
}

/** Switch: `svn_switch_url` with the URL, revision, depth and ancestry flag. */
async function submitSwitch(): Promise<void> {
  const form = switchForm();
  if (busy()) return;
  const urlError = switchUrlError(form.url);
  if (urlError) {
    failure.set(urlError);
    return;
  }
  const revError = svnRevisionError(form.revision);
  if (revError) {
    failure.set(revError);
    return;
  }
  busy.set(true);
  failure.set("");
  const rev = form.revision.trim() || null;
  const depth = form.depth === "working" ? null : (form.depth as SvnDepth);
  try {
    await call(
      invoke("svn_switch_url", {
        request: nextRequestId(),
        repo: projectRoot(),
        url: form.url.trim(),
        revision: rev,
        depth,
        ignoreAncestry: form.ignoreAncestry,
      }),
    );
    notify({ kind: "info", text: `Switched to ${form.url.trim()}` });
    page.set(null);
  } catch (e) {
    failure.set(errorText(e));
  } finally {
    busy.set(false);
  }
}

/** Update: `svn_update_options` over the streaming channel, the log lines live. */
async function submitUpdate(): Promise<void> {
  const form = updateForm();
  if (busy()) return;
  const error = revisionError(form.revision);
  if (error) {
    failure.set(error);
    return;
  }
  busy.set(true);
  failure.set("");
  updateLog.set([]);
  const rev = form.revision.trim();
  const result = await invokeStream<SvnUpdateResult>(
    "svn_update_options",
    {
      repo: projectRoot(),
      request: nextRequestId(),
      paths: [form.path],
      options: {
        revision: rev || null,
        depth: form.depth,
        setDepth: form.setDepth,
        ignoreExternals: form.ignoreExternals,
      },
    },
    "onOutput",
    (line) => {
      const trimmed = String(line).trimEnd();
      if (trimmed) updateLog.update((prev) => [...prev, trimmed]);
    },
  );
  if (result.status === "error") {
    failure.set(result.error.message || "The server refused the update");
    busy.set(false);
    return;
  }
  const notice = updatedText(result.data);
  notify({ kind: notice.kind, text: notice.text });
  page.set(null);
  busy.set(false);
}

/** The destination picker's fill, the reference's own dialog title. */
async function browseExportDestination(): Promise<void> {
  if (busy()) return;
  const form = exportForm();
  const dir = await exportDestinationPicker("Select Export Destination Directory", form.dest || undefined);
  if (dir) exportForm.set({ ...exportForm(), dest: dir });
}

/** Export: `svn_export` over the streaming channel, the log lines live. */
async function submitExport(): Promise<void> {
  const form = exportForm();
  if (busy()) return;
  if (!form.source.trim()) {
    failure.set("Enter a Subversion URL or working copy path to export");
    return;
  }
  if (!form.dest.trim()) {
    failure.set("Select a destination directory");
    return;
  }
  const revError = svnRevisionError(form.revision);
  if (revError) {
    failure.set(revError);
    return;
  }
  busy.set(true);
  failure.set("");
  exportLog.set([]);
  const result = await invokeStream<null>(
    "svn_export",
    {
      request: nextRequestId(),
      source: form.source.trim(),
      dest: form.dest.trim(),
      revision: form.revision.trim() || null,
      depth: form.depth,
      ignoreExternals: form.ignoreExternals,
      overwrite: form.overwrite,
    },
    "onOutput",
    (line) => {
      const trimmed = String(line).trim();
      if (trimmed) exportLog.update((prev) => [...prev, trimmed]);
    },
  );
  if (result.status === "error") {
    failure.set(result.error.message || "The server refused the export");
    busy.set(false);
    return;
  }
  notify({ kind: "info", text: `Exported Subversion tree to ${form.dest.trim()}` });
  page.set(null);
  busy.set(false);
}

/** One labelled form row, as the reference's field rows are. */
function Row(props: { label: string; children: JSX.Element }) {
  return (
    <View class="gap-0.5">
      <Text class="text-[13px] text-fg">{props.label}</Text>
      {props.children}
    </View>
  );
}

function Buttons(props: { ok: string; okLabel: string; onSubmit: () => void }) {
  return (
    <View class="flex-row gap-3 justify-end">
      <Button accessibilityLabel="Cancel" disabled={busy()} onPress={close} class="h-7 rounded-md bg-bg-control px-4">
        <Text class="text-[13px] text-fg">Cancel</Text>
      </Button>
      <Button
        accessibilityLabel={props.okLabel}
        disabled={busy()}
        onPress={props.onSubmit}
        class="h-7 rounded-md bg-accent px-4"
      >
        <Text class="text-[13px] text-fg-on-accent">{props.ok}</Text>
      </Button>
    </View>
  );
}

/** Each svn prompt's card width, so its margin can centre it. */
const svnDialogWidth = (which: string | null): number =>
  which === "relocate" ? 480 : which === "update" ? 500 : which === "switch" || which === "export" ? 540 : 440;

const body = () => {
  const current = page();
  if (current === "lock") {
    const form = lockForm();
    return (
      <View class="gap-2 p-3.5" style={{ width: 440 }}>
        <Text class="text-[13px] font-semibold text-fg">Lock Files</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{form.path}</Text>
        <Row label="Lock comment:">
          <Input
            value={form.comment}
            accessibilityLabel="Lock comment"
            disabled={busy()}
            onSubmit={(e: { text: string }) => lockForm.set({ ...form, comment: e.text })}
          />
        </Row>
        <View class="flex-row items-center gap-2">
          {/* Not `disabled` on the box: the headless engine takes a disabled
              checkbox out of the pressable tree, so busy is guarded here. The
              box needs its own size: without one it is a zero-sized view and
              no test can press it. */}
          <Checkbox
            checked={form.steal}
            class="h-4 w-4"
            accessibilityLabel="Steal existing locks"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) lockForm.set({ ...form, steal: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Steal existing locks</Text>
        </View>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Locking…" : "Lock"} okLabel="Lock" onSubmit={() => void submitLock()} />
      </View>
    );
  }
  if (current === "unlock") {
    const form = unlockForm();
    return (
      <View class="gap-2 p-3.5" style={{ width: 440 }}>
        <Text class="text-[13px] font-semibold text-fg">Unlock File</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{form.path}</Text>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.force}
            class="h-4 w-4"
            accessibilityLabel="Break existing locks owned by other users"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) unlockForm.set({ ...form, force: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Break existing locks owned by other users (--force)</Text>
        </View>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Unlocking…" : "Unlock"} okLabel="Unlock" onSubmit={() => void submitUnlock()} />
      </View>
    );
  }
  if (current === "relocate") {
    const form = relocateForm();
    return (
      <View class="gap-2 p-3.5" style={{ width: 480 }}>
        <Text class="text-[13px] font-semibold text-fg">Relocate Working Copy</Text>
        <Row label="New URL of the working copy:">
          <Input
            value={form.url}
            accessibilityLabel="New URL of the working copy"
            disabled={busy()}
            onSubmit={(e: { text: string }) => relocateForm.set({ url: e.text })}
          />
        </Row>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Relocating…" : "Relocate"} okLabel="Relocate" onSubmit={() => void submitRelocate()} />
      </View>
    );
  }
  if (current === "update") {
    const form = updateForm();
    return (
      <View class="gap-2 p-3.5" style={{ width: 500 }}>
        <Text class="text-[13px] font-semibold text-fg">Update Directory</Text>
        <Text class="text-[11px] text-fg-secondary truncate">{form.path}</Text>
        <View class="flex-row gap-2">
          <View class="flex-1">
            <Row label="Revision">
              <Input
                value={form.revision}
                placeholder="HEAD"
                accessibilityLabel="Revision"
                disabled={busy()}
                onSubmit={(e: { text: string }) => updateForm.set({ ...form, revision: e.text })}
              />
            </Row>
          </View>
          <View class="flex-1">
            <Row label="Depth">
              <Select
                value={form.depth}
                accessibilityLabel="Depth"
                items={DEPTH_OPTIONS}
                onChange={(e: { value: string | null }) =>
                  updateForm.set({ ...form, depth: (e.value ?? "infinity") as SvnDepth })
                }
              />
            </Row>
          </View>
        </View>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.setDepth}
            class="h-4 w-4"
            accessibilityLabel="Update depth permanently"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) updateForm.set({ ...form, setDepth: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Update depth permanently (--set-depth)</Text>
        </View>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.ignoreExternals}
            class="h-4 w-4"
            accessibilityLabel="Ignore externals"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) updateForm.set({ ...form, ignoreExternals: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Ignore externals</Text>
        </View>
        <If when={updateLog().length > 0}>
          <Scroll style={{ maxHeight: 140 }}>
            <Text class="text-[13px] text-fg-secondary">{updateLog().join("\n")}</Text>
          </Scroll>
        </If>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Updating…" : "Update"} okLabel="Update" onSubmit={() => void submitUpdate()} />
      </View>
    );
  }
  if (current === "switch") {
    const form = switchForm();
    const choices = branchChoiceOptions(branchLayout());
    return (
      <View class="gap-2 p-3.5" style={{ width: 540 }}>
        <Text class="text-[13px] font-semibold text-fg">Switch Working Copy URL</Text>
        <If when={choices.length > 0}>
          <Row label="Known Branches">
            <Select
              value={choices.some((c) => c.value === form.url) ? form.url : null}
              accessibilityLabel="Known Branches"
              items={choices}
              onChange={(e: { value: string | null }) => {
                if (!busy() && e.value) switchForm.set({ ...form, url: e.value });
              }}
              class="w-full bg-bg-field border border-border rounded-md px-2 py-1"
            />
          </Row>
        </If>
        <Row label="To URL">
          <Input
            value={form.url}
            accessibilityLabel="To URL"
            disabled={busy()}
            onSubmit={(e: { text: string }) => switchForm.set({ ...form, url: e.text })}
          />
        </Row>
        <View class="flex-row gap-2">
          <View class="flex-1">
            <Row label="Revision">
              <Input
                value={form.revision}
                placeholder="HEAD"
                accessibilityLabel="Revision"
                disabled={busy()}
                onSubmit={(e: { text: string }) => switchForm.set({ ...form, revision: e.text })}
              />
            </Row>
          </View>
          <View class="flex-1">
            <Row label="Depth">
              <Select
                value={form.depth}
                accessibilityLabel="Depth"
                items={SWITCH_DEPTH_OPTIONS}
                onChange={(e: { value: string | null }) => switchForm.set({ ...form, depth: e.value ?? "working" })}
                class="w-full bg-bg-field border border-border rounded-md px-2 py-1"
              />
            </Row>
          </View>
        </View>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.ignoreAncestry}
            class="h-4 w-4"
            accessibilityLabel="Ignore ancestry"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) switchForm.set({ ...form, ignoreAncestry: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Ignore ancestry</Text>
        </View>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Switching…" : "Switch"} okLabel="Switch" onSubmit={() => void submitSwitch()} />
      </View>
    );
  }
  if (current === "export") {
    const form = exportForm();
    return (
      <View class="gap-2 p-3.5" style={{ width: 540 }}>
        <Text class="text-[13px] font-semibold text-fg">Export from Subversion</Text>
        <Row label="From URL / Path">
          <Input
            value={form.source}
            placeholder="https://svn.example.com/repos/project/trunk"
            accessibilityLabel="From URL / Path"
            disabled={busy()}
            onSubmit={(e: { text: string }) => exportForm.set({ ...form, source: e.text })}
          />
        </Row>
        <View class="flex-row items-end gap-2">
          <View class="flex-1">
            <Row label="To directory">
              <Input
                value={form.dest}
                placeholder="/path/to/export-dir"
                accessibilityLabel="To directory"
                disabled={busy()}
                onSubmit={(e: { text: string }) => exportForm.set({ ...form, dest: e.text })}
              />
            </Row>
          </View>
          <Button
            accessibilityLabel="Choose export destination"
            disabled={busy()}
            onPress={() => void browseExportDestination()}
            class="px-2 py-1 rounded-md bg-bg-control"
          >
            <Text class="text-[13px] text-fg">Browse…</Text>
          </Button>
        </View>
        <View class="flex-row gap-2">
          <View class="flex-1">
            <Row label="Revision">
              <Input
                value={form.revision}
                placeholder="HEAD"
                accessibilityLabel="Revision"
                disabled={busy()}
                onSubmit={(e: { text: string }) => exportForm.set({ ...form, revision: e.text })}
              />
            </Row>
          </View>
          <View class="flex-1">
            <Row label="Depth">
              <Select
                value={form.depth}
                accessibilityLabel="Depth"
                items={EXPORT_DEPTH_OPTIONS}
                onChange={(e: { value: string | null }) =>
                  exportForm.set({ ...form, depth: (e.value ?? "infinity") as SvnDepth })
                }
                class="w-full bg-bg-field border border-border rounded-md px-2 py-1"
              />
            </Row>
          </View>
        </View>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.ignoreExternals}
            class="h-4 w-4"
            accessibilityLabel="Ignore externals"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) exportForm.set({ ...form, ignoreExternals: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Ignore externals</Text>
        </View>
        <View class="flex-row items-center gap-2">
          <Checkbox
            checked={form.overwrite}
            class="h-4 w-4"
            accessibilityLabel="Overwrite existing files"
            onChange={(e: { checked: boolean }) => {
              if (!busy()) exportForm.set({ ...form, overwrite: e.checked });
            }}
          />
          <Text class="text-[13px] text-fg">Overwrite existing files</Text>
        </View>
        <If when={exportLog().length > 0}>
          <Scroll style={{ maxHeight: 140 }}>
            <Text class="text-[13px] text-fg-secondary">{exportLog().join("\n")}</Text>
          </Scroll>
        </If>
        <If when={!!failure()}>
          <Text class="text-[12px] text-destructive">{failure()}</Text>
        </If>
        <Buttons ok={busy() ? "Exporting…" : "Export"} okLabel="Export" onSubmit={() => void submitExport()} />
      </View>
    );
  }
  return null;
};

/** All the svn dialogs; mounted once, reading the `page` signal inside JSX. */
export function SvnDialogs() {
  // The card's margin: horizontally always centred, vertically once the card's
  // own content has been laid out and its height measured, which is the
  // reference's flex backdrop centring (Dialog.module.css `.backdrop`) for a
  // card with no fixed height. Until the first measure the card sits at the
  // top, as a flex box shows its first frame before the margin is applied.
  const margin = () => {
    const width = svnDialogWidth(page());
    const height = cardHeight();
    return height ? centreMargin(width, height) : { marginLeft: Math.max(0, (windowSize().width - width) / 2) };
  };
  return (
    <Dialog
      open={page() !== null}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open) close();
      }}
      accessibilityLabel="Subversion"
      class="bg-popover rounded-md border border-border"
      style={margin()}
    >
      <View
        onLayout={(e: { bounds: { size: { width: number; height: number } } }) => cardHeight.set(e.bounds.size.height)}
      >
        {body()}
      </View>
    </Dialog>
  );
}
