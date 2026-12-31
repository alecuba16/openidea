/**
 * The build tool windows' shared settings and run options: the Offline and
 * Skip Tests toggles, per project, persisted under the reference's
 * `openidea.buildTools:<root>` key (`src/features/build-tools/store.ts`), so
 * a settings object the reference wrote restores here too.
 *
 * The reference keeps them in synchronous localStorage; nsh's `Storage` is
 * async, so `loadBuildToolSettings` seeds the signal from it once and the
 * defaults hold until it lands. Profiles stay out: they need the profile
 * nodes this port has not built.
 */
import { signal } from "nsh";
import { Storage } from "nsh";
import { projectRoot } from "./projectRoot";

export type MavenRunOptions = { offline: boolean; skipTests: boolean };
export type GradleRunOptions = { offline: boolean; skipTests: boolean };

export type BuildToolSettings = { maven: MavenRunOptions; gradle: GradleRunOptions };

export const DEFAULT_SETTINGS: BuildToolSettings = {
  maven: { offline: false, skipTests: false },
  gradle: { offline: false, skipTests: false },
};

/** The reference's per-project key, with the root in it. */
export const buildSettingsKey = (root: string) => `openidea.buildTools:${root}`;

/** The bits of `GradleModel` the option shaping needs. */
export type GradleModelLite = {
  projects: { path: string; name: string; tasks: { name: string; group: string }[] }[];
};

/** What was written, merged over the defaults so older objects restore whole. */
export function mergeSettings(raw: unknown): BuildToolSettings {
  const r = (raw ?? {}) as Partial<BuildToolSettings> & {
    maven?: Partial<MavenRunOptions>;
    gradle?: Partial<GradleRunOptions>;
  };
  return {
    maven: { offline: r.maven?.offline === true, skipTests: r.maven?.skipTests === true },
    gradle: { offline: r.gradle?.offline === true, skipTests: r.gradle?.skipTests === true },
  };
}

export const buildToolSettings = signal<BuildToolSettings>(DEFAULT_SETTINGS);

let loadedRoot: string | null = null;
let loadPromise: Promise<void> | null = null;

/**
 * Loads the settings for the current project, once per root: a switch reads the
 * new root's own object, never the previous project's.
 */
export function loadBuildToolSettings(): Promise<void> {
  const root = projectRoot();
  if (!root) {
    loadedRoot = null;
    loadPromise = null;
    buildToolSettings.set(DEFAULT_SETTINGS);
    return Promise.resolve();
  }
  if (loadPromise && loadedRoot === root) return loadPromise;
  loadedRoot = root;
  buildToolSettings.set(DEFAULT_SETTINGS);
  loadPromise = (async () => {
    try {
      const raw = await Storage.getItem(buildSettingsKey(root));
      if (loadedRoot !== root) return;
      buildToolSettings.set(mergeSettings(raw ? JSON.parse(raw) : null));
    } catch {
      if (loadedRoot === root) buildToolSettings.set(DEFAULT_SETTINGS);
    }
  })();
  return loadPromise;
}

async function update(patch: (s: BuildToolSettings) => BuildToolSettings) {
  const settings = patch(buildToolSettings());
  buildToolSettings.set(settings);
  const root = projectRoot();
  if (!root) return;
  try {
    await Storage.setItem(buildSettingsKey(root), JSON.stringify(settings));
  } catch {
    /* storage unavailable */
  }
}

export const toggleGradleOffline = () =>
  void update((s) => ({ ...s, gradle: { ...s.gradle, offline: !s.gradle.offline } }));
export const toggleGradleSkipTests = () =>
  void update((s) => ({ ...s, gradle: { ...s.gradle, skipTests: !s.gradle.skipTests } }));
export const toggleMavenOffline = () =>
  void update((s) => ({ ...s, maven: { ...s.maven, offline: !s.maven.offline } }));
export const toggleMavenSkipTests = () =>
  void update((s) => ({ ...s, maven: { ...s.maven, skipTests: !s.maven.skipTests } }));

/** The current toggles, as the run configuration builders read them. */
export const gradleOptions = (): GradleRunOptions => buildToolSettings().gradle;
export const mavenOptions = (): MavenRunOptions => buildToolSettings().maven;

/**
 * The reference's `mavenArgs`: `-o` and `-DskipTests` appended after the
 * goals, never duplicated when the line already carries one. Profiles are
 * this port's next lane, not here.
 */
export function mavenArgs(goals: readonly string[], options: MavenRunOptions): string[] {
  const args = [...goals];
  const has = (flag: string) => args.some((a) => a === flag || a.startsWith(`${flag}=`));
  if (options.offline && !has("-o") && !has("--offline")) args.push("-o");
  if (options.skipTests && !has("-DskipTests")) args.push("-DskipTests");
  return args;
}

/** Whether a Gradle command line already excludes the `test` task. */
function excludesTest(args: readonly string[]): boolean {
  return args.some((a, i) => {
    const value =
      a === "-x" || a === "--exclude-task"
        ? args[i + 1]
        : a.startsWith("--exclude-task=")
          ? a.slice("--exclude-task=".length)
          : a.startsWith("-x")
            ? a.slice(2)
            : undefined;
    return value === "test";
  });
}

/** Whether one of the projects has a task named `test`: `-x test` fails a run without one. */
export function gradleHasTestTask(models: readonly GradleModelLite[]): boolean {
  return models.some((m) => m.projects.some((p) => p.tasks.some((t) => t.name === "test")));
}

/**
 * The toggles applied to a Gradle task line, the reference's `gradleTaskConfig`
 * rule: `--offline` and `-x test` appended, never duplicated, and `-x test`
 * only when the build has a test task to exclude.
 */
export function gradleArgs(tasks: readonly string[], build: GradleModelLite, options: GradleRunOptions): string[] {
  const args = [...tasks];
  if (options.offline && !args.includes("--offline")) args.push("--offline");
  // Typed task names are project-path prefixed, so the typed line is the one to inspect.
  if (options.skipTests && gradleHasTestTask([build]) && !excludesTest(tasks)) args.push("-x", "test");
  return args;
}

/** The current toggles applied to a saved Gradle configuration (the reference's `withGradleOptions`). */
export function withGradleOptions<T extends { args: string[] }>(
  config: T,
  options: GradleRunOptions,
  hasTestTask = true,
): T {
  let args = config.args;
  if (options.offline && !args.includes("--offline")) args = [...args, "--offline"];
  if (options.skipTests && hasTestTask && !excludesTest(args)) args = [...args, "-x", "test"];
  return args === config.args ? config : { ...config, args };
}
