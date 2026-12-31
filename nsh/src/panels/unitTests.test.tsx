/**
 * The Unit Tests panel's .NET discovery, driven through `unitTestsHarness.tsx`:
 * a scripted backend answers `run_configs` (one .NET test project, one cargo
 * test) and the project's `run_dotnet_discover_tests`. The tests watch the
 * discovery asked per project with the config's framework and a request id of
 * its own, the discovered tree drawn under the project, and the panel's
 * cross-kind listing still showing the cargo configuration.
 */
import { expect, open, test } from "nsh/test";

type Call = { cmd: string; args: Record<string, unknown> };

async function app() {
  const a = await open("../../unitTestsHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await a.waitFor("id:unit-tests-harness-ready");
  return a;
}

/** The commands the harness was sent, parsed from the rows it echoes per frame. */
function wire(a: Awaited<ReturnType<typeof app>>): Call[] {
  return a
    .texts()
    .filter((t) => t.startsWith("cmd "))
    .map((t) => {
      // `cmd <name> <args json>`: the name is one word, the args the rest.
      const rest = t.slice("cmd ".length);
      const space = rest.indexOf(" ");
      const cmd = rest.slice(0, space);
      const args = JSON.parse(rest.slice(space + 1)) as Record<string, unknown>;
      return { cmd, args };
    });
}

test("the panel discovers the .NET project's tests once its configurations land", async () => {
  const a = await app();
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "run_dotnet_discover_tests"));
  const discovery = wire(a).filter((c) => c.cmd === "run_dotnet_discover_tests");
  // One call per project, with the config's project and framework and its own request id.
  expect(discovery).toHaveLength(1);
  expect(discovery[0].args.project).toBe("tests/Shop.Tests.csproj");
  expect(discovery[0].args.framework).toBe("net8.0");
  expect(typeof discovery[0].args.request).toBe("number");
  expect(discovery[0].args.refresh).toBe(false);
});

test("the discovered tests draw as namespace › class › test, and a test's cases expand", async () => {
  const a = await app();
  await a.waitFor("text:CartTests");
  expect(a.shows("text:AddsUp")).toBe(true);
  expect(a.shows("text:Takes")).toBe(true);
  // The namespace level is drawn from the class name.
  expect(a.shows("text:Shop.Tests")).toBe(true);
  // A test's cases start folded; expanding it shows them.
  expect(a.shows("text:Takes(1)")).toBe(false);
  await a.press("text:Takes");
  await a.keyboard.press("ArrowRight");
  await a.waitFor("text:Takes(1)");
  expect(a.shows("text:Takes(2)")).toBe(true);
});

test("the cross-kind listing still shows the cargo test configuration", async () => {
  const a = await app();
  await a.waitFor("text:cargo test inventory");
  expect(a.shows("text:dotnet test (Shop.Tests)")).toBe(true);
});

test("a configuration's menu runs, debugs and covers it, as the reference's tree menu", async () => {
  const a = await app();
  await a.waitFor("text:dotnet test (Shop.Tests)");
  await a.rightClick("text:dotnet test (Shop.Tests)");
  // The dotnet configuration has a debugger, so its Debug entry is enabled and
  // sends `debug_start` with the configuration's launch.
  expect(a.shows("text:Run 'dotnet test (Shop.Tests)'")).toBe(true);
  expect(a.shows("text:Debug 'dotnet test (Shop.Tests)'")).toBe(true);
  expect(a.shows("text:Run 'dotnet test (Shop.Tests)' with Coverage")).toBe(true);
  await a.press("text:Debug 'dotnet test (Shop.Tests)'");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "debug_start"));
  const started = wire(a).find((c) => c.cmd === "debug_start");
  expect((started?.args.config as { name?: string } | undefined)?.name).toBe("dotnet test (Shop.Tests)");
});

test("the cargo configuration's Debug entry stays disabled without a debugger", async () => {
  const a = await app();
  await a.waitFor("text:cargo test inventory");
  await a.rightClick("text:cargo test inventory");
  expect(a.shows("text:Debug 'cargo test inventory'")).toBe(true);
  // The entry cannot be chosen without a debugger: the press rejects as disabled
  // and no `debug_start` ever reaches the wire.
  let refused = false;
  await a.press("text:Debug 'cargo test inventory'").catch((e) => {
    refused = true;
    expect(String(e?.code ?? e)).toContain("ERR_NSH_TEST_DISABLED");
  });
  expect(refused).toBe(true);
  expect(wire(a).some((c) => c.cmd === "debug_start")).toBe(false);
});

test("the Coverage entry prepares the configuration for a covered run", async () => {
  const a = await app();
  await a.waitFor("text:cargo test inventory");
  await a.rightClick("text:cargo test inventory");
  await a.press("text:Run 'cargo test inventory' with Coverage");
  await a.waitUntil(() => wire(a).some((c) => c.cmd === "coverage_prepare"));
  const prepared = wire(a).find((c) => c.cmd === "coverage_prepare");
  expect((prepared?.args.config as { id?: string } | undefined)?.id).toBe("cargo:test");
});

test("the results split shows the selected test's message, stack trace and printed output", async () => {
  const a = await app();
  await a.waitFor("text:Double-press a test configuration to run it");
  await a.press("label:Run dotnet test (Shop.Tests)");
  // The harness's run exits at once, so the reports land and the results tree draws.
  await a.waitFor("text:Shop.Tests.CartTests");
  // The output pane prompts before a row is selected.
  expect(a.shows("text:Select a test to see its output")).toBe(true);
  await a.press("text:Takes(1)");
  expect(a.shows("text:expected 3 items, found 2")).toBe(true);
  expect(a.shows("text:at CartTests.Takes(1) in CartTests.cs: line 12")).toBe(true);
  expect(a.shows("text:cart holds 2 items")).toBe(true);
  // A test that printed nothing says so, as the reference's pane does. The
  // results row is the second `AddsUp`: the discovery tree draws the first.
  await a.press("text:AddsUp >> nth=1");
  expect(a.shows("text:No output")).toBe(true);
});
