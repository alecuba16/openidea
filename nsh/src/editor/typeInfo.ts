/**
 * Expression Type Info: the type of the symbol at the caret, taken from the
 * language server's hover code block, ported from the reference's
 * `editor/lsp/typeInfo.ts` (the pure part; the popup is the hover one nsh has,
 * and a plaintext hover takes its first line as the reference does).
 */

export interface TypeInfo {
  /** The type, or the whole signature when no type can be split off. */
  text: string;
  /** Fence language of the hover's code block, if any. */
  language: string | null;
}

const FENCE = /```([\w+#-]*)[^\n]*\n([\s\S]*?)```/g;
/** A lone module / package path (rust-analyzer's first hover block). */
const PATH_ONLY = /^[\w$]+(?:(?:::|\.)[\w$]+)*$/;
const MODIFIERS =
  "(?:let|const|var|val|mut|static|readonly|export|declare|public|private|protected|internal|final|ref)";
/** `(local var) x: T`, `let mut x: T`, `(property) a.b?: T`, `x: T`. */
const COLON_TYPED = new RegExp(`^(?:\\([\\w ]+\\)\\s*)?(?:${MODIFIERS}\\s+)*[\\w$.]+\\??\\s*:\\s*([\\s\\S]+)$`);
/** Go: `var x int`, `field x string`, `const x untyped int`. */
const GO_TYPED = /^(?:var|field|const)\s+[\w$]+\s+([\s\S]+?)(?:\s*=.*)?$/;

/** Signature → type for variables / properties / parameters; other signatures as they are. */
export function typeFromSignature(signature: string): string {
  const sig = signature.replace(/\s+/g, " ").trim();
  const colon = COLON_TYPED.exec(sig);
  if (colon) return colon[1]!.replace(/\s=(?!>)\s[\s\S]*$/, "").trim();
  const go = GO_TYPED.exec(sig);
  if (go) return go[1]!.trim();
  return sig;
}

/** Extracts the type shown by Expression Type Info from the hover's markup, or null. */
export function extractTypeInfo(markup: { kind: string; value: string } | null | undefined): TypeInfo | null {
  if (!markup || !markup.value.trim()) return null;
  if (markup.kind !== "markdown") {
    const first = markup.value.split(/\r?\n/).find((l) => l.trim());
    return first ? { text: typeFromSignature(first), language: null } : null;
  }
  const blocks = [...markup.value.matchAll(FENCE)]
    .map((b) => ({ language: b[1] || null, code: b[2]!.trim() }))
    .filter((b) => b.code);
  const block = blocks.find((b) => !PATH_ONLY.test(b.code)) ?? blocks[0];
  if (block) return { text: typeFromSignature(block.code), language: block.language };
  const inline = /`([^`]+)`/.exec(markup.value);
  return inline ? { text: typeFromSignature(inline[1]!), language: null } : null;
}
