/**
 * The pure half of Run/Debug Context (`run.runContext` / `run.debugContext`),
 * the reference's `features/run` context production. Only Cargo targets are
 * derived here (`run_cargo_targets` is the only per-file lookup this port has,
 * with no test/element selection); every other file answers "none".
 */
import type { PickItem } from "../ui/pickOne";

/** `ide_sdk::libraries::CargoTarget`, the backend's camelCase shape. */
export type CargoTarget = {
  kind: "bin" | "example" | "test" | "bench";
  name: string;
  packageName: string;
  manifestPath: string;
};

export type CargoTargetLookup = { targets: CargoTarget[]; complete: boolean };

export type ContextRunConfig = {
  id: string;
  name: string;
  kind: "cargo";
  command: "cargo";
  args: string[];
  cwd: string | null;
  env: { [key: string]: string };
  detected: boolean;
  isTest: boolean;
  debugAdapter: string | null;
};

/** Short stable hash, as the reference's `producers.hash`: same-named targets of different manifests don't collide. */
function hash(s: string): string {
  let h = 5381;
  for (let i = 0; i < s.length; i++) h = ((h * 33) ^ s.charCodeAt(i)) >>> 0;
  return h.toString(36);
}

function dirName(p: string): string {
  return p.includes("/") ? p.slice(0, p.lastIndexOf("/")) || "/" : "";
}

function relTo(path: string, root: string): string {
  return path.startsWith(root + "/") ? path.slice(root.length + 1) : path;
}

/** The configuration of the file's Cargo target, as the reference's `cargoTargetProduction`. */
export function contextConfig(file: string, root: string, target: CargoTarget): ContextRunConfig {
  const subcommand = target.kind === "bench" ? "bench" : target.kind === "test" ? "test" : "run";
  const packageDir = dirName(target.manifestPath);
  return {
    id: `context:file:${relTo(file, root)}#${hash(target.manifestPath)}:${target.kind}:${target.name}`,
    name: `cargo ${subcommand} ${target.name}`,
    kind: "cargo",
    command: "cargo",
    args: [subcommand, "--package", target.packageName, `--${target.kind}`, target.name],
    cwd: packageDir === root ? null : relTo(packageDir, root),
    env: {},
    detected: true,
    isTest: subcommand !== "run",
    debugAdapter: target.kind === "bench" ? null : "codelldb",
  };
}

export type ContextChoice =
  | { outcome: "none" }
  | { outcome: "single"; config: ContextRunConfig }
  | { outcome: "many"; items: PickItem<ContextRunConfig>[] };

/** What the open file's lookup offers: nothing, one target, or several to pick between. */
export function chooseContext(file: string, root: string, lookup: CargoTargetLookup | null): ContextChoice {
  const targets = lookup?.targets ?? [];
  const configs = targets.map((target) => contextConfig(file, root, target));
  if (!configs.length) return { outcome: "none" };
  if (configs.length === 1) return { outcome: "single", config: configs[0]! };
  return {
    outcome: "many",
    items: configs.map((config) => ({
      key: config.id,
      label: config.name,
      detail: [config.command, ...config.args].join(" "),
      value: config,
    })),
  };
}

/** Drops configurations without a debug adapter; a bench has none, so the reference's Debug menu hides it. */
export function debuggable(choice: ContextChoice): ContextChoice {
  if (choice.outcome === "none") return choice;
  const can = (config: ContextRunConfig) => !!config.debugAdapter;
  if (choice.outcome === "single") return can(choice.config) ? choice : { outcome: "none" };
  const items = choice.items.filter((item) => can(item.value));
  if (!items.length) return { outcome: "none" };
  if (items.length === 1) return { outcome: "single", config: items[0]!.value };
  return { outcome: "many", items };
}
