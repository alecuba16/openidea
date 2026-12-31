/**
 * Code › Analyze Stack Trace or Thread Dump…, ported from the reference's
 * `src/features/run/stackTrace.ts` and `StackTraceViews.tsx` (origin/main
 * de43714b98): paste a trace (prefilled from the clipboard when it holds one)
 * and browse it as a console tab of the Run tool window, next to the run
 * sessions, whose frames link to sources through the run console's own link
 * parser (`findOutputLinks`) and navigation (`openOutputLink`).
 *
 * The reference's thread-dump half (`isThreadDump`, the thread viewer) and
 * the copied-trace watcher stay out: the dump parser and the viewer are their
 * own surfaces, and the watcher's "detect outside OpenIDEA" needs a clipboard
 * monitor this shell has none of. What lands is the trace the action names:
 * the dialog, the tab, the linked frames.
 */
import { signal, Clipboard, Text, View } from "nsh";
import { Button, Dialog, Input } from "nsh/base";
import { findOutputLinks } from "../ui/outputLinks";
import type { Line } from "./runTabs";

/** Text of the open Analyze Stack Trace dialog, or null when closed. */
export const dialog = signal<string | null>(null);

/** Normalises pasted text: line endings, trailing blanks, surrounding empty lines. */
export function normalizeTrace(text: string): string {
  return text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((l) => l.replace(/\s+$/, ""))
    .join("\n")
    .replace(/^\n+|\n+$/g, "");
}

/** Tab title: the exception (or first) line, shortened, as the reference's `traceTitle`. */
export function traceTitle(text: string): string {
  const lines = text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);
  const head =
    lines.find((l) => /(Exception|Error|panicked|Traceback|^Full thread dump)/.test(l) && !/^at\s/.test(l)) ??
    lines[0] ??
    "Stack trace";
  // `java.lang.IllegalStateException: boom` → `IllegalStateException`
  const m = /^(?:Exception in thread "[^"]*"\s+)?(?:[\w$]+\.)*([\w$]+(?:Exception|Error))\b/.exec(head);
  const title = m ? m[1]! : head;
  return title.length > 40 ? `${title.slice(0, 39)}…` : title;
}

/** Number of lines in `text` with a clickable source location. */
export function countFrames(text: string): number {
  return text.split("\n").filter((l) => findOutputLinks(l).some((k) => k.kind === "file")).length;
}

/** One trace line as the run console's `Line`: one plain span, its links found as the console does. */
export function traceLine(text: string, key: number): Line {
  return { key, kind: "stdout", text, spans: [{ text }], links: findOutputLinks(text) };
}

/** All of a trace as console lines, keyed from 1 upward. */
export function traceLines(text: string): Line[] {
  let key = 1;
  return text.split("\n").map((l) => traceLine(l || " ", key++));
}

/**
 * Opens the dialog, prefilled from the clipboard when it holds a trace, as
 * the reference's `openDialog` does (`readClipboardPlainText`, refused or
 * empty starts blank).
 */
export async function openStackTraceDialog(): Promise<void> {
  let clip = "";
  try {
    clip = await Clipboard.readText();
  } catch {
    // Clipboard unavailable or denied: start empty.
  }
  dialog.set(countFrames(normalizeTrace(clip)) > 0 ? clip : "");
}

/**
 * The Analyze Stack Trace dialog, the reference's own: a label, a multiline
 * input in the editor's monospaced font, the copied-trace checkbox left out
 * (it needs the watcher above), Analyze disabled on empty text.
 */
export function StackTraceDialog(props: { onAnalyze: (text: string) => void }) {
  const initial = dialog();
  if (initial === null) return null;
  const text = signal(initial);
  const close = () => dialog.set(null);
  const analyze = () => {
    const value = normalizeTrace(text());
    if (!value) return;
    dialog.set(null);
    props.onAnalyze(value);
  };
  return (
    <Dialog
      open
      onClose={close}
      onCancel={close}
      accessibilityLabel="Analyze Stack Trace"
      class="w-[634px] p-3 gap-2 bg-popover rounded-lg border border-border"
    >
      <Text class="text-[13px] font-semibold text-fg">Analyze Stack Trace</Text>
      <Text class="text-[12px] text-fg-secondary">Put a stack trace or a complete thread dump here:</Text>
      <Input
        value={text()}
        multiline
        submitBehavior="submit"
        autoFocus
        accessibilityLabel="Stack trace text"
        onChange={(e) => text.set(e.value)}
        class="bg-bg-editor border border-border rounded-md px-2 py-1 text-[12px] text-fg"
        style={{ height: 200, fontFamily: "var(--font-mono)" }}
      />
      <View class="flex-row justify-end gap-2">
        <Button accessibilityLabel="Cancel" onPress={close} class="h-6 rounded-md hover:bg-bg-hover px-3">
          <Text class="text-[11px] text-fg">Cancel</Text>
        </Button>
        <Button
          accessibilityLabel="Analyze"
          disabled={!text().trim()}
          onPress={analyze}
          class="h-6 rounded-md bg-accent px-3"
        >
          <Text class="text-[11px] text-fg-on-accent">Analyze</Text>
        </Button>
      </View>
    </Dialog>
  );
}
