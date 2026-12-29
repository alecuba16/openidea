/**
 * The Update Application action's rules, the parts that decide before any wire
 * is called: which sessions can be updated (`updatableSessions`, mirroring the
 * reference's `applicationUpdate.ts` over this port's run store), which modes
 * the reference's `updatePolicies.ts` allows (`updateAllowed`), which session
 * the update targets (`updateTarget`), the mode's build policy
 * (`buildPolicyFor`: "classes" compiles, "resources" resolves without
 * building) and the argument an action call carries (`updateRequest`, the
 * reference's `updateTargetConfigId` plus a direct mode).
 *
 * The update run itself (`java_resolve_launch` / `run_application_build` /
 * `run_application_publish`) is driven over the scripted socket below, so the
 * test pins the exact commands and arguments the shell sends, and the failure
 * the module reports instead of a success. The chooser stays out: no engine
 * draws its menu here, so the direct-mode argument is the honest way in.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { connect } from "../platform/ipc";
import { notifications } from "../platform/notifications";
import {
  buildPolicyFor,
  registerRunUpdateActions,
  updateAllowed,
  updateRequest,
  updateTarget,
  updatableSessions,
  updatingIds,
  type RunConfig,
  type UpdateSession,
} from "./applicationUpdate";

type WireFrame = { type: string; id?: number; cmd?: string; args?: Record<string, unknown> };

const config = (over: Partial<RunConfig>): RunConfig => ({
  id: "spring:app",
  name: "app",
  kind: "spring-boot",
  command: "java",
  args: ["-cp", "${classpath}", "com.example.App"],
  cwd: null,
  env: {},
  detected: true,
  isTest: false,
  debugAdapter: null,
  module: "mod",
  ...over,
});

/** A running session, as the port's run store holds one. */
const boot = (id: number, cfg: RunConfig = config({})): UpdateSession => ({
  id: `run${id}`,
  config: cfg,
  running: true,
});

test("updatableSessions keeps only live sessions of a served kind", () => {
  const sessions = [
    boot(1),
    boot(2, config({ kind: "tomcat", id: "tomcat:server" })),
    { ...boot(3), running: false },
    boot(4, config({ id: "npm:dev", kind: "npm" })),
  ];
  // Only Spring Boot is served; the Tomcat kind is served by the refusal path, not the chooser.
  expect(updatableSessions(sessions, (c) => c.kind === "spring-boot").map((s) => s.id)).toEqual(["run1"]);
  expect(updatableSessions(sessions, (c) => c.kind === "tomcat").map((s) => s.id)).toEqual(["run2"]);
});

test("updateAllowed mirrors the reference's policies", () => {
  const spring = config({});
  const tomcat = config({ kind: "tomcat" });
  const war = config({ kind: "tomcat", params: { deployment: "war" } });
  expect(updateAllowed(spring, "resources")).toBe(true);
  expect(updateAllowed(spring, "classes")).toBe(true);
  expect(updateAllowed(spring, "restart")).toBe(true);
  // Redeploy is a Tomcat-only mode, and a WAR deployment cannot hot-update.
  expect(updateAllowed(spring, "redeploy")).toBe(false);
  expect(updateAllowed(tomcat, "redeploy")).toBe(true);
  expect(updateAllowed(war, "resources")).toBe(false);
  expect(updateAllowed(war, "classes")).toBe(false);
  expect(updateAllowed(tomcat, "restart")).toBe(true);
  expect(updateAllowed(tomcat, "nonsense")).toBe(false);
  // The reference refuses a configuration with a target.
  expect(updateAllowed(config({ target: "device" }), "resources")).toBe(false);
});

test("updateTarget picks the asked session, else the first candidate, else none", () => {
  const a = boot(1, config({ id: "spring:a" }));
  const b = boot(2, config({ id: "spring:b" }));
  const candidates = [a, b];
  expect(updateTarget(candidates, "run2")?.id).toBe("run2");
  expect(updateTarget(candidates, "spring:b")?.id).toBe("run2");
  expect(updateTarget(candidates, "spring:a")?.id).toBe("run1");
  expect(updateTarget(candidates, undefined)?.id).toBe("run1");
  expect(updateTarget([], undefined)).toBe(null);
});

test("buildPolicyFor compiles only the classes mode", () => {
  expect(buildPolicyFor("classes")).toBe("make");
  expect(buildPolicyFor("resources")).toBe("noBuild");
  expect(buildPolicyFor("restart")).toBe("noBuild");
  expect(buildPolicyFor("redeploy")).toBe("noBuild");
});

test("updateRequest reads the reference's toolbar JSON and a direct mode", () => {
  // The reference's ContributedToolbar defaultArg.
  expect(updateRequest('{"id":"run1","configId":"spring:app","kind":"spring-boot","running":true}')).toEqual({
    configId: "spring:app",
    mode: undefined,
  });
  expect(updateRequest({ mode: "classes", configId: "spring:app" })).toEqual({
    configId: "spring:app",
    mode: "classes",
  });
  expect(updateRequest({ mode: "nonsense" })).toBe(null);
  expect(updateRequest("not json")).toBe(null);
  expect(updateRequest(undefined)).toBe(null);
});

const wire: string[] = [];
const wireArgs = new Map<string, Record<string, unknown>>();

/**
 * A scripted `openidea-server`: `java_resolve_launch` resolves the module,
 * `run_application_build` answers the builder configuration and `run_start`
 * adopts it as a run; everything else answers null.
 */
async function ensureWire() {
  const socket = {
    onopen: null as ((event: unknown) => void) | null,
    onmessage: null as ((event: { data: string }) => void) | null,
    onerror: null,
    onclose: null,
    send(raw: string) {
      const frame = JSON.parse(raw) as WireFrame;
      if (frame.type === "hello") {
        socket.onmessage?.({ data: JSON.stringify({ type: "ready" }) });
        return;
      }
      if (frame.type !== "invoke" || !frame.cmd) return;
      wire.push(frame.cmd);
      wireArgs.set(frame.cmd, frame.args ?? {});
      const data =
        frame.cmd === "java_resolve_launch"
          ? {
              build: "succeeded",
              projectRoot: "/p",
              classPaths: ["/p/target/classes"],
              modulePaths: [],
              outputDirs: ["/p/target/classes"],
              writtenClasses: ["/p/target/classes/com/example/App.class"],
              pathListSeparator: ":",
              javaHome: null,
              javaExec: "java",
              shortenCommandLine: null,
              errors: [],
              errorCount: 0,
              hints: [],
            }
          : frame.cmd === "run_application_build"
            ? {
                id: "application-build:spring:app",
                name: "Update app",
                kind: "maven",
                command: "mvn",
                args: ["-q", "resources:resources"],
                cwd: "/p",
                env: {},
                detected: false,
                isTest: false,
                debugAdapter: null,
              }
            : frame.cmd === "run_start"
              ? {
                  id: 42,
                  configId: "application-build:spring:app",
                  name: "Update app",
                  pid: null,
                  running: true,
                  pty: false,
                }
              : null;
      socket.onmessage?.({ data: JSON.stringify({ type: "response", id: frame.id, ok: true, data }) });
    },
    close() {},
  };
  const globals = globalThis as unknown as { WebSocket: unknown };
  globals.WebSocket = class {
    constructor() {
      queueMicrotask(() => socket.onopen?.({}));
      return socket;
    }
  };
  await connect("main");
}

test("an update resolves the launch, builds and publishes, then reports", async () => {
  await ensureWire();
  wire.length = 0;
  notifications.set([]);
  const undo = registerRunUpdateActions(() => [boot(7)]);
  await getAction("run.updateApplication")!.run({ arg: { mode: "resources", configId: "spring:app" } });
  undo();
  expect(wire).toEqual(["java_resolve_launch", "run_application_build", "run_start", "run_application_publish"]);
  // The resources mode resolves without building, as the reference passes noBuild.
  expect(wireArgs.get("java_resolve_launch")).toMatchObject({
    module: "mod",
    policy: "noBuild",
    test: false,
    includeProvided: true,
  });
  expect(wireArgs.get("run_application_build")).toMatchObject({ module: "mod" });
  expect(wireArgs.get("run_application_publish")).toMatchObject({
    classPaths: ["/p/target/classes"],
    mainClass: "com.example.App",
  });
  expect(notifications().some((n) => n.text.startsWith("Resources updated"))).toBe(true);
  expect(updatingIds().size).toBe(0);
});

test("an update that cannot run reports the failure, not a success", async () => {
  await ensureWire();
  notifications.set([]);
  // A configuration without a module cannot resolve its launch.
  const undo = registerRunUpdateActions(() => [boot(8, config({ id: "spring:fail", module: undefined }))]);
  await getAction("run.updateApplication")!.run({ arg: { mode: "resources", configId: "spring:fail" } });
  undo();
  expect(notifications().some((n) => n.text.startsWith("Application update failed"))).toBe(true);
  expect(updatingIds().size).toBe(0);
});

test("nothing updatable reports honestly instead of opening a menu", async () => {
  await ensureWire();
  notifications.set([]);
  const undo = registerRunUpdateActions(() => []);
  await getAction("run.updateApplication")!.run({ arg: { mode: "resources" } });
  undo();
  expect(notifications().some((n) => n.text === "No running Spring Boot application to update")).toBe(true);
});
