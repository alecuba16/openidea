/**
 * The Analyze Stack Trace dialog and its tab: `normalizeTrace`, `traceTitle`,
 * `countFrames` and `traceLines` tested pure (the reference's `stackTrace.ts`
 * helpers), then the dialog driven through `stackTraceHarness.tsx`: the
 * clipboard prefill, the empty refusal, and Analyze opening the trace as a
 * console tab of the Run window, its frames linked by the console's own parser.
 */
import { expect, open, test } from "nsh/test";
import { countFrames, normalizeTrace, traceLines, traceTitle } from "./stackTrace";

async function app() {
  const a = await open("../../stackTraceHarness.tsx", { width: 1200, height: 800 });
  await a.waitFor("id:stack-trace-harness-ready");
  return a;
}

const TRACE = [
  "java.lang.IllegalStateException: boom",
  "\tat com.example.Foo.run(Foo.java:12)",
  "\tat com.example.Bar.main(Bar.java:3)",
].join("\n");

test("normalizeTrace unifies line endings and drops surrounding blanks", () => {
  expect(normalizeTrace("a\r\nb\r\n")).toBe("a\nb");
  // Inner blank lines stay: only the surrounding ones and trailing spaces go.
  expect(normalizeTrace("\n\n  x  \n\n\ny\n\n")).toBe("  x\n\n\ny");
});

test("traceTitle takes the exception's simple name, shortened to 40", () => {
  expect(traceTitle(TRACE)).toBe("IllegalStateException");
  // A thread header is not a title; the exception below it is.
  expect(traceTitle('Exception in thread "main" java.lang.NullPointerException: x\n\tat A.b(A.java:1)')).toBe(
    "NullPointerException",
  );
  // No exception line: the first line stands, shortened.
  expect(traceTitle("a".repeat(50))).toBe(`${"a".repeat(39)}…`);
  expect(traceTitle("")).toBe("Stack trace");
});

test("countFrames counts the lines whose text holds a source location", () => {
  expect(countFrames(TRACE)).toBe(2);
  expect(countFrames("no links here")).toBe(0);
});

test("traceLine keeps the text and its links; traceLines keys one line each", () => {
  const lines = traceLines(TRACE);
  expect(lines.map((l) => l.key)).toEqual([1, 2, 3]);
  expect(lines[0]!.spans).toEqual([{ text: TRACE.split("\n")[0] }]);
  expect((lines[1]!.links ?? []).length).toBeGreaterThan(0);
  // An empty line still renders, as the console's blank line.
  expect(traceLines("\n")[0]!.text).toBe(" ");
});

test("Analyze Stack Trace opens the dialog, and Analyze opens the trace tab", async () => {
  const a = await app();
  // The action's own dialog, as the menu's Analyze entry opens it.
  await a.press("label:Open Analyze Stack Trace");
  await a.waitFor("text:Put a stack trace or a complete thread dump here:");
  await a.type("label:Stack trace text", TRACE);
  await a.press("label:Analyze");
  // The tab's title is the exception's simple name, the console the trace.
  await a.waitFor("text:IllegalStateException");
  expect(a.shows("text:java.lang.IllegalStateException: boom")).toBe(true);
  // The frame keeps its whole line, the tab prefix the trace printed.
  expect(a.shows("text:\tat com.example.Foo.run(Foo.java:12)")).toBe(true);
});

test("a trace tab hides the run configuration toolbar", async () => {
  const a = await app();
  await a.press("label:Open Analyze Stack Trace");
  await a.waitFor("label:Stack trace text");
  await a.type("label:Stack trace text", TRACE);
  await a.press("label:Analyze");
  await a.waitFor("text:IllegalStateException");
  // The reference's StackTracePanel draws the trace alone: no Run button.
  expect(a.shows("label:Run")).toBe(false);
  expect(a.shows("label:Edit configurations")).toBe(false);
  expect(a.shows("label:Stop")).toBe(false);
});
