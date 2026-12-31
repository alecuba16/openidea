/**
 * The Python Console tool window, ported from `src/features/python-console`:
 * the project interpreter running the reference's console.py driver through
 * `run_start`, code sent with `run_stdin`, output streamed on the `onOutput`
 * channel of the shared socket (`invokeStream`).
 *
 * Backend commands used (verified in `ide-host/src/ops/` and `bindings.ts`):
 * `project_current`, `sdk_python_effective`, `run_start`, `run_stdin`,
 * `run_stop`, and the `runExited` event.
 *
 * Output arrives as ANSI-styled spans through the shared `AnsiStream`, split
 * into lines that keep their colour and their links, as the reference's
 * `outputLinks.ts` does (`splitOutputLines`). Links open files in the editor
 * at their printed line and URLs outside the app, resolved against the
 * project root as the reference's `openFileTarget` does. The input box keeps
 * the last 200 commands per project (`MAX_HISTORY`, `loadHistory`,
 * `saveHistory` in the reference's `store.ts:44-73`), browsed with ArrowUp
 * and ArrowDown when the caret is on the line's edge, as the reference's
 * `ConsoleView.tsx:379-390` does.
 *
 * Not ported, deliberately rather than faked: the Django console environment
 * (`findManage`, `fs_read_text`), running the editor's selection, and the Show
 * Variables toggle (the pane is always drawn).
 */
import { Storage, cleanup, effect, signal, untracked, List, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { call, invoke, invokeStream, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { openSettings } from "../ui/settingsDialog";
import { AnsiStream, appendSpans, spanStyle, type Span } from "../ui/ansi";
import { segmentSpans } from "../ui/spanSegments";
import { findOutputLinks, type OutputLink } from "../ui/outputLinks";
import { openOutputLink } from "../ui/runNavigate";
import { projectRoot } from "./projectRoot";
import type { Panel } from "./types";

type RunConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
  allowParallel?: boolean;
};

type RunInfo = { id: number; configId: string; name: string; pid: number | null; running: boolean; pty: boolean };
type OutputChunk = { kind: "stdout" | "stderr" | "system"; text: string };
type RunExitedEvent = { type: "runExited"; run: number; code: number | null };
type ConsoleVariable = { name: string; type: string; value: string };
type ConsoleMessage =
  | { ready: { version: string; ipython: string | null; django?: string } }
  | { done: { variables: ConsoleVariable[] } };

/** The driver the reference runs (`features/python-console/console.py`), verbatim. */
const DRIVER =
  '# The Python Console\'s driver. Reads one JSON request per stdin line ({"code": ...}),\n# runs it in IPython when installed, else in a plain namespace, and after each run writes\n# a record-separator line (\\x1e + JSON) with the console\'s variables.\nimport json\nimport os\nimport reprlib\nimport signal\nimport sys\nimport textwrap\nimport types\n\nRS = "\\x1e"\n# In a container (`docker compose run` has no `--init`) the driver is PID 1, which ignores\n# SIGTERM without a handler: Stop would wait for docker\'s SIGKILL after 10 s.\nsignal.signal(signal.SIGTERM, lambda *_: os._exit(128 + signal.SIGTERM))\n_out = sys.stdout\n_repr = reprlib.Repr()\n_repr.maxstring = _repr.maxother = 200\n_hidden = set()\n\n\ndef _send(message):\n    sys.stdout.flush()\n    sys.stderr.flush()\n    _out.write(RS + json.dumps(message) + "\\n")\n    _out.flush()\n\n\ndef _variables(namespace):\n    rows = []\n    for name, value in list(namespace.items()):\n        if name.startswith("_") or name in _hidden or isinstance(value, types.ModuleType):\n            continue\n        if name in _auto and _auto[name] is value:\n            continue\n        try:\n            text = _repr.repr(value)\n        except Exception as error:  # a broken __repr__ must not break the console\n            text = "<repr failed: %s>" % type(error).__name__\n        rows.append({"name": name, "type": type(value).__name__, "value": text})\n    rows.sort(key=lambda row: row["name"])\n    return rows\n\n\ntry:\n    from IPython.core.interactiveshell import InteractiveShell\n    import IPython\n\n    _shell = InteractiveShell.instance(colors="Neutral")  # readable on light and dark themes\n    namespace = _shell.user_ns\n    _hidden = set(_shell.user_ns_hidden)  # what IPython put there itself (%who hides it too)\n    flavour = "IPython " + IPython.__version__\n    # exit() / quit() ask the shell to end, which only the terminal shell implements.\n    _shell.ask_exit = lambda: setattr(_shell, "exit_now", True)\n\n    def run(code):\n        _shell.run_cell(code, store_history=True)\n        return _shell.exit_now\n\nexcept ImportError:\n    import ast\n    import code as _code\n\n    # The console\'s own __main__, so its classes pickle and `import __main__` sees its names.\n    _main = types.ModuleType("__main__")\n    sys.modules["__main__"] = _main\n    namespace = _main.__dict__\n    _console = _code.InteractiveInterpreter(namespace)\n    flavour = None\n\n    def run(code):\n        # Like a notebook cell: a trailing expression prints its value, as at the >>> prompt.\n        try:\n            tree = ast.parse(code, "<console>")\n        except (SyntaxError, ValueError, OverflowError):\n            _console.showsyntaxerror("<console>")\n            return\n        last = tree.body[-1:] if tree.body and isinstance(tree.body[-1], ast.Expr) else []\n        body = tree.body[: len(tree.body) - len(last)]\n        try:\n            exec(compile(ast.Module(body=body, type_ignores=[]), "<console>", "exec"), namespace)\n            if last:\n                exec(compile(ast.Interactive(body=last), "<console>", "single"), namespace)\n        except SystemExit:\n            raise\n        except BaseException:\n            _console.showtraceback()\n\n\nready = {"version": sys.version.split()[0], "ipython": flavour}\n# Names `manage.py shell` imports, hidden from the variables while they keep their value.\n_auto = {}\n# A Django project (PyCharm\'s Django Console): set Django up and import what `manage.py shell` does.\nif os.environ.get("OPENIDEA_DJANGO_DIR"):\n    if os.environ["OPENIDEA_DJANGO_DIR"] not in sys.path:\n        sys.path.insert(0, os.environ["OPENIDEA_DJANGO_DIR"])  # where manage.py imports the settings from\n    if not os.environ.get("DJANGO_SETTINGS_MODULE") and os.environ.get("OPENIDEA_DJANGO_SETTINGS"):\n        os.environ["DJANGO_SETTINGS_MODULE"] = os.environ["OPENIDEA_DJANGO_SETTINGS"]  # as manage.py: the environment\'s wins\nif os.environ.get("OPENIDEA_DJANGO_DIR") and os.environ.get("DJANGO_SETTINGS_MODULE"):\n    try:\n        import django\n\n        django.setup()\n        ready["django"] = django.get_version()\n        try:\n            from django.core.management.commands.shell import Command\n\n            # Django 5.2+: the models; 6.0+ also settings, timezone, models, functions\u2026\n            _auto = Command().get_namespace()\n        except Exception:\n            pass\n        namespace.update(_auto)\n    except Exception:\n        import traceback\n\n        traceback.print_exc()\n_send({"ready": ready})\nwhile True:\n    line = sys.stdin.readline()\n    if not line:\n        break\n    try:\n        request = json.loads(line)\n    except ValueError:\n        request = None\n    if not isinstance(request, dict) or not isinstance(request.get("code"), str):\n        continue  # input typed while code ran that nothing read\n    try:\n        if run(textwrap.dedent(request["code"])):\n            break\n    except SystemExit:\n        raise  # the console ends with the code\'s exit status\n    except BaseException:\n        import traceback\n\n        traceback.print_exc()\n    _send({"done": {"variables": _variables(namespace)}})\n';

const RS = "\x1e";
/** The stdin line that asks the driver to run `code`, as the reference's `protocol.ts`. */
const request = (code: string) => `${JSON.stringify({ code })}\n`;

type Line = {
  key: number;
  kind: "out" | "err" | "echo" | "note";
  text: string;
  spans: readonly Span[];
  links: readonly OutputLink[];
};

const MAX_LINES = 4000;
let nextKey = 1;

type Status = "stopped" | "starting" | "idle" | "busy";
const status = signal<Status>("stopped");
const header = signal<string | null>(null);
const variables = signal<readonly ConsoleVariable[]>([]);
const noInterpreter = signal(false);
const failure = signal("");
const lines = signal<readonly Line[]>([]);
const draft = signal("");

let runId: number | null = null;
let generation = 0;
const queue: string[] = [];
/** Stdout not yet shown: text before a complete driver message, as `stdoutParser` keeps. */
let pendingOut = "";

/** The console's two ANSI streams, recreated on every start so no style carries across a Restart, as the reference's per-session pair (store.ts:246-247). */
let outStream = new AnsiStream();
let errStream = new AnsiStream();

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

function append(kind: Line["kind"], text: string) {
  appendSpansOutput(kind, outStream.parse(text));
}

/** Splits parsed spans into lines, each keeping its ANSI style and links. */
function appendSpansOutput(kind: Line["kind"], spans: readonly Span[]) {
  if (!spans.length) return;
  let rest = spans;
  const done: Line[] = [];
  for (;;) {
    const at = rest.findIndex((s) => s.text.includes("\n"));
    if (at < 0) break;
    let before = rest.slice(0, at);
    const split = rest[at]!;
    const nl = split.text.indexOf("\n");
    if (nl > 0) before = appendSpans(before, [{ ...split, text: split.text.slice(0, nl) }]);
    const after = nl + 1 < split.text.length ? [{ ...split, text: split.text.slice(nl + 1) }] : [];
    done.push({ key: nextKey++, kind, spans: before, text: spanTextOf(before), links: [] });
    rest = [...after, ...rest.slice(at + 1)];
  }
  if (rest.length) done.push({ key: nextKey++, kind, spans: rest, text: spanTextOf(rest), links: [] });
  lines.update((all) => {
    let next = [...all, ...done];
    // The widest ring MAX_LINES keeps, as the reference's `tail` caps its output.
    next = next.length > MAX_LINES ? next.slice(next.length - MAX_LINES) : next;
    // Links are found once per line, at the end of the slice a settled console keeps.
    return next.map((line) => (line.links.length ? line : { ...line, links: linksForLine(line) }));
  });
}

const spanTextOf = (spans: readonly Span[]): string => spans.map((s) => s.text).join("");

/** The line's links, cached as the reference's `linksForLine` (outputLinks.ts:22-31). */
const lineLinkCache = new Map<string, readonly OutputLink[]>();
function linksForLine(line: Line): readonly OutputLink[] {
  const cached = lineLinkCache.get(line.text);
  if (cached !== undefined) return cached;
  if (lineLinkCache.size >= 2000) lineLinkCache.delete(lineLinkCache.keys().next().value ?? "");
  // URLs and printed file paths; JVM-class targets need the Run feature's project index.
  const links = findOutputLinks(line.text).filter(
    (l) => l.kind === "url" || (l.kind === "file" && l.target.resolve === "path"),
  );
  lineLinkCache.set(line.text, links);
  return links;
}

function note(text: string) {
  append("note", text);
}

function echo(code: string) {
  const typed = code.replace(/\n+$/, "").split("\n");
  append("echo", typed.map((l, i) => (i ? "... " : ">>> ") + l).join("\n"));
}

/** A driver message on stdout: the text to show and the messages it carried. */
function parseStdout(chunk: string): { text: string; messages: ConsoleMessage[] } {
  let rest = pendingOut + chunk;
  pendingOut = "";
  let text = "";
  const messages: ConsoleMessage[] = [];
  for (;;) {
    const first = rest.indexOf(RS);
    if (first < 0) break;
    const end = rest.indexOf("\n", first);
    if (end < 0) {
      pendingOut = rest.slice(first);
      rest = rest.slice(0, first);
      break;
    }
    const start = rest.lastIndexOf(RS, end);
    text += rest.slice(0, start);
    try {
      messages.push(JSON.parse(rest.slice(start + 1, end)) as ConsoleMessage);
    } catch {
      text += rest.slice(start, end + 1);
    }
    rest = rest.slice(end + 1);
  }
  return { text: text + rest, messages };
}

function onMessage(message: ConsoleMessage) {
  if ("ready" in message) {
    const { version, ipython } = message.ready;
    header.set(ipython ? `Python ${version} (${ipython})` : `Python ${version}`);
    status.set("idle");
  } else {
    variables.set(message.done.variables);
    status.set("idle");
  }
  next();
}

/** Sends the next queued statement, as the reference's `next()`. */
function next() {
  if (runId === null || status() !== "idle") return;
  const code = queue.shift();
  if (code === undefined) return;
  status.set("busy");
  echo(code);
  void call(invoke("run_stdin", { id: runId, data: request(code) })).catch((e) => note(`${msg(e)}\n`));
}

/** A line typed while code runs: what its `input()` reads (`store.ts:311-315`). */
function sendInput(line: string) {
  if (runId === null) return;
  append("out", `${line}\n`);
  void call(invoke("run_stdin", { id: runId, data: `${line}\n` })).catch(() => {});
}

async function startConsole() {
  if (status() !== "stopped") return;
  const mine = ++generation;
  status.set("starting");
  failure.set("");
  try {
    const project = await call<{ root: string } | null>(invoke("project_current"));
    const root = project?.root ?? null;
    if (mine !== generation) return;
    const python = await call<string | null>(invoke("sdk_python_effective", { near: null }));
    if (mine !== generation) return;
    if (!python || !root) {
      queue.length = 0;
      noInterpreter.set(true);
      status.set("stopped");
      return;
    }
    noInterpreter.set(false);
    const config: RunConfig = {
      id: `python-console:nsh:${Date.now().toString(36)}`,
      name: "Python Console",
      // "python" puts the project's source roots on PYTHONPATH and unbuffers output.
      kind: "python",
      command: python,
      args: ["-u", "-c", DRIVER],
      cwd: root,
      env: {},
      detected: true,
      isTest: false,
      debugAdapter: null,
      allowParallel: false,
    };
    const result = await invokeStream<RunInfo>("run_start", { config, request: null }, "onOutput", (value) => {
      if (mine !== generation) return;
      const chunk = value as OutputChunk;
      if (typeof chunk?.text !== "string") return;
      if (chunk.kind === "stdout") {
        const { text, messages } = parseStdout(chunk.text);
        appendSpansOutput("out", outStream.parse(text));
        messages.forEach(onMessage);
      } else if (chunk.kind === "stderr") {
        // Uncoloured stderr takes the theme's error colour, as the reference's channel does (store.ts:252).
        const spans = errStream.parse(chunk.text).map((s) => (s.fg ? s : { ...s, fg: "var(--ansi-red)" }));
        appendSpansOutput("err", spans);
      }
      // "system" chunks echo the command line, which is the driver's source here.
    });
    if (mine !== generation) {
      if (result.status === "ok") void call(invoke("run_stop", { id: result.data.id })).catch(() => {});
      return;
    }
    if (result.status === "error") {
      queue.length = 0;
      status.set("stopped");
      failure.set(result.error.message);
      return;
    }
    runId = result.data.id;
    // The driver may be ready before the start call returns.
    if (status() === "idle") next();
  } catch (e) {
    if (mine !== generation) return;
    queue.length = 0;
    status.set("stopped");
    failure.set(msg(e));
  }
}

function stopConsole() {
  generation++;
  queue.length = 0;
  const id = runId;
  runId = null;
  if (id !== null) void call(invoke("run_stop", { id })).catch(() => {});
  status.set("stopped");
  variables.set([]);
}

function restartConsole() {
  stopConsole();
  lines.set([]);
  pendingOut = "";
  outStream = new AnsiStream();
  errStream = new AnsiStream();
  void startConsole();
}

const clearOutput = () => lines.set([]);

/** How many commands the history keeps, as the reference's `MAX_HISTORY` (store.ts:45). */
const MAX_HISTORY = 200;
/** Storage key of a project's console history, as the reference's `historyKey`: separators and trailing slashes normalised. */
const historyKey = () => {
  const root = projectRoot();
  if (!root) return null;
  const normalized = root.replace(/\\/g, "/").replace(/\/+$/, "") || "/";
  return `pythonConsole.history.v1:${normalized}`;
};

const history = signal<readonly string[]>([]);
/** Where history browsing stands; null is the draft, as the reference's `browse` ref. */
let browseAt: number | null = null;

/** Reads the saved commands of this project once, as the reference's `loadHistory` (store.ts:54-63). */
function loadHistory(): void {
  void (async () => {
    const key = historyKey();
    if (!key) {
      history.set([]);
      return;
    }
    try {
      const raw: unknown = JSON.parse((await Storage.getItem(key)) ?? "[]");
      history.set(Array.isArray(raw) ? raw.filter((x): x is string => typeof x === "string").slice(-MAX_HISTORY) : []);
    } catch {
      history.set([]);
    }
  })();
}

/** Remembers `code` in the history, as the reference's `execute` dedupes and caps it (store.ts:287-292). */
async function rememberCode(code: string): Promise<void> {
  const all = history();
  if (all[all.length - 1] === code) return;
  const updated = [...all, code].slice(-MAX_HISTORY);
  history.set(updated);
  browseAt = null;
  const key = historyKey();
  if (!key) return;
  try {
    await Storage.setItem(key, JSON.stringify(updated));
  } catch {
    /* storage unavailable; the in-memory list still serves this session */
  }
}

/** Runs the input box's text now, or after the statement in progress. */
function submit(text: string) {
  const code = text.trim();
  if (!code) return;
  // While code runs the line is what its `input()` reads, not a queued
  // statement, as the reference's keydown decides (`ConsoleView.tsx:362-368`).
  if (status() === "busy") {
    sendInput(text);
    draft.set("");
    return;
  }
  void rememberCode(code);
  queue.push(code);
  draft.set("");
  if (status() === "stopped") void startConsole();
  else if (status() === "idle") next();
}

function LineView(props: { line: Line }) {
  const color =
    props.line.kind === "err"
      ? "text-danger"
      : props.line.kind === "echo"
        ? "text-fg-secondary"
        : props.line.kind === "note"
          ? "text-fg-muted"
          : "text-fg";
  const segments = segmentSpans(props.line.spans, props.line.links);
  return (
    <View class="px-2" style={{ minHeight: metrics.row }}>
      <Text class={`text-[12px] ${color}`} style={{ fontFamily: "var(--font-mono)" }}>
        {segments.length ? (
          <Each of={segments} key="index">
            {(seg) =>
              seg().link ? (
                <Text
                  class="text-[12px] text-link underline"
                  style={{ fontFamily: "var(--font-mono)", ...spanStyle(seg().style) }}
                  accessibilityLabel={`Console link: ${seg().text}`}
                  onPress={() => void openOutputLink(seg().link!, projectRoot() ?? "/")}
                >
                  {seg().text}
                </Text>
              ) : (
                <Text class="text-[12px]" style={{ fontFamily: "var(--font-mono)", ...spanStyle(seg().style) }}>
                  {seg().text}
                </Text>
              )
            }
          </Each>
        ) : (
          " "
        )}
      </Text>
    </View>
  );
}

function VariablesPane() {
  return (
    <View class="border-l border-border" style={{ width: 240 }}>
      <View class="flex-row items-center px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="text-[12px] font-semibold text-fg">Variables</Text>
      </View>
      <List
        each={variables()}
        keyExtractor={(v) => v.name}
        estimatedItemSize={metrics.row}
        class="flex-1"
        accessibilityLabel="Console variables"
        empty={
          <View class="p-2">
            <Text class="text-[11px] text-fg-secondary">No variables</Text>
          </View>
        }
      >
        {(v) => (
          <View class="flex-row items-center gap-1 px-2" style={{ height: metrics.row }}>
            <Text class="text-[11px] text-fg truncate">{v().name}</Text>
            <Text class="text-[11px] text-fg-secondary truncate">{v().type}</Text>
            <View class="flex-1" />
            <Text class="text-[11px] text-fg-muted truncate">{v().value}</Text>
          </View>
        )}
      </List>
    </View>
  );
}

function NoInterpreter() {
  return (
    <View class="flex-1 items-center justify-center gap-2 px-4">
      <Text class="text-[12px] font-semibold text-fg">No Python interpreter</Text>
      <Text class="text-[12px] text-fg-secondary text-center">
        Select an interpreter for this project to use the Python Console.
      </Text>
      {/* The reference's two actions (`ConsoleView.tsx:42-48`): its interpreter
       * settings page, and Retry. The tree's `languages` group is where the
       * project's interpreter leaf lives here. */}
      <View class="flex-row gap-2">
        <Button onPress={() => void openSettings("languages")} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Interpreter Settings…</Text>
        </Button>
        <Button onPress={() => void startConsole()} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Retry</Text>
        </Button>
      </View>
    </View>
  );
}

function PythonConsolePanel() {
  effect(() => {
    loadHistory();
    // Untracked: `startConsole` reads `status()`, so without this a Stop would re-run this
    // effect and start a fresh driver at once instead of leaving the console stopped.
    // Untracked: `startConsole` reads `status()`, so without this a Stop would re-run this
    // effect and start a fresh driver at once instead of leaving the console stopped.
    untracked(() => void startConsole());
    const off = onEvent("runExited", (event) => {
      const e = event as RunExitedEvent;
      if (e.run !== runId) return;
      runId = null;
      queue.length = 0;
      status.set("stopped");
      note(`\n[Process finished with exit code ${String(e.code ?? "?")}]`);
    });
    return off;
  });
  cleanup(stopConsole);
  return (
    <View class="flex-1">
      <If when={noInterpreter() && status() === "stopped"} else={<ConsoleBody />}>
        <NoInterpreter />
      </If>
    </View>
  );
}

function ConsoleBody() {
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button accessibilityLabel="Restart Console" onPress={restartConsole} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Restart</Text>
        </Button>
        <Button
          accessibilityLabel="Stop Console"
          disabled={status() === "stopped"}
          onPress={stopConsole}
          class="h-6 rounded-md bg-bg-control px-2"
        >
          <Text class="text-[11px] text-fg">Stop</Text>
        </Button>
        <Button accessibilityLabel="Clear Console" onPress={clearOutput} class="h-6 rounded-md bg-bg-control px-2">
          <Text class="text-[11px] text-fg">Clear</Text>
        </Button>
        <Text class="flex-1 text-[11px] text-fg-secondary truncate">
          {header() ?? (status() === "starting" ? "Starting…" : "")}
        </Text>
      </View>
      <View class="flex-1 flex-row">
        <View class="flex-1">
          <List
            each={lines()}
            keyExtractor={(line) => String(line.key)}
            estimatedItemSize={metrics.row}
            initialScrollAtEnd
            class="flex-1 bg-bg-editor"
            contentClass="py-1"
            accessibilityLabel="Python Console output"
            empty={
              <View class="flex-1 items-center justify-center">
                <Text class="text-[12px] text-fg-secondary">
                  {status() === "stopped" ? "Console stopped" : status() === "starting" ? "Starting…" : ""}
                </Text>
              </View>
            }
          >
            {(line) => <LineView line={line()} />}
          </List>
          <If when={!!failure()}>
            <View class="px-2" style={{ minHeight: metrics.row }}>
              <Text class="text-[11px] text-danger truncate">{failure()}</Text>
            </View>
          </If>
          <View class="border-t border-border px-2 py-1">
            <Input
              value={draft()}
              accessibilityLabel="Python Console input"
              placeholder={status() === "busy" ? "Input for the running code" : ">>>"}
              onChange={(e) => {
                draft.set(e.value);
                browseAt = null;
              }}
              onSubmit={() => submit(draft())}
              onKeyPress={(e) => {
                /* ArrowUp / ArrowDown walk the history when no line break sits
                 * between the caret and the edge the arrow leaves from, as the
                 * reference's keydown (ConsoleView.tsx:379-390); the draft is
                 * where browsing starts, and ArrowDown past the newest returns to it. */
                if (status() === "busy") return;
                const up = e.key === "ArrowUp";
                const down = e.key === "ArrowDown";
                if ((!up && !down) || !history().length) return;
                const at = browseAt ?? history().length;
                const next = Math.max(0, Math.min(history().length, at + (up ? -1 : 1)));
                browseAt = next;
                draft.set(history()[next] ?? "");
              }}
              class="bg-bg-field border border-border rounded-md px-2 py-1 text-[12px] text-fg"
            />
          </View>
        </View>
        <VariablesPane />
      </View>
    </View>
  );
}

export const panel: Panel = {
  id: "pythonConsole",
  render: () => <PythonConsolePanel />,
};
