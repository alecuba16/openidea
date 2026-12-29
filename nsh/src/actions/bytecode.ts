/**
 * View › Show Bytecode, ported from the reference's
 * `features/code-insight/bytecode.ts:62` (`showBytecode`) and registered as
 * `view.showBytecode` at `features/code-insight/index.ts:276` (title
 * "Show Bytecode", the javap wording of the description).
 *
 * `java_class_file` (`ops/java/bytecode.rs:49`) finds the compiled class,
 * `doc_open_virtual` (`ops/doc/commands.rs:18`) opens the `javap:` URI the
 * backend disassembles into a read-only buffer, and the Build Module offer
 * the missing / stale case raises is the same `build.buildModule` action the
 * Build menu runs. The module directory heuristic follows the reference's
 * `jvmModuleDir` (`platform/javaLaunch.ts:198`), reduced to what the port can
 * ask: the part before `src/{main,test}/…`, else the working directory of the
 * closest Maven / Gradle run configuration (`run_configs`).
 *
 * Left out on purpose: the reference's virtual-document cache invalidation
 * and `closePath` re-open (this shell opens a fresh `doc_open_virtual` answer
 * every time), and its caret-sync wait (the port's editor holds one buffer,
 * so its stored text is what the backend has).
 */
import { registerActions, runAction } from "../platform/actions";
import { call, invoke, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { caretPosition, openDocument } from "../editor/EditorArea";
import { appendAndFocus } from "../editor/tabs";
import type { OutlineItem } from "../panels/structureView";

/** The outline kinds a class file is named after, as the reference's `TYPES`. */
const TYPES = new Set(["class", "interface", "struct", "enum"]);

const IDENTIFIER = /^[\p{L}_$][\p{L}\p{N}_$]*$/u;

const contains = (item: OutlineItem, pos: { line: number; col: number }) =>
  (item.range.start.line < pos.line || (item.range.start.line === pos.line && item.range.start.col <= pos.col)) &&
  (pos.line < item.range.end.line || (pos.line === item.range.end.line && pos.col <= item.range.end.col));

/**
 * The types around `pos`, outermost first, as javac names their class files.
 * A local or anonymous class inside a method shows its enclosing type
 * instead, exactly as the reference's `enclosingTypes` does.
 */
export function enclosingTypes(outline: readonly OutlineItem[], pos: { line: number; col: number }): string[] {
  const names: string[] = [];
  let items = outline;
  for (;;) {
    const item = items.find((i) => contains(i, pos));
    if (!item || !TYPES.has(item.kind)) return names;
    // jdtls may name a generic type with its parameters (`Box<T>`).
    const name = item.name.replace(/<.*$/, "").trim();
    if (!IDENTIFIER.test(name)) return names;
    names.push(name);
    items = item.children;
  }
}

/** `pkg.Outer$Inner`: the package declared in `text` and the type chain. */
export function binaryName(text: string, types: readonly string[]): string {
  const pkg = /^\s*package\s+([\p{L}\p{N}_$.]+)\s*;/mu.exec(text)?.[1];
  const nested = types.join("$");
  return pkg ? `${pkg}.${nested}` : nested;
}

type RunConfig = { kind: string; cwd: string | null } & Record<string, unknown>;

/**
 * Module directory of a JVM source, as the reference's `jvmModuleDir`: the
 * part before `src/{main,test}/…`, else the working directory of the closest
 * Maven / Gradle configuration.
 */
export function moduleDir(relPath: string, configs: readonly RunConfig[]): string {
  const m = /^(?:(.*)\/)?src\/(?:main|test|[\w-]+)\/(?:java|kotlin|scala|groovy)\//.exec(relPath);
  if (m) return m[1] ?? "";
  const cwds = configs
    .filter((c) => c.kind === "maven" || c.kind === "gradle")
    .map((c) => (c.cwd ?? "").replace(/^\.\/?/, "").replace(/\/+$/, ""))
    .filter((cwd) => !cwd || relPath.startsWith(cwd + "/"))
    .sort((a, b) => b.length - a.length);
  return cwds[0] ?? "";
}

/** Show Bytecode's document of a compiled class: `javap:<hex of its JSON>/<Class>.javap`. */
export function bytecodeUri(module: string, classFile: string, binaryName: string): string {
  const bytes = new TextEncoder().encode(JSON.stringify({ module, classFile, binaryName }));
  const encoded = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `javap:${encoded}/${encodeURIComponent(binaryName.slice(binaryName.lastIndexOf(".") + 1))}.javap`;
}

/** The reference's `offerBuild`: the class file is missing or stale, so a build is needed. */
function offerBuild(title: string, path: string) {
  notify({
    kind: "warn",
    text: title,
    actions: [
      {
        label: "Build Module",
        run: () => void runAction("build.buildModule", path),
      },
    ],
  });
}

/** A wire `DocumentInfo`, as `doc_open_virtual` answers it, into a read-only tab. */
type VirtualDoc = {
  id: number;
  path: string;
  text: string;
  version: number;
  language: string;
  encoding?: string;
  lineEnding?: string;
  readOnly?: boolean;
};

async function showBytecode() {
  const doc = openDocument();
  if (!doc || doc.page || doc.viewer || !/\.java$/i.test(doc.path)) {
    notify({ kind: "info", text: "Show Bytecode works on a Java source file" });
    return;
  }
  try {
    const outline = await call(invoke<OutlineItem[]>("doc_outline", { doc: doc.id }));
    const types = enclosingTypes(outline, await caretPosition());
    if (!types.length) {
      notify({ kind: "info", text: "No class at the caret to show the bytecode of" });
      return;
    }
    const binary = binaryName(doc.text, types);
    const relPath = doc.path;
    const configs = await call(invoke<RunConfig[]>("run_configs"));
    const module = moduleDir(relPath, configs);
    const test = /(^|\/)src\/test\//.test(relPath);
    const found = await call(
      invoke<{ kind: "found"; path: string; stale: boolean } | { kind: "missing" }>("java_class_file", {
        module,
        test,
        source: doc.path,
        binaryName: binary,
        request: nextRequestId(),
      }),
    );
    const name = types.join("$");
    if (found.kind === "missing") {
      offerBuild(`${name} is not compiled yet`, doc.path);
      return;
    }
    if (found.stale) {
      offerBuild(`${name} changed since it was compiled`, doc.path);
      return;
    }
    // The backend disassembles the class into this read-only virtual document.
    const vd = await call(invoke<VirtualDoc>("doc_open_virtual", { uri: bytecodeUri(module, found.path, binary) }));
    appendAndFocus({
      id: vd.id,
      path: vd.path,
      text: vd.text,
      version: vd.version,
      language: vd.language,
      dirty: false,
      readOnly: true,
      encoding: vd.encoding,
      lineEnding: vd.lineEnding,
    });
  } catch (e) {
    notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
  }
}

/** Registers the View menu's Show Bytecode entry; the returned disposer removes it. */
export function registerShowBytecode(): () => void {
  return registerActions([{ id: "view.showBytecode", title: "Show Bytecode", run: showBytecode }]);
}
