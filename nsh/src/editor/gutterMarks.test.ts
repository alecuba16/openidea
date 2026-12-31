/**
 * The gutter and ruler mappers: a breakpoint becomes exactly one gutter mark
 * on its line, a disabled one a different mark, and each problem a ruler mark
 * on its lane with its severity's colour. The line-number press goes through
 * the debug store, so its wire form is proven against a scripted server.
 */
import { expect, test } from "nsh/test";
import type { EditorDiagnostic } from "nsh/base";
import type { BreakpointMap } from "../panels/breakpoints";
import { connect } from "../platform/ipc";
import { appendAndFocus, openDocuments } from "./tabs";
import { breakpoints as breakpointStore, toggleAt, writeBreakpoints } from "../panels/breakpoints";
import { openDocument } from "./EditorArea";
import {
  breakpointDecoration,
  breakpointDecorations,
  coverageDecorations,
  diagnosticDecoration,
  diagnosticDecorations,
  surfaceDecorations,
} from "./gutterMarks";

function diagnostic(severity: EditorDiagnostic["severity"], startLine: number): EditorDiagnostic {
  return {
    range: { start: { line: startLine, column: 0 }, end: { line: startLine, column: 3 } },
    severity,
    message: "m",
  };
}

test("a breakpoint at line N is exactly one gutter mark covering that line", () => {
  const one = breakpointDecoration({ line: 5, enabled: true, temporary: false });
  expect(one.range).toEqual({ start: { line: 5, column: 0 }, end: { line: 6, column: 0 } });
  expect(one.gutter).toBeTruthy();
  // One breakpoint in the map, one decoration; another file's stays out.
  const map: BreakpointMap = {
    "/p/a.ts": [{ line: 5, enabled: true, temporary: false }],
    "/p/other.ts": [{ line: 1, enabled: true, temporary: false }],
  };
  const mine = breakpointDecorations(map, "/p/a.ts");
  expect(mine.length).toBe(1);
  expect(mine[0]!.range.start.line).toBe(5);
  expect(breakpointDecorations(map, "/p/other.ts").length).toBe(1);
});

test("a disabled breakpoint differs from an enabled one", () => {
  const enabled = breakpointDecoration({ line: 3, enabled: true, temporary: false });
  const disabled = breakpointDecoration({ line: 3, enabled: false, temporary: false });
  expect(enabled.gutter!.class).toContain("bg-danger");
  // The reference's disabled breakpoint is a hollow ring, not a faded solid.
  expect(disabled.gutter!.class).not.toBe(enabled.gutter!.class);
  expect(disabled.gutter!.class).not.toContain("bg-danger");
  const style = disabled.gutter!.style as { borderWidth?: number } | null | undefined;
  expect(style?.borderWidth).toBe(1.5);
});

test("diagnostics become ruler marks, error and warning on different colours", () => {
  const error = diagnosticDecoration(diagnostic("error", 2));
  const warning = diagnosticDecoration(diagnostic("warning", 4));
  expect(error.overviewRuler!.lane).toBe("center");
  expect(error.range.start.line).toBe(2);
  expect(error.overviewRuler!.class).toContain("bg-danger");
  expect(warning.overviewRuler!.class).toContain("bg-warning");
  expect(warning.overviewRuler!.class).not.toBe(error.overviewRuler!.class);
  const list = diagnosticDecorations([diagnostic("error", 2), diagnostic("warning", 4)]);
  expect(list.length).toBe(2);
  expect(list[0]!.range.start.line).toBe(2);
  expect(list[1]!.range.start.line).toBe(4);
});

test("surfaceDecorations reads its accessors each call, not once at mount", () => {
  let map: BreakpointMap = {};
  let list: EditorDiagnostic[] = [];
  const decorations = surfaceDecorations({
    breakpoints: () => map,
    path: () => "/p/a.ts",
    diagnostics: () => list,
  });
  expect(decorations().length).toBe(0);
  map = { "/p/a.ts": [{ line: 1, enabled: true, temporary: false }] };
  list = [diagnostic("error", 9)];
  const next = decorations();
  expect(next.length).toBe(2);
  expect(next[0]!.gutter).toBeTruthy();
  expect(next[1]!.overviewRuler).toBeTruthy();
});

test("coverage lines become gutter stripes, one class per state", () => {
  const file = {
    lines: [
      { line: 1, hits: 3, branchesTotal: 2, branchesCovered: 2 },
      { line: 2, hits: 1, branchesTotal: 4, branchesCovered: 1 },
      { line: 3, hits: 0, branchesTotal: 0, branchesCovered: 0 },
    ],
  };
  const stripes = coverageDecorations(file);
  expect(stripes.length).toBe(3);
  expect(stripes[0]!.range).toEqual({ start: { line: 1, column: 0 }, end: { line: 2, column: 0 } });
  expect(stripes[0]!.gutter!.class).toContain("bg-coverage-covered");
  expect(stripes[1]!.gutter!.class).toContain("bg-coverage-partial");
  expect(stripes[2]!.gutter!.class).toContain("bg-coverage-uncovered");
  expect(coverageDecorations(null)).toEqual([]);
});

test("surfaceDecorations appends the coverage stripes after the breakpoints and problems", () => {
  let file: { lines: { line: number; hits: number; branchesTotal: number; branchesCovered: number }[] } | null = null;
  const decorations = surfaceDecorations({
    breakpoints: () => ({}),
    path: () => "/p/a.ts",
    diagnostics: () => [],
    coverage: () => file,
  });
  expect(decorations().length).toBe(0);
  file = { lines: [{ line: 4, hits: 0, branchesTotal: 0, branchesCovered: 0 }] };
  const next = decorations();
  expect(next.length).toBe(1);
  expect(next[0]!.gutter!.class).toContain("bg-coverage-uncovered");
});

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };
type ServerCalls = { cmd: string; args: Record<string, unknown> }[];

/** Every socket the fake served, so a test can read the calls of ipc's own. */
const served: Array<{ calls: ServerCalls }> = [];

/** A scripted `openidea-server`, recording what the shell asked it. */
function FakeServerSocket(this: {
  onopen: ((event: unknown) => void) | null;
  onmessage: ((event: { data: string }) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onclose: ((event: unknown) => void) | null;
  calls: ServerCalls;
  send: (raw: string) => void;
  close: () => void;
}) {
  this.calls = [];
  this.send = (raw: string) => {
    const frame = JSON.parse(raw) as WireFrame;
    if (frame.type === "hello") {
      this.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
      return;
    }
    if (frame.type !== "invoke" || !frame.cmd) return;
    this.calls.push({ cmd: frame.cmd, args: frame.args ?? {} });
    this.onmessage?.({
      data: JSON.stringify({ type: "response", id: frame.id, ok: true, data: [] }),
    });
  };
  this.close = () => {};
  queueMicrotask(() => this.onopen?.({}));
  served.push(this);
}

/** The editor's line-number press, through the store, as the wiring runs it. */
async function toggleBreakpointOnLine(line: number) {
  const doc = openDocument();
  if (!doc) return;
  await writeBreakpoints(toggleAt(breakpointStore(), doc.path, line), doc.path);
}

test("a line-number press toggles the breakpoint through the store, on the wire", async () => {
  const globals = globalThis as unknown as { WebSocket: unknown };
  const realSocket = globals.WebSocket;
  globals.WebSocket = FakeServerSocket;
  await connect("main");
  const socket = served[served.length - 1]!;
  openDocuments.set([]);
  appendAndFocus({
    id: 9,
    path: "/p/a.rs",
    text: "fn main() {}",
    version: 1,
    language: "rust",
    dirty: false,
    readOnly: false,
  });
  await toggleBreakpointOnLine(3);
  // The store holds the line, and the wire carries it as the backend's list.
  expect(breakpointDecorations(breakpointStore(), "/p/a.rs").map((d) => d.range.start.line)).toEqual([3]);
  const set = socket.calls.find((c) => c.cmd === "debug_set_breakpoints");
  expect(set?.args).toEqual({
    path: "/p/a.rs",
    breakpoints: [{ line: 3, condition: null, hitCondition: null, logMessage: null, enabled: true }],
  });
  // Pressing the same line again takes it back off, on the wire too.
  await toggleBreakpointOnLine(3);
  expect(breakpointDecorations(breakpointStore(), "/p/a.rs")).toEqual([]);
  const calls = socket.calls.filter((c) => c.cmd === "debug_set_breakpoints");
  expect(calls[1]!.args).toEqual({ path: "/p/a.rs", breakpoints: [] });
  globals.WebSocket = realSocket;
});
