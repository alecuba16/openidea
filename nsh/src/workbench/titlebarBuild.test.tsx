/**
 * The title bar's build hammer (`build.project`), measured over the real
 * widget: the reference's `BuildTitleItem` gate (shown for a configuration
 * whose kind resolves a build target, hidden for scripts), its `Build '<name>'`
 * label, and its disabled rule while a build runs. The harness seeds
 * configurations the way a connected socket would, so no server is needed.
 */
import { expect, open, test } from "nsh/test";

const WIDTH = 1200;
const HEIGHT = 800;

async function app() {
  const a = await open("../../titlebarBuildHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:build-harness-ready");
  return a;
}

test("the hammer follows the reference's gate: a cargo configuration shows it, a script or none hides it", async () => {
  const a = await app();
  // No configuration: hidden, as on the reference's tinyproj.
  expect(a.accessibility("label:Build 'cargo run app'")).toBeNull();
  expect(a.accessibility("label:Build Project")).toBeNull();

  // A cargo configuration builds the project root, so the hammer shows its name.
  await a.press("label:Seed cargo config");
  const hammer = a.accessibility("label:Build 'cargo run app'");
  expect(hammer?.disabled).toBe(false);

  // A script configuration has nothing to compile, as the reference's gate reads it.
  await a.press("label:Seed python config");
  expect(a.accessibility("label:Build 'python main'")).toBeNull();
  expect(a.accessibility("label:Build Project")).toBeNull();

  // Cleared again: hidden.
  await a.press("label:Clear configs");
  expect(a.accessibility("label:Build Project")).toBeNull();
});

test("the hammer disables while its build runs, and re-enables when it finishes", async () => {
  const a = await app();
  await a.press("label:Seed cargo config");
  // The scripted socket holds the answer, so the build stays in flight.
  await a.press("label:Build 'cargo run app'");
  expect(a.accessibility("label:Build 'cargo run app'")?.disabled).toBe(true);
  await a.press("label:Finish build");
  await a.wait(200);
  expect(a.accessibility("label:Build 'cargo run app'")?.disabled).toBe(false);
});
