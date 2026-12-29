/**
 * Smart Type Completion (Ctrl+Shift+Space), ported from the reference's
 * `src/editor/lsp/smartCompletion.ts`, cut to what the port's completion
 * surface has: the native editor asks for completions itself
 * (`onCompletionRequest`), so this module is the flag the request handler
 * reads, the expected type at the caret (an annotation before the caret, else
 * the active parameter of the call's signature help) and the filter that keeps
 * the items whose type fits.
 *
 * The reference's `bases` walk (a class fits by a base's name too) is the
 * `nav_inheritance` graph here, fetched per lookup: no project store holds it
 * to cache on.
 */

import { call, invoke } from "../platform/ipc";
import type { EditorCompletionItem, EditorCompletionKind } from "nsh/base";
import { toEditorCompletionItem } from "./lsp";

/** The one-shot flag: set by the action, read and cleared by the next completion request. */
export let smartTypeNext = false;

/** Arms the next completion request as the Smart Type lookup, as the reference's `setSmartLookup.of(true)` does. */
export function armSmartType(): void {
  smartTypeNext = true;
}

/** Takes the flag; the caller that gets `false` runs the ordinary lookup. */
export function takeSmartType(): boolean {
  if (!smartTypeNext) return false;
  smartTypeNext = false;
  return true;
}

/**
 * The annotation of a parameter label (`p: Priority = ...` becomes `Priority`),
 * as the reference's `parameterAnnotation` reads it: the text between the first
 * colon and the assignment, without a `*args` / `**kwargs` label.
 */
export function parameterAnnotation(label: string): string | null {
  const colon = label.indexOf(":");
  if (colon < 0 || label.trimStart().startsWith("*")) return null;
  const type = label
    .slice(colon + 1)
    .split("=")[0]
    ?.trim();
  return type || null;
}

/**
 * The caret's expected type from the signature help: the active parameter's
 * annotation. The editor's `lsp.ts` returns the label and the active span, so
 * the label is already the pair's shape here.
 */
export function expectedFromSignature(label: string, activeStart: number, activeEnd: number): string | null {
  if (activeStart < 0 || activeEnd < activeStart || activeEnd > label.length) return null;
  return parameterAnnotation(label.slice(activeStart, activeEnd));
}

/**
 * The expected type from the line before the caret, as the reference's
 * `expectedFromText` reads an annotated assignment: a name, a colon, the type,
 * then `=` at the caret. `offset` is the caret's column. A `return` expects
 * nothing this text read can name: the function's own annotation sits on
 * another line, and no syntax tree is held here.
 */
export function expectedFromText(line: string, offset: number): string | null {
  const before = line.slice(0, offset);
  const assigned = /^\s*([A-Za-z_][\w.]*)\s*:\s*([^=]+?)\s*=\s*$/.exec(before);
  if (!assigned) return null;
  // A keyword is not a variable being assigned to.
  if (NOT_A_TARGET.has(assigned[1]!)) return null;
  return assigned[2]!;
}

const NOT_A_TARGET = new Set([
  "else",
  "try",
  "finally",
  "lambda",
  "if",
  "elif",
  "while",
  "for",
  "with",
  "except",
  "match",
  "case",
]);

/** One non-union type, canonical: no module prefix, arguments kept. */
function canonicalMember(type: string): string {
  const m = /^([A-Za-z_][\w.]*)\s*(?:\[([\s\S]*)\])?$/.exec(type);
  if (!m) return type.replace(/\s+/g, "");
  const base = m[1]!.slice(m[1]!.lastIndexOf(".") + 1);
  const name = TYPING_ALIASES[base] ?? base;
  return m[2] === undefined ? name : `${name}[${splitTopLevel(m[2], ",").map(canonicalType).join(", ")}]`;
}

const TYPING_ALIASES: Record<string, string> = {
  List: "list",
  Dict: "dict",
  Set: "set",
  FrozenSet: "frozenset",
  Tuple: "tuple",
  Type: "type",
};

/** `a | b` and the function shapes into one list, nested unions flattened. */
function splitTopLevel(text: string, sep: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i]!;
    if (ch === "[" || ch === "(") depth++;
    else if (ch === "]" || ch === ")") depth--;
    else if (ch === sep && depth === 0) {
      parts.push(text.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(text.slice(start));
  return parts.map((p) => p.trim()).filter(Boolean);
}

/** The union members of a type, each canonical, nested ones flattened. */
export function typeParts(type: string): string[] {
  const text = type.trim().replace(/^["']|["']$/g, "");
  const members = splitTopLevel(text, "|");
  if (members.length > 1) return [...new Set(members.flatMap(typeParts))];
  const optional = /^(?:typing\.)?Optional\s*\[([\s\S]*)\]$/.exec(text);
  if (optional) return [...new Set([...typeParts(optional[1]!), "None"])];
  const union = /^(?:typing\.)?Union\s*\[([\s\S]*)\]$/.exec(text);
  if (union) return [...new Set(splitTopLevel(union[1]!, ",").flatMap(typeParts))];
  return text ? [canonicalMember(text)] : [];
}

/** A type written canonically, so two spellings read equal. */
function canonicalType(type: string): string {
  return typeParts(type).sort().join(" | ");
}

/** Numeric promotion (PEP 484): `float` accepts `int`, `complex` accepts both; `bool` is an `int`. */
const PROMOTED: Record<string, readonly string[]> = {
  bool: ["int", "float", "complex"],
  int: ["float", "complex"],
  float: ["complex"],
};

/**
 * How a value of type `actual` fits the expected members: yes, maybe (`Any` or
 * a generic the server could not infer), or no.
 */
export function typeFit(actual: string, expected: readonly string[]): "yes" | "maybe" | "no" {
  const parts = typeParts(actual);
  if (!parts.length) return "no";
  let maybe = false;
  for (const part of parts) {
    if (expected.includes(part)) continue;
    const name = part.replace(/\[[\s\S]*$/, "");
    if (PROMOTED[part]?.some((p) => expected.includes(p))) continue;
    // `Any`, or a generic whose arguments the server could not infer.
    const unknownArgs =
      part !== name && /\b(?:Unknown|Any)\b/.test(part) && expected.some((e) => e.startsWith(`${name}[`) || e === name);
    if (part === "Any" || unknownArgs) {
      maybe = true;
      continue;
    }
    return "no";
  }
  return maybe ? "maybe" : "yes";
}

/**
 * The type of a resolved completion item, read from its documentation's code
 * block (a variable's `name: type`, or a `def`'s return annotation), as the
 * reference's `itemType` does.
 */
export function itemType(label: string, detail: string | null, documentation: string | null): string | null {
  const value = documentation ?? "";
  const code = (/```\w*\n([\s\S]*?)```/.exec(value)?.[1] ?? detail ?? "").trim().replace(/^\(\w+\)\s*/, "");
  if (!code) return null;
  if (/^async\s/.test(code)) return null;
  if (/^def\s/.test(code)) return /\)\s*->\s*([\s\S]+)$/.exec(code)?.[1]?.trim() ?? null;
  const name = label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`^${name}\\s*:\\s*([\\s\\S]+)$`).exec(code)?.[1]?.trim() ?? null;
}

/** The kinds whose type a resolve reads; keywords and snippets have none. */
const TYPED_KINDS = new Set(["variable", "field", "property", "constant", "enumMember", "function", "method"]);

/**
 * The candidates worth resolving for a Smart Type lookup, as the reference's
 * `smartItems` picks them: a typed kind whose label contains the letters of the
 * typed query, and, outside a member access, only names the document mentions.
 */
export function resolveCandidates(
  items: readonly { label: string; kind: string | null }[],
  typed: string,
  member: boolean,
  mentioned: ReadonlySet<string>,
): number[] {
  const out: number[] = [];
  items.forEach((item, i) => {
    if (item.kind === null || !TYPED_KINDS.has(item.kind)) return;
    if (!matches(item.label, typed)) return;
    if (!member && !mentioned.has(item.label)) return;
    out.push(i);
  });
  return out;
}

/** Whether `label` contains the letters of `typed` in order, ignoring case. */
function matches(label: string, typed: string): boolean {
  let i = 0;
  const l = label.toLowerCase();
  const t = typed.toLowerCase();
  for (let j = 0; j < l.length && i < t.length; j++) if (l[j] === t[i]) i++;
  return i === t.length;
}

/** The identifiers of `text`, the names a Smart Type lookup may resolve outside a member access. */
export function mentionedNames(text: string): Set<string> {
  return new Set(text.match(/[A-Za-z_]\w*/g));
}

/** At most this many candidates are resolved per lookup, as the reference caps them. */
const MAX_RESOLVED = 150;
const RESOLVE_CONCURRENCY = 8;

/** The reference's `SMART_TYPE_LANGUAGES`: the lookup reads Python annotations. */
export const SMART_TYPE_LANGUAGES = new Set(["python"]);

/** A backend completion item, the raw shape `lsp_snapshot_completion` answers (see `lsp.ts`). */
export type RawCompletionItem = {
  label: string;
  labelDetail: string | null;
  labelDescription: string | null;
  detail: string | null;
  kind: string | null;
  documentation: { kind: string; value: string } | null;
  sortText: string | null;
  filterText: string | null;
  preselect: boolean;
  deprecated: boolean;
  insertText: string;
  isSnippet: boolean;
  replaceRange: { start: { line: number; col: number }; end: { line: number; col: number } } | null;
  replaceRangeTab: { start: { line: number; col: number }; end: { line: number; col: number } } | null;
  additionalEdits: {
    range: { start: { line: number; col: number }; end: { line: number; col: number } };
    new_text: string;
  }[];
  commitCharacters: string[];
  command: unknown;
  data: string | null;
  server: number;
};

/** The wire kind, snake- or camel-cased as the server sent it, narrowed to the editor's. */
const KINDS: ReadonlySet<string> = new Set<EditorCompletionKind>([
  "text",
  "method",
  "function",
  "constructor",
  "field",
  "variable",
  "class",
  "interface",
  "module",
  "property",
  "unit",
  "value",
  "enum",
  "keyword",
  "snippet",
  "color",
  "file",
  "reference",
  "folder",
  "enumMember",
  "constant",
  "struct",
  "event",
  "operator",
  "typeParameter",
]);

function editorKind(kind: string | null): EditorCompletionKind | null {
  if (!kind) return null;
  const camel = kind === "enum_member" ? "enumMember" : kind === "type_parameter" ? "typeParameter" : kind;
  return KINDS.has(camel) ? (camel as EditorCompletionKind) : null;
}

/** Resolves one candidate through `lsp_resolve_completion`; a refused resolve answers the item unchanged. */
async function resolveRaw(doc: number, item: RawCompletionItem): Promise<RawCompletionItem> {
  if (item.data == null && item.documentation?.value) return item;
  try {
    return await call(invoke<RawCompletionItem>("lsp_resolve_completion", { doc, item }));
  } catch {
    return item;
  }
}

/** Resolves `items` a few at a time (the server answers one request at a time). */
async function resolveFew(
  doc: number,
  items: readonly RawCompletionItem[],
): Promise<(RawCompletionItem | undefined)[]> {
  const out: (RawCompletionItem | undefined)[] = [];
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const i = next++;
      // oxlint-disable-next-line no-await-in-loop -- each worker resolves one item at a time, as the reference's own pool does
      out[i] = await resolveRaw(doc, items[i]!);
    }
  };
  await Promise.all(Array.from({ length: Math.min(RESOLVE_CONCURRENCY, items.length) }, worker));
  return out;
}

/** The base class names of each class, as `nav_inheritance` reports the project's own classes. */
export async function inheritanceBases(): Promise<Map<string, string[]>> {
  try {
    const graph = await call(invoke<{ name: string; bases: string[] }[]>("nav_inheritance"));
    const bases = new Map<string, string[]>();
    for (const c of graph) bases.set(c.name, [...(bases.get(c.name) ?? []), ...c.bases]);
    return bases;
  } catch {
    return new Map();
  }
}

/** A candidate's ancestors by name, transitively, as the reference's `ancestors` walks its graph. */
export function ancestors(name: string, bases: ReadonlyMap<string, readonly string[]>): string[] {
  const seen = new Set<string>();
  const todo = [...(bases.get(name) ?? [])];
  while (todo.length) {
    const next = todo.pop()!;
    if (seen.has(next)) continue;
    seen.add(next);
    todo.push(...(bases.get(next) ?? []));
  }
  return [...seen];
}

export type SmartOptions = {
  /** The document the candidates belong to, for the resolve calls. */
  doc: number;
  /** The identifier typed so far: only items it matches are resolved. */
  typed: string;
  /** Completing after `x.`: attributes are resolved whether or not the file mentions them. */
  member: boolean;
  /** Names the document mentions (`mentionedNames`). */
  mentioned: ReadonlySet<string>;
  /** Base class names of a class name, from the project's classes. */
  bases: ReadonlyMap<string, readonly string[]>;
};

/** The items whose type fits, each labelled with its type, and the maybe-fitting ones after them. */
export type SmartResult = { items: RawCompletionItem[]; lower: ReadonlySet<RawCompletionItem> };

/**
 * The items of `items` whose type fits `expected`, in their order, as the
 * reference's `smartItems` filters them: a class fits by its name (or a
 * base's) and literals by their value (`True` / `False` for `bool`, `None` for
 * an optional type); the others are resolved for their type. Outside a member
 * access, only names the document's text mentions are resolved. An expected
 * `Any` or `object` keeps every item.
 */
export async function smartItems(
  items: readonly RawCompletionItem[],
  expected: string,
  opts: SmartOptions,
): Promise<SmartResult> {
  const want = typeParts(expected);
  if (want.includes("Any") || want.includes("object")) return { items: [...items], lower: new Set() };
  const literal = (item: RawCompletionItem) =>
    ((item.label === "True" || item.label === "False") &&
      ["bool", "int", "float", "complex"].some((t) => want.includes(t))) ||
    (item.label === "None" && want.includes("None"));
  const fit = (type: string): "yes" | "maybe" | "no" => {
    const parts = typeParts(type);
    if (!parts.length) return "no";
    let maybe = false;
    for (const part of parts) {
      if (want.includes(part)) continue;
      const name = part.replace(/\[[\s\S]*$/, "");
      if (PROMOTED[part]?.some((p) => want.includes(p))) continue;
      if (ancestors(name, opts.bases).some((a) => want.includes(a))) continue;
      const unknownArgs =
        part !== name && /\b(?:Unknown|Any)\b/.test(part) && want.some((e) => e.startsWith(`${name}[`) || e === name);
      if (part === "Any" || unknownArgs) {
        maybe = true;
        continue;
      }
      return "no";
    }
    return maybe ? "maybe" : "yes";
  };
  // The reference caps the resolves; a file mentioning more matching names misses the rest.
  const candidates = items
    .filter(
      (i) =>
        i.kind !== null &&
        TYPED_KINDS.has(i.kind) &&
        matches(i.label, opts.typed) &&
        (opts.member || opts.mentioned.has(i.label)),
    )
    .slice(0, MAX_RESOLVED);
  const resolved = await resolveFew(opts.doc, candidates);
  // The matched type fills the item's right-aligned label, which basedpyright's items leave empty.
  const fits = new Map<RawCompletionItem, { type: string; fit: "yes" | "maybe" }>();
  candidates.forEach((item, i) => {
    const done = resolved[i];
    const type = done ? itemType(done.label, done.detail, done.documentation?.value ?? null) : null;
    if (type !== null) {
      const verdict = fit(type);
      if (verdict !== "no") fits.set(item, { type, fit: verdict });
    }
  });
  const lower = new Set<RawCompletionItem>();
  const out = items.flatMap((item) => {
    const found =
      item.kind === "class" && fit(item.label) === "yes" ? { type: item.label, fit: "yes" as const } : fits.get(item);
    if (found) {
      const typed = { ...item, labelDescription: item.labelDescription ?? found.type.replace(/\s+/g, " ") };
      if (found.fit === "maybe") lower.add(typed);
      return [typed];
    }
    return literal(item) ? [item] : [];
  });
  return { items: out, lower };
}

/**
 * The whole Smart Type lookup, as the reference's smart completion source runs
 * it: the expected type at the caret (an annotated assignment before it, else
 * the active parameter's annotation from the signature help), the raw
 * completion list (each item's `data` and `server` are what the resolve needs,
 * and the mapped editor items drop them), each candidate resolved for its
 * type, the fitting ones kept. The editor's own items are what comes back.
 */
export async function smartCompletions(
  doc: number,
  path: string,
  text: string,
  pos: { line: number; col: number },
  request: number,
  typed: string,
  member: boolean,
): Promise<EditorCompletionItem[]> {
  const say = (info: string) =>
    void import("../platform/notifications").then(({ notify }) => notify({ kind: "info", text: info }));
  const expected = await smartExpectedType(doc, text, pos, request);
  if (!expected) {
    say("No expected type at the caret");
    return [];
  }
  let items: RawCompletionItem[];
  try {
    items = await call(invoke<RawCompletionItem[]>("lsp_snapshot_completion", { path, text, pos, request }));
  } catch {
    return [];
  }
  const result = await smartItems(items, expected, {
    doc,
    typed,
    member,
    mentioned: mentionedNames(text),
    bases: await inheritanceBases(),
  });
  if (!result.items.length) say(`No suggestions of type ${expected}`);
  // The raw items carry the fields the resolve needs (`data`, `server`), which
  // the editor's shape drops; the mapping here reuses `toEditorCompletionItem`
  // over the narrowed kind, the same shape it maps for the plain list.
  return result.items.map((item) =>
    toEditorCompletionItem({
      label: item.label,
      labelDetail: item.labelDetail,
      labelDescription: item.labelDescription,
      detail: item.detail,
      kind: editorKind(item.kind),
      documentation: item.documentation,
      sortText: item.sortText,
      filterText: item.filterText,
      insertText: item.insertText,
      replaceRange: item.replaceRange,
    }),
  );
}

/**
 * The type expected at the caret, as the reference's `expectedType` reads it:
 * an annotated assignment on the line before the caret, else the active
 * parameter's annotation from the call's signature help. A `return` expects
 * nothing this text read can name: the function's own annotation sits on
 * another line, and no syntax tree is held here.
 */
export async function smartExpectedType(
  doc: number,
  text: string,
  pos: { line: number; col: number },
  request: number,
): Promise<string | null> {
  const line = text.split("\n")[pos.line] ?? "";
  const fromText = expectedFromText(line, pos.col);
  if (fromText) return fromText;
  try {
    const help = await call(
      invoke<{
        signatures: { label: string; parameters: [number, number][] }[];
        activeSignature: number;
        activeParameter: number;
      } | null>("lsp_signature_help", { request, doc, pos }),
    );
    const sig = help?.signatures[help.activeSignature] ?? help?.signatures[0];
    const span = sig && help ? sig.parameters[help.activeParameter] : undefined;
    return sig && span ? expectedFromSignature(sig.label, span[0], span[1]) : null;
  } catch {
    return null;
  }
}
