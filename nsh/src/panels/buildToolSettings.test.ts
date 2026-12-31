/**
 * The Offline and Skip Tests toggles' pure half, the reference
 * `mavenArgs` / `gradleTaskConfig` / `withGradleOptions` rules: what a goal or
 * task line runs, which flags the toggles add, and which they leave alone
 * because the line already carries one.
 */
import { expect, test } from "nsh/test";
import {
  buildSettingsKey,
  gradleArgs,
  mavenArgs,
  mergeSettings,
  withGradleOptions,
  type GradleModelLite,
} from "./buildToolSettings";

const off = { offline: true, skipTests: true, profiles: {} };
const none = { offline: false, skipTests: false, profiles: {} };

const build = (tasks: string[]): GradleModelLite => ({
  projects: [{ path: ":", name: "root", tasks: tasks.map((name) => ({ name, group: "other" })) }],
});

test("mavenArgs adds -o and -DskipTests after the goals, once each", () => {
  expect(mavenArgs(["test"], none)).toEqual(["test"]);
  expect(mavenArgs(["test"], off)).toEqual(["test", "-o", "-DskipTests"]);
  expect(mavenArgs(["clean", "install"], off)).toEqual(["clean", "install", "-o", "-DskipTests"]);
});

test("mavenArgs never duplicates a flag the line already carries", () => {
  expect(mavenArgs(["-o", "test"], off)).toEqual(["-o", "test", "-DskipTests"]);
  expect(mavenArgs(["--offline", "test"], off)).toEqual(["--offline", "test", "-DskipTests"]);
  expect(mavenArgs(["test", "-DskipTests"], off)).toEqual(["test", "-DskipTests", "-o"]);
});

test("each toggle shapes its own flag only", () => {
  expect(mavenArgs(["test"], { offline: true, skipTests: false, profiles: {} })).toEqual(["test", "-o"]);
  expect(mavenArgs(["test"], { offline: false, skipTests: true, profiles: {} })).toEqual(["test", "-DskipTests"]);
});

test("gradleArgs adds --offline, and -x test only when a test task exists", () => {
  expect(gradleArgs([":app:build"], build(["build", "test"]), none)).toEqual([":app:build"]);
  expect(gradleArgs([":app:build"], build(["build", "test"]), off)).toEqual([":app:build", "--offline", "-x", "test"]);
  // No `test` task in the build: -x test would fail the whole run.
  expect(gradleArgs([":app:build"], build(["build"]), off)).toEqual([":app:build", "--offline"]);
});

test("gradleArgs never duplicates an exclude the line already carries", () => {
  expect(gradleArgs(["build", "-x", "test"], build(["build", "test"]), off)).toEqual([
    "build",
    "-x",
    "test",
    "--offline",
  ]);
  expect(gradleArgs(["build", "--exclude-task=test"], build(["build", "test"]), off)).toEqual([
    "build",
    "--exclude-task=test",
    "--offline",
  ]);
  expect(gradleArgs(["build", "--offline"], build(["build", "test"]), off)).toEqual([
    "build",
    "--offline",
    "-x",
    "test",
  ]);
});

test("withGradleOptions applies the toggles to a saved configuration", () => {
  const config = { id: "g", name: "g", kind: "gradle", command: "gradle", args: ["build"], isTest: true };
  expect(withGradleOptions(config, none, true).args).toEqual(["build"]);
  expect(withGradleOptions(config, off, true).args).toEqual(["build", "--offline", "-x", "test"]);
  // hasTestTask false: the build has no test task to exclude.
  expect(withGradleOptions(config, off, false).args).toEqual(["build", "--offline"]);
  const excluded = { ...config, args: ["build", "-x", "test"] };
  expect(withGradleOptions(excluded, off, true).args).toEqual(["build", "-x", "test", "--offline"]);
});

test("mergeSettings fills every missing field over the reference's defaults", () => {
  expect(mergeSettings(null)).toEqual({ maven: none, gradle: { offline: false, skipTests: false } });
  // What the reference's own store writes: profiles and skipped lists this port keeps as-is.
  const reference = mergeSettings({
    maven: { offline: true, skipTests: false, profiles: { dev: true } },
    gradle: { skipTests: true },
    skippedPoms: ["a/pom.xml"],
  } as never);
  expect(reference.maven).toEqual({ offline: true, skipTests: false, profiles: { dev: true } });
  expect(reference.gradle).toEqual({ offline: false, skipTests: true });
  // An older nsh build's object: no gradle entry at all.
  expect(mergeSettings({ maven: { skipTests: true } } as never)).toEqual({
    maven: { offline: false, skipTests: true, profiles: {} },
    gradle: { offline: false, skipTests: false },
  });
});

test("buildSettingsKey is the reference's, with the root in it", () => {
  expect(buildSettingsKey("/tmp/rust-app")).toBe("openidea.buildTools:/tmp/rust-app");
});
