/**
 * ANSI escape handling for process output (the Run and Python consoles),
 * ported from the reference's `src/ui/ansi.ts` (origin/main de43714b98): one
 * stateful parser per stream turns text with SGR colours into styled spans,
 * keeping a style across chunks and dropping the other escapes. Colours are
 * the `ansi-*` tokens of the theme (`nsh.json`), read through `token()`.
 *
 * The reference runs `anser` for the SGR parameters; this shell has no
 * dependency tree, so the parser here splits the SGR parameters itself (the
 * same colon sub-parameter rules, `38:2::r:g:b`, `38:5:n` and `4:3`):
 * `sgrParams` below is the reference's `sgrParams` (src/ui/ansi.ts:100-118).
 */
import { token } from "nsh";

/* eslint-disable no-control-regex -- escape-sequence parsing matches control characters by design, as the reference's src/ui/ansi.ts:7 */

/** One run of console text, with the style the process asked for. */
export interface SpanStyle {
  /** A CSS colour (`rgb(…)` or a theme token resolved through `token()` by the caller). */
  fg?: string;
  bg?: string;
  bold?: boolean;
  dim?: boolean;
  italic?: boolean;
  underline?: boolean;
  strike?: boolean;
}

export interface Span extends SpanStyle {
  text: string;
}

export function sameStyle(a: SpanStyle, b: SpanStyle) {
  return (
    a.fg === b.fg &&
    a.bg === b.bg &&
    !!a.bold === !!b.bold &&
    !!a.dim === !!b.dim &&
    !!a.italic === !!b.italic &&
    !!a.underline === !!b.underline &&
    !!a.strike === !!b.strike
  );
}

/** Appends `spans` to `into`, merging a span into the previous one of the same style. */
export function appendSpans(into: readonly Span[], spans: readonly Span[]): Span[] {
  const out = into.slice();
  for (const span of spans) {
    const prev = out[out.length - 1];
    if (prev && sameStyle(prev, span)) out[out.length - 1] = { ...prev, text: prev.text + span.text };
    else out.push(span);
  }
  return out;
}

/** Inline style of a span (none for plain text), as the reference's `spanStyle` (src/ui/ansi.ts:65-76). */
export function spanStyle(s: SpanStyle): Record<string, string | undefined> | undefined {
  if (!s.fg && !s.bg && !s.bold && !s.dim && !s.italic && !s.underline && !s.strike) return undefined;
  const deco = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ");
  return {
    color: s.fg,
    background: s.bg,
    fontWeight: s.bold ? "700" : undefined,
    opacity: s.dim ? "0.6" : undefined,
    fontStyle: s.italic ? "italic" : undefined,
    textDecoration: deco || undefined,
  };
}

/** The plain text of spans, for copy and search. */
export const spanText = (spans: readonly Span[]): string => spans.map((s) => s.text).join("");

// The 16 base colours: parameter 30-37 / 90-97 and 40-47 / 100-107, the theme's
// `ansi-*` / `ansi-bright-*` tokens.
const NAMED = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;

/** SGR parameter value of `n`, as the reference's `paletteColor` (src/ui/ansi.ts:28-38). */
function paletteColor(n: number): string | undefined {
  if (n < 16) return token(`ansi${n >= 8 ? "-bright-" : "-"}${NAMED[n % 8]}` as `ansi-${(typeof NAMED)[number]}`);
  if (n >= 232) {
    const v = 8 + (n - 232) * 10;
    return `rgb(${v}, ${v}, ${v})`;
  }
  const i = n - 16;
  const steps = [0, 95, 135, 175, 215, 255];
  return `rgb(${steps[Math.floor(i / 36)]}, ${steps[Math.floor(i / 6) % 6]}, ${steps[i % 6]})`;
}

/**
 * SGR parameters with ITU T.416 colon sub-parameters (`38:2::r:g:b`, `38:5:n`, `4:3`) in the
 * `;` form, as the reference's `sgrParams` (src/ui/ansi.ts:100-118): ones without a style
 * here (underline colour `58:…`) are dropped.
 */
function sgrParams(params: string): string[] {
  return params.split(";").flatMap((param) => {
    if (!param.includes(":")) return [param];
    const [code, ...sub] = param.split(":");
    if (code === "4") return [sub[0] === "0" || sub[0] === "" ? "24" : "4"];
    if (code === "38" || code === "48") {
      // `5:n`, or `2:[colour space id:]r:g:b`.
      const rgb = sub[0] === "2";
      const from = rgb && sub.length > 4 ? 2 : 1;
      const values = sub.slice(from, from + (rgb ? 3 : 1));
      if ((rgb || sub[0] === "5") && values.length === (rgb ? 3 : 1) && !values.includes("")) {
        return [[code, sub[0], ...values].join(";")];
      }
    }
    return [];
  });
}

/** Applies one SGR parameter list to `style`, as anser's state machine. */
function applySgr(style: SpanStyle, params: string): SpanStyle {
  const next: SpanStyle = { ...style };
  const list = sgrParams(params);
  let i = 0;
  for (; i < list.length; i++) {
    const p = list[i]!;
    const n = Number(p === "" ? "0" : p);
    if (Number.isNaN(n)) continue;
    if (n === 0) {
      delete next.fg;
      delete next.bg;
      delete next.bold;
      delete next.dim;
      delete next.italic;
      delete next.underline;
      delete next.strike;
    } else if (n === 1) next.bold = true;
    else if (n === 2) next.dim = true;
    else if (n === 3) next.italic = true;
    else if (n === 4) next.underline = true;
    else if (n === 7) {
      // Inverted: the reference swaps fg/bg (`src/ui/ansi.ts:131-133`).
      const fg = next.bg ?? token("bg-app");
      const bg = next.fg ?? token("fg");
      next.fg = fg;
      next.bg = bg;
    } else if (n === 9) next.strike = true;
    else if (n === 22) {
      delete next.bold;
      delete next.dim;
    } else if (n === 23) delete next.italic;
    else if (n === 24) delete next.underline;
    else if (n === 27) {
      const fg = next.bg ?? token("bg-app");
      const bg = next.fg ?? token("fg");
      next.fg = fg;
      next.bg = bg;
    } else if (n === 29) delete next.strike;
    else if (n >= 30 && n <= 37) next.fg = paletteColor(n - 30);
    else if (n === 38 || n === 48) {
      // Extended colour: `38;5;n` or `38;2;r;g;b`, the following parameter consumed.
      const mode = Number(list[i + 1]);
      if (mode === 5 && list[i + 2] !== undefined) {
        const color = paletteColor(Number(list[i + 2]));
        i += 2;
        if (n === 38) next.fg = color;
        else next.bg = color;
      } else if (mode === 2 && list[i + 4] !== undefined) {
        const color = `rgb(${list[i + 2]}, ${list[i + 3]}, ${list[i + 4]})`;
        i += 4;
        if (n === 38) next.fg = color;
        else next.bg = color;
      }
    } else if (n >= 40 && n <= 47) next.bg = paletteColor(n - 40);
    else if (n >= 90 && n <= 97) next.fg = paletteColor(n - 90 + 8);
    else if (n >= 100 && n <= 107) next.bg = paletteColor(n - 100 + 8);
  }
  return next;
}

// OSC (…BEL or …ST), and escape sequences other than CSI, dropped: the reference's
// `src/ui/ansi.ts:79-81`.
const OSC_RE = /\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g;
const NON_CSI_ESC_RE = /\x1b(?:[()][0-9A-Za-z]|[=>78DEHMNOZc])/g;
// CSI that isn't SGR: erase-line becomes a carriage return, everything else is dropped.
const CSI_RE = /\x1b\[([0-?]*)([ -/]*)([@-~])/g;
// An escape sequence cut off at the end of a chunk, kept for the next one.
const INCOMPLETE_RE = /\x1b(?:\[[0-?]*[ -/]*|\][^\x07\x1b]*\x1b?)?$/;

/**
 * The ANSI state of one output stream: keeps the style in effect and an escape
 * sequence cut off at a chunk's end, as the reference's `AnsiStream`
 * (src/ui/ansi.ts:144-176).
 */
export class AnsiStream {
  private carry = "";
  private carryStyle: SpanStyle = {};

  /** Splits `text` into styled spans, dropping escapes the consoles cannot render. */
  parse(text: string): Span[] {
    let s = this.carry + text;
    this.carry = "";
    const cut = INCOMPLETE_RE.exec(s);
    if (cut && cut[0].length > 0) {
      this.carry = cut[0];
      s = s.slice(0, cut.index);
    }
    // Keep SGR only; `K`/`G` become `\r` (the consoles overwrite lines), others go.
    s = s
      .replace(OSC_RE, "")
      .replace(NON_CSI_ESC_RE, "")
      .replace(CSI_RE, (all, params: string, intermediate: string, final: string) => {
        if (final === "m") {
          // Private parameters or intermediate bytes: not SGR.
          if (/[<=>?]/.test(params) || intermediate) return "";
          if (!params.includes(":")) return all;
          const sgr = sgrParams(params);
          return sgr.length ? `\x1b[${sgr.join(";")}m` : "";
        }
        if (final === "K" && (params === "2" || params === "1")) return "\r";
        if (final === "G" && (params === "" || params === "1" || params === "0")) return "\r";
        return "";
      })
      .replace(/[\x00-\x08\x0b\x0c\x0e-\x1a\x1c-\x1f\x7f]/g, "");
    const out: Span[] = [];
    let style: SpanStyle = this.carryStyle;
    let plain = "";
    for (let i = 0; i < s.length;) {
      if (s.charCodeAt(i) === 27 && s[i + 1] === "[" && s.indexOf("m", i) !== -1) {
        const end = s.indexOf("m", i);
        style = applySgr(style, s.slice(i + 2, end));
        i = end + 1;
        continue;
      }
      const next = s.indexOf("\x1b[", i + 1);
      const stop = next === -1 ? s.length : next;
      plain = s.slice(i, stop);
      i = stop;
      if (plain) out.push({ text: plain, ...style });
      plain = "";
    }
    this.carryStyle = style;
    return out;
  }
}
