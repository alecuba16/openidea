/**
 * The Offline and Skip Tests toggles as the Gradle and Maven toolbars show
 * them, over `buildToolTogglesHarness.tsx` (no backend, empty trees): the
 * pressed state per tool, the settings each toggle persists under the
 * reference's per-project key, and the args a started run configuration
 * carries once a toggle is on.
 */
import { expect, open, test } from "nsh/test";
import { Storage } from "nsh";
import { buildSettingsKey, type MavenRunOptions } from "./buildToolSettings";

const WIDTH = 1200;
const HEIGHT = 800;

type App = Awaited<ReturnType<typeof open>>;

async function app() {
  const a = await open("../../buildToolTogglesHarness.tsx", { width: WIDTH, height: HEIGHT });
  await a.waitFor("id:build-tool-toggles-ready");
  return a;
}

/** The settings under the reference's key, as the panel persisted them. */
function readSettings(a: App): { maven: MavenRunOptions; gradle: MavenRunOptions } {
  const raw = a.storage()[buildSettingsKey("/fixture")];
  return raw
    ? JSON.parse(raw)
    : { maven: { offline: false, skipTests: false }, gradle: { offline: false, skipTests: false } };
}

test("the gradle toolbar offers both toggles, pressed per press", async () => {
  const a = await app();
  await Storage.removeItem(buildSettingsKey("/fixture"));
  expect(a.accessibility("label:Toggle Offline Mode")?.pressed).toBe("false");
  await a.press("label:Toggle Offline Mode");
  expect(a.accessibility("label:Toggle Offline Mode")?.pressed).toBe("true");
  expect(a.accessibility("label:Toggle 'Skip Tests' Mode")?.pressed).toBe("false");
  await a.press("label:Toggle 'Skip Tests' Mode");
  expect(a.accessibility("label:Toggle 'Skip Tests' Mode")?.pressed).toBe("true");
  // Off again, both at once, as the reference's buttons do.
  await a.press("label:Toggle Offline Mode");
  await a.press("label:Toggle 'Skip Tests' Mode");
  expect(a.accessibility("label:Toggle Offline Mode")?.pressed).toBe("false");
  expect(a.accessibility("label:Toggle 'Skip Tests' Mode")?.pressed).toBe("false");
});

test("the maven toolbar toggles maven's own flags, gradle's untouched", async () => {
  const a = await app();
  await Storage.removeItem(buildSettingsKey("/fixture"));
  await a.press("label:Show Maven");
  await a.waitFor("text:No Maven project");
  await a.press("label:Toggle Offline Mode");
  await a.press("label:Toggle 'Skip Tests' Mode");
  const settings = readSettings(a);
  expect(settings.maven.offline).toBe(true);
  expect(settings.maven.skipTests).toBe(true);
  expect(settings.gradle.offline).toBe(false);
  expect(settings.gradle.skipTests).toBe(false);
});

test("a toggle reaches the run configuration args", async () => {
  const a = await app();
  await Storage.removeItem(buildSettingsKey("/fixture"));
  expect(a.texts()).toContain("build");
  await a.press("label:Toggle Offline Mode");
  await a.press("label:Toggle 'Skip Tests' Mode");
  // The sample build has a `test` task, so Skip Tests adds `-x test` too.
  await a.waitFor("text:build --offline -x test");
  await a.press("label:Toggle Offline Mode");
  await a.press("label:Toggle 'Skip Tests' Mode");
  await a.waitFor("text:build");
});
