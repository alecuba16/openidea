// @vitest-environment node
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** One row of the state file, as far as these tests read it. */
type SurfaceRow = { kind: string; id: string; view?: unknown; ui?: unknown };
/** One ledger entry. */
type Claim = { row: string; who: string };

/** Runs the tracker against a scratch copy of the state, never the repo's own. */
function scratch() {
  const dir = mkdtempSync(join(tmpdir(), "nsh-surfaces-"));
  const state = join(dir, "state.json");
  writeFileSync(state, readFileSync(join(repo, "docs/nsh-surfaces.json")));
  mkdirSync(join(dir, "fragments"));
  const env = {
    ...process.env,
    NSH_SURFACES_STATE: state,
    NSH_SURFACES_OUT: join(dir, "view.md"),
    NSH_SURFACES_CLAIMS: join(dir, "claims.json"),
    NSH_SURFACES_FRAGMENTS: join(dir, "fragments"),
  };
  const run = (...args: string[]) =>
    spawnSync("node", ["nsh/scripts/surfaces.mjs", ...args], { cwd: repo, env, encoding: "utf8" });
  return { dir, state, env, run, cleanup: () => rmSync(dir, { recursive: true, force: true }) };
}

describe("the nsh surface tracker", () => {
  // A panel or dialog module that no row lists would leave the tracker silently
  // behind the tree, which is the one thing it exists not to be.
  it("lists every panel and dialog the tree has, and every cell is well shaped", () => {
    const out = execFileSync("node", ["nsh/scripts/surfaces.mjs", "--check"], {
      cwd: repo,
      encoding: "utf8",
    });
    expect(out.trim()).toMatch(/surfaces listed, tree scan clean$/);
  });

  // The rendered view is generated, so a stale one means someone edited the JSON
  // and forgot to render, or edited the Markdown by hand.
  it("renders the view the JSON state describes", () => {
    const before = execFileSync("cat", ["docs/nsh-surfaces.md"], { cwd: repo, encoding: "utf8" });
    execFileSync("node", ["nsh/scripts/surfaces.mjs"], { cwd: repo, encoding: "utf8" });
    const after = execFileSync("cat", ["docs/nsh-surfaces.md"], { cwd: repo, encoding: "utf8" });
    expect(after).toEqual(before);
  });

  // The parity summary is the number people quote. If it does not add up to the rows
  // the file lists, the "how many surfaces are verified" answer is wrong.
  it("sums the UI compare summary to every surface it lists", () => {
    execFileSync("node", ["nsh/scripts/surfaces.mjs"], { cwd: repo, encoding: "utf8" });
    const md = readFileSync(join(repo, "docs/nsh-surfaces.md"), "utf8");
    const listed = Number(md.match(/Surfaces listed: \*\*(\d+)\*\*/)![1]);
    const rows = [...md.match(/\| UI compare state \|[\s\S]*?\n\n/)![0].matchAll(/^\| (\S[^|]*?)\s*\| (\d+)\s*\|$/gm)];
    const summed = rows.reduce((n, r) => n + Number(r[2]), 0);
    expect(rows.length).toBeGreaterThan(0);
    expect(summed).toBe(listed);
  });

  // A `source` cell is a claim a later pass still has to confirm, so it must say where the
  // fact came from. Without that the row reads as measured when nobody ran anything.
  it("names a file in every source cell and leaves no cell without a note", () => {
    const state = JSON.parse(readFileSync(join(repo, "docs/nsh-surfaces.json"), "utf8"));
    const bad = [];
    for (const e of state.surfaces) {
      for (const axis of ["function", "style", "view", "position", "ui"]) {
        const v = e[axis];
        if (v === undefined) continue;
        const where = `${e.kind}:${e.id}.${axis}`;
        if (typeof v === "string") {
          if (!v.trim()) bad.push(`${where} is an empty string`);
          continue;
        }
        if (!(v.note ?? "").trim()) bad.push(`${where} has no note`);
        if (v.state === "source" && !/(?:[\w.-]+\/)+[\w.-]+|[\w-]+\.[a-z]{2,4}\b/.test(v.note ?? "")) {
          bad.push(`${where} is source without a file`);
        }
      }
    }
    expect(bad).toEqual([]);
  });

  // A note copied from a screen can hold a double space, which oxfmt rewrites in a
  // Markdown cell; the renderer must collapse it or every render breaks format:check.
  it("collapses whitespace in a cell so the view stays formatter-stable", () => {
    const s = scratch();
    try {
      const state = JSON.parse(readFileSync(s.state, "utf8"));
      const row = state.surfaces.find((e: SurfaceRow) => e.kind === "panel" && e.id === "notebook");
      row.view = { state: "verified", note: "2880 × 1800  168 KB  100%" };
      writeFileSync(s.state, `${JSON.stringify(state, null, 2)}\n`);
      const out = s.run();
      expect(out.status).toBe(0);
      const view = readFileSync(s.env.NSH_SURFACES_OUT, "utf8");
      expect(view).toContain("2880 × 1800 168 KB 100%");
      expect(view).not.toContain("1800  168");
    } finally {
      s.cleanup();
    }
  });

  // oxfmt rewrites a `__dunder__` run in a table cell as bold, so a path in a note
  // came back with `__tests__` turned into `**tests**`: the render then failed
  // `format:check` and the committed view disagreed with a fresh one.
  it("escapes a dunder path and a pipe so the rendered cell survives the formatter", () => {
    const s = scratch();
    try {
      const state = JSON.parse(readFileSync(s.state, "utf8"));
      const row = state.surfaces.find((e: SurfaceRow) => e.kind === "panel" && e.id === "notebook");
      row.view = { state: "verified", note: "src/features/settings/__tests__/a.test.ts, toggles ab| here" };
      writeFileSync(s.state, `${JSON.stringify(state, null, 2)}\n`);
      const out = s.run();
      expect(out.status).toBe(0);
      const view = readFileSync(s.env.NSH_SURFACES_OUT, "utf8");
      expect(view).toContain("settings/\\_\\_tests\\_\\_/a.test.ts");
      expect(view).not.toContain("**tests**");
      expect(view).toContain("ab\\| here");
      const line = (view.split("\n").find((l) => l.includes("`notebook`")) ?? "").replace(/\\\|/g, "");
      expect(line.split("|").length).toBe(8);
    } finally {
      s.cleanup();
    }
  });

  // Two workers on one file is the failure mode the ledger exists for: claims must not
  // overlap, and a fold must land the measured cells and release what it settled.
  it("gives two workers disjoint rows and folds a fragment into the state", () => {
    const s = scratch();
    try {
      s.run("--claim", "alpha", "2");
      s.run("--claim", "beta", "2");
      const ledger = JSON.parse(readFileSync(s.env.NSH_SURFACES_CLAIMS, "utf8")).claims;
      const rows = ledger.map((c: Claim) => c.row);
      expect(new Set(rows).size).toBe(4);
      expect(ledger.filter((c: Claim) => c.who === "alpha")).toHaveLength(2);
      expect(ledger.filter((c: Claim) => c.who === "beta")).toHaveLength(2);

      const claimed = ledger[0].row;
      writeFileSync(
        join(s.env.NSH_SURFACES_FRAGMENTS, "alpha.json"),
        JSON.stringify([{ row: claimed, axes: { view: { state: "verified", note: "two rows drawn" } } }]),
      );
      const fold = s.run("--merge");
      expect(fold.status).toBe(0);
      expect(fold.stdout).toMatch(/merged 1 fragment\(s\), 1 axis cell\(s\), released 1 claim\(s\)/);

      const state = JSON.parse(readFileSync(s.state, "utf8"));
      const [kind, id] = claimed.split(":");
      const row = state.surfaces.find((e: SurfaceRow) => e.kind === kind && e.id === id);
      expect(row.view).toEqual({ state: "verified", note: "two rows drawn" });

      const left = JSON.parse(readFileSync(s.env.NSH_SURFACES_CLAIMS, "utf8")).claims;
      expect(left.map((c: Claim) => c.row)).not.toContain(claimed);
      expect(left).toHaveLength(3);
    } finally {
      s.cleanup();
    }
  });

  // A coordinator partitions the file by giving each worker its rows by name. A row
  // another worker already holds must be refused, or the partition means nothing.
  it("claims named rows and refuses one another worker holds", () => {
    const s = scratch();
    try {
      const first = s.run("--claim", "alpha", "dialog:cloneDialog", "dialog:contextMenu");
      expect(first.status).toBe(0);
      expect(first.stdout).toContain("dialog:cloneDialog");

      const steal = s.run("--claim", "beta", "dialog:contextMenu");
      expect(steal.status).toBe(1);
      expect(steal.stderr).toMatch(/dialog:contextMenu is already held by alpha/);

      const unknown = s.run("--claim", "beta", "dialog:nope");
      expect(unknown.status).toBe(1);
      expect(unknown.stderr).toMatch(/no such row: dialog:nope/);

      const ledger = JSON.parse(readFileSync(s.env.NSH_SURFACES_CLAIMS, "utf8")).claims;
      expect(ledger.map((c: Claim) => c.row).sort()).toEqual(["dialog:cloneDialog", "dialog:contextMenu"]);
    } finally {
      s.cleanup();
    }
  });

  // A worker checks its own file before handing it over, so the coordinator's fold
  // does not have to be the first thing that reads it. Same rules, nothing written.
  it("validates a fragment the way the fold will, without writing", () => {
    const s = scratch();
    try {
      const fragment = join(s.env.NSH_SURFACES_FRAGMENTS, "probe.json");
      writeFileSync(fragment, JSON.stringify([{ row: "panel:notebook", axes: { view: "source: read it" } }]));
      const ok = s.run("--validate", fragment);
      expect(ok.status).toBe(0);
      expect(ok.stdout).toMatch(/1 axis cell\(s\), would fold cleanly/);

      writeFileSync(
        fragment,
        JSON.stringify([{ row: "panel:notebook", axes: { ui: { state: "looks-fine", note: "" } } }]),
      );
      const bad = s.run("--validate", fragment);
      expect(bad.status).toBe(1);
      expect(bad.stderr).toMatch(/panel:notebook\.ui has unknown state looks-fine/);
    } finally {
      s.cleanup();
    }
  });

  // A fragment that names a row the state does not have, or an axis it does not
  // carry, must stop the fold: a worker's typo cannot be what the tracker says.
  it("refuses a fragment that names an unknown row or a malformed cell", () => {
    const s = scratch();
    try {
      const before = readFileSync(s.state, "utf8");
      writeFileSync(
        join(s.env.NSH_SURFACES_FRAGMENTS, "bad.json"),
        JSON.stringify([{ row: "panel:nope", axes: { view: "x" } }]),
      );
      const unknown = s.run("--merge");
      expect(unknown.status).toBe(1);
      expect(unknown.stderr).toMatch(/unknown row panel:nope/);

      writeFileSync(
        join(s.env.NSH_SURFACES_FRAGMENTS, "bad.json"),
        JSON.stringify([{ row: "panel:git", axes: { view: { state: "verified", note: 42 } } }]),
      );
      const malformed = s.run("--merge");
      expect(malformed.status).toBe(1);
      expect(malformed.stderr).toMatch(/panel:git\.view is not a string or \{ state, note \}/);
      expect(readFileSync(s.state, "utf8")).toBe(before);
    } finally {
      s.cleanup();
    }
  });
});
