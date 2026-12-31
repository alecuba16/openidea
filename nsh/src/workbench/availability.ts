/**
 * Which project-gated windows the open project has, as the backend reports it:
 * Maven/Gradle/sbt from `build_model`, Unity Project from `project_current`, the
 * Flutter six only while the root `pubspec.yaml` has `sdk: flutter`. A window
 * that does not apply is in neither the stripe nor the "…".
 */
import { effect } from "nsh";
import { call, invoke, status } from "../platform/ipc";
import { projectPath } from "../platform/session";
import { unavailable } from "./toolWindows";

type BuildModel = {
  maven?: unknown | null;
  gradle?: unknown[] | null;
  sbt?: unknown[] | null;
};

type Project = { root?: string | null; unity?: unknown | null } | null;

/** A gate names the windows it decides and which of them the project has. */
type Gate = { ids: string[]; present: () => Promise<Set<string>> };

/** `sdk: flutter` in the root pubspec, the reference's own rule. */
const isFlutterPubspec = (text: string) => text.includes("sdk: flutter");

const FLUTTER_WINDOWS = [
  "flutter-deep-links",
  "flutter-devtools",
  "flutter-devtools-extensions",
  "flutter-inspector",
  "flutter-property-editor",
  "flutter-widget-preview",
];

const GATES: Gate[] = [
  {
    // `build_model` names each build system it found: a Maven project reports
    // `maven` and an empty `gradle` list, so the three gates are independent.
    ids: ["maven", "gradle", "sbt"],
    present: async () => {
      const model = await call(invoke<BuildModel>("build_model"));
      const has = new Set<string>();
      if (model?.maven) has.add("maven");
      if (model?.gradle?.length) has.add("gradle");
      if (model?.sbt?.length) has.add("sbt");
      return has;
    },
  },
  {
    ids: ["unityProject"],
    present: async () => {
      const project = await call(invoke<Project>("project_current"));
      return project?.unity ? new Set(["unityProject"]) : new Set<string>();
    },
  },
  {
    ids: FLUTTER_WINDOWS,
    present: async () => {
      const root = projectPath();
      if (!root) return new Set<string>();
      try {
        const text = await call(invoke<string>("fs_read_text", { path: `${root}/pubspec.yaml` }));
        return isFlutterPubspec(text) ? new Set(FLUTTER_WINDOWS) : new Set<string>();
      } catch {
        // No root pubspec: the reference's own failed read means not Flutter.
        return new Set<string>();
      }
    },
  },
];

/** Re-reads the backend's facts and publishes the set of windows that do not apply. */
export async function refreshAvailability(): Promise<void> {
  // Without a project they all apply, as the reference registers them only per project.
  if (!projectPath()) {
    unavailable.set(new Set());
    return;
  }
  const results = await Promise.all(GATES.map(async (gate) => [gate, await gate.present().catch(() => null)] as const));
  const next = new Set<string>();
  for (const [gate, has] of results) {
    // A gate that could not answer hides nothing: a failed question is not a "no".
    if (!has) continue;
    for (const id of gate.ids) {
      if (!has.has(id)) next.add(id);
    }
  }
  unavailable.set(next);
}

/**
 * Keeps the set current: on boot, on a project switch, and when the connection
 * comes back (the first read fails while the socket is still opening).
 */
export function installToolWindowAvailability(): void {
  effect(() => {
    projectPath();
    status();
    void refreshAvailability();
  });
}
