#!/usr/bin/env node
/**
 * Generates the nsh theme file from OpenIDEA's design tokens.
 *
 * `src/styles/tokens.css` is the source of truth for colour and metrics, and nsh
 * takes shadcn's `cssVars` theme format, so this maps Islands' variables onto
 * nsh's role names and keeps the rest as the app's own tokens (`bg-island`,
 * `fg-secondary`, `h-titlebar`, ...), usable as `bg-island`, `text-fg-secondary`.
 *
 *   node nsh/scripts/gen-theme.mjs
 *
 * Writes `nsh/openidea-theme.json`, which `nsh/nsh.json` names as its theme.
 * Islands Dark is the bare `:root` (the app's default palette), Islands Light is
 * `:root[data-theme="light"]` laid over it, as the stylesheet applies them.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const css = readFileSync(join(root, "src/styles/tokens.css"), "utf8");

/** Every `{ selectors, vars }` rule of the stylesheet, in source order. */
function rules(text) {
  const out = [];
  let i = 0;
  while (i < text.length) {
    const open = text.indexOf("{", i);
    if (open < 0) break;
    const selectors = text.slice(i, open).split("}").pop().trim();
    let depth = 0;
    let j = open;
    for (; j < text.length; j++) {
      if (text[j] === "{") depth++;
      else if (text[j] === "}" && --depth === 0) break;
    }
    const body = text.slice(open + 1, j);
    const vars = {};
    for (const line of body.split("\n")) {
      const m = /^\s*(--[a-z0-9-]+):\s*(.+?);\s*$/i.exec(line);
      if (m) vars[m[1].slice(2)] = m[2];
    }
    out.push({ selectors: selectors.replace(/\s+/g, " "), vars });
    i = j + 1;
  }
  return out;
}

const all = rules(css);

/** Whether a rule applies to an appearance: its selector list mentions it. */
const mentions = (rule, word) => rule.selectors.includes(word);

/** Islands Dark is the unpainted base (`:root`), Light paints over it. */
const isBase = (rule) => rule.selectors === ":root" || /^:root,$/.test(rule.selectors);

function collect(include) {
  const vars = {};
  for (const rule of all) if (include(rule)) Object.assign(vars, rule.vars);
  return vars;
}

const base = collect(isBase);
const light = collect((r) => isBase(r) || mentions(r, 'data-theme="light"'));
const dark = { ...base };
// High contrast is its own appearance in the reference (dark, stronger borders and
// separators). It reuses the dark tokens where it does not override them.
const darkHc = {
  ...dark,
  ...collect(
    (r) =>
      mentions(r, 'data-theme="dark-hc"') ||
      mentions(r, '[data-contrast="high"]') ||
      mentions(r, 'data-contrast="high"'),
  ),
};

/** Islands name to nsh role, where the meaning is the same. */
const roles = {
  background: "bg-frame",
  foreground: "fg",
  card: "bg-island",
  "card-foreground": "fg",
  popover: "bg-popup",
  "popover-foreground": "fg",
  primary: "accent",
  "primary-foreground": "fg-on-accent",
  secondary: "bg-island",
  "secondary-foreground": "fg",
  muted: "bg-island",
  "muted-foreground": "fg-secondary",
  accent: "accent-soft",
  "accent-foreground": "fg",
  destructive: "palette-red",
  border: "border",
  input: "border",
  ring: "accent",
  sidebar: "bg-frame",
  "sidebar-foreground": "fg-secondary",
  "sidebar-primary": "accent",
  "sidebar-accent": "bg-island",
  "sidebar-border": "border",
};

const isColor = (value) => /^(#|rgb|hsl|oklch|oklab|color-mix|var\()/.test(value);
const isSize = (value) => /^-?\d/.test(value) || /^(calc|min|max|clamp)\(/.test(value);
/** Token families nsh has no use for: shadows, decorations, transitions. */
const skipped = /^(shadow|text-shadow|ring-offset|transition|ease|dur-|blur|spacing)|-effect$/;

/** The tokens nsh can take: colours, numbers and lengths. */
function usable(vars) {
  const out = {};
  for (const [name, value] of Object.entries(vars)) {
    if (skipped.test(name)) continue;
    if (isColor(value) || isSize(value)) out[name] = value;
  }
  return out;
}

function appearance(vars) {
  const tokens = usable(vars);
  const out = {};
  for (const [role, source] of Object.entries(roles)) {
    if (tokens[source]) out[role] = `var(--${source})`;
  }
  return { ...out, ...tokens };
}

const theme = {
  cssVars: {
    theme: {
      radius: light["radius-island"] ?? "8px",
      "font-sans": "Inter Variable, system-ui, sans-serif",
      "font-mono": "JetBrains Mono Variable, ui-monospace, monospace",
    },
    light: appearance(light),
    dark: appearance(dark),
    "dark-hc": appearance(darkHc),
  },
};

const target = join(root, "nsh/openidea-theme.json");
writeFileSync(target, JSON.stringify(theme, null, 2) + "\n");
const count = (o) => Object.keys(o).length;
console.log(
  `wrote ${target}: ${count(theme.cssVars.light)} light tokens, ` + `${count(theme.cssVars.dark)} dark tokens`,
);
