/**
 * Which project-gated tool windows the open project has, as the backend reports
 * it. The reference registers Maven, Gradle and sbt only while `build_model`
 * reports that build system, Unity Project only while `project_current.unity` is
 * set, and the Flutter windows only while the root `pubspec.yaml` depends on
 * Flutter. A window that does not apply is not in the stripe and not under the
 * "…", which is what the reference's own absence looks like.
 *
 * Read once per project and again when the project or the connection changes, so
 * a window appears with the pom.xml that made it relevant.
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
    // `build_model` names each build system it found; a Maven project reports
    // `maven` and an empty `gradle` list, and the reference registers the three
    // windows independently.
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
  // Without a project they all apply: the reference registers the ungated ones
  // and shows no project-gated window before a project opens.
  if (!projectPath()) {
    unavailable.set(new Set());
    return;
  }
  const results = await Promise.all(GATES.map(async (gate) => [gate, await gate.present().catch(() => null)] as const));
  const next = new Set<string>();
  for (const [gate, has] of results) {
    // A gate that could not answer hides nothing: the project-gated windows are
    // the reference's registration, and a failed question is not a "no".
    if (!has) continue;
    for (const id of gate.ids) {
      if (!has.has(id)) next.add(id);
    }
  }
  unavailable.set(next);
}

/**
 * Keeps the availability set current: on boot, on a project switch, and when
 * the connection comes back (the first read after launch fails while the socket
 * is still opening, and that would leave every window looking available).
 */
export function installToolWindowAvailability(): void {
  effect(() => {
    projectPath();
    status();
    void refreshAvailability();
  });
}
