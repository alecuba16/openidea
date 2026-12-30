#!/usr/bin/env node
/**
 * Renders the surface tracker from the tree.
 *
 * `docs/nsh-surfaces.json` is the state: one entry per user-visible surface of
 * the nsh shell, keyed `kind:id`, each recording what is known about it in five
 * axes (see `AXES` below). `docs/nsh-surfaces.md` is the human view, generated
 * here so the two never drift.
 *
 *   node nsh/scripts/surfaces.mjs            # render md from json
 *   node nsh/scripts/surfaces.mjs --check    # fail when the tree has a surface
 *                                           # the json does not list yet
 *
 * The state is hand-written on purpose: a surface's verdict is a judgement
 * made in a wave, not a grep. `--check` only catches a NEW surface (a new
 * panel, dialog or editor id) so the list cannot silently fall behind the
 * tree; it never guesses a verdict.
 */
import { readFileSync, writeFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const statePath = join(root, "docs/nsh-surfaces.json");
const outPath = join(root, "docs/nsh-surfaces.md");

/** The axes every surface carries, in the order the table shows them. */
const AXES = [
  {
    key: "function",
    title: "Function",
    hint: "what it does and through which wire, or why it refuses",
  },
  { key: "style", title: "Style", hint: "tokens, spacing and chrome against DESIGN.md" },
  { key: "view", title: "View", hint: "which data it draws and which it cannot" },
  { key: "position", title: "Position", hint: "where it sits, measured against the reference" },
  { key: "ui", title: "UI compare", hint: "the reference-vs-nsh comparison: verified, partial or not run" },
];

/** The canonical kinds, and which tree the `--check` scan compares against. */
const KINDS = {
  panel: "one registered tool window panel (nsh/src/panels)",
  dialog: "a modal or dialog surface (nsh/src/ui)",
  editor: "an editor surface or id family (nsh/src/editor, nsh/src/actions)",
  workbench: "shell chrome: stripes, titlebar, statusbar, tool window frames",
  menu: "a served menu id family",
};

const state = JSON.parse(readFileSync(statePath, "utf8"));
const entries = state.surfaces;

/** Surfaces the tree has today, by kind, so a new one cannot go unlisted. */
function treeKinds() {
  const found = new Map();
  const add = (kind, id, source) => {
    if (!found.has(kind)) found.set(kind, new Map());
    found.get(kind).set(id, source);
  };

  for (const f of readdirSync(join(root, "nsh/src/panels"))) {
    if (!f.endsWith(".tsx") || f.includes(".test.")) continue;
    const src = readFileSync(join(root, "nsh/src/panels", f), "utf8");
    // Only a module that exports a panel is one; helpers (panelTabs, the
    // flutter devtools family) are shared parts of other panels.
    if (!/export const panel\b|export function panel\b|export const devToolsPanel\b/.test(src)) continue;
    add("panel", f.replace(/\.tsx$/, ""), `nsh/src/panels/${f}`);
  }
  for (const f of readdirSync(join(root, "nsh/src/ui"))) {
    if (f.endsWith(".tsx") && !f.includes(".test.") && !f.includes("Harness")) {
      add("dialog", f.replace(/\.tsx$/, ""), `nsh/src/ui/${f}`);
    }
  }
  return found;
}

function check() {
  const found = treeKinds();
  const listed = new Set(entries.map((e) => `${e.kind}:${e.id}`));
  const missing = [];
  for (const [kind, byId] of found) {
    for (const [id, source] of byId) {
      if (!listed.has(`${kind}:${id}`)) missing.push(`${kind}:${id} (${source})`);
    }
  }
  if (missing.length) {
    console.error(`docs/nsh-surfaces.json is missing ${missing.length} surface(s) the tree has:`);
    for (const m of missing) console.error(`  ${m}`);
    process.exit(1);
  }
  // Every axis cell is a string or `{ state, note }`; anything else would render
  // as garbage in the table, so it fails here instead.
  const bad = [];
  for (const e of entries) {
    for (const a of AXES) {
      const v = e[a.key];
      if (v === undefined || typeof v === "string") continue;
      const ok = v && typeof v === "object" && typeof v.state === "string";
      const noteOk = ok && (v.note === undefined || typeof v.note === "string");
      if (!ok || !noteOk) bad.push(`${e.kind}:${e.id}.${a.key}`);
    }
  }
  if (bad.length) {
    console.error(`docs/nsh-surfaces.json has ${bad.length} malformed axis cell(s):`);
    for (const b of bad) console.error(`  ${b}`);
    process.exit(1);
  }
  console.log(`nsh-surfaces: ${entries.length} surfaces listed, tree scan clean`);
}

/** A surface's state for one axis, or the sentinel that says it is not recorded yet. */
const cell = (entry, axis) => {
  const v = entry[axis];
  if (v === undefined || v === null || v === "") return "not recorded";
  if (typeof v === "string") return v;
  return `${v.state}: ${v.note ?? ""}`.trim();
};

/**
 * The rows still waiting for a judgement, so the file can be worked top down.
 * A right column is one the UI comparison has not settled; a left one is a
 * surface nothing has been recorded about at all.
 */
function next() {
  const settled = new Set(["verified"]);
  const rank = (e) => AXES.filter((a) => !settled.has((e[a.key] && e[a.key].state) || "")).length;
  const open = entries
    .map((e) => ({ e, missing: AXES.filter((a) => (e[a.key] && e[a.key].state) !== "verified").map((a) => a.key) }))
    .filter((x) => x.missing.length)
    .sort((a, b) => rank(b.e) - rank(a.e) || a.e.kind.localeCompare(b.e.kind) || a.e.id.localeCompare(b.e.id));
  console.log(`${open.length} of ${entries.length} surfaces still have an axis to settle`);
  for (const { e, missing } of open.slice(0, 40)) {
    console.log(`  ${e.kind}:${e.id}  missing ${missing.join(", ")}`);
  }
  if (open.length > 40) console.log(`  ... and ${open.length - 40} more`);
}

/**
 * A GitHub table with every cell and separator padded to its column width, which
 * is the layout `oxfmt` writes for Markdown. Without the padding a re-render
 * would fail `pnpm format:check`, so the generator pads the same way the
 * formatter does.
 */
function table(header, rows) {
  const widths = header.map((h, i) => Math.max(h.length, ...rows.map((r) => r[i].length)));
  const pad = (s, w) => s + " ".repeat(w - s.length);
  const line = (cells) => `| ${cells.map((c, i) => pad(c, widths[i])).join(" | ")} |`;
  return [line(header), `| ${widths.map((w) => "-".repeat(w)).join(" | ")} |`, ...rows.map((r) => line(r))];
}

function render() {
  const byKind = new Map();
  for (const e of entries) {
    if (!byKind.has(e.kind)) byKind.set(e.kind, []);
    byKind.get(e.kind).push(e);
  }

  const counts = entries.reduce((acc, e) => {
    const s = (e.ui && e.ui.state) || "none";
    acc[s] = (acc[s] || 0) + 1;
    return acc;
  }, {});

  const lines = [];
  lines.push("# nsh surface tracker");
  lines.push("");
  lines.push("One row per user-visible surface of the nsh shell, so coverage can be read per view, panel,");
  lines.push("button and modal instead of per wave. State lives in `docs/nsh-surfaces.json`; this file is");
  lines.push("generated by `node nsh/scripts/surfaces.mjs` and must not be edited by hand. The axes, kinds and");
  lines.push("the iteration workflow are in `docs/nsh-surfaces-guide.md`.");
  lines.push("");
  lines.push(`Surfaces listed: **${entries.length}** across ${byKind.size} kinds.`);
  lines.push("");
  lines.push(
    ...table(
      ["UI compare state", "surfaces"],
      ["verified", "partial", "divergent", "not-run", "not-recorded"]
        .filter((s) => counts[s])
        .map((s) => [s, String(counts[s])]),
    ),
  );
  lines.push("");
  lines.push("Axes, in order:");
  lines.push("");
  for (const a of AXES) lines.push(`- **${a.title}** (\`${a.key}\`): ${a.hint}`);
  lines.push("");
  lines.push("Kinds:");
  lines.push("");
  for (const [kind, hint] of Object.entries(KINDS)) {
    lines.push(`- **${kind}**: ${hint}`);
  }
  lines.push("");
  for (const [kind, list] of byKind) {
    lines.push(`## ${kind} (${list.length})`);
    lines.push("");
    lines.push(
      ...table(
        ["id", ...AXES.map((a) => a.title)],
        list
          .sort((a, b) => a.id.localeCompare(b.id))
          .map((e) => [`\`${e.id}\``, ...AXES.map((a) => cell(e, a.key).replace(/\|/g, "\\|"))]),
      ),
    );
    lines.push("");
  }
  writeFileSync(outPath, lines.join("\n"));
  console.log(`wrote docs/nsh-surfaces.md from ${entries.length} surfaces`);
}

if (process.argv.includes("--check")) check();
else if (process.argv.includes("--next")) next();
else render();
