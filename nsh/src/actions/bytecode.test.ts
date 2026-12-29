/**
 * Show Bytecode (`view.showBytecode`), ported from the reference's
 * `features/code-insight/bytecode.ts:62` (`showBytecode`) and its registration
 * at `features/code-insight/index.ts:276` (id, title, description, keywords).
 *
 * The wire commands the reference uses are the ones the port can already
 * reach: `doc_outline` for the type around the caret, `run_configs` for the
 * Maven / Gradle module's working directory, `java_class_file`
 * (crates/ide-host/src/ops/java/bytecode.rs:49, `[command(trust = trusted)]`,
 * project_host placement) for the compiled class, and `doc_open_virtual`
 * (`ops/doc/commands.rs:18`) for the `javap:` URI the backend disassembles.
 * The module directory heuristic follows the reference's `jvmModuleDir`
 * (`platform/javaLaunch.ts:198`): the part before `src/{main,test}/…`, else
 * the closest Maven / Gradle configuration's working directory.
 *
 * Left out on purpose: the reference's `invalidateVirtualDocument` /
 * `closePath` re-open dance (the port's `doc_open_virtual` answers fresh text
 * every time and the shell keeps no virtual document cache), and the
 * caret-sync wait before the outline read (this shell's editor holds one
 * buffer, so what `onChange` stored is what the backend has).
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { clearNotifications, notifications } from "../platform/notifications";
import { appendAndFocus, openDocuments, type DocumentInfo } from "../editor/tabs";
import { registerViewActions } from "./view";
import { bytecodeUri, enclosingTypes, binaryName, registerShowBytecode } from "./bytecode";

// The ipc keeps one socket per process, so its status must be connected for
// every test below; the fake socket is what answers.
await import("../platform/ipc").then(({ status }) => {
  status.set("connected");
});

/** A focused Java source tab, as `doc_open` would have made it. */
function javaDoc(text: string, path = "/p/app/src/main/java/com/acme/Main.java"): DocumentInfo {
  return { id: 7, path, text, version: 1, language: "java", dirty: false, readOnly: false };
}

const OUTLINE = [
  {
    name: "Main<T>",
    detail: null,
    kind: "class",
    range: { start: { line: 0, col: 0 }, end: { line: 40, col: 0 } },
    selection_range: { start: { line: 1, col: 6 }, end: { line: 1, col: 10 } },
    children: [],
  },
];

const pos = (line: number, col: number) => ({ line, col });

test("enclosingTypes walks the outline outermost first and stops at a method", () => {
  const outline = [
    {
      name: "Outer",
      detail: null,
      kind: "class",
      range: { start: { line: 0, col: 0 }, end: { line: 20, col: 0 } },
      selection_range: { start: { line: 0, col: 6 }, end: { line: 0, col: 11 } },
      children: [
        {
          name: "run()",
          detail: null,
          kind: "method",
          range: { start: { line: 2, col: 2 }, end: { line: 6, col: 2 } },
          selection_range: { start: { line: 2, col: 6 }, end: { line: 2, col: 9 } },
          children: [
            {
              name: "Helper",
              detail: null,
              kind: "class",
              range: { start: { line: 3, col: 4 }, end: { line: 5, col: 4 } },
              selection_range: { start: { line: 3, col: 8 }, end: { line: 3, col: 14 } },
              children: [],
            },
          ],
        },
      ],
    },
  ];
  // Inside the method the enclosing type is Outer, not the local class below.
  expect(enclosingTypes(outline as never, pos(4, 6))).toEqual(["Outer"]);
  expect(enclosingTypes(outline as never, pos(0, 0))).toEqual(["Outer"]);
  // Outside every type there is nothing to disassemble.
  expect(enclosingTypes(outline as never, pos(21, 0))).toEqual([]);
});

test("binaryName joins the package with the type chain", () => {
  expect(binaryName("package com.acme;", ["Main"])).toBe("com.acme.Main");
  expect(binaryName("package com.acme  ;", ["Outer", "Inner"])).toBe("com.acme.Outer$Inner");
  expect(binaryName("class Main {}", ["Main"])).toBe("Main");
});

test("bytecodeUri matches the backend's javap scheme", () => {
  const uri = bytecodeUri("", "/out/com/acme/Main.class", "com.acme.Main");
  expect(uri.startsWith("javap:")).toBe(true);
  expect(uri.endsWith("/Main.javap")).toBe(true);
  // The module and class file travel inside, as the backend's bytecode_target reads them.
  const hex = uri.slice("javap:".length, uri.indexOf("/"));
  const json = JSON.parse(Array.from(hex.match(/../g)!, (h) => String.fromCharCode(parseInt(h, 16))).join("")) as {
    module: string;
    classFile: string;
    binaryName: string;
  };
  expect(json).toEqual({ module: "", classFile: "/out/com/acme/Main.class", binaryName: "com.acme.Main" });
});

test("registers view.showBytecode with the reference's title", () => {
  const undo = registerShowBytecode();
  const action = getAction("view.showBytecode");
  expect(action?.id).toBe("view.showBytecode");
  expect(action?.title).toBe("Show Bytecode");
  undo();
  expect(getAction("view.showBytecode")).toBeUndefined();
});

/** One scripted backend answer per command; the store is swapped per test, the socket stays. */
type Answer = (args: Record<string, unknown>) => unknown;
type Call = { cmd: string; args: Record<string, unknown> };
let answers: Record<string, Answer> = {};
/** Every invoke the socket carried, cleared per test; the one socket answers them all. */
const calls: Call[] = [];

function fakeSocket() {
  const socket = {
    onopen: null as ((event: unknown) => void) | null,
    onmessage: null as ((event: { data: string }) => void) | null,
    onerror: null,
    onclose: null,
    send(raw: string) {
      const frame = JSON.parse(raw) as { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      calls.push({ cmd: frame.cmd, args: frame.args ?? {} });
      const answer = answers[frame.cmd];
      if (!answer) {
        socket.onmessage?.({
          data: JSON.stringify({
            type: "response",
            id: frame.id,
            ok: false,
            error: { kind: "unavailable", message: `no answer for ${frame.cmd}` },
          }),
        });
        return;
      }
      Promise.resolve()
        .then(() => answer(frame.args ?? {}))
        .then((data) =>
          socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) }),
        )
        .catch((e) =>
          socket.onmessage?.({
            data: JSON.stringify({
              type: "response",
              id: frame.id,
              ok: false,
              error: { kind: "internal", message: e instanceof Error ? e.message : String(e) },
            }),
          }),
        );
    },
    close() {},
  };
  return socket;
}

/** Swaps the scripted answers; the fake socket is wired once, the ipc keeps its one connection. */
async function wire(next: Record<string, Answer>) {
  answers = next;
  calls.length = 0;
  const globals = globalThis as unknown as { WebSocket: unknown };
  function FakeSocket() {
    const socket = fakeSocket();
    queueMicrotask(() => socket.onopen?.({}));
    return socket;
  }
  globals.WebSocket = FakeSocket;
  const ipc = await import("../platform/ipc");
  await ipc.connect("main");
}

test("reports that it needs a Java file and a type at the caret", async () => {
  const undo = registerShowBytecode();
  await wire({});
  clearNotifications();
  openDocuments.set([]);
  await runAction("view.showBytecode");
  expect(notifications()[0]?.text).toBe("Show Bytecode works on a Java source file");
  appendAndFocus({ ...javaDoc("class Main {}"), path: "/p/app/src/main/rust/main.rs", language: "rust" });
  await runAction("view.showBytecode");
  expect(notifications()[0]?.text).toBe("Show Bytecode works on a Java source file");
  // A Java file whose outline has no type around the caret.
  appendAndFocus(javaDoc("package com.acme;\n"));
  await wire({ doc_outline: () => [] });
  clearNotifications();
  await runAction("view.showBytecode");
  expect(notifications()[0]?.text).toBe("No class at the caret to show the bytecode of");
  undo();
  openDocuments.set([]);
});

test("opens the javap document of the compiled class", async () => {
  const undo = registerShowBytecode();
  await wire({
    doc_outline: () => OUTLINE,
    run_configs: () => [],
    java_class_file: () => ({ kind: "found", path: "/out/com/acme/Main.class", stale: false }),
    doc_open_virtual: () => ({
      id: 9,
      path: "javap:abcd/Main.javap",
      text: "public class com.acme.Main {}",
      version: 1,
      language: "java",
      encoding: "utf-8",
      hasBom: false,
      lineEnding: "lf",
      readOnly: true,
      dirty: false,
    }),
  });
  clearNotifications();
  openDocuments.set([]);
  appendAndFocus(javaDoc("package com.acme;\nclass Main<T> {}\n"));
  await runAction("view.showBytecode");
  // The source tab stays; the focused one is the read-only javap document.
  const open = openDocuments()[openDocuments().length - 1]!;
  expect(open.readOnly).toBe(true);
  expect(open.path.startsWith("javap:")).toBe(true);
  expect(open.text).toContain("com.acme.Main");
  // The class lookup names the module, the test output and the binary name.
  const lookup = calls.find((c) => c.cmd === "java_class_file")!;
  expect(lookup.args.module).toBe("/p/app");
  expect(lookup.args.test).toBe(false);
  expect(lookup.args.binaryName).toBe("com.acme.Main");
  expect(lookup.args.source).toBe("/p/app/src/main/java/com/acme/Main.java");
  expect(notifications().some((n) => n.kind === "error")).toBe(false);
  undo();
  openDocuments.set([]);
});

test("a test source looks in the test output", async () => {
  const undo = registerShowBytecode();
  await wire({
    doc_outline: () => OUTLINE,
    run_configs: () => [],
    java_class_file: () => ({ kind: "missing" }),
  });
  clearNotifications();
  openDocuments.set([]);
  appendAndFocus(javaDoc("package com.acme;\nclass Main {}\n", "/p/app/src/test/java/com/acme/MainTest.java"));
  await runAction("view.showBytecode");
  expect(calls.find((c) => c.cmd === "java_class_file")?.args.test).toBe(true);
  expect(calls.find((c) => c.cmd === "java_class_file")?.args.module).toBe("/p/app");
  undo();
  openDocuments.set([]);
});

test("offers Build Module when the class file is missing or stale", async () => {
  const undo = registerShowBytecode();
  await wire({
    doc_outline: () => OUTLINE,
    run_configs: () => [],
    java_class_file: () => ({ kind: "missing" }),
  });
  clearNotifications();
  openDocuments.set([]);
  appendAndFocus(javaDoc("package com.acme;\nclass Main {}\n"));
  await runAction("view.showBytecode");
  const missing = notifications()[0]!;
  expect(missing.text).toBe("Main is not compiled yet");
  expect(missing.actions?.[0]?.label).toBe("Build Module");

  await wire({
    doc_outline: () => OUTLINE,
    run_configs: () => [],
    java_class_file: () => ({ kind: "found", path: "/out/Main.class", stale: true }),
  });
  clearNotifications();
  await runAction("view.showBytecode");
  const stale = notifications()[0]!;
  expect(stale.text).toBe("Main changed since it was compiled");
  expect(stale.actions?.[0]?.label).toBe("Build Module");
  undo();
  openDocuments.set([]);
});

test("the Build Module offer runs build.buildModule on the source", async () => {
  const undo = registerShowBytecode();
  await wire({
    doc_outline: () => OUTLINE,
    run_configs: () => [],
    java_class_file: () => ({ kind: "missing" }),
  });
  clearNotifications();
  openDocuments.set([]);
  const source = javaDoc("package com.acme;\nclass Main {}\n");
  appendAndFocus(source);
  await runAction("view.showBytecode");
  let ran: unknown = null;
  const undoBuild = registerViewActions();
  // The real build.buildModule needs the Build tool window; register a stand-in
  // for the action the notification runs, so only the id and argument are checked.
  const { registerActions } = await import("../platform/actions");
  const undoProbe = registerActions([
    {
      id: "build.buildModule",
      title: "Build Module",
      run: ({ arg }) => {
        ran = arg;
      },
    },
  ]);
  await notifications()[0]!.actions?.[0]!.run();
  expect(ran).toBe(source.path);
  undoProbe();
  undoBuild();
  undo();
  openDocuments.set([]);
});

test("reports a refused java_class_file instead of opening nothing silently", async () => {
  const undo = registerShowBytecode();
  await wire({ doc_outline: () => OUTLINE, run_configs: () => [] });
  clearNotifications();
  openDocuments.set([]);
  appendAndFocus(javaDoc("package com.acme;\nclass Main {}\n"));
  await runAction("view.showBytecode");
  expect(notifications()[0]?.kind).toBe("error");
  expect(openDocuments().length).toBe(1);
  undo();
  openDocuments.set([]);
});
