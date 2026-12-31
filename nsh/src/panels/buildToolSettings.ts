/**
 * The build tool windows' shared settings and run options: the Offline and
 * Skip Tests toggles and the Maven profile choices, per project, persisted
 * under the reference's `openidea.buildTools:<root>` key
 * (`src/features/build-tools/store.ts`), so a settings object the reference
 * wrote restores here too.
 *
 * The reference keeps them in synchronous localStorage; nsh's `Storage` is
 * async, so `loadBuildToolSettings` seeds the signal from it once and the
 * defaults hold until it lands.
 */
import { signal } from "nsh";
import { Storage } from "nsh";
import { projectRoot } from "./projectRoot";

export type MavenRunOptions = { offline: boolean; skipTests: boolean; profiles: Record<string, boolean> };
export type GradleRunOptions = { offline: boolean; skipTests: boolean };

export type BuildToolSettings = { maven: MavenRunOptions; gradle: GradleRunOptions };

export const DEFAULT_SETTINGS: BuildToolSettings = {
  maven: { offline: false, skipTests: false, profiles: {} },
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
    maven: {
      offline: r.maven?.offline === true,
      skipTests: r.maven?.skipTests === true,
      profiles: { ...(r.maven?.profiles ?? {}) },
    },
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

/** A Maven profile as the model lists it: the choices are keyed per workspace member. */
export type MavenProfileLite = { projectRoot?: string | null; id: string; activeByDefault: boolean };

/** The reference's `profileKey` (model.ts:121): choices in different workspace members are independent. */
export function profileKey(profile: MavenProfileLite): string {
  return profile.projectRoot ? JSON.stringify([profile.projectRoot, profile.id]) : profile.id;
}

/** How a Maven profile shows: active by default (grey check), explicitly enabled or disabled, or off. */
export type MavenProfileState = "default" | "enabled" | "disabled" | "unchecked";

/** The reference's `profileState` (model.ts:128). */
export function profileState(profile: MavenProfileLite, choices: Record<string, boolean>): MavenProfileState {
  const choice = choices[profileKey(profile)];
  if (choice === true) return "enabled";
  if (choice === false) return profile.activeByDefault ? "disabled" : "unchecked";
  return profile.activeByDefault ? "default" : "unchecked";
}

/**
 * The choice a click stores: explicitly disabled -> enabled -> default, as
 * IDEA's Toggle Profile (the reference's `nextProfileChoice`, model.ts:139).
 * From the default, an active profile becomes explicitly disabled and an
 * inactive one explicitly enabled.
 */
export function nextProfileChoice(profile: MavenProfileLite, choices: Record<string, boolean>): boolean | undefined {
  const choice = choices[profileKey(profile)];
  if (choice === false) return true;
  if (choice === true) return undefined;
  return !profile.activeByDefault;
}

/**
 * `-P` value for explicit profile choices (`a,!b`), or null: explicitly
 * enabled default profiles are included so `-P` does not deactivate them
 * (the reference's `profilesArg`, model.ts:147).
 */
export function profilesArg(profiles: readonly MavenProfileLite[], choices: Record<string, boolean>): string | null {
  const ids: string[] = [];
  for (const p of profiles) {
    const choice = choices[profileKey(p)];
    if (choice === true) ids.push(p.id);
    else if (choice === false && p.activeByDefault) ids.push(`!${p.id}`);
  }
  return ids.length ? ids.join(",") : null;
}

/** Profile list for a sync (`-P` entries), the reference's `profilesList` (model.ts:158). */
export function profilesList(profiles: readonly MavenProfileLite[], choices: Record<string, boolean>): string[] {
  return profilesArg(profiles, choices)?.split(",") ?? [];
}

/** Stores an explicit profile choice, as the reference's `setProfile` (store.ts:171). */
export const setProfile = (profile: MavenProfileLite, checked: boolean | undefined) =>
  void update((s) => {
    const profiles = { ...s.maven.profiles };
    if (checked === undefined) delete profiles[profileKey(profile)];
    else profiles[profileKey(profile)] = checked;
    return { ...s, maven: { ...s.maven, profiles } };
  });

/** The current toggles, as the run configuration builders read them. */
export const gradleOptions = (): GradleRunOptions => buildToolSettings().gradle;
export const mavenOptions = (): MavenRunOptions => buildToolSettings().maven;

/**
 * The reference's `mavenArgs` (model.ts:587): `-o` and `-DskipTests` appended
 * after the goals, never duplicated when the line already carries one, and
 * `-P<profiles>` from the tool window's own choices, likewise never
 * duplicated over a line that names profiles itself.
 */
export function mavenArgs(
  goals: readonly string[],
  options: MavenRunOptions,
  profiles: readonly MavenProfileLite[] = [],
): string[] {
  const args = [...goals];
  const has = (flag: string) => args.some((a) => a === flag || a.startsWith(`${flag}=`));
  if (options.offline && !has("-o") && !has("--offline")) args.push("-o");
  if (options.skipTests && !has("-DskipTests")) args.push("-DskipTests");
  const chosen = profilesArg(profiles, options.profiles);
  if (
    chosen &&
    !args.some((a) => a.startsWith("-P") || a === "--activate-profiles" || a.startsWith("--activate-profiles="))
  )
    args.push(`-P${chosen}`);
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
