/**
 * Update Application, the reference's `run.updateApplication`
 * (`src/features/run/applicationUpdate.ts`): updating a running JVM
 * application without restarting it.
 *
 * What this port serves honestly: the Spring Boot branch, over the same wires
 * the reference uses, for a session this shell's own run panel started.
 * `run.updateApplication` resolves the launch (`java_resolve_launch`),
 * rebuilds the application's resources (`run_application_build`, whose builder
 * configuration it runs as a run of its own) and publishes them to the
 * running process (`run_application_publish`). The "classes" mode then hands
 * the compiled classes to a debug session's HotSwap
 * (`debug_redefine_classes`, which `debugExtra.ts` wires); without one it
 * says so instead of pretending the running process reloaded them. Restart
 * stops the console's active session and starts the configuration again.
 *
 * Not served, said plainly: the Tomcat branch. It needs the reference's
 * deployment model (`run_tomcat_artifacts`, per-deployment `run_tomcat_sync` /
 * `run_tomcat_build` around `run_tomcat_update`), which this shell holds no
 * surface for, so a Tomcat configuration is refused with a notice naming
 * `run_tomcat_update` rather than half-run. The frame-deactivation policy
 * (`updateOnDeactivation`) needs window focus events this shell does not
 * receive, and the update-policy form fields (`updatePolicyFields`) belong to
 * the configurations dialog this port keeps minimal; both stay out.
 */
import { windowSize } from "nsh";
import { registerActions, runAction, type Action, type ActionContext } from "../platform/actions";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { showContextMenu } from "../ui/contextMenu";
import { configs, reloadConfigs, startConfig } from "../panels/run";
import { currentSession } from "../panels/debug";

/** A run configuration, the fields the update flow reads (the backend's camelCase wire shape). */
export type RunConfig = {
  id: string;
  name: string;
  kind: string;
  command: string;
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
  /** Owning module, as the backend's `extras.module` carries it. */
  module?: string;
  /** A remote or device target refuses the update, as the reference's `isUpdatable` checks. */
  target?: string | null;
  /** The type's own form fields, as `extras.params` carries them. */
  params?: { [key: string]: string };
} & Record<string, unknown>;

/** The update modes the reference's `updatePolicies.ts` allows. */
export type UpdateMode = "resources" | "classes" | "redeploy" | "restart";

/** One updatable session, as the reference's `UpdateSession`: its id, configuration and liveness. */
export type UpdateSession = {
  id: string;
  config: RunConfig;
  running: boolean;
};

/** Whether this shell serves the configuration's kind of update. */
export const servedKinds = (config: RunConfig): boolean => config.kind === "spring-boot";

/** A configuration the update flow can work on, the reference's `isUpdatable`. */
export function isUpdatable(config: RunConfig, serving: (config: RunConfig) => boolean): boolean {
  return config.target == null && serving(config);
}

/**
 * The updatable sessions of `sessions`, mirroring the reference's
 * `updatableSessions`: live ones of a kind this shell serves, keyed as the
 * reference keys them (`run1`). The reference's debug-service sessions are
 * not here: this port's debug panel holds no per-configuration link to them.
 */
export function updatableSessions(
  sessions: readonly UpdateSession[],
  serving: (config: RunConfig) => boolean,
): UpdateSession[] {
  return sessions.filter((s) => s.running && isUpdatable(s.config, serving));
}

/** Whether `mode` is one the configuration accepts, the reference's `updateAllowed`. */
export function updateAllowed(config: RunConfig, mode: string): mode is UpdateMode {
  if (!isUpdatable(config, (c) => c.kind === "tomcat" || c.kind === "spring-boot")) return false;
  if (mode === "resources" || mode === "classes" || mode === "restart") {
    // A WAR deployment on Tomcat has no exploded directory to update into.
    return !(config.kind === "tomcat" && config.params?.deployment === "war");
  }
  return mode === "redeploy" && config.kind === "tomcat";
}

/**
 * The session the update targets, as the reference's `showApplicationUpdate`
 * picks: the asked one (a session id or a configuration id), else the first
 * candidate, else none.
 */
export function updateTarget(candidates: readonly UpdateSession[], target: string | undefined): UpdateSession | null {
  if (!candidates.length) return null;
  return candidates.find((s) => s.id === target || s.config.id === target) ?? candidates[0]!;
}

/** The build the update's `java_resolve_launch` runs: only the classes mode compiles. */
export function buildPolicyFor(mode: UpdateMode): "make" | "noBuild" {
  return mode === "classes" ? "make" : "noBuild";
}

/** Session ids an update is already running for, so a second one does not stack. */
const updating = new Set<string>();
export function updatingIds(): ReadonlySet<string> {
  return updating;
}

/** `java_resolve_launch`'s answer, the fields the update flow reads. */
type JavaLaunchInfo = {
  build: "failed" | "succeeded" | "withErrors" | "cancelled" | null;
  classPaths: string[];
  modulePaths: string[];
  outputDirs: string[];
  writtenClasses: string[];
  pathListSeparator: string;
  errors: { path: string; line: number; column: number; message: string }[];
  errorCount: number;
  hints: string[];
};

/**
 * Splits `java` arguments to the main class and the classpath placeholder, the
 * part of the reference's `parseJavaArgs` the update needs.
 */
function parseJavaArgs(args: readonly string[]): { mainClass: string | null; classpath: "runtime" | "test" | null } {
  let classpath: "runtime" | "test" | null = null;
  for (let i = 0; i < args.length; i++) {
    const a = args[i]!;
    if (a === "-cp" || a === "-classpath" || a === "--class-path") {
      const value = args[++i] ?? "";
      if (value === "${classpath}") classpath = "runtime";
      else if (value === "${testClasspath}") classpath = "test";
      continue;
    }
    if (a.startsWith("-")) continue;
    return { mainClass: a, classpath };
  }
  return { mainClass: null, classpath };
}

/** The configuration's module, as the reference's `resolveJavaModule` finds it stored. */
function moduleOf(config: RunConfig): string | null {
  return typeof config.module === "string" && config.module ? config.module : null;
}

/** The compile errors of a failed resolve, as the reference's `formatCompileErrors` renders them. */
function formatCompileErrors(info: JavaLaunchInfo): string {
  const lines = info.errors.map((e) => `${e.path}:${e.line}:${e.column}: error: ${e.message}`);
  const more = info.errorCount - info.errors.length;
  if (more > 0) lines.push(`… and ${more} more error${more === 1 ? "" : "s"}`);
  lines.push(...info.hints);
  return lines.join("\n");
}

/** The debug session whose JVM a HotSwap can reach: this shell's current one. */
function debugSessionFor(config: RunConfig): number | null {
  // The port's debug sessions carry their launch name (the configuration's
  // name) and no configuration id, so the current session of the same name is
  // the only one a reload can honestly target.
  const s = currentSession();
  return s && s.name === config.name && s.status !== "terminated" ? s.id : null;
}

/** The Spring Boot update, the reference's `updateSpringBoot` over this shell's wires. */
async function updateSpringBoot(config: RunConfig, mode: UpdateMode): Promise<void> {
  const module = moduleOf(config);
  if (!module) throw new Error(`Cannot determine the module of '${config.name}'`);
  const parsed = parseJavaArgs(config.args);
  if (!parsed.mainClass) throw new Error("The Spring Boot configuration has no main class");
  const request = nextRequestId();
  const info = await call(
    invokeStream<JavaLaunchInfo>(
      "java_resolve_launch",
      {
        module,
        test: parsed.classpath === "test",
        policy: buildPolicyFor(mode),
        request,
        includeProvided: parsed.classpath === "runtime",
        gradle: false,
      },
      "onEvent",
      () => undefined,
    ),
  );
  if (info.build === "failed" || info.build === "withErrors" || info.build === "cancelled") {
    const errors = formatCompileErrors(info);
    throw new Error(errors ? `Application update build failed\n${errors}` : "Application update build failed");
  }
  const build = await call(invoke<RunConfig>("run_application_build", { config, module }));
  // The builder configuration is a run of its own; the reference runs it as a
  // watched task. This shell's one honest way to run a configuration and show
  // its output is the run panel's own start.
  if ((await startConfig(build)) === "failed") throw new Error(`Application update build failed: ${build.name}`);
  await call(invoke("run_application_publish", { config, classPaths: info.classPaths, mainClass: parsed.mainClass }));
  if (mode === "classes") {
    const session = debugSessionFor(config);
    if (session != null) {
      await call(
        invoke("debug_redefine_classes", {
          session,
          outputDirs: info.outputDirs.length ? info.outputDirs : null,
          classFiles: info.writtenClasses.length ? info.writtenClasses : null,
        }),
      );
      return;
    }
  }
  notify({
    kind: "info",
    text:
      mode === "classes"
        ? "Resources updated. Classes were compiled; restart the application to load them, or launch with the debugger to use HotSwap."
        : "Resources updated",
  });
}

/**
 * One session's update, the reference's `updateApplication` reduced to what
 * this shell serves: the Spring Boot modes run, a Tomcat configuration is
 * refused with a notice naming the command it cannot stand in for.
 */
export async function updateApplication(session: UpdateSession, mode: UpdateMode): Promise<void> {
  if (!updateAllowed(session.config, mode) || updating.has(session.config.id)) return;
  updating.add(session.config.id);
  try {
    if (mode === "restart") {
      // The reference stops the session and starts its configuration again;
      // this port's run panel owns the stop of the console's active session.
      await runAction("run.stop");
      await reloadConfigs();
      const config = configs().find((c) => c.id === session.config.id) ?? session.config;
      await startConfig(config as RunConfig);
      return;
    }
    if (session.config.kind === "spring-boot") await updateSpringBoot(session.config, mode);
    else
      notify({
        kind: "warn",
        text: "Tomcat updates need run_tomcat_update's deployment model, which this shell does not serve; restart the server instead",
      });
  } catch (e) {
    notify({ kind: "error", text: `Application update failed: ${e instanceof Error ? e.message : String(e)}` });
  } finally {
    updating.delete(session.config.id);
  }
}

/** The reference's chooser labels, `showApplicationUpdate`'s choices. */
const CHOICES: [UpdateMode, string][] = [
  ["resources", "Update resources"],
  ["classes", "Update classes and resources"],
  ["restart", "Restart"],
];

/** The sessions the chooser offers, replaceable so a test can script them. */
let readSessions: () => UpdateSession[] | Promise<UpdateSession[]> = defaultReadSessions;

/**
 * Asks how to update the application, the reference's `showApplicationUpdate`:
 * the target session (the action's argument, else the first candidate), then
 * the modes its configuration allows, from the window's centre as an action
 * without an anchor must open.
 */
export async function showApplicationUpdate(target?: string): Promise<void> {
  const session = updateTarget(updatableSessions(await readSessions(), servedKinds), target);
  if (!session) {
    notify({ kind: "info", text: "No running Spring Boot application to update" });
    return;
  }
  const size = windowSize();
  const picked = await showContextMenu({
    x: Math.max(0, size.width / 2 - 120),
    y: Math.max(0, size.height / 2 - 60),
    items: CHOICES.filter(([mode]) => updateAllowed(session.config, mode)).map(([mode, label]) => ({
      value: mode,
      label,
      disabled: updating.has(session.config.id),
    })),
  });
  if (picked) await updateApplication(session, picked);
}

/**
 * The configuration id and mode an action argument asks for, as the reference's
 * `updateTargetConfigId` reads its toolbar's JSON (`{ id, configId, kind,
 * running, debug }`); a `mode` beside them is this port's own, so a caller can
 * ask for one update mode directly.
 */
export function updateRequest(arg: unknown): { configId?: string; mode?: UpdateMode } | null {
  let value: unknown = arg;
  if (typeof value === "string") {
    try {
      value = JSON.parse(value);
    } catch {
      return null;
    }
  }
  if (!value || typeof value !== "object") return null;
  const record = value as { configId?: unknown; mode?: unknown };
  const configId = typeof record.configId === "string" ? record.configId : undefined;
  const mode = CHOICES.some(([m]) => m === record.mode) ? (record.mode as UpdateMode) : undefined;
  return configId || mode ? { configId, mode } : null;
}

/** The run panel's live sessions, read as its own store does: `run_list`, joined with `run_configs`. */
async function defaultReadSessions(): Promise<UpdateSession[]> {
  type LiveRun = { id: number; configId: string; name: string; running: boolean };
  let live: LiveRun[];
  try {
    live = await call(invoke<LiveRun[]>("run_list"));
  } catch {
    return [];
  }
  await reloadConfigs();
  const list = configs() as readonly RunConfig[];
  return live
    .filter((run) => run.running)
    .map((run) => {
      const config = list.find((c) => c.id === run.configId);
      return config ? { id: `run${run.id}`, config, running: true } : null;
    })
    .filter((s): s is UpdateSession => s != null);
}

/** Registers `run.updateApplication` with the reference's title; `read` scripts the session list in tests. */
export function registerRunUpdateActions(read?: () => UpdateSession[] | Promise<UpdateSession[]>): () => void {
  const previous = readSessions;
  if (read) readSessions = read;
  const actions: Action[] = [
    {
      id: "run.updateApplication",
      title: "Update Application",
      run: (ctx: ActionContext) => {
        const asked = updateRequest(ctx.arg);
        if (asked?.mode) return showUpdate(asked.configId, asked.mode);
        return showApplicationUpdate(asked?.configId);
      },
    },
  ];
  const undo = registerActions(actions);
  return () => {
    undo();
    readSessions = previous;
  };
}

/** Runs one mode on the asked session, refusing honestly when nothing matches. */
async function showUpdate(configId: string | undefined, mode: UpdateMode): Promise<void> {
  const session = updateTarget(updatableSessions(await readSessions(), servedKinds), configId);
  if (!session) {
    notify({ kind: "info", text: "No running Spring Boot application to update" });
    return;
  }
  await updateApplication(session, mode);
}
