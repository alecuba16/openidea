/**
 * Get from Version Control, ported from the reference's
 * `src/features/vcs/clone.tsx` (`showCloneDialog`, the in-page `CloneDialog`),
 * registered as `vcs.clone` and `vcs.cloneProject`
 * (`src/features/vcs/actions.tsx:615-626`). The wire is `vcs_clone`
 * (`always`/`project_host`, commands.snap:1122), streaming its progress
 * over the `onOutput` channel, so this port runs it through `invokeStream`
 * with a Cancel over `cancel_request`, as the reference's `run` does.
 *
 * Scoped honestly, as the wave-26 brief asks: the URL, the parent
 * directory (wave-26 lane 0's `pickFolder`), the folder name derived from
 * the URL by `cloneDirName`, the streamed progress with its live line, and
 * the cloned folder opened by `openProject` once the clone answers, as the
 * reference's `openCloned` opens it in its one window. The reference's
 * Subversion checkout options (`svnCheckout.tsx`), its GitHub account
 * sources, its shallow-clone depth, its Run-in-Background handoff
 * (`vcs_clone_background`, a native window thing) and its recent-URL
 * history are left out: this shell has one window, no account store and
 * no sidebar of clone sources, and the svn checkout has its own port in
 * `svnDialog.tsx`'s dialogs. The destination is not editable by hand
 * either, since `pickFolder` is the way this port names a directory.
 *
 * The picker is lane 0's `folderPicker.tsx`: its `pickFolder(title, start?)`
 * opens the in-app directory browser for the Parent directory row. The
 * harnesses script it through `setFolderPickerForTests`, which swaps the
 * Browse row's picker without touching the shipped default.
 */
import { signal, Text, View, Scroll } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { centreLeft } from "./dialogPlacement";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openProject } from "../platform/session";
import { pickFolder } from "./folderPicker";
import {
  cloneDirName,
  destinationOf,
  parentOf,
  progressFraction,
  rememberedParent,
  rememberParent,
  validateClone,
} from "./cloneRules";

/** The form the dialog edits: the URL and the parent directory chosen. */
export type CloneForm = { url: string; parent: string };

const page = signal(false);
const form = signal<CloneForm>({ url: "", parent: "" });
const busy = signal(false);
const failure = signal("");
const logLine = signal("");
const logFraction = signal<number | null>(null);
/** The request id of the running clone, null when none. */
let runningRequest: number | null = null;

/** The picker the Browse row calls: the real one, scriptable by a harness. */
let pickFolderFn: typeof pickFolder = pickFolder;

/** Test-only: the scripted picker a harness installs. */
export function setFolderPickerForTests(fn: typeof pickFolder): void {
  pickFolderFn = fn;
}

/** The destination the Clone button would clone into, derived as the reference's `dir` is. */
export function cloneTarget(current: CloneForm): string {
  return destinationOf(current.parent, cloneDirName(current.url)).trim();
}

/** The reference's `showCloneDialog`: the form opens, prefilled with the remembered parent. */
export async function showCloneDialog(initialUrl = ""): Promise<void> {
  if (busy()) return;
  form.set({ url: initialUrl, parent: await rememberedParent() });
  failure.set("");
  logLine.set("");
  logFraction.set(null);
  page.set(true);
}

function close(): void {
  if (busy()) return;
  page.set(false);
}

/** The form as it stands, for the tests that read what an action prefilled. */
export function currentCloneForm(): CloneForm {
  return form();
}

/** Cancel: the running clone is stopped through `cancel_request`, else the dialog closes. */
function cancel(): void {
  if (runningRequest !== null) {
    void call(invoke<null>("cancel_request", { id: runningRequest })).catch(() => {});
    return;
  }
  close();
}

/** The Browse row: the folder picker names the parent, as the reference's `open({directory: true})` does. */
async function browse(): Promise<void> {
  if (busy()) return;
  const picked = await pickFolderFn("Directory to Clone Into", form().parent || undefined);
  if (!picked) return;
  form.update((prev) => ({ ...prev, parent: picked }));
}

/** Clone: `vcs_clone` over the streaming channel, then the cloned folder opens. */
async function clone(): Promise<void> {
  if (busy()) return;
  const current = form();
  const url = current.url.trim();
  const target = cloneTarget(current);
  const error = validateClone(url, target);
  if (error) {
    failure.set(error);
    return;
  }
  busy.set(true);
  failure.set("");
  logLine.set("Cloning…");
  logFraction.set(null);
  const request = nextRequestId();
  runningRequest = request;
  const result = await invokeStream<null>(
    "vcs_clone",
    { request, url, dest: target, depth: null, githubLogin: null },
    "onOutput",
    (line) => {
      const text = String(line).trim();
      if (text) {
        logLine.set(text);
        logFraction.set(progressFraction(text));
      }
    },
  );
  runningRequest = null;
  busy.set(false);
  if (result.status === "error") {
    const message = result.error.message || "The server refused the clone";
    failure.set(result.error.kind === "cancelled" ? "Clone cancelled" : message);
    logFraction.set(null);
    return;
  }
  logFraction.set(null);
  page.set(false);
  await rememberParent(parentOf(target));
  await openProject(target);
}

/** The clone dialog; mounted once next to the svn dialogs (App.tsx). */
export function CloneDialogs() {
  return (
    <Dialog
      open={page()}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open) cancel();
      }}
      accessibilityLabel="Clone Repository"
      class="bg-popover rounded-md border border-border"
      style={{ ...centreLeft(500) }}
    >
      <If when={page()}>
        <View class="gap-2 p-3" style={{ width: 500 }}>
          <Text class="text-[13px] font-semibold text-fg">Clone Repository</Text>
          <View class="flex-1">
            <Text class="text-[11px] text-fg-secondary">URL:</Text>
            <Input
              value={form().url}
              placeholder="https://github.com/user/repository.git"
              accessibilityLabel="URL"
              disabled={busy()}
              onSubmit={(e: { text: string }) => form.update((prev) => ({ ...prev, url: e.text }))}
            />
          </View>
          <View class="flex-1">
            <Text class="text-[11px] text-fg-secondary">Parent directory:</Text>
            <View class="flex-row gap-2 items-center">
              <Text class="text-[11px] text-fg truncate flex-1">{form().parent || "None chosen"}</Text>
              <Button
                accessibilityLabel="Browse"
                disabled={busy()}
                onPress={() => void browse()}
                class="px-2 py-1 rounded-md bg-bg-control"
              >
                <Text class="text-[11px] text-fg">Browse…</Text>
              </Button>
            </View>
          </View>
          <View class="flex-1">
            <Text class="text-[11px] text-fg-secondary">Directory:</Text>
            <Text class="text-[11px] text-fg truncate">{cloneTarget(form()) || "None"}</Text>
          </View>
          <If when={busy()}>
            <Scroll style={{ maxHeight: 100 }}>
              <Text class="text-[11px] text-fg-secondary">
                {logLine()
                  ? `${logLine()}${logFraction() !== null ? ` (${Math.round(logFraction()! * 100)}%)` : ""}`
                  : "Cloning…"}
              </Text>
            </Scroll>
          </If>
          <If when={!!failure()}>
            <Text class="text-[11px] text-destructive">{failure()}</Text>
          </If>
          <View class="flex-row gap-2 justify-end">
            <Button
              accessibilityLabel="Cancel"
              disabled={false}
              onPress={cancel}
              class="px-2 py-1 rounded-md bg-bg-control"
            >
              <Text class="text-[11px] text-fg">Cancel</Text>
            </Button>
            <Button
              accessibilityLabel="Clone"
              disabled={busy() || !!validateClone(form().url, cloneTarget(form()))}
              onPress={() => void clone()}
              class="px-2 py-1 rounded-md bg-accent"
            >
              <Text class="text-[11px] text-fg-on-accent">{busy() ? "Cloning…" : "Clone"}</Text>
            </Button>
          </View>
        </View>
      </If>
    </Dialog>
  );
}
