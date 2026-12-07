// Writes crates/ide-gpui/src/platform/keymaps/presets.json, the preset
// keymaps the GPUI workbench embeds via include_str!, from the TS presets in
// src/platform/keymaps.
//
//   node scripts/gen-gpui-keymaps.ts

import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const KEYMAPS_DIR = fileURLToPath(new URL("../src/platform/keymaps", import.meta.url));
const OUT = fileURLToPath(new URL("../crates/ide-gpui/src/platform/keymaps/presets.json", import.meta.url));

const vars = {
  "intellij-macos": "intellijMacos",
  "intellij-windows": "intellijWindows",
  "vscode-macos": "vscodeMacos",
  "eclipse-macos": "eclipseMacos",
  "eclipse-windows": "eclipseWindows",
  "netbeans-macos": "netbeansMacos",
  "netbeans-windows": "netbeansWindows",
  "visualstudio-macos": "visualStudioMacos",
  "visualstudio-windows": "visualStudioWindows",
  "resharper-macos": "resharperMacos",
  "resharper-windows": "resharperWindows",
};

const cache: Record<string, Record<string, string[]>> = {};
function load(name: string): Record<string, string[]> {
  if (cache[name]) return cache[name];
  const src = readFileSync(`${KEYMAPS_DIR}/${name}.ts`, "utf8");
  const m = src.match(/export const (\w+)[^=]*=([\s\S]*?);\s*$/);
  if (!m) throw new Error(`no export found in ${name}.ts`);
  const env: Record<string, Record<string, string[]>> = {};
  for (const d of src.matchAll(/import \{ (\w+) \} from "\.\/([\w-]+)";/g)) {
    env[d[1]!] = load(d[2]!);
  }
  if (name === "vscode-windows") {
    // "VS Code (Windows)" is the macOS preset with ⌘ read as Ctrl; a stroke
    // that already uses Ctrl has no Windows spelling and is dropped.
    const withCtrl = (binding: string): string | null => {
      const strokes = binding.split(" ").map((s) => {
        const parts = s.split("+");
        if (parts.includes("Meta") && parts.includes("Ctrl")) return null;
        return parts.map((p) => (p === "Meta" ? "Ctrl" : p)).join("+");
      });
      return strokes.includes(null) ? null : strokes.join(" ");
    };
    const translated = Object.fromEntries(
      Object.entries(load("vscode-macos")).map(([id, keys]) => [
        id,
        keys.map(withCtrl).filter((k: string | null): k is string => k !== null),
      ]),
    );
    const body = m[2]!.replace(/\.\.\.translated,/g, "");
    cache[name] = { ...translated, ...eval(`(${body})`) };
    return cache[name]!;
  }
  const arg = JSON.stringify(env);
  cache[name] = eval(`(function(){ const {${Object.keys(env).join(",")}} = ${arg}; return (${m[2]}); })`)();
  return cache[name]!;
}

const out: Record<string, Record<string, string[]>> = {};
for (const name of [...Object.keys(vars), "vscode-windows"]) out[name] = load(name);
writeFileSync(OUT, JSON.stringify(out, null, 1) + "\n");
for (const [preset, map] of Object.entries(out)) console.log(`${preset}: ${Object.keys(map).length} actions`);
