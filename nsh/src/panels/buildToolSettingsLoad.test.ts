/**
 * The settings load's per-project half: the key carries the project root, so a
 * switch between two projects reads each one's own object instead of keeping
 * the first root's. Driven through the same `Storage` and `projectRoot` the
 * panels use, with no backend.
 */
import { expect, test } from "nsh/test";
import { Storage } from "nsh";
import { buildSettingsKey, buildToolSettings, loadBuildToolSettings } from "./buildToolSettings";
import { projectRoot } from "./projectRoot";

test("loadBuildToolSettings reads each project's own object after a switch", async () => {
  await Storage.setItem(buildSettingsKey("/tmp/one"), JSON.stringify({ gradle: { offline: true, skipTests: false } }));
  await Storage.setItem(buildSettingsKey("/tmp/two"), JSON.stringify({ maven: { skipTests: true, offline: false } }));

  projectRoot.set("/tmp/one");
  await loadBuildToolSettings();
  expect(buildToolSettings().gradle.offline).toBe(true);
  expect(buildToolSettings().maven.skipTests).toBe(false);

  projectRoot.set("/tmp/two");
  await loadBuildToolSettings();
  // The second project's object, not the first root's kept promise.
  expect(buildToolSettings().maven.skipTests).toBe(true);
  expect(buildToolSettings().gradle.offline).toBe(false);

  projectRoot.set(null);
  await loadBuildToolSettings();
  expect(buildToolSettings().gradle.offline).toBe(false);
  expect(buildToolSettings().maven.skipTests).toBe(false);
});
