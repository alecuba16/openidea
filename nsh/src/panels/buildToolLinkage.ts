/**
 * Linking and unlinking external builds, the reference's
 * `linkGradleProjects` / `unlinkGradleProjects` / `linkSbtProjects` /
 * `unlinkSbtProjects` (`src/features/build-tools/store.ts:707-825`): the
 * picker is nsh's own `pickFiles` (`src/ui/folderPicker.tsx`, which browses
 * `fs_read_dir`, since nsh has no OS file dialog), the wire is
 * `gradle_link_projects` / `gradle_unlink_projects` /
 * `sbt_link_projects` / `sbt_unlink_projects`, and an unlink asks the
 * reference's own confirm question.
 */
import { call, invoke } from "../platform/ipc";
import { pickFiles } from "../ui/folderPicker";
import { projectRoot } from "./projectRoot";

type BuildModel = { gradle?: unknown; sbt?: unknown };

/** Whether the absolute `dir` is outside the project root, as the sbt message decides. */
const isAbsoluteDir = (dir: string) => /^(?:[A-Za-z]:[\\/]|\/)/.test(dir);

export async function linkGradleBuilds(): Promise<void> {
  const root = projectRoot();
  if (!root) return;
  const paths = await pickFiles("Link Gradle Projects", root, ["gradle", "kts"]);
  if (!paths.length) return;
  await call(invoke<BuildModel>("gradle_link_projects", { paths }));
}

export async function linkSbtBuilds(): Promise<void> {
  const root = projectRoot();
  if (!root) return;
  const paths = await pickFiles("Link sbt Projects", root, ["sbt"]);
  if (!paths.length) return;
  await call(invoke<BuildModel>("sbt_link_projects", { paths }));
}

/** The reference's `unlinkGradleProjects` confirm (store.ts:754-760). */
export function gradleUnlinkMessage(): { title: string; message: string; ok: string } {
  return {
    title: "Unlink Gradle project?",
    message:
      "Remove this build from Gradle? Files will remain in the Project view; link its build file again to restore it.",
    ok: "Unlink",
  };
}

/** The reference's `unlinkSbtProjects` confirm: outside-root builds promise only the disk (store.ts:808-816). */
export function sbtUnlinkMessage(dir: string): { title: string; message: string; ok: string } {
  return {
    title: "Unlink sbt project?",
    message: isAbsoluteDir(dir)
      ? "Remove this build from sbt? Its files stay on disk; link its build.sbt again to restore it."
      : "Remove this build from sbt? Files will remain in the Project view; link its build.sbt again to restore it.",
    ok: "Unlink",
  };
}

/** Unlinks `dir`; the caller confirmed and reloads the model it owns. */
export async function unlinkGradleBuild(dir: string): Promise<BuildModel> {
  return call(invoke<BuildModel>("gradle_unlink_projects", { paths: [dir] }));
}

/** Unlinks `dir`; the caller confirmed and reloads the model it owns. */
export async function unlinkSbtBuild(dir: string): Promise<BuildModel> {
  return call(invoke<BuildModel>("sbt_unlink_projects", { paths: [dir] }));
}
