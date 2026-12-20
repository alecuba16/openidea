/**
 * The Documentation tool window: the documentation of the symbol at the caret
 * in the open file, over `lsp_hover`.
 *
 * Ported from `src/features/editor/lsp/docs.ts` + `DocView.tsx`, reduced to
 * what this shell has. A hover result is markdown-ish; it is rendered as
 * plain paragraphs with fenced blocks and `` `code` `` spans kept monospaced,
 * and nothing else is parsed: no headers-by-level, no links, no lists.
 *
 * The caret's column is asked first; when the server has nothing for it, the
 * line's other identifier columns follow (the reference's `hoverCandidates`,
 * declaration keywords skipped) and the first documented one wins.
 *
 * Not ported yet, deliberately rather than faked: pinning, back/forward
 * history, doc links (source or web, which open other documents or the
 * browser), the find-in-doc bar and font zoom. The caret has no change event
 * in this shell, so the panel polls `caretPosition()` while it is open.
 */
import { cleanup, effect, signal, Text, View } from "nsh";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { caretPosition, openDocument } from "../editor/EditorArea";
let seq = 0;

let runSeq = 0;

import type { Panel } from "./types";

type Pos = { line: number; col: number };
type Markup = { kind: string; value: string };
type Hover = { contents: Markup; range: { start: Pos; end: Pos } | null };

/** How often the caret's line is re-read while the panel is open. */
const POLL_MS = 700;
/** A slower re-check while the server has nothing for the caret yet (still
 * indexing, or no symbol on the line): `lastKey` alone would never retry it. */
const EMPTY_POLL_MS = 2500;

const contents = signal<Markup | null>(null);
const loading = signal(false);
const failure = signal("");

/** The request this load may cancel; the backend keys cancellation by it. */
let request: number | null = null;
/** Runs that started later make earlier ones drop their results. */
/** What was last shown, so an unchanged caret line is not re-queried. */
let lastKey = "";

const DECLARATION_KEYWORDS =
  /^(export|default|declare|abstract|public|private|protected|internal|static|final|async|const|let|var|val|function|fun|fn|func|def|class|interface|struct|enum|trait|type|impl|pub|mod|object|record|override|readonly|open|data|sealed|extends|implements)$/;

const IDENTIFIER = /[A-Za-z_$][\w$]*/g;

/** Identifier start columns on `line` worth asking the server about. */
function hoverCandidates(line: string): number[] {
  const out: number[] = [];
  for (let m = IDENTIFIER.exec(line); m && out.length < 5; m = IDENTIFIER.exec(line)) {
    if (DECLARATION_KEYWORDS.test(m[0])) continue;
    if (!out.includes(m.index)) out.push(m.index);
  }
  IDENTIFIER.lastIndex = 0;
  return out;
}

function cancel() {
  if (request === null) return;
  const id = request;
  request = null;
  void call(invoke<null>("cancel_request", { id })).catch(() => {});
}

async function load() {
  const doc = openDocument();
  if (!doc) {
    contents.set(null);
    lastKey = "";
    return;
  }
  const seq = nextRequestId();
  runSeq = seq;
  const caret = await caretPosition();
  if (seq !== runSeq) return;
  const line = caret.line;
  const lineText = doc.text.split("\n")[line] ?? "";
  // The caret's own column first: it is where the user actually is. The line's
  // other identifier columns follow, which is the reference's `hoverCandidates`.
  const key = `${doc.id}:${line}:${caret.col}:${lineText}`;
  if (key === lastKey && contents()) return;
  lastKey = key;
  failure.set("");
  loading.set(true);
  try {
    for (const col of [caret.col, ...hoverCandidates(lineText)]) {
      cancel();
      const id = nextRequestId();
      request = id;
      // oxlint-disable-next-line no-await-in-loop -- the first documented symbol wins; later candidates must not be requested
      const hover = await call(
        invoke<Hover | null>("lsp_hover", { request: id, doc: doc.id, pos: { line, col } }),
      ).catch(() => null);
      if (seq !== runSeq) return;
      request = null;
      if (hover && hover.contents.value.trim()) {
        contents.set(hover.contents);
        return;
      }
    }
    // No documentation: keep the answer provisional, so the next poll re-asks
    // while the language server is still warming up.
    contents.set(null);
    lastKey = "";
  } finally {
    if (seq === runSeq) loading.set(false);
  }
}

/** One rendered piece of the markup: a fenced code block, or a paragraph. */
type Block = { kind: "code"; text: string } | { kind: "para"; lines: string[] };

/**
 * Splits markup into blocks without parsing it: fenced blocks are kept as code,
 * everything else is grouped into paragraphs on blank lines.
 */
function blocks(value: string): Block[] {
  const out: Block[] = [];
  let code: string[] | null = null;
  let para: string[] = [];
  const flush = () => {
    if (para.length) out.push({ kind: "para", lines: para });
    para = [];
  };
  for (const line of value.split("\n")) {
    if (line.trimStart().startsWith("```")) {
      if (code) {
        out.push({ kind: "code", text: code.join("\n") });
        code = null;
      } else {
        flush();
        code = [];
      }
      continue;
    }
    if (code) code.push(line);
    else if (line.trim()) para.push(line);
    else flush();
  }
  if (code) out.push({ kind: "code", text: code.join("\n") });
  flush();
  return out;
}

/** Splits a line around `` ` `` spans, so code stays monospaced. */
function segments(line: string): { text: string; code: boolean }[] {
  return line
    .split("`")
    .filter((part, i, all) => part !== "" || i === 0 || i !== all.length - 1)
    .map((part, i) => ({ text: part, code: i % 2 === 1 }));
}

function Paragraph(props: { lines: string[] }) {
  return (
    <View class="px-2">
      <Each of={props.lines}>
        {(line) => (
          <Text class="text-[12px] text-fg leading-5">
            <Each of={segments(line())}>
              {(part) => (
                <Text
                  class={part().code ? "text-[12px] text-fg" : "text-[12px] text-fg"}
                  style={part().code ? { fontFamily: "var(--font-mono)" } : undefined}
                >
                  {part().text}
                </Text>
              )}
            </Each>
          </Text>
        )}
      </Each>
    </View>
  );
}

function CodeBlock(props: { text: string }) {
  return (
    <View class="mx-2 rounded-md bg-bg-hover p-2">
      <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)" }}>
        {props.text}
      </Text>
    </View>
  );
}

function EmptyDocumentation() {
  const text = () =>
    !openDocument()
      ? "No file is open"
      : loading()
        ? "Reading documentation…"
        : failure()
          ? failure()
          : "No documentation at the caret";
  return (
    <View class="flex-1 items-center justify-center">
      <Text class="text-[12px] text-fg-secondary">{text()}</Text>
    </View>
  );
}

function DocumentationPanel() {
  // Reloads when another document is shown, and follows the caret while open:
  // the editor has no selection event this shell can subscribe to.
  effect(() => {
    const doc = openDocument();
    void doc;
    void load();
  });
  effect(() => {
    const timer = setInterval(() => void load(), contents() ? POLL_MS : EMPTY_POLL_MS);
    cleanup(() => clearInterval(timer));
  });
  const shown = () => (contents() && !failure() ? blocks(contents()!.value) : []);
  return (
    <View class="flex-1 gap-2 py-2" accessibilityLabel="Documentation">
      <If when={shown().length > 0} else={<EmptyDocumentation />}>
        <View class="flex-1 gap-2">
          <Each of={shown()}>
            {(block) => {
              const b = block();
              return b.kind === "code" ? <CodeBlock text={b.text} /> : <Paragraph lines={b.lines} />;
            }}
          </Each>
        </View>
      </If>
    </View>
  );
}

export const panel: Panel = {
  id: "documentation",
  render: () => <DocumentationPanel />,
};
