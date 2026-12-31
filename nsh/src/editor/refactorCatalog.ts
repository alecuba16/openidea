/**
 * IDEA's refactorings and how language-server code actions map onto them, ported
 * from the reference's `editor/refactor/catalog.ts`: `refactor.extract.*` →
 * Extract Method / Introduce Variable…, `refactor.inline*` → Inline,
 * `refactor.move*` → Move, signature rewrites → Change Signature.
 *
 * Pure classification, so the action layer asks the server once per kind and
 * picks the action this module names. The reference's client-side refactorings
 * (rename, Safe Delete, Pull Members Up / Push Members Down) are not here: they
 * need the reference's dialogs and its Java extension.
 */

export type RefactoringId =
  | "extractMethod"
  | "extractVariable"
  | "extractConstant"
  | "extractField"
  | "extractParameter"
  | "inline"
  | "move"
  | "changeSignature";

export interface Refactoring {
  id: RefactoringId;
  /** Action id (keymaps, menu). */
  action: string;
  label: string;
  /** LSP kind to ask the server for, or null when the kind is generic (`refactor`). */
  kind: string | null;
  /** IDEA's reason when nothing applies at the caret / selection. */
  reason: (selection: boolean) => string;
}

export const REFACTORINGS: readonly Refactoring[] = [
  {
    id: "changeSignature",
    action: "refactor.changeSignature",
    label: "Change Signature…",
    kind: "refactor.rewrite",
    reason: () => "Caret should be positioned at the name of the function or method to be refactored",
  },
  {
    id: "extractVariable",
    action: "refactor.extractVariable",
    label: "Introduce Variable…",
    kind: "refactor.extract",
    reason: (sel) => (sel ? "Selected block should represent an expression" : "Caret should be inside an expression"),
  },
  {
    id: "extractConstant",
    action: "refactor.extractConstant",
    label: "Introduce Constant…",
    kind: "refactor.extract",
    reason: (sel) => (sel ? "Selected block should represent an expression" : "Caret should be inside an expression"),
  },
  {
    id: "extractField",
    action: "refactor.extractField",
    label: "Introduce Field…",
    kind: "refactor.extract",
    reason: (sel) =>
      sel ? "Selected block should represent an expression" : "Caret should be inside an expression in a class",
  },
  {
    id: "extractParameter",
    action: "refactor.extractParameter",
    label: "Introduce Parameter…",
    kind: "refactor.extract",
    reason: (sel) =>
      sel ? "Selected block should represent an expression" : "Caret should be inside an expression in a function",
  },
  {
    id: "extractMethod",
    action: "refactor.extractMethod",
    label: "Extract Method…",
    kind: "refactor.extract",
    reason: (sel) =>
      sel ? "Selected block should represent a set of statements or an expression" : "Select the code to extract",
  },
  {
    id: "inline",
    action: "refactor.inline",
    label: "Inline…",
    kind: "refactor.inline",
    reason: () => "Caret should be positioned at the name of the element to be refactored",
  },
  {
    id: "move",
    action: "refactor.move",
    label: "Move…",
    kind: "refactor.move",
    reason: () => "Caret should be positioned at the name of the element to be refactored",
  },
];

export function refactoring(id: RefactoringId): Refactoring | undefined {
  return REFACTORINGS.find((r) => r.id === id);
}

/** IDEA's hint text for a refactoring that cannot run. */
export function cannotPerform(reason: string): string {
  return `Cannot perform refactoring. ${reason.replace(/\.$/, "")}`;
}

const kindIs = (kind: string, prefix: string) => kind === prefix || kind.startsWith(`${prefix}.`);

/** java-analyzer can return all five with the same kind and localized titles; its actions carry a stable id. */
const JAVA_EXTRACT_IDS = new Map<string, RefactoringId>([
  ["extract_variable", "extractVariable"],
  ["extract_constant", "extractConstant"],
  ["extract_field", "extractField"],
  ["extract_method", "extractMethod"],
  ["introduce_parameter", "extractParameter"],
]);

/**
 * The IDEA refactoring a server code action implements, or null (e.g. "Convert
 * to arrow function"). Some servers (typescript-language-server) report every
 * refactoring as plain `refactor`, so titles decide when the kind is generic.
 */
export function classifyAction(action: { kind: string | null; title: string; data?: unknown }): RefactoringId | null {
  const kind = action.kind ?? "";
  const { title, data } = action;
  if (!kindIs(kind, "refactor")) return null;
  if (kind === "refactor.extract" && typeof data === "object" && data && "id" in data && typeof data.id === "string") {
    const id = JAVA_EXTRACT_IDS.get(data.id);
    if (id) return id;
  }
  const generic = kind === "refactor" || kindIs(kind, "refactor.rewrite");
  if (kindIs(kind, "refactor.extract") || (generic && /^(extract|introduce)\b/i.test(title))) {
    const sub = kind.slice("refactor.extract".length);
    const is = (re: RegExp) => re.test(sub) || re.test(title);
    if (
      /^(extract|introduce)( (in)?to)?( an?)? (type\b|typedef|interface|struct|enum|trait|superclass|module)/i.test(
        title,
      )
    )
      return null;
    // rope: a module-level method has no IDEA counterpart; a module-level variable is a constant.
    if (/\bglobal method\b/i.test(title)) return null;
    if (/\bglobal variable\b/i.test(title)) return "extractConstant";
    if (is(/function|method/i)) return "extractMethod";
    if (is(/field|member|property/i)) return "extractField";
    if (is(/parameter|argument/i)) return "extractParameter";
    // TypeScript: "Extract to constant in enclosing scope" is a local (IDEA's Introduce Variable).
    if (/enclosing scope/i.test(title)) return "extractVariable";
    if (is(/constant|static/i)) return "extractConstant";
    if (is(/variable|local|\blet\b/i)) return "extractVariable";
    return null;
  }
  if (kindIs(kind, "refactor.inline") || (generic && /^inline\b/i.test(title))) return "inline";
  if (kindIs(kind, "refactor.move") || (generic && /^move\b/i.test(title))) return "move";
  if (/signature/i.test(kind) || /\bchange signature\b|\breorder (parameters|arguments)\b/i.test(title))
    return "changeSignature";
  return null;
}
