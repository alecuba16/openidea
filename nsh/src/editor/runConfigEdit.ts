/**
 * Run configurations editor's pure half: command-line parsing and formatting,
 * the name a duplicate takes, and the defaults of a new configuration. Ported
 * from the reference's `platform/commandLine.ts` and
 * `features/run/EditConfigsDialog.tsx`; the dialog is `RunConfigDialog` in the
 * Run window's module.
 */

/** Splits a command line into arguments: whitespace, '…' / "…" quoting, backslash escapes. */
export function parseArgs(input: string): string[] {
  const out: string[] = [];
  let cur = "";
  let has = false;
  let quote: "'" | '"' | null = null;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i]!;
    if (quote) {
      if (ch === quote) quote = null;
      else if (ch === "\\" && quote === '"' && i + 1 < input.length && '"\\$`'.includes(input[i + 1]!))
        cur += input[++i];
      else cur += ch;
    } else if (ch === "'" || ch === '"') {
      quote = ch;
      has = true;
    } else if (ch === "\\" && i + 1 < input.length) {
      cur += input[++i];
      has = true;
    } else if (/\s/.test(ch)) {
      if (has || cur) out.push(cur);
      cur = "";
      has = false;
    } else {
      cur += ch;
    }
  }
  if (has || cur) out.push(cur);
  return out;
}

/** `path` as one word of a command line: quoted when it has whitespace. */
export function quoteArg(arg: string): string {
  return /\s/.test(arg) ? `"${arg}"` : arg;
}

/** The arguments field's text for a configuration's own `args`. */
export function argsText(args: readonly string[]): string {
  return args.map(quoteArg).join(" ");
}

/** The environment field's text: `KEY=value` lines, sorted by the server's map order. */
export function envText(env: Readonly<Record<string, string>>): string {
  return Object.entries(env)
    .map(([key, value]) => `${key}=${value}`)
    .join("\n");
}

/** `KEY=value` lines back to a map; a line without `=` is ignored. */
export function parseEnv(text: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const line of text.split(/\r?\n/)) {
    const at = line.indexOf("=");
    if (at <= 0) continue;
    env[line.slice(0, at).trim()] = line.slice(at + 1);
  }
  return env;
}

/**
 * The name a duplicate takes: `Run app` → `Run app 1` → `Run app 2`, as the
 * reference's copy does. `isTest` copies are named after the test runner.
 */
export function copyName(config: { name: string; isTest: boolean }, taken: (name: string) => boolean): string {
  const base = config.isTest ? `${config.name} (copy)` : `${config.name} Copy`;
  if (!taken(base)) return base;
  for (let n = 2; ; n++) {
    const candidate = config.isTest ? `${config.name} (copy ${n})` : `${config.name} Copy ${n}`;
    if (!taken(candidate)) return candidate;
  }
}

/** A new user configuration of `kind` with the name it takes in the current list. */
export function newConfig(
  kind: string,
  name: string,
  ids: readonly string[],
): {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: Record<string, string>;
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
} {
  const base = `user:${kind}:${name.replace(/\s+/g, "-").toLowerCase()}`;
  let id = base;
  for (let n = 2; ids.includes(id); n++) id = `${base}-${n}`;
  return {
    id,
    name,
    kind,
    command: "",
    args: [],
    cwd: null,
    env: {},
    detected: false,
    isTest: false,
    debugAdapter: null,
  };
}

/** What a save sends: the user configurations in the draft, and the detected ones
 *  that were in the loaded list and are gone from it. */
export function savePayload<C extends { id: string; detected: boolean }>(
  draft: readonly C[],
  loaded: readonly C[],
): { configs: C[]; removedDetectedIds: string[] } {
  return {
    configs: draft.filter((c) => !c.detected),
    removedDetectedIds: loaded.filter((c) => c.detected && !draft.some((n) => n.id === c.id)).map((c) => c.id),
  };
}
