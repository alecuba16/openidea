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
 * Not ported yet, deliberately rather than faked: doc links that are
 * neither source nor web (the reference's `docLinks/` language rules and
 * `jdt://` virtual URIs need the servers' own metadata, which a plain hover
 * text does not carry). The caret moves are the reactive `caret` signal the
 * editor feeds, subscribed as the structure view does; the panel no longer
 * polls. The zoom follows the reference's
 * keymap: `editor.increaseFontSize` / `editor.decreaseFontSize` are actions
 * the reference's IntelliJ macOS preset leaves unbound
 * (`src/platform/keymaps/intellij-macos.ts:476`), so this shell registers them
 * without a binding too; the wheel trigger follows the reference's
 * `editor.general.wheelZoom` preference, default off.
 */
import { cleanup, effect, signal, Clipboard, Image, Text, View, token, type Accessor } from "nsh";
import { Button, Input, Link, Tooltip } from "nsh/base";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { caretPosition, openDocument, openFile, revealLine, navigation } from "../editor/EditorArea";
import { caret as caretSignal } from "../workbench/statusBar";
import { font, metrics } from "../ui/metrics";
import { iconFor } from "../workbench/icons";
import { pushHistory, stepHistory, type DocEntry, type DocHistory } from "./docHistory";
import { findDocMatches, stepMatch, type DocSearchMatch } from "./docSearch";
import {
  documentationFontZoom,
  initDocumentationFontZoom,
  loadWheelZoomPreference,
  stepDocumentationFontZoom,
  wheelZoomEnabled,
} from "./docFontZoom";
import { docTarget, markdownLinks, openWebLink } from "./docLinks";
import { projectRoot } from "./projectRoot";
import type { Panel } from "./types";

let runSeq = 0;

type Pos = { line: number; col: number };
type Markup = { kind: string; value: string };
type Hover = { contents: Markup; range: { start: Pos; end: Pos } | null };

/** How often the wheel zoom's preference is reread while the panel is open. */
const SETTINGS_POLL_MS = 5000;
/** The reference's caret-move debounce (`AUTO_UPDATE_DEBOUNCE_MS`, hover.ts:679). */
const CARET_DEBOUNCE_MS = 200;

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
  declaration.set(null);
  void refreshImportStatement(entry);
  applyFind();
}

/**
 * The declaration of the shown entry's symbol, as the reference's `docEntry`
 * resolves it lazily for Edit Source (`definitionOf`, `src/editor/lsp/hover.ts:539`):
 * the first `lsp_goto` definition target of the position the entry was asked about.
 */
async function entryDeclaration(
  entry: DocEntry,
): Promise<{ path: string; line: number; col: number; range: { start: { line: number; col: number } } } | null> {
  if (!entry.origin) return null;
  const doc = openDocument();
  if (!doc) return null;
  try {
    const targets = await call(
      invoke<
        {
          path: string;
          range: { start: { line: number; col: number } };
        }[]
      >("lsp_goto", {
        doc: doc.id,
        pos: { line: entry.origin.line, col: entry.origin.col },
        kind: "definition",
        exact: null,
      }),
    );
    const t = targets[0];
    return t ? { path: t.path, line: t.range.start.line, col: t.range.start.col, range: t.range } : null;
  } catch {
    return null;
  }
}

/** The shown entry's declaration, kept for the import row's module. */
const declaration = signal<{
  path: string;
  line: number;
  col: number;
  range: { start: { line: number; col: number } };
} | null>(null);
/** The shown entry's import statement, as the reference's row shows it. */
const importStatement = signal<string | null>(null);

/** Edit Source (F4), the reference's `editDocSource`: open the declaration. */
async function editSource() {
  const entry = shown();
  const loc = (await entryDeclaration(entry)) ?? null;
  if (!loc) return;
  await openFile(loc.path);
  revealLine(loc.line);
  // A jump is a navigation even inside one file, as the reference records it.
  navigation.update({ path: loc.path, line: loc.line, col: loc.col }, true);
}

/** Reads the shown entry's import statement, as the reference's `useImportStatement` resolves it on show. */
async function refreshImportStatement(entry: DocEntry) {
  importStatement.set(null);
  declaration.set(null);
  const doc = openDocument();
  if (!entry.origin || !doc) return;
  const loc = await entryDeclaration(entry);
  declaration.set(loc);
  if (!loc) return;
  if ((entry.language ?? "").toLowerCase() !== "python") return;
  const { pythonImportStatement, readFileLines, navPythonModule } = await import("./docImport");
  const statement = await pythonImportStatement(
    doc.path,
    doc.text,
    offsetOf(doc.text, entry.origin.line, entry.origin.col),
    async () => loc,
    readFileLines,
    navPythonModule,
  ).catch(() => null);
  importStatement.set(statement);
}

/** The offset of a line and column in UTF-16 units, as the editor counts them. */
function offsetOf(text: string, line: number, col: number): number {
  const lineStarts = [0];
  for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) lineStarts.push(i + 1);
  return (lineStarts[line] ?? text.length) + col;
}

async function load(at?: { line: number; col: number }) {
  const doc = openDocument();
  // No open document: the window keeps its content, as the reference's does
  // (its auto-update reacts to caret moves, not to a closed file).
  if (!doc) return;
  const seq = nextRequestId();
  runSeq = seq;
  const caret = at ?? (await caretPosition());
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
        if (autoUpdate())
          showEntry({
            markup: hover.contents.value,
            key,
            origin: { path: doc.path, line, col },
            language: doc.language,
          });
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
  const entry = shown();
  declaration.set(null);
  void refreshImportStatement(entry);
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

/** One paragraph line's runs, links pressable where the reference's doc links opened: source links reveal the file, web links open the browser. */
function LineRuns(props: {
  line: string;
  marks: { start: number; end: number }[];
  current: { start: number; end: number } | null;
}) {
  const runs = markedRuns(
    props.line,
    [...props.marks, ...(props.current ? [props.current] : [])].sort((a, b) => a.start - b.start),
  );
  const root = () => projectRoot() ?? "";
  return (
    <Each of={runs}>
      {(run) => {
        const r = run();
        const links = r.marked ? [] : markdownLinks(r.text);
        if (!links.length)
          return (
            <Text
              class={r.marked ? "text-[12px] text-fg-search-match" : "text-[12px] text-fg"}
              style={{
                ...(r.code ? { fontFamily: "var(--font-mono)" } : {}),
                ...(r.marked
                  ? {
                      backgroundColor:
                        props.current && r.text ? token("bg-search-match-current") : token("bg-search-match"),
                    }
                  : {}),
                fontSize: zoomSize(),
              }}
            >
              {r.text}
            </Text>
          );
        const linkTarget = links.length === 1 ? docTarget(links[0]!.href, root()) : null;
        const targetKind =
          linkTarget && "path" in linkTarget ? "source" : linkTarget && "url" in linkTarget ? "web" : null;
        return (
          <Link
            href={targetKind ? links[0]!.href : null}
            openWith={targetKind ? "app" : "system"}
            disabled={!targetKind}
            onOpen={() => {
              const t = linkTarget;
              if (t && "path" in t) void openFile(t.path).then(() => revealLine(t.line));
              else if (t && "url" in t) void openWebLink(t.url);
            }}
            class={"cursor-pointer text-[12px] text-fg-link underline".concat(
              targetKind ? "" : " cursor-default no-underline",
            )}
          >
            {r.text}
          </Link>
        );
      }}
    </Each>
  );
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
          return (
            <Text class="text-[12px] text-fg leading-5" style={{ fontSize: zoomSize() }}>
              <LineRuns line={text} marks={marks} current={current} />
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

/** The entry's own toolbar row: the import statement with its copy button, as the reference's `docImport` span. */
function ImportRow() {
  const statement = () => importStatement();
  return (
    <If when={!!statement()}>
      <View class="flex-row items-center gap-1 px-2" style={{ minHeight: metrics.row }}>
        <Text class="flex-1 text-[12px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
          {statement()}
        </Text>
        <Button
          accessibilityLabel="Copy Import Statement"
          onPress={() => statement() && void Clipboard.writeText(statement()!)}
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: 20, height: 20 }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">Copy Import Statement</Text>
            </Tooltip>
          }
        >
          <Image src={iconFor("copy")} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
        </Button>
      </View>
    </If>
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
  // the reactive `caret` signal the editor feeds, as the structure view reads
  // it, debounced as the reference's auto-update is (hover.ts:693).
  effect(() => {
    const doc = openDocument();
    void doc;
    void load();
  });
  effect(() => {
    const at = caretSignal();
    if (!at) return;
    const doc = openDocument();
    if (!doc) return;
    const timer = setTimeout(() => void load({ line: at.line, col: at.col }), CARET_DEBOUNCE_MS);
    cleanup(() => clearTimeout(timer));
  });
  // The wheel zoom's gate, reread while the panel is open so a settings
  // change applies without a reopen (the reference's live editor prefs do).
  effect(() => {
    const timer = setInterval(() => void loadWheelZoomPreference(), SETTINGS_POLL_MS);
    void loadWheelZoomPreference();
    cleanup(() => clearInterval(timer));
  });
  return (
    <View
      class="flex-1"
      accessibilityLabel="Documentation"
      onWheel={(e) => {
        if (!wheelZoomEnabled()) return;
        if (!(e.modifiers.control || e.modifiers.platform)) return;
        if (e.delta.y === 0) return;
        stepDocumentationFontZoom(e.delta.y < 0 ? 1 : -1);
      }}
    >
      <ImportRow />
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

/** The header actions, the reference's window toolbar: Back, Forward, Edit Source, Find, Pin, Auto-Update. */
function DocumentationHeaderActions() {
  // Accessors, not values: the header draws once, so the buttons read the
  // signals live to follow the history and the toggles.
  const atStart = () => history().index === 0;
  const atEnd = () => history().index >= history().entries.length - 1;
  const canEditSource = () => !!shown()?.origin;
  return (
    <View class="flex-row items-center gap-1">
      <HeaderButton label="Back" icon="arrow-left" disabled={atStart} onPress={() => docStep(-1)} />
      <HeaderButton label="Forward" icon="arrow-right" disabled={atEnd} onPress={() => docStep(1)} />
      <HeaderButton
        label="Edit Source"
        icon="edit"
        disabled={() => !canEditSource()}
        onPress={() => void editSource()}
      />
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
