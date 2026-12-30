/**
 * The Documentation tool window: the documentation of the symbol at the caret
 * in the open file, over `lsp_hover`.
 *
 * Ported from `src/editor/lsp/docs.ts` + `DocView.tsx` + `DocFindBar.tsx` +
 * `fontZoom.ts`, reduced to what this shell has. A hover result is markdown-ish;
 * it is rendered as plain paragraphs with fenced blocks and `` `code` `` spans
 * kept monospaced, and nothing else is parsed: no headers-by-level, no links,
 * no lists. Back/forward history (`docHistory.ts`), the find bar over the
 * rendered text (`docSearch.ts`) and the font zoom (`docFontZoom.ts`) are the
 * reference's behaviours on the shell's own rendering.
 *
 * The caret's column is asked first; when the server has nothing for it, the
 * line's other identifier columns follow (the reference's `hoverCandidates`,
 * declaration keywords skipped) and the first documented one wins.
 *
 * Not ported yet, deliberately rather than faked: doc links (source or web,
 * which open other documents or the browser), Edit Source and the import
 * statement row. The font zoom has no trigger: the reference reaches it via
 * its keymap and a wheel preference defaulting off, and this shell has
 * neither, so `stepDocumentationFontZoom` stays exported and unused. The
 * caret has no change event in this shell, so the panel polls
 * `caretPosition()` while it is open.
 */
import { cleanup, effect, signal, Image, Text, View, token, type Accessor } from "nsh";
import { Button, Input, Tooltip } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { caretPosition, openDocument } from "../editor/EditorArea";
import { font, metrics } from "../ui/metrics";
import { iconFor } from "../workbench/icons";
import { pushHistory, stepHistory, type DocEntry, type DocHistory } from "./docHistory";
import { findDocMatches, stepMatch, type DocSearchMatch } from "./docSearch";
import { documentationFontZoom, initDocumentationFontZoom, stepDocumentationFontZoom } from "./docFontZoom";
import type { Panel } from "./types";

let runSeq = 0;

type Pos = { line: number; col: number };
type Markup = { kind: string; value: string };
type Hover = { contents: Markup; range: { start: Pos; end: Pos } | null };

/** How often the caret's line is re-read while the panel is open. */
const POLL_MS = 700;
/** A slower re-check while the server has nothing for the caret yet (still
 * indexing, or no symbol on the line): `lastKey` alone would never retry it. */
const EMPTY_POLL_MS = 2500;

/** The window's history, as the reference's `useDocWindow` store: every answer is a step. */
const history = signal<DocHistory>({ entries: [], index: 0 });
/** Keep This Documentation: the caret's next answers do not replace the shown content. */
const pinned = signal(false);
/** Auto-update off: the caret's answers only arrive by hand, as the reference's setting holds it back. */
const autoUpdate = signal(true);

const loading = signal(false);
const failure = signal("");

/** The request this load may cancel; the backend keys cancellation by it. */
let request: number | null = null;
/** Runs that started later make earlier ones drop their results. */
/** What was last asked, so an unchanged caret line is not re-queried. */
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

/** The history after the caret's answer, as the reference's `showInDocWindow` builds it. */
function showEntry(entry: DocEntry) {
  if (pinned()) return;
  history.update((h) => pushHistory(h, entry));
  applyFind();
}

async function load() {
  const doc = openDocument();
  // No open document: the window keeps its content, as the reference's does
  // (its auto-update reacts to caret moves, not to a closed file).
  if (!doc) return;
  const seq = nextRequestId();
  runSeq = seq;
  const caret = await caretPosition();
  if (seq !== runSeq) return;
  const line = caret.line;
  const lineText = doc.text.split("\n")[line] ?? "";
  // The caret's own column first: it is where the user actually is. The line's
  // other identifier columns follow, which is the reference's `hoverCandidates`.
  const key = `${doc.id}:${line}:${caret.col}:${lineText}`;
  if (key === lastKey) return;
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
        if (autoUpdate()) showEntry({ markup: hover.contents.value, key });
        // Auto-update off: keep the answer provisional, as the reference's window does until a reload.
        else lastKey = "";
        return;
      }
    }
    // No documentation: keep the answer provisional, so the next poll re-asks
    // while the language server is still warming up.
    lastKey = "";
  } finally {
    if (seq === runSeq) loading.set(false);
  }
}

/** The shown entry, at whichever history step the user walked. */
const shown = () => {
  const h = history();
  return h.entries[h.index] ?? null;
};

const contents = () => shown()?.markup ?? null;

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

/** The block lines the find bar searches: every rendered line, in order. */
function flatLines(list: Block[]): string[] {
  const out: string[] = [];
  for (const block of list) {
    if (block.kind === "code") out.push(...block.text.split("\n"));
    else out.push(...block.lines);
  }
  return out;
}

/** Splits a line around `` ` `` spans, so code stays monospaced. */
function segments(line: string): { text: string; code: boolean }[] {
  return line
    .split("`")
    .filter((part, i, all) => part !== "" || i === 0 || i !== all.length - 1)
    .map((part, i) => ({ text: part, code: i % 2 === 1 }));
}

// ---------------------------------------------------------------------------
// Find in Documentation

/** The find bar's state, as the reference's `DocView` keeps it. */
const findOpen = signal(false);
const query = signal("");
const matchCount = signal(0);
const activeMatch = signal(-1);
const matches = signal<readonly DocSearchMatch[]>([]);

/** Re-marks the shown page: a new query, or another history step. */
function applyFind() {
  if (!findOpen() || !query() || !contents()) {
    matches.set([]);
    matchCount.set(0);
    activeMatch.set(-1);
    return;
  }
  const found = findDocMatches(flatLines(blocks(contents()!)), query());
  matches.set(found);
  matchCount.set(found.length);
  activeMatch.set(found.length ? 0 : -1);
}

function goFind(delta: -1 | 1) {
  const next = stepMatch(activeMatch(), matchCount(), delta);
  activeMatch.set(next);
}

function openFind() {
  findOpen.set(true);
}

function closeFind() {
  findOpen.set(false);
  query.set("");
  applyFind();
}

function docStep(delta: -1 | 1) {
  history.update((h) => ({ entries: h.entries, index: stepHistory(h, delta) }));
  applyFind();
}

// ---------------------------------------------------------------------------
// Font zoom

const zoomSize = () => Math.max(9, font.body + documentationFontZoom());

// ---------------------------------------------------------------------------
// Views

/** The runs of one rendered line: text, and the matched fragments split out of it. */
function markedRuns(line: string, marks: { start: number; end: number }[]) {
  const runs: { text: string; code: boolean; marked: boolean }[] = [];
  let at = 0;
  for (const mark of marks) {
    if (mark.start > at) runs.push(...segments(line.slice(at, mark.start)).map((s) => ({ ...s, marked: false })));
    runs.push(...segments(line.slice(mark.start, mark.end)).map((s) => ({ ...s, marked: true })));
    at = mark.end;
  }
  if (at < line.length) runs.push(...segments(line.slice(at)).map((s) => ({ ...s, marked: false })));
  return runs;
}

/** The find marks of one line, as the reference's marks highlighted it. */
function marksOnLine(line: number): { start: number; end: number }[] {
  const out: { start: number; end: number }[] = [];
  const active = activeMatch();
  const all = matches();
  for (let m = 0; m < all.length; m++) {
    for (const fragment of all[m]!) {
      if (fragment.line !== line) continue;
      if (m === active) continue;
      out.push({ start: fragment.start, end: fragment.end });
    }
  }
  return out;
}

function currentMarkOnLine(line: number): { start: number; end: number } | null {
  const active = activeMatch();
  const match = matches()[active];
  const fragment = match?.find((f) => f.line === line);
  return fragment ? { start: fragment.start, end: fragment.end } : null;
}

function Paragraph(props: { index: number; lines: string[] }) {
  const marked = () => matchCount() > 0;
  return (
    <View class="px-2">
      <Each of={props.lines} key="index">
        {(line, i) => {
          const text = line();
          const marks = marked() ? marksOnLine(props.index + i()) : [];
          const current = marked() ? currentMarkOnLine(props.index + i()) : null;
          const runs = markedRuns(
            text,
            [...marks, ...(current ? [current] : [])].sort((a, b) => a.start - b.start),
          );
          return (
            <Text class="text-[12px] text-fg leading-5" style={{ fontSize: zoomSize() }}>
              <Each of={runs}>
                {(run) => (
                  <Text
                    class={
                      run().marked
                        ? "text-[12px] text-fg-search-match"
                        : run().code
                          ? "text-[12px] text-fg"
                          : "text-[12px] text-fg"
                    }
                    style={{
                      ...(run().code ? { fontFamily: "var(--font-mono)" } : {}),
                      ...(run().marked
                        ? {
                            backgroundColor:
                              current && run().text ? token("bg-search-match-current") : token("bg-search-match"),
                          }
                        : {}),
                      fontSize: zoomSize(),
                    }}
                  >
                    {run().text}
                  </Text>
                )}
              </Each>
            </Text>
          );
        }}
      </Each>
    </View>
  );
}

function CodeBlock(props: { text: string }) {
  return (
    <View class="mx-2 rounded-md bg-bg-hover p-2">
      <Text class="text-[12px] text-fg" style={{ fontFamily: "var(--font-mono)", fontSize: zoomSize() }}>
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

/** One header button, as the plots panel's, matching the reference's `IconButton`. */
function HeaderButton(props: {
  label: string;
  icon: string;
  disabled?: Accessor<boolean>;
  pressed?: Accessor<boolean>;
  onPress: () => void;
}) {
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={props.disabled?.() ?? false}
      onPress={props.onPress}
      accessibilityState={props.pressed ? { pressed: props.pressed() } : undefined}
      class="items-center justify-center rounded-md hover:bg-bg-hover disabled:opacity-50"
      style={{ width: metrics.toolwindowHeader - 8, height: metrics.toolwindowHeader - 8 }}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
        </Tooltip>
      }
    >
      <Image src={iconFor(props.icon)} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
    </Button>
  );
}

/** The find bar, as the reference's `DocFindBar`: a field, the count, previous, next and close. */
function FindBar() {
  const count = () => matchCount();
  const active = () => activeMatch();
  const label = () => (!query() ? "" : count() ? `${active() + 1}/${count()}` : "No matches");
  const none = () => !!query() && count() === 0;
  return (
    <View
      class="flex-row items-center gap-1 border-t border-border px-2 py-1"
      accessible
      accessibilityLabel="Find in Documentation"
    >
      <Input
        class="flex-1 min-w-0"
        value={query()}
        onChange={(e) => {
          query.set(e.value);
          applyFind();
        }}
        placeholder="Find in Documentation"
        submitBehavior="submit"
        returnKeyType="search"
        onSubmit={() => goFind(1)}
        autoFocus
        selectTextOnFocus
        accessibilityLabel="Find in Documentation"
      />
      <Text class={`min-w-20 text-right text-[11px] ${none() ? "text-destructive" : "text-fg-secondary"}`}>
        {label()}
      </Text>
      <HeaderButton label="Previous Match" icon="arrow-up" disabled={() => count() === 0} onPress={() => goFind(-1)} />
      <HeaderButton label="Next Match" icon="arrow-down" disabled={() => count() === 0} onPress={() => goFind(1)} />
      <HeaderButton label="Close" icon="close" onPress={closeFind} />
    </View>
  );
}

/** The rendered blocks with their offsets in the searched lines, so a paragraph knows its lines' indices. */
function renderList() {
  const out: { block: Block; lineStart: number }[] = [];
  let at = 0;
  for (const block of contents() && !failure() ? blocks(contents()!) : []) {
    out.push({ block, lineStart: at });
    at += block.kind === "code" ? block.text.split("\n").length : block.lines.length;
  }
  return out;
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
  return (
    <View class="flex-1" accessibilityLabel="Documentation">
      <If when={renderList().length > 0} else={<EmptyDocumentation />}>
        <View class="flex-1 gap-2 py-2">
          <Each of={renderList()}>
            {(item) => {
              const { block, lineStart } = item();
              return block.kind === "code" ? (
                <CodeBlock text={block.text} />
              ) : (
                <Paragraph index={lineStart} lines={block.lines} />
              );
            }}
          </Each>
        </View>
      </If>
      <If when={findOpen()}>
        <FindBar />
      </If>
    </View>
  );
}

/** The header actions, the reference's window toolbar: Back, Forward, Find, Pin, Auto-Update. */
function DocumentationHeaderActions() {
  // Accessors, not values: the header draws once, so the buttons read the
  // signals live to follow the history and the toggles.
  const atStart = () => history().index === 0;
  const atEnd = () => history().index >= history().entries.length - 1;
  return (
    <View class="flex-row items-center gap-1">
      <HeaderButton label="Back" icon="arrow-left" disabled={atStart} onPress={() => docStep(-1)} />
      <HeaderButton label="Forward" icon="arrow-right" disabled={atEnd} onPress={() => docStep(1)} />
      <HeaderButton label="Find in Documentation" icon="search" onPress={openFind} />
      <HeaderButton
        label="Keep This Documentation"
        icon="pin"
        pressed={() => pinned()}
        onPress={() => pinned.set(!pinned())}
      />
      <HeaderButton
        label="Auto-Update"
        icon="rerun-automatically"
        pressed={() => !autoUpdate()}
        onPress={() => autoUpdate.set(!autoUpdate())}
      />
    </View>
  );
}

export const panel: Panel = {
  id: "documentation",
  render: () => <DocumentationPanel />,
  header: () => <DocumentationHeaderActions />,
};

void initDocumentationFontZoom();

// The reference exposes the zoom to its keymap actions; this shell has no
// documentation-specific keys, so the module exports the step for the panel
// and any future action.
export { stepDocumentationFontZoom };
