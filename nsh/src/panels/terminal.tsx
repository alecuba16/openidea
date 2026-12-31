/**
 * The Terminal tool window: a header tab strip of PTY sessions, as the
 * reference's Terminal keeps one closable tab per session in its own header
 * (`TerminalTabs`). Each session is its own PTY
 * (`term_spawn`) with its own emulator instance, hidden (`display: none`)
 * when not selected, so its screen and scrollback survive tab switches the
 * way the reference's xterm.js hosts do; keystrokes go back through
 * `term_write` for the selected one.
 *
 * Re-attach: on mount the panel lists the project's live sessions
 * (`term_list`, per project root) and attaches to each with `term_attach`,
 * which replays the buffered scrollback, instead of leaking a new PTY per
 * remount. Unmounting detaches only, never kills: the panel remounts on every
 * tool window switch, and the backend ends the sessions when the project's
 * last window leaves (`ide-terminal` keeps them across disconnects). A tab
 * close kills its PTY (`term_kill`); a shell that exits itself drops its tab
 * on the `terminalExited` event.
 *
 * `term_spawn`/`term_attach` stream their output through a channel argument,
 * which the wire protocol carries as `{ "$channel": id }`, the values arriving
 * as `{ type: "channel", id, data }` frames on the connection that sent the
 * command. `platform/ipc`'s `invokeStream` runs it over the shell's own
 * socket, so the panel adds no handshake and no second window on the server.
 *
 * The strip's New Predefined Session menu lists the shells
 * `term_available_shells` answers (term.rs:292), one session each, as the
 * reference's menu does (`TerminalView.tsx:612-633`). Split panes are not
 * ported, deliberately rather than faked: no wire command splits a terminal,
 * and the reference's layout tree has no shell primitive here.
 */
import { cleanup, effect, signal, type JSX, Text, View, Image, token } from "nsh";
import { Button, Tabs, Tab, Terminal, type TerminalRef } from "nsh/base";
import { font } from "../ui/metrics";
import { iconFor } from "../workbench/icons";
import chevronDownIcon from "../../assets/icons/chevronDown.svg";
import { call, invoke, invokeStream, onEvent } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import {
  addSession,
  reconcilePlan,
  removeSessionAt,
  selectedKey,
  sessions,
  type TerminalSession,
} from "./terminalSessions";
import type { Panel } from "./types";

type TerminalInfo = { id: number; title: string; pid: number | null };
type TerminalAttach = { session: { id: number; title: string; cwd: string }; buffered: string };
type TerminalSessionInfo = { id: number; title: string; cwd: string };
type TerminalOptions = {
  cwd: string;
  shell: string | null;
  args: string[];
  env: { [key: string]: string };
  cols: number;
  rows: number;
};
type ProjectInfo = { root: string } | null;

/** For the driven tests: seeds the strip without a backend, as `reconcile` would from `term_list`. */
export const forTests = {
  seedSessions: (list: { title: string; cwd: string }[]) => {
    // addSession numbers the titles ("Local", "Local (2)") as the strip reads them.
    const seeded: TerminalSession[] = [];
    for (const s of list) seeded.push(addSession(seeded, { id: null, title: s.title, cwd: s.cwd }));
    sessions.set(seeded);
    selectedKey.set(seeded[0]?.key ?? null);
  },
};

/**
 * Where the next session spawns: the project root, or a folder another panel
 * asked the terminal to open on (the project tree's Open in Terminal).
 */
const requestedCwd = signal<string | null>(null);

/** Makes the next spawn (a remount or a not-yet-started one) open at `dir`. */
export function setTerminalCwd(dir: string) {
  requestedCwd.set(dir);
}

function fail(message: unknown) {
  notify({ kind: "error", text: message instanceof Error ? message.message : String(message) });
}

async function projectRoot(): Promise<string> {
  // An explicit folder wins over the project root; it is cleared after use,
  // so the panel's next own remount goes back to the root.
  const wanted = requestedCwd();
  requestedCwd.set(null);
  if (wanted) return wanted;
  return (await call<ProjectInfo>(invoke("project_current")))?.root ?? "";
}

/** True once the panel is going away; work in flight is dropped, its PTY stays for the remount to attach. */
let closing = false;

function upsert(session: TerminalSession) {
  sessions.update((list) =>
    list.some((s) => s.key === session.key)
      ? list.map((s) => (s.key === session.key ? session : s))
      : [...list, session],
  );
}

/**
 * One live PTY and its emulator: the backend id (once the spawn/attach
 * answers), the `Terminal` view fed by it, and its ref. Kept outside the
 * signals: views and refs are not state the strip draws.
 */
class Pane {
  id: number | null = null;
  readonly view: JSX.Element;
  private readonly ref: { current: TerminalRef | null } = { current: null };
  private disposed = false;

  constructor(
    readonly session: TerminalSession,
    firstOutput: string,
  ) {
    this.view = (
      <Terminal
        ref={(r) => {
          if (this.disposed) return;
          this.ref.current = r;
          r.write(firstOutput);
        }}
        class="flex-1"
        fontSize={font.mono}
        accessibilityLabel="Terminal"
        onData={(event) => {
          if (this.id !== null) void invoke("term_write", { id: this.id, data: event.data });
        }}
        onResize={(event) => {
          if (this.id !== null) void invoke("term_resize", { id: this.id, cols: event.cols, rows: event.rows });
        }}
      />
    );
  }

  write(data: string) {
    this.ref.current?.write(data);
  }

  kill() {
    const id = this.id;
    if (id === null) return;
    void call(invoke<null>("term_kill", { id })).catch(fail);
  }

  focus() {
    this.ref.current?.focus();
  }

  dispose() {
    this.disposed = true;
  }
}

/** The panes by session key, the wire's counterpart of the strip's list. */
const panes = new Map<number, Pane>();

function dropPane(key: number, kill: boolean) {
  const pane = panes.get(key);
  if (!pane) return;
  pane.dispose();
  if (kill) pane.kill();
  panes.delete(key);
}

async function spawn(session: TerminalSession, shell: string | null) {
  const pane = panes.get(session.key);
  const result = await invokeStream<TerminalInfo>(
    "term_spawn",
    { options: { cwd: session.cwd, shell, args: [], env: {}, cols: 80, rows: 24 } satisfies TerminalOptions },
    "onOutput",
    (data) => {
      if (typeof data === "string") pane?.write(data);
    },
  );
  if (!pane || panes.get(session.key) !== pane) return;
  if (result.status === "error") {
    fail(result.error.message);
    dropPane(session.key, false);
    sessions.update((list) => list.filter((s) => s.key !== session.key));
    return;
  }
  pane.id = result.data.id;
  // The numbered title `addSession` gave stays: the backend names every plain
  // shell the same ("zsh"), which would make every tab read alike.
  upsert({ ...session, id: result.data.id });
}

/**
 * Spawns a fresh session at `dir` (or the requested/project root) and selects
 * it. `shell` (a path from `term_available_shells`) starts that shell instead
 * of the default one, as the reference's `terminal.newPredefinedSession`.
 */
async function startSession(dir?: string, shell: string | null = null) {
  let cwd = dir ?? "";
  if (!cwd) {
    try {
      cwd = await projectRoot();
    } catch (e) {
      fail(e);
      return;
    }
  }
  // The reference's `shellName`: the shell's own base name as the tab's title.
  const title = shell ? shellName(shell) : "Local";
  const session = addSession(sessions(), { id: null, title, cwd });
  const pane = new Pane(session, "");
  panes.set(session.key, pane);
  upsert(session);
  selectedKey.set(session.key);
  pane.focus();
  await spawn(session, shell);
}

/** "zsh", or "bash (/opt/homebrew/bin/bash)" when several shells share a name, as `shellItems` labels them. */
function shellLabel(paths: readonly string[], path: string): string {
  const name = path
    .split(/[\\/]/)
    .pop()!
    .replace(/\.exe$/i, "");
  return paths.filter(
    (q) =>
      q
        .split(/[\\/]/)
        .pop()!
        .replace(/\.exe$/i, "") === name,
  ).length > 1
    ? `${name} (${path})`
    : name;
}

/** "zsh" from "/bin/zsh": the base name without `.exe`, as the reference's `shellName`. */
function shellName(path: string): string {
  return path
    .split(/[\\/]/)
    .pop()!
    .replace(/\.exe$/i, "");
}

/** Attaches `pane` to the live PTY `info`, replaying its buffered scrollback. */
async function attachPane(info: TerminalSessionInfo, pane: Pane) {
  const result = await invokeStream<TerminalAttach>(
    "term_attach",
    { id: info.id, cols: 80, rows: 24 },
    "onOutput",
    (data) => {
      if (typeof data === "string") pane.write(data);
    },
  );
  if (panes.get(pane.session.key) !== pane) return;
  if (result.status === "error") {
    fail(result.error.message);
    dropPane(pane.session.key, false);
    sessions.update((list) => list.filter((s) => s.key !== pane.session.key));
    return;
  }
  pane.id = info.id;
  pane.write(result.data.buffered);
}

/** A live PTY the project already owns, listed as a fresh tab the pane attaches to. */
async function attach(info: TerminalSessionInfo) {
  const session = addSession(sessions(), { id: info.id, title: info.title, cwd: info.cwd });
  const pane = new Pane(session, "");
  panes.set(session.key, pane);
  upsert(session);
  if (selectedKey() === null) selectedKey.set(session.key);
  await attachPane(info, pane);
}

async function reconcile() {
  let existing: TerminalSessionInfo[];
  try {
    existing = await call<TerminalSessionInfo[]>(invoke("term_list"));
  } catch {
    return;
  }
  if (closing) return;
  // Remounts keep the strip (the sessions signal survives the unmount): each
  // wire session binds a pane to the tab that already lists it, so a tool
  // window switch never duplicates a tab, and a PTY that died while the panel
  // was away drops its stale tab.
  const { ops, stale } = reconcilePlan(sessions(), existing);
  for (const session of stale) {
    dropPane(session.key, false);
    sessions.update((list) => list.filter((s) => s.key !== session.key));
  }
  if (selectedKey() !== null && !sessions().some((s) => s.key === selectedKey())) {
    selectedKey.set(sessions()[0]?.key ?? null);
  }
  for (const op of ops) {
    if (op.kind === "attach") {
      await attach(op.info);
    } else if (!panes.has(op.session.key)) {
      const pane = new Pane(op.session, "");
      panes.set(op.session.key, pane);
      // The pane map is not a signal: the bind changed nothing the strip draws,
      // so upsert the session (a fresh array) to re-render and mount the pane
      // view, whose ref the buffered replay writes through.
      upsert({ ...op.session });
      await attachPane({ id: op.session.id, title: op.session.title, cwd: op.session.cwd }, pane);
    }
  }
  if (sessions().length === 0) await startSession();
}

function closeSession(session: TerminalSession) {
  const index = sessions().findIndex((s) => s.key === session.key);
  const { list, selected, removed } = removeSessionAt(sessions(), index);
  if (removed === null) return;
  sessions.set(list);
  selectedKey.set(selected?.key ?? null);
  dropPane(session.key, true);
}

/** Drops the pane views, keeping every PTY: the remount re-attaches, the backend ends them with the project. */
function detach() {
  for (const pane of panes.values()) pane.dispose();
  panes.clear();
}

function TerminalPanel() {
  effect(() => {
    closing = false;
    const off = onEvent("terminalExited", (event) => {
      const { terminal } = event as { terminal: number };
      const session = sessions().find((s) => s.id === terminal);
      if (!session) return;
      const index = sessions().findIndex((s) => s.key === session.key);
      const { list, selected } = removeSessionAt(sessions(), index);
      sessions.set(list);
      selectedKey.set(selected?.key ?? null);
      dropPane(session.key, false);
    });
    cleanup(() => {
      off();
      closing = true;
      detach();
    });
    void reconcile();
  });

  return (
    <View class="flex-1">
      <If when={selectedKey() !== null} else={<NoSessions onOpen={() => void startSession()} />}>
        <Each of={sessions()} key={(s: TerminalSession) => s.key}>
          {(s) => (
            <View class="flex-1" style={{ display: s().key === selectedKey() ? "flex" : "none" }}>
              {panes.get(s().key)?.view ?? null}
            </View>
          )}
        </Each>
      </If>
    </View>
  );
}

/** The shells `term_available_shells` found, looked up once, as the reference's memoised `shellList`. */
let shellList: Promise<string[]> | null = null;
function availableShells(): Promise<string[]> {
  shellList ??= call(invoke<string[]>("term_available_shells")).catch(() => {
    shellList = null;
    return [];
  });
  return shellList;
}

/**
 * The strip's New Predefined Session menu, as the reference's session items
 * (TerminalView.tsx:544-550, 612-633): the installed shells, one session each.
 */
async function showShellMenu(at: { x: number; y: number }) {
  const paths = await availableShells();
  if (!paths.length) {
    fail("No shells found");
    return;
  }
  type Choice = string;
  const items: Array<ContextMenuItem<Choice>> = paths.map((p) => ({ value: p, label: shellLabel(paths, p) }));
  void showContextMenu<Choice>({ x: at.x, y: at.y, items }).then((picked) => {
    if (picked !== null) void startSession(undefined, picked);
  });
}

/**
 * The header's session tab strip, as the reference's `TerminalTabs`: one
 * closable tab per session plus the strip's own New Session button, drawn in
 * the tool window header where the reference keeps it. Each tab is a `Tab`
 * inside the strip's `Tabs`, so the arrows walk the sessions and screen
 * readers hear them as one list.
 */
export function TerminalTabs() {
  return (
    <Tabs orientation="horizontal" testID="terminal-tabs" accessibilityLabel="Terminal sessions">
      <View class="flex-row items-center gap-1">
        <Each of={sessions()} key={(s: TerminalSession) => s.key}>
          {(s) => <SessionTab session={s()} />}
        </Each>
        {/* The reference's trailing actions: 20x20 IconButtons with a
            16px glyph (TerminalView.tsx:608-623, Button.module.css:113). */}
        <Button
          accessibilityLabel="New Session"
          onPress={() => void startSession()}
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: 20, height: 20 }}
        >
          <Image src={iconFor("plus")} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
        </Button>
        {/* The reference's New Predefined Session menu (TerminalView.tsx:612-633):
            the shells `term_available_shells` lists, one session each. `Button`
            drops the press position, so this is a View button, as the git
            header's are. */}
        <View
          role="button"
          accessibilityLabel="New Predefined Session"
          onPress={(e: { pagePosition: { x: number; y: number } }) => void showShellMenu(e.pagePosition)}
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: 20, height: 20 }}
        >
          <Image src={chevronDownIcon} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
        </View>
      </View>
    </Tabs>
  );
}

/** One strip entry: the session's name, press to select, its close button.
 * The tab label is the reference's `--fs-chrome` 13px in --fg-strong
 * (Tabs.module.css:21 .compact fs-chrome, :41-51 .tab fg-strong) and the
 * close button its 20x20 IconButton (Button.module.css:113-115). */
function SessionTab(props: { session: TerminalSession }) {
  const session = () => props.session;
  const focused = () => selectedKey() === session().key;
  return (
    <Tab
      selected={focused()}
      onPress={() => {
        selectedKey.set(session().key);
        panes.get(session().key)?.focus();
      }}
      accessibilityLabel={session().title}
    >
      {/* The close button is a sibling of the name, not inside the press that
          selects: a press has no stopPropagation here. */}
      <View class="flex-row items-center gap-1 shrink-0">
        <Text
          class={`px-2 py-0.5 rounded-md text-[13px] ${
            focused() ? "bg-bg-selected text-fg" : "text-fg-strong hover:bg-bg-hover"
          }`}
        >
          {session().title}
        </Text>
        <Button
          accessibilityLabel={`Close ${session().title}`}
          onPress={() => closeSession(session())}
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: 20, height: 20 }}
        >
          <Image src={iconFor("close")} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
        </Button>
      </View>
    </Tab>
  );
}

/**
 * The strip's own empty state, shown when the last session closed: the
 * reference hides its Terminal tool window here, but its window outlives its
 * tabs; this panel is unmounted with its window, so hiding would remount it
 * and spawn again. A button in place keeps the choice the user made.
 */
function NoSessions(props: { onOpen: () => void }) {
  return (
    <View class="flex-1 items-center justify-center gap-2">
      {/* EmptyState: 13px --fg-muted title (Feedback.module.css:79-93). */}
      <Text class="text-[13px] text-fg-muted">No terminal sessions</Text>
      <Button
        accessibilityLabel="New Session"
        onPress={props.onOpen}
        class="rounded-md px-2 py-1 hover:bg-bg-hover border border-border"
      >
        <Text class="text-[13px] text-fg">New Session</Text>
      </Button>
    </View>
  );
}

export const panel: Panel = {
  id: "terminal",
  render: () => <TerminalPanel />,
  header: () => <TerminalTabs />,
};
