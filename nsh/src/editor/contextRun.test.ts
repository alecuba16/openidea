/**
 * The pure half of Run/Debug Context, ported from the reference's
 * `features/run/__tests__` cases for `cargoTargetProduction`: the target kinds,
 * the working directory at and below the manifest, and the none/single/many
 * chooser outcomes.
 */
import { expect, test } from "nsh/test";
import { chooseContext, contextConfig, debuggable, type CargoTarget, type CargoTargetLookup } from "./contextRun";

const ROOT = "/repo";
const target = (kind: CargoTarget["kind"], name: string, manifestPath: string, packageName = "app"): CargoTarget => ({
  kind,
  name,
  packageName,
  manifestPath,
});
const lookup = (targets: CargoTarget[]): CargoTargetLookup => ({
  targets,
  complete: true,
});

test("a bin runs, an example runs, with the package selected and the root cwd null", () => {
  const bin = contextConfig(`${ROOT}/src/main.rs`, ROOT, target("bin", "app", `${ROOT}/Cargo.toml`));
  expect(bin).toEqual({
    id: `context:file:src/main.rs#${bin.id.split("#")[1]?.split(":")[0]}:bin:app`,
    name: "cargo run app",
    kind: "cargo",
    command: "cargo",
    args: ["run", "--package", "app", "--bin", "app"],
    cwd: null,
    env: {},
    detected: true,
    isTest: false,
    debugAdapter: "codelldb",
  });
  const example = contextConfig(`${ROOT}/examples/demo.rs`, ROOT, target("example", "demo", `${ROOT}/Cargo.toml`));
  expect(example.args).toEqual(["run", "--package", "app", "--example", "demo"]);
  expect(example.isTest).toBe(false);
});

test("a test runs as a test, a bench as a bench, and neither debugs through codelldb", () => {
  const t = contextConfig(`${ROOT}/tests/it.rs`, ROOT, target("test", "it", `${ROOT}/Cargo.toml`));
  expect(t.args).toEqual(["test", "--package", "app", "--test", "it"]);
  expect(t.name).toBe("cargo test it");
  expect(t.isTest).toBe(true);
  expect(t.debugAdapter).toBe("codelldb");
  const bench = contextConfig(`${ROOT}/benches/scan.rs`, ROOT, target("bench", "scan", `${ROOT}/Cargo.toml`));
  expect(bench.args).toEqual(["bench", "--package", "app", "--bench", "scan"]);
  expect(bench.name).toBe("cargo bench scan");
  expect(bench.isTest).toBe(true);
  expect(bench.debugAdapter).toBeNull();
});

test("a nested manifest's folder is the cwd, relative to the project root", () => {
  const nested = contextConfig(
    `${ROOT}/crates/core/src/main.rs`,
    ROOT,
    target("bin", "core", `${ROOT}/crates/core/Cargo.toml`, "core"),
  );
  expect(nested.cwd).toBe("crates/core");
  expect(nested.id.startsWith("context:file:crates/core/src/main.rs#")).toBe(true);
});

test("the chooser reports none for a file without targets", () => {
  expect(chooseContext(`${ROOT}/src/lib.rs`, ROOT, null)).toEqual({
    outcome: "none",
  });
  expect(chooseContext(`${ROOT}/src/lib.rs`, ROOT, lookup([]))).toEqual({
    outcome: "none",
  });
});

test("the chooser reports a single target's configuration", () => {
  const choice = chooseContext(`${ROOT}/src/main.rs`, ROOT, lookup([target("bin", "app", `${ROOT}/Cargo.toml`)]));
  expect(choice.outcome).toBe("single");
  if (choice.outcome !== "single") return;
  expect(choice.config.name).toBe("cargo run app");
});

test("the chooser offers several targets with their labels and details", () => {
  const choice = chooseContext(
    `${ROOT}/src/main.rs`,
    ROOT,
    lookup([target("bin", "app", `${ROOT}/Cargo.toml`), target("bin", "cli", `${ROOT}/Cargo.toml`)]),
  );
  expect(choice.outcome).toBe("many");
  if (choice.outcome !== "many") return;
  expect(choice.items.map((i) => i.label)).toEqual(["cargo run app", "cargo run cli"]);
  expect(choice.items[1]?.detail).toBe("cargo run --package app --bin cli");
  expect(choice.items[0]?.value.cwd).toBeNull();
});

test("debug drops the targets without a debug adapter, and none is left for a lone bench", () => {
  const bench = chooseContext(`${ROOT}/benches/scan.rs`, ROOT, lookup([target("bench", "scan", `${ROOT}/Cargo.toml`)]));
  expect(debuggable(bench)).toEqual({ outcome: "none" });
  const mixed = chooseContext(
    `${ROOT}/src/main.rs`,
    ROOT,
    lookup([target("bin", "app", `${ROOT}/Cargo.toml`), target("bench", "scan", `${ROOT}/Cargo.toml`)]),
  );
  const debug = debuggable(mixed);
  expect(debug.outcome).toBe("single");
  if (debug.outcome !== "single") return;
  expect(debug.config.name).toBe("cargo run app");
  expect(debuggable({ outcome: "none" })).toEqual({ outcome: "none" });
});
