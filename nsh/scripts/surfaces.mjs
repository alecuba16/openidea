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
import { readFileSync, writeFileSync, readdirSync, unlinkSync, mkdirSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const statePath = process.env.NSH_SURFACES_STATE ?? join(root, "docs/nsh-surfaces.json");
const outPath = process.env.NSH_SURFACES_OUT ?? join(root, "docs/nsh-surfaces.md");
/** Whose rows a worker has taken, so two workers never measure the same one. */
const claimsPath = process.env.NSH_SURFACES_CLAIMS ?? join(root, "docs/nsh-surfaces-claims.json");
/** One fragment per worker: the rows it settled, folded in by `--merge`. */
const fragments = process.env.NSH_SURFACES_FRAGMENTS ?? join(root, "docs/nsh-surfaces-fragments");

/** The cell state vocabulary, and what each one claims (see the guide). */
const STATES = new Set(["verified", "partial", "divergent", "source", "not-run"]);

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
  {
    key: "ui",
    title: "UI compare",
    hint: "the reference-vs-nsh comparison: verified, partial, divergent, source or not run",
  },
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
      const stateOk = ok && STATES.has(v.state);
      if (!ok || !noteOk || !stateOk) bad.push(`${e.kind}:${e.id}.${a.key}`);
    }
  }
  if (bad.length) {
    console.error(`docs/nsh-surfaces.json has ${bad.length} malformed axis cell(s):`);
    for (const b of bad) console.error(`  ${b}`);
    process.exit(1);
  }
  console.log(`nsh-surfaces: ${entries.length} surfaces listed, tree scan clean`);
}

/**
 * A surface's state for one axis, or the sentinel that says it is not recorded yet.
 * Runs of whitespace collapse to one space: oxfmt rewrites a Markdown cell that holds
 * a double space, so a note copied verbatim from a screen would leave the generated
 * view failing `format:check` after every render.
 */
const cell = (entry, axis) => {
  const v = entry[axis];
  if (v === undefined || v === null || v === "") return "not recorded";
  const text = typeof v === "string" ? v : `${v.state}: ${v.note ?? ""}`;
  return text.replace(/\s+/g, " ").trim();
};

/**
 * A cell's text as a Markdown table cell can carry it. A pipe would add a column,
 * and oxfmt rewrites a `__dunder__` run as bold where CommonMark leaves an
 * intraword one alone, so a `__tests__` path would come back as `**tests**` and
 * break `format:check` on the next render. Both are escaped outside inline code
 * spans, which is where the formatter leaves the characters alone.
 */
const escapeCell = (text) =>
  text
    .split(/(`[^`]*`)/)
    .map((part) =>
      part.startsWith("`") ? part : part.replace(/\|/g, "\\|").replace(/_{2,}/g, (run) => "\\_".repeat(run.length)),
    )
    .join("");

/**
 * The rows still waiting for a judgement, most-settled first so the near-done
 * ones get closed before the untouched ones. Shares `openRows` with `--claim`,
 * so what this prints and what a worker is handed cannot disagree.
 */
function next() {
  const open = openRows();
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

/**
 * The rows a worker has taken. The ledger is a flat list of `{ row, who,
 * at }`, so two workers can see who holds what before they measure.
 */
function readClaims() {
  try {
    return JSON.parse(readFileSync(claimsPath, "utf8")).claims;
  } catch {
    return [];
  }
}

function writeClaims(claims) {
  writeFileSync(claimsPath, `${JSON.stringify({ claims }, null, 2)}\n`);
}

/** The axes of one row that are not settled yet. */
const missingAxes = (e) => AXES.filter((a) => (e[a.key] && e[a.key].state) !== "verified").map((a) => a.key);

/** The rows that still have an axis to settle, most-settled first. */
function openRows() {
  return entries
    .map((e) => ({ e, missing: missingAxes(e) }))
    .filter((x) => x.missing.length)
    .sort(
      (a, b) => a.missing.length - b.missing.length || a.e.kind.localeCompare(b.e.kind) || a.e.id.localeCompare(b.e.id),
    );
}

/**
 * Checks one fragment file the way `--merge` will, without writing anything, so
 * a worker can be sure its file will fold before it hands it over.
 */
function validate(name) {
  if (!name) {
    console.error("usage: surfaces.mjs --validate <fragment.json>");
    process.exit(2);
  }
  const byRow = new Map(entries.map((e) => [`${e.kind}:${e.id}`, e]));
  const cells = applyFragment(name, JSON.parse(readFileSync(name, "utf8")), byRow, false, new Set());
  console.log(`${name}: ${cells} axis cell(s), would fold cleanly`);
}

/**
 * Takes rows for `who`. With no row ids it takes the next `n` free ones, so two
 * workers started at once never overlap; with row ids it takes exactly those,
 * which is how a coordinator partitions the file by niche. A row another worker
 * already holds is refused, never stolen. The ledger is what makes it safe.
 */
function claim(who, n, explicit) {
  if (!who) {
    console.error("usage: surfaces.mjs --claim <who> [n | kind:id ...]");
    process.exit(2);
  }
  const claims = readClaims().filter((c) => c.who !== who);
  const byRow = new Map(entries.map((e) => [`${e.kind}:${e.id}`, e]));
  const mine = [];
  const add = (row, missing) => {
    claims.push({ row, who, at: new Date().toISOString() });
    mine.push({ row, missing });
  };

  if (explicit.length) {
    for (const row of explicit) {
      const e = byRow.get(row);
      if (!e) {
        console.error(`no such row: ${row}`);
        process.exit(1);
      }
      const held = claims.find((c) => c.row === row);
      if (held) {
        console.error(`${row} is already held by ${held.who}`);
        process.exit(1);
      }
      add(row, missingAxes(e));
    }
  } else {
    const free = openRows().filter((x) => !claims.some((c) => c.row === `${x.e.kind}:${x.e.id}`));
    for (const x of free.slice(0, Math.max(1, n))) add(`${x.e.kind}:${x.e.id}`, x.missing);
  }
  writeClaims(claims);
  if (!mine.length) {
    console.log("nothing free to claim");
    return;
  }
  for (const m of mine) console.log(`${m.row}\tmissing ${m.missing.join(", ")}`);
  console.log(`claimed ${mine.length} row(s) for ${who}; write them to ${fragments}/${who}.json`);
}

/** Prints the ledger, so a worker can see who holds what. */
function claims() {
  const list = readClaims();
  if (!list.length) {
    console.log("no claims");
    return;
  }
  for (const c of list) console.log(`${c.row}\t${c.who}\t${c.at}`);

  // The ledger is the whole point of the swarm workflow: two workers holding
  // one row is a bug in the claiming, so it is reported here, not tanked.
  const seen = new Map();
  for (const c of list) {
    if (seen.has(c.row)) console.error(`row held twice: ${c.row} (${seen.get(c.row)}, ${c.who})`);
    seen.set(c.row, c.who);
  }
}

/**
 * Applies one fragment's parts to the state. With `write` false nothing is
 * touched, which is how `--validate` checks a worker's file before the fold.
 * Either way an unknown row, an unknown axis or a malformed cell throws, so a
 * fragment can never half-apply.
 */
function applyFragment(name, parts, byRow, write, taken) {
  if (!Array.isArray(parts)) {
    console.error(`${name}: a fragment is an array of { row, axes }`);
    process.exit(1);
  }
  let cells = 0;
  for (const part of parts) {
    const e = byRow.get(part.row);
    if (!e) {
      console.error(`${name}: unknown row ${part.row}`);
      process.exit(1);
    }
    const axes = Object.entries(part.axes ?? {});
    if (!axes.length) {
      console.error(`${name}: ${part.row} records no axis`);
      process.exit(1);
    }
    for (const [axis, value] of axes) {
      if (!AXES.some((a) => a.key === axis)) {
        console.error(`${name}: ${part.row} has unknown axis ${axis}`);
        process.exit(1);
      }
      const okString = typeof value === "string";
      const okCell =
        value &&
        typeof value === "object" &&
        typeof value.state === "string" &&
        (value.note === undefined || typeof value.note === "string");
      if (!okString && !okCell) {
        console.error(`${name}: ${part.row}.${axis} is not a string or { state, note }`);
        process.exit(1);
      }
      // Only a `{ state, note }` cell names a state; a plain string cell is prose and
      // is what the hand-written `function` cells already are.
      if (okCell && !STATES.has(value.state)) {
        console.error(`${name}: ${part.row}.${axis} has unknown state ${value.state}`);
        process.exit(1);
      }
      if (write) e[axis] = value;
      cells++;
    }
    if (write) taken.add(part.row);
  }
  return cells;
}

/**
 * Folds every fragment into the state and drops the claims it settles. A
 * fragment is an array of `{ row, axes }`, where `axes` is any subset of the
 * five axis keys; every axis it names is written, and the claim for that row
 * is released. The fold fails rather than guessing: a row that is not in the
 * state, or an axis whose value is not a string or `{ state, note }`, stops it.
 */
function merge() {
  const names = existsSync(fragments) ? readdirSync(fragments).filter((f) => f.endsWith(".json")) : [];
  if (!names.length) {
    console.log("no fragments to merge");
    return;
  }
  const byRow = new Map(entries.map((e) => [`${e.kind}:${e.id}`, e]));
  const taken = new Set();
  let written = 0;
  for (const name of names) {
    const parts = JSON.parse(readFileSync(join(fragments, name), "utf8"));
    written += applyFragment(name, parts, byRow, true, taken);
  }
  writeFileSync(statePath, `${JSON.stringify({ surfaces: entries }, null, 2)}\n`);
  writeClaims(readClaims().filter((c) => !taken.has(c.row)));
  for (const name of names) unlinkSync(join(fragments, name));
  render();
  console.log(`merged ${names.length} fragment(s), ${written} axis cell(s), released ${taken.size} claim(s)`);
}

function render() {
  const byKind = new Map();
  for (const e of entries) {
    if (!byKind.has(e.kind)) byKind.set(e.kind, []);
    byKind.get(e.kind).push(e);
  }

  // Rows with no `ui` cell yet are counted too: a summary that sums to fewer than
  // `entries.length` invites reading the parity numbers as the whole file.
  const counts = entries.reduce((acc, e) => {
    const s = (e.ui && e.ui.state) || "not-recorded";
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
      // Every state the vocabulary has, in the guide's order, so a state a lane uses
      // cannot fall out of the summary and make the counts lie.
      [...STATES, "not-recorded"].filter((s) => counts[s]).map((s) => [s, String(counts[s])]),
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
          .map((e) => [`\`${e.id}\``, ...AXES.map((a) => escapeCell(cell(e, a.key)))]),
      ),
    );
    lines.push("");
  }
  writeFileSync(outPath, lines.join("\n"));
  console.log(`wrote docs/nsh-surfaces.md from ${entries.length} surfaces`);
}

if (process.argv.includes("--check")) check();
else if (process.argv.includes("--next")) next();
else if (process.argv.includes("--claim")) {
  const at = process.argv.indexOf("--claim");
  const who = process.argv[at + 1];
  const rest = process.argv.slice(at + 2).filter((a) => !a.startsWith("--"));
  const rows = rest.filter((a) => a.includes(":"));
  const n = Number(rest.find((a) => /^\d+$/.test(a))) || 3;
  mkdirSync(fragments, { recursive: true });
  claim(who, n, rows);
} else if (process.argv.includes("--claims")) claims();
else if (process.argv.includes("--merge")) merge();
else if (process.argv.includes("--validate")) validate(process.argv[process.argv.indexOf("--validate") + 1]);
else render();
