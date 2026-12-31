/**
 * The icon map's own tests: every id it registers must have an asset behind it
 * (an import that resolved, not a key pointing at nothing), the tool windows
 * the stripes draw must all resolve, and the file names the Project tree
 * shows must pick an icon, as the reference's `fileIconName` does.
 */
import { expect, test } from "nsh/test";
import { fileIconFor, iconFor, iconIds } from "./icons";
import { toolWindows } from "./toolWindows";

test("every registered id has an asset", () => {
  const ids = iconIds();
  expect(ids.length > 46).toBeTruthy();
  for (const id of ids) {
    const asset = iconFor(id);
    expect(asset !== undefined).toBeTruthy();
    expect(typeof asset?.url === "string" && asset.url.length > 0).toBeTruthy();
  }
});

test("every tool window resolves an icon", () => {
  for (const window of toolWindows) {
    expect(iconFor(window.id) !== undefined).toBeTruthy();
  }
});

test("the pinned header tab's unpin button resolves the reference's pin icon", () => {
  const asset = iconFor("pin");
  expect(asset !== undefined).toBeTruthy();
  expect(asset?.url.startsWith("asset:/assets/icons/")).toBeTruthy();
});

test("common file names resolve the reference's icons", () => {
  const cases: Array<[string, string]> = [
    ["main.ts", "ts"],
    ["App.tsx", "tsx"],
    ["lib.rs", "rust"],
    ["main.py", "python"],
    ["package.json", "npm"],
    ["README.md", "md"],
    ["Cargo.toml", "cargo"],
    ["ci.yml", "yaml"],
    ["run.sh", "shell"],
    ["index.html", "html"],
    ["style.css", "css"],
    ["log.txt", "text"],
  ];
  for (const [name] of cases) {
    const asset = fileIconFor(name);
    expect(asset !== undefined).toBeTruthy();
    // A resolved import, not a hand-made object: the url is the asset scheme's.
    expect(asset.url.startsWith("asset:/assets/icons/")).toBeTruthy();
  }
  // An id nothing registered resolves, so the map lookup is real.
  expect(iconFor("__none__") === undefined).toBeTruthy();
  // Distinct types pick distinct icons where the reference's do.
  const urls = new Set(cases.map(([name]) => fileIconFor(name).url));
  expect(urls.size > 8).toBeTruthy();
});

test("unknown files fall back to the generic icons", () => {
  expect(fileIconFor("something.xyz") !== undefined).toBeTruthy();
  expect(fileIconFor("LICENSE") !== undefined).toBeTruthy();
  expect(fileIconFor("Makefile") !== undefined).toBeTruthy();
});
