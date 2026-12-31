/**
 * Get from Version Control, ported from the reference's
 * `src/features/vcs/clone.tsx` (`showCloneDialog` at :148, the in-page
 * `CloneDialog` at :225), registered as `vcs.clone` and `vcs.cloneProject`
 * (`src/features/vcs/actions.tsx:632-646`). The wire is `vcs_clone`
 * (`crates/ide-host/src/ops/vcs/commands.rs:2464-2473`: `request`, `url`,
 * `dest`, `depth`, `github_login`, `on_output`), so this port runs it through
 * `invokeStream` with a Cancel over `cancel_request`, as the reference's `run`
 * does, and `vcs_clone_background` (`commands.rs:2504`) moves a running clone
 * behind the dialog without cancelling it.
 *
 * The chrome is the reference's own, measured live on both sides (2026-12-31,
 * reference cd81e7f76f): a 920x660 card centred in the window with a 200-wide
 * clone-source sidebar (Repository URL, GitHub, `clone.tsx:483-500`), a
 * Version control selector (Git/Subversion), the URL row with its recent-URL
 * history button, an editable Directory field with Browse, the shallow-clone
 * checkbox with its depth spinner, and a footer whose buttons sit at its end
 * in the mac order (Cancel, Clone), Run in Background joining them while a
 * clone runs (`clone.tsx:472-481`).
 *
 * Scoped honestly: the GitHub side lists the signed-in gh account's
 * repositories over `gh_account_repos`
 * (`crates/ide-host/src/ops/github.rs:40`), the whole of the wire the
 * reference's `GitHubCloneSource.tsx` reads; its Sign In / install flows are
 * left out because they need the desktop app's `tools.install` action and the
 * CliSignInDialog, which this shell does not have, and the failure is said in
 * the pane instead. The Subversion side keeps the reference's empty state
 * (Repositories:, no locations, Check Out inert) because its repository tree
 * lives on the locations store of `svnCheckout.tsx`, which belongs to the
 * svnDialog row; `svn_checkout` itself is on the wire
 * (`crates/ide-host/src/ops/svn.rs:402-413`) should that row take it. The
 * destination is typed or picked: the reference's editable Directory field
 * (`clone.tsx:583-597`) with the port's `pickFolder` on Browse.
 */
import { computed, signal, Text, View, Scroll, windowSize, type JSX } from "nsh";
import { Button, Checkbox, Dialog, Input, Select } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { showContextMenu } from "./contextMenu";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { openProject } from "../platform/session";
import { pickFolder } from "./folderPicker";
import { metrics } from "./metrics";
import {
  cloneDirName,
  destinationOf,
  parentOf,
  parseCloneDepth,
  progressFraction,
  readRecentUrls,
  rememberedParent,
  rememberParent,
  rememberUrl,
  validateClone,
} from "./cloneRules";

/** The reference's card width (`clone.tsx:211`: `min(920px, calc(100vw - 48px))`). */
const DIALOG_WIDTH = 920;
/** The reference's card height (`clone.module.css` `.dialog`: min(660px, 100vh - 48px)). */
const DIALOG_HEIGHT = 660;

/** The card's size in this window, the reference's own two clamps. */
const cardSize = () => {
  const size = windowSize();
  return {
    width: Math.min(DIALOG_WIDTH, Math.max(0, size.width - 48)),
    height: Math.min(DIALOG_HEIGHT, Math.max(0, size.height - 48)),
  };
};
/** The centred card's margin, as the reference's flex backdrop centres it. */
const cardMargin = computed(() => {
  const { width, height } = cardSize();
  return centreMargin(width, height);
});
/** The reference's sidebar column (`clone.module.css` `.sidebar`: 0 0 200px). */
const SIDEBAR_WIDTH = 200;
/** The reference's label column (`clone.module.css` `.form`: 112px). */
const LABEL_WIDTH = 112;
/** The reference's Version control trigger (`clone.module.css` `.versionSelect`: 138px). */
const VERSION_WIDTH = 138;
/** The reference's depth field (`clone.module.css` `.depthInput`: 84px). */
const DEPTH_WIDTH = 84;

/** The form the dialog edits: the URL, the parent directory and the depth rules. */
export type CloneForm = { url: string; parent: string };

/** The gh account's repositories, the wire's `GhAccountRepos` shapes the port reads. */
type GhRepos =
  | { kind: "ready"; login: string; repos: Array<{ nameWithOwner: string; cloneUrl: string }> }
  | { kind: "notInstalled" | "notLoggedIn" }
  | { kind: "error"; message: string };

const page = signal(false);
const form = signal<CloneForm>({ url: "", parent: "" });
const system = signal<"git" | "subversion">("git");
const sourceId = signal<"url" | "github">("url");
const github = signal<GhRepos | null>(null);
/** Directory edited by hand: stop deriving it from the URL, as the reference's `customDir`. */
const customDir = signal<string | null>(null);
const shallow = signal(false);
const depthInput = signal("1");
const recentUrls = signal<string[]>([]);
const busy = signal(false);
const failure = signal("");
const logLine = signal("");
const logFraction = signal<number | null>(null);
/** The request id of the running clone, null when none. */
let runningRequest: number | null = null;
/** Whether the running clone was moved to the background, as the reference's `backgrounded`. */
let backgrounded = false;

/** The picker the Browse row calls: the real one, scriptable by a harness. */
let pickFolderFn: typeof pickFolder = pickFolder;

/** Test-only: the scripted picker a harness installs. */
export function setFolderPickerForTests(fn: typeof pickFolder): void {
  pickFolderFn = fn;
}

/** The destination the Clone button would clone into: typed, or derived as the reference's `dir` is. */
export function cloneTarget(current: CloneForm): string {
  const typed = customDir();
  if (typed !== null) return typed.trim();
  return destinationOf(current.parent, cloneDirName(current.url)).trim();
}

/** The reference's `showCloneDialog`: the form opens, prefilled with the remembered parent. */
export async function showCloneDialog(initialUrl = ""): Promise<void> {
  if (busy()) return;
  form.set({ url: initialUrl, parent: await rememberedParent() });
  customDir.set(null);
  shallow.set(false);
  depthInput.set("1");
  system.set(/^svn(\+ssh)?:\/\//i.test(initialUrl) ? "subversion" : "git");
  sourceId.set("url");
  failure.set("");
  logLine.set("");
  logFraction.set(null);
  recentUrls.set(await readRecentUrls());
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

/** Run in Background: the running clone keeps going behind the closed dialog (`vcs_clone_background`). */
function moveToBackground(): void {
  if (runningRequest !== null && !backgrounded) {
    backgrounded = true;
    void call(invoke<null>("vcs_clone_background", { request: runningRequest })).catch(() => {});
  }
  page.set(false);
}

/** Closing the dialog mid-clone moves the clone to the background, as the reference's `handleClose`. */
function handleClose(): void {
  if (runningRequest !== null) moveToBackground();
  else close();
}

/** The recent-URL history, the reference's `showUrlHistory` (`clone.tsx:300`): a menu under the URL field. */
async function showUrlHistory(): Promise<void> {
  if (busy() || !recentUrls().length || !urlFieldAnchor) return;
  const measured = await urlFieldAnchor.measure();
  if (!measured) return;
  const picked = await showContextMenu<string>({
    x: measured.pagePosition.x,
    y: measured.pagePosition.y + measured.bounds.size.height,
    items: recentUrls().map((item) => ({ kind: "item" as const, value: item, label: item })),
  });
  if (picked !== null) form.update((prev) => ({ ...prev, url: picked }));
}

/** The Browse row: the folder picker names the parent, as the reference's `open({directory: true})` does. */
async function browse(): Promise<void> {
  if (busy()) return;
  const picked = await pickFolderFn("Directory to Clone Into", form().parent || undefined);
  if (!picked) return;
  form.update((prev) => ({ ...prev, parent: picked }));
  customDir.set(null);
}

/** Where the history menu anchors: the URL row's field, as the reference's `urlField` ref. */
let urlFieldAnchor: {
  measure(): Promise<{
    bounds: { size: { width: number; height: number } };
    pagePosition: { x: number; y: number };
  } | null>;
} | null = null;

/** The depth the Clone button would send, null when shallow is on and the field is invalid. */
function cloneDepth(): number | null {
  return shallow() ? parseCloneDepth(depthInput()) : null;
}

/** The form's own validation, plus the depth rule the reference adds while shallow is on. */
function invalidMessage(): string | null {
  const current = form();
  const depth = cloneDepth();
  return (
    validateClone(current.url, cloneTarget(current)) ??
    (shallow() && depth === null ? "Enter a positive number of commits" : null)
  );
}

/** Clone: `vcs_clone` over the streaming channel, then the cloned folder opens. */
async function clone(cloneUrl?: string): Promise<void> {
  if (busy()) return;
  const current = form();
  const url = (cloneUrl ?? current.url).trim();
  const target = cloneTarget(current);
  const depth = cloneDepth();
  const error =
    validateClone(url, target) ?? (shallow() && depth === null ? "Enter a positive number of commits" : null);
  if (error) {
    failure.set(error);
    return;
  }
  busy.set(true);
  backgrounded = false;
  failure.set("");
  logLine.set("Cloning…");
  logFraction.set(null);
  const request = nextRequestId();
  runningRequest = request;
  const result = await invokeStream<null>(
    "vcs_clone",
    { request, url, dest: target, depth, githubLogin: null },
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
  await Promise.all([rememberParent(parentOf(target)), rememberUrl(url)]);
  if (!backgrounded) await openProject(target);
}

/** Loads the gh account's repositories, as the reference's GitHub source pane does on mount. */
async function loadGithub(): Promise<void> {
  github.set(null);
  try {
    const answer = (await call(invoke<unknown>("gh_account_repos"))) as Record<string, unknown>;
    const kind = typeof answer.kind === "string" ? answer.kind : "error";
    if (kind === "ready") {
      const repos = Array.isArray(answer.repos)
        ? answer.repos.map((repo) => {
            const r = repo as Record<string, unknown>;
            return {
              nameWithOwner: typeof r.nameWithOwner === "string" ? r.nameWithOwner : "",
              cloneUrl: typeof r.cloneUrl === "string" ? r.cloneUrl : "",
            };
          })
        : [];
      github.set({ kind: "ready", login: typeof answer.login === "string" ? answer.login : "", repos });
    } else if (kind === "notInstalled" || kind === "notLoggedIn") {
      github.set({ kind });
    } else {
      github.set({
        kind: "error",
        message: typeof answer.message === "string" ? answer.message : "Could not reach GitHub",
      });
    }
  } catch (e) {
    github.set({ kind: "error", message: e instanceof Error ? e.message : String(e) });
  }
}

/** One sidebar source row: the reference's `sourceItem` (`clone.tsx:488-500`). */
function SourceItem(props: { id: "url" | "github"; label: string }) {
  const selected = () => sourceId() === props.id;
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={busy()}
      onPress={() => {
        sourceId.set(props.id);
        if (props.id === "github" && !github()) void loadGithub();
      }}
      selected={selected()}
      class={`flex-row items-center gap-2 px-2 w-full ${selected() ? "bg-bg-list-selected" : "hover:bg-bg-hover"}`}
      style={{ height: metrics.listRow, borderRadius: metrics.radiusControl }}
    >
      <Text class={`text-[13px] ${selected() ? "text-fg-strong" : "text-fg"}`}>{props.label}</Text>
    </Button>
  );
}

/** One form row: the reference's `fieldRow`, a 112 label column and the field beside it. */
function FieldRow(props: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row items-center" style={{ gap: 12 }}>
      <Text class="text-[13px] text-fg-strong" style={{ width: LABEL_WIDTH }}>
        {props.label}
      </Text>
      {props.children}
    </View>
  );
}

/** The GitHub pane's states, the reference's `GitHubCloneSource.tsx` reduced to the wire's own answers. */
function GithubPane() {
  const ready = computed(() => {
    const g = github();
    return g && g.kind === "ready" ? g : null;
  });
  const failed = computed(() => {
    const g = github();
    return g && g.kind === "error" ? g : null;
  });
  return (
    <View class="flex-1 py-2">
      <If when={github() === null}>
        <Text class="text-[12px] text-fg-secondary">Loading repositories…</Text>
      </If>
      <If when={github()?.kind === "notInstalled"}>
        <Text class="text-[12px] text-fg-secondary">
          GitHub CLI is not installed. Install it, then run gh auth login.
        </Text>
      </If>
      <If when={github()?.kind === "notLoggedIn"}>
        <Text class="text-[12px] text-fg-secondary">Sign in with GitHub CLI to list and clone your repositories.</Text>
      </If>
      <If when={!!failed()}>
        <Text class="text-[12px] text-fg-secondary">Could not reach GitHub: {failed()!.message}</Text>
      </If>
      <If when={!!ready()}>
        <View class="flex-1 min-h-0">
          <Text class="text-[12px] text-fg-strong">{ready()!.login}</Text>
          <Scroll style={{ flex: 1 }}>
            <View class="gap-0.5">
              <Each of={ready()!.repos}>
                {(repo) => (
                  <Button
                    accessibilityLabel={repo().nameWithOwner}
                    disabled={busy()}
                    onPress={() => form.update((prev) => ({ ...prev, url: repo().cloneUrl }))}
                    class="flex-row items-center rounded-sm px-2 hover:bg-bg-hover"
                    style={{ height: metrics.listRow }}
                  >
                    <Text class="text-[13px] text-fg">{repo().nameWithOwner}</Text>
                  </Button>
                )}
              </Each>
              <If when={ready()!.repos.length === 0}>
                <Text class="text-[12px] text-fg-secondary">No repositories</Text>
              </If>
            </View>
          </Scroll>
        </View>
      </If>
    </View>
  );
}

/** The Git URL pane: the URL row with its history button, as the reference's Repository URL pane. */
function UrlPane() {
  return (
    <View class="gap-3 py-2">
      <FieldRow label="Version control:">
        <Select
          value={system()}
          testID="version-control"
          accessibilityLabel="Version control"
          items={[
            { value: "git", title: "Git" },
            { value: "subversion", title: "Subversion" },
          ]}
          onChange={(e: { value: string | null }) => system.set(e.value === "subversion" ? "subversion" : "git")}
          disabled={busy()}
          class="bg-bg-field border border-border rounded-md px-2 py-1 text-[13px] text-fg"
          style={{ width: VERSION_WIDTH }}
        />
      </FieldRow>
      <If
        when={system() === "subversion"}
        else={
          <FieldRow label="URL:">
            <View
              class="flex-1 flex-row items-center bg-bg-field border border-border rounded-md"
              style={{ height: metrics.field }}
            >
              <Input
                value={form().url}
                placeholder="https://github.com/user/repository.git"
                accessibilityLabel="URL"
                disabled={busy()}
                onChange={(e: { value: string }) => form.update((prev) => ({ ...prev, url: e.value }))}
                onSubmit={(e: { text: string }) => form.update((prev) => ({ ...prev, url: e.text }))}
                class="flex-1 bg-transparent px-2"
                ref={(r: unknown) => {
                  urlFieldAnchor = r as typeof urlFieldAnchor;
                }}
              />
              <Button
                accessibilityLabel={recentUrls().length ? "Recent repository URLs" : "No recent repository URLs"}
                disabled={busy() || !recentUrls().length}
                onPress={() => void showUrlHistory()}
                class="px-2 border-l border-border"
                style={{ height: 26 }}
              >
                <Text class="text-[11px] text-fg-secondary">▾</Text>
              </Button>
            </View>
          </FieldRow>
        }
      >
        <View class="py-2 gap-1">
          <Text class="text-[13px] text-fg-strong">Repositories:</Text>
          <Text class="text-[12px] text-fg-secondary">No repository locations added.</Text>
        </View>
      </If>
    </View>
  );
}

/** The clone dialog; mounted once next to the svn dialogs (App.tsx). */
export function CloneDialogs() {
  const svn = () => system() === "subversion" && sourceId() === "url";
  const invalid = () => invalidMessage();
  return (
    <Dialog
      open={page()}
      onOpenChange={(e: { open: boolean }) => {
        if (!e.open) handleClose();
      }}
      accessibilityLabel="Clone Repository"
      class="bg-popover rounded-md border border-border"
      style={cardMargin()}
    >
      <If when={page()}>
        <View class="flex-col" style={cardSize()}>
          <View class="px-4" style={{ height: metrics.titlebar }}>
            <Text class="text-[13px] font-semibold text-fg">Clone Repository</Text>
          </View>
          <View class="flex-1 flex-row min-h-0">
            <View
              class={`py-1 px-1 border-r border-border bg-bg-island`}
              style={{ width: SIDEBAR_WIDTH }}
              accessibilityLabel="Clone source"
            >
              <SourceItem id="url" label="Repository URL" />
              <SourceItem id="github" label="GitHub" />
            </View>
            <View class="flex-1 p-4 min-w-0">
              <If when={sourceId() === "github"} else={<UrlPane />}>
                <GithubPane />
              </If>
              <If when={!svn()}>
                <View class="gap-3 py-2">
                  <FieldRow label="Directory:">
                    <View
                      class="flex-1 flex-row items-center bg-bg-field border border-border rounded-md"
                      style={{ height: metrics.field }}
                    >
                      <Input
                        value={cloneTarget(form())}
                        accessibilityLabel="Directory"
                        disabled={busy()}
                        onChange={(e: { value: string }) => customDir.set(e.value)}
                        onSubmit={(e: { text: string }) => customDir.set(e.text)}
                        class="flex-1 bg-transparent px-2"
                      />
                      <Button
                        accessibilityLabel="Browse"
                        disabled={busy()}
                        onPress={() => void browse()}
                        class="px-2 border-l border-border"
                        style={{ height: 26 }}
                      >
                        <Text class="text-[11px] text-fg-secondary">…</Text>
                      </Button>
                    </View>
                  </FieldRow>
                  <View class="flex-row items-center flex-wrap" style={{ paddingLeft: LABEL_WIDTH + 12, gap: 8 }}>
                    <Checkbox
                      checked={shallow()}
                      disabled={busy()}
                      accessibilityLabel="Shallow clone with a history truncated to"
                      onChange={(e: { checked: boolean }) => shallow.set(e.checked)}
                      class="h-4 w-4"
                    />
                    <Text class="text-[13px] text-fg">Shallow clone with a history truncated to</Text>
                    <Input
                      value={depthInput()}
                      accessibilityLabel="Clone depth"
                      disabled={busy() || !shallow()}
                      onChange={(e: { value: string }) => depthInput.set(e.value)}
                      class="bg-bg-field border border-border rounded-md px-2"
                      style={{ width: DEPTH_WIDTH, height: 26 }}
                    />
                    <Text class="text-[13px] text-fg">commits</Text>
                  </View>
                </View>
              </If>
              <View class="flex-1" />
              <If when={busy()}>
                <Scroll style={{ maxHeight: 100 }}>
                  <Text class="text-[12px] text-fg-secondary">
                    {logLine()
                      ? `${logLine()}${logFraction() !== null ? ` (${Math.round(logFraction()! * 100)}%)` : ""}`
                      : "Cloning…"}
                  </Text>
                </Scroll>
              </If>
              <If when={!!failure()}>
                <Text class="text-[12px] text-destructive">{failure()}</Text>
              </If>
              <If when={!svn() && !busy() && !!failure() && !!form().url.trim() && !!invalid()}>
                <Text class="text-[12px] text-fg-secondary">{invalid()}</Text>
              </If>
            </View>
          </View>
          <View class="flex-row items-center justify-end gap-2 px-4 py-2 border-t border-border">
            <If when={busy()}>
              <Button
                accessibilityLabel="Run in Background"
                onPress={moveToBackground}
                class="px-2 py-1 rounded-md bg-bg-control"
              >
                <Text class="text-[11px] text-fg">Run in Background</Text>
              </Button>
            </If>
            <Button accessibilityLabel="Cancel" onPress={cancel} class="px-3 py-1 rounded-md bg-bg-control">
              <Text class="text-[11px] text-fg">Cancel</Text>
            </Button>
            <Button
              accessibilityLabel={svn() ? "Check Out" : "Clone"}
              disabled={svn() || busy() || !!invalid()}
              onPress={() => void clone()}
              class="px-3 py-1 rounded-md bg-accent"
            >
              <Text class="text-[11px] text-fg-on-accent">{svn() ? "Check Out" : busy() ? "Cloning…" : "Clone"}</Text>
            </Button>
          </View>
        </View>
      </If>
    </Dialog>
  );
}
