/**
 * Run configurations editor's helpers, ported from the reference's
 * `platform/commandLine.ts` and `features/run/EditConfigsDialog.tsx` cases.
 */
import { expect, test } from "nsh/test";
import { argsText, copyName, envText, newConfig, parseArgs, parseEnv, quoteArg, savePayload } from "./runConfigEdit";

test("parseArgs splits on whitespace with quoting and escapes", () => {
  expect(parseArgs("--run main.py")).toEqual(["--run", "main.py"]);
  expect(parseArgs('--msg "hello world" x')).toEqual(["--msg", "hello world", "x"]);
  expect(parseArgs("--msg 'hello world' x")).toEqual(["--msg", "hello world", "x"]);
  expect(parseArgs("--path a\\ b")).toEqual(["--path", "a b"]);
  expect(parseArgs("")).toEqual([]);
  expect(parseArgs("   ")).toEqual([]);
  // Odd-length quoting is kept as typed and terminates at the end.
  expect(parseArgs('--msg "unterminated')).toEqual(["--msg", "unterminated"]);
});

test("argsText quotes only what needs it, and round-trips through parseArgs", () => {
  expect(argsText(["-x", "a b", "c"])).toBe('-x "a b" c');
  expect(quoteArg("plain")).toBe("plain");
  expect(quoteArg("a b")).toBe('"a b"');
  expect(parseArgs(argsText(["-x", "a b", "c"]))).toEqual(["-x", "a b", "c"]);
});

test("envText and parseEnv round-trip KEY=value lines", () => {
  expect(envText({ A: "1", B: "x=y" })).toBe("A=1\nB=x=y");
  expect(parseEnv("A=1\nB=x=y\n\nnoassign\n")).toEqual({ A: "1", B: "x=y" });
  expect(parseEnv("=value")).toEqual({});
  expect(parseEnv("K=")).toEqual({ K: "" });
});

test("copyName avoids a name already in the list", () => {
  const app = { name: "Run app", isTest: false };
  expect(copyName(app, () => false)).toBe("Run app Copy");
  expect(copyName(app, (n) => n === "Run app Copy")).toBe("Run app Copy 2");
  expect(copyName({ name: "tests", isTest: true }, () => false)).toBe("tests (copy)");
});

test("newConfig gives a unique user id", () => {
  const created = newConfig("shell", "Run", ["user:shell:run"]);
  expect(created.id).toBe("user:shell:run-2");
  expect(created).toMatchObject({ name: "Run", kind: "shell", command: "", args: [], cwd: null, env: {} });
  expect(created.detected).toBe(false);
});

test("a save sends the user configurations, never the detected ones", () => {
  const loaded = [
    { id: "npm:dev", detected: true },
    { id: "user:1", detected: false },
  ];
  const payload = savePayload(loaded, loaded);
  expect(payload.configs.map((c) => c.id)).toEqual(["user:1"]);
  expect(payload.removedDetectedIds).toEqual([]);
});

test("removing a detected configuration suppresses its id", () => {
  const loaded = [
    { id: "npm:dev", detected: true },
    { id: "user:1", detected: false },
  ];
  const payload = savePayload([loaded[1]!], loaded);
  expect(payload.configs.map((c) => c.id)).toEqual(["user:1"]);
  expect(payload.removedDetectedIds).toEqual(["npm:dev"]);
});

test("editing a detected configuration into a user one overrides the detection", () => {
  const loaded = [{ id: "npm:dev", detected: true }];
  const payload = savePayload([{ id: "npm:dev", detected: false }], loaded);
  expect(payload.configs.map((c) => c.id)).toEqual(["npm:dev"]);
  expect(payload.removedDetectedIds).toEqual([]);
});

test("a new user configuration is added and no detection is touched", () => {
  const loaded = [{ id: "npm:dev", detected: true }];
  const payload = savePayload([...loaded, { id: "user:new", detected: false }], loaded);
  expect(payload.configs.map((c) => c.id)).toEqual(["user:new"]);
  expect(payload.removedDetectedIds).toEqual([]);
});
