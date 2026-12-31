#!/usr/bin/env node
/**
 * Seeds `docs/nsh-surfaces.json` from the tree.
 *
 * Only facts a script can know go in: the id, the source file, the tool window
 * title and anchor for a panel, and the header comment's own "ported from" /
 * "not ported" sentences. Everything else (function verdict, style, view,
 * position, the UI comparison) is a judgement recorded by hand in a wave, so a
 * re-seed keeps an existing entry's judged axes and only refreshes the derived
 * ones. Run `node nsh/scripts/surfaces.mjs` afterwards to render the Markdown.
 */
import { readFileSync, writeFileSync, readdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const statePath = join(root, "docs/nsh-surfaces.json");

/** The boot comment of a module, or an empty string when it has none. */
function headerOf(path) {
  if (!existsSync(path)) return "";
  const text = readFileSync(path, "utf8");
  if (!text.trimStart().startsWith("/**")) return "";
  const end = text.indexOf("*/");
  return end === -1 ? "" : text.slice(0, end);
}

/** The tool window catalogue: id, title and anchor per window. */
function catalogue() {
  const src = readFileSync(join(root, "nsh/src/workbench/toolWindows.ts"), "utf8");
  const out = new Map();
  for (const m of src.matchAll(/\{\s*\n?\s*id: "([^"]+)",\s*\n?\s*title: "([^"]+)",\s*\n?\s*anchor: "([^"]+)"/g)) {
    out.set(m[1], { title: m[2], anchor: m[3] });
  }
  return out;
}

/** The ported panel modules, id = file stem, skipping shared helpers. */
function panelFiles() {
  const dir = join(root, "nsh/src/panels");
  return readdirSync(dir)
    .filter((f) => f.endsWith(".tsx") && !f.includes(".test."))
    .map((f) => ({ id: f.replace(/\.tsx$/, ""), path: join(dir, f) }))
    .filter(({ path }) =>
      /export const panel\b|export function panel\b|export const devToolsPanel\b/.test(readFileSync(path, "utf8")),
    );
}

/** The dialog modules under `src/ui`, skipping harnesses. */
function dialogFiles() {
  const dir = join(root, "nsh/src/ui");
  return readdirSync(dir)
    .filter((f) => f.endsWith(".tsx") && !f.includes(".test.") && !f.includes("Harness"))
    .map((f) => ({ id: f.replace(/\.tsx$/, ""), path: join(dir, f) }));
}

/** The first sentence of a header naming the reference source, if it has one. */
function referenceSource(header) {
  const m = header.match(/(?:[Pp]orted from|from the (?:desktop|reference)[^\n]*?)`([^`]+)`/);
  return m ? m[1] : undefined;
}

/** The header's own "Not ported"/"Left out" sentence, trimmed to one line. */
function leftOut(header) {
  const m = header.match(/\* (?:Not ported|Left out)[^\n]*/);
  if (!m) return undefined;
  return m[0].replace(/^\* /, "").trim();
}

const cat = catalogue();
const existing = existsSync(statePath) ? JSON.parse(readFileSync(statePath, "utf8")) : { surfaces: [] };
const prior = new Map(existing.surfaces.map((s) => [`${s.kind}:${s.id}`, s]));

/** Keeps every hand-recorded axis, refreshing the derived ones. */
function merge(entry) {
  const before = prior.get(`${entry.kind}:${entry.id}`) ?? {};
  const out = { ...entry };
  for (const axis of ["function", "style", "view", "position", "ui"]) {
    if (before[axis] !== undefined) out[axis] = before[axis];
  }
  return out;
}

const surfaces = [];

for (const { id, path } of panelFiles()) {
  const head = headerOf(path);
  surfaces.push(
    merge({
      kind: "panel",
      id,
      source: `nsh/src/panels/${id}.tsx`,
      ...(cat.get(id) ? { title: cat.get(id).title, anchor: cat.get(id).anchor } : {}),
      ...(referenceSource(head) ? { reference: referenceSource(head) } : {}),
      ...(leftOut(head) ? { leftOut: leftOut(head) } : {}),
    }),
  );
}

for (const { id, path } of dialogFiles()) {
  const head = headerOf(path);
  surfaces.push(
    merge({
      kind: "dialog",
      id,
      source: `nsh/src/ui/${id}.tsx`,
      ...(referenceSource(head) ? { reference: referenceSource(head) } : {}),
      ...(leftOut(head) ? { leftOut: leftOut(head) } : {}),
    }),
  );
}

// Chrome and the menu/editor families are not file-per-surface; they are
// listed by the ids the shell draws and are refreshed by hand as waves land.
const keep = existing.surfaces.filter((s) => s.kind === "editor" || s.kind === "workbench" || s.kind === "menu");
for (const s of keep) if (!surfaces.some((x) => x.kind === s.kind && x.id === s.id)) surfaces.push(s);

writeFileSync(statePath, `${JSON.stringify({ surfaces }, null, 2)}\n`);
console.log(`seeded docs/nsh-surfaces.json with ${surfaces.length} surfaces`);
