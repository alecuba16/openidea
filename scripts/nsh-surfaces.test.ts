// @vitest-environment node
import { execFileSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "..");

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
});
