/**
 * The enriched settings pages: what they draw and what they write. The
 * `languageServers` and `tools` groups hold empty maps on a fresh home, so
 * their pages drew nothing; the rows here come from the `lsp_servers`,
 * `languages` and `tools_list` answers, and each row's edit must go through
 * `settings_set` with the dotted key the backend resolves, because a control
 * that cannot persist is a lie.
 *
 * The seven bare-array groups (`externalTools` … `ssh`) draw the reference's
 * own empty-state sentence. A listing that fails falls back to the generic
 * tree: no rows, no crash, the reference's own `No settings on this page`.
 *
 * Runs against `settingsPagesHarness.tsx`: a scripted backend over a fake
 * WebSocket, with Storage choosing whether the listings answer or refuse.
 */
import { expect, open, test } from "nsh/test";
import { emptyArrayNote, isEnrichedPage, serverStatusText, toolKey } from "./settingsPages";

async function app(mode: string) {
  const a = await open("../../settingsPagesHarness.tsx", {
    width: 1000,
    height: 700,
    storage: { "settings-harness-mode": mode },
  });
  await a.waitFor("id:settings-harness-ready");
  await a.press("label:Open Settings");
  await a.waitFor("text:This project");
  return a;
}

test("a server status reads as the reference words it, an unknown one verbatim", () => {
  expect(serverStatusText("ready")).toBe("Ready");
  expect(serverStatusText("misconfigured")).toBe("Misconfigured");
  expect(serverStatusText("hibernating")).toBe("hibernating");
});

test("a tool's settings key is the executable the IDE launches", () => {
  expect(
    toolKey({ name: "RA", displayName: "rust-analyzer", command: "rust-analyzer", languages: [], status: "onPath" }),
  ).toBe("rust-analyzer");
  expect(isEnrichedPage("languageServers")).toBe(true);
  expect(isEnrichedPage("tools")).toBe(true);
  expect(isEnrichedPage("plugins")).toBe(false);
});

test("the seven bare groups say the reference's sentence, and only when empty", () => {
  expect(emptyArrayNote("externalTools", [])).toBe("No external tools. Click + to add one.");
  expect(emptyArrayNote("jsonSchemas", [])).toBe("No schema mappings. Click + to add one.");
  expect(emptyArrayNote("quickLists", [])).toBe("No quick lists. Click + to add one.");
  expect(emptyArrayNote("runTargets", [])).toBe("No run targets. Click + to add one.");
  expect(emptyArrayNote("scopes", [])).toBe("No scopes. Click + to add one.");
  expect(emptyArrayNote("toolchains", [])).toBe(
    "Not saved yet: until a toolchain is edited or added, the tools found on PATH are used.",
  );
  // `ssh` keeps its list nested in an object, so the note reads it out.
  expect(emptyArrayNote("ssh", { configs: [] })).toBe("No SSH configurations. Click + to add one.");
  expect(emptyArrayNote("ssh", { configs: [{ name: "a" }] })).toBeNull();
  expect(emptyArrayNote("externalTools", [{ name: "a" }])).toBeNull();
  expect(emptyArrayNote("appearance", {})).toBeNull();
});

test("the languageServers page draws the server row from the listing", async () => {
  const a = await app("full");
  await a.press("label:languageServers");
  await a.waitFor("text:rust-analyzer");
  // The row: the server's name, its language, its status.
  expect(a.shows("text:rust")).toBe(true);
  expect(a.shows("text:Ready")).toBe(true);
  // The languages a server could serve, from `languages`.
  expect(a.shows("text:rust, python")).toBe(true);
});

test("flipping the enabled checkbox writes the dotted key through settings_set", async () => {
  const a = await app("full");
  await a.press("label:languageServers");
  await a.waitFor("text:rust-analyzer");
  await a.press("label:Enabled rust-analyzer");
  await a.waitUntil(() => a.texts().some((t) => t === "write languageServers.rust-analyzer.enabled false"));
  // The backend resolves `languageServers.<name>.enabled`; the row uses the
  // same lever as the generic leaves.
  expect(a.texts()).toContain("write languageServers.rust-analyzer.enabled false");
});

test("the tools page draws the tool row and a path edit writes tools.<command>.path", async () => {
  const a = await app("full");
  await a.press("label:tools");
  await a.waitFor("text:rust-analyzer");
  expect(a.shows("text:rust-analyzer")).toBe(true);
  await a.type("label:Path for rust-analyzer", "/opt/ra/rust-analyzer");
  await a.submit("label:Path for rust-analyzer");
  await a.waitUntil(() => a.texts().some((t) => t === 'write tools.rust-analyzer.path "/opt/ra/rust-analyzer"'));
  expect(a.texts()).toContain('write tools.rust-analyzer.path "/opt/ra/rust-analyzer"');
});

test("a group with an empty array draws the reference's empty sentence", async () => {
  const a = await app("full");
  await a.press("label:scopes");
  await a.waitFor("text:No scopes. Click + to add one.");
  expect(a.shows("text:No scopes. Click + to add one.")).toBe(true);
});

test("a listing that fails falls back to the generic tree without an error", async () => {
  const a = await app("refuse");
  await a.press("label:languageServers");
  await a.waitFor("text:No settings on this page");
  // No rows were drawn and nothing threw: the failure text belongs to settings,
  // not the dialog's own error line.
  expect(a.shows("text:rust-analyzer")).toBe(false);
  expect(a.shows("text:the listing refused")).toBe(false);
});
