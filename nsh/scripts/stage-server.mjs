// Copies the built backend next to the app so `nsh package` ships it: `nsh.json`
// `assets` lists `worker/openidea-server`, and the app starts it on launch.
//
//   cargo build --release -p ide-host --bin openidea-server
//   node nsh/scripts/stage-server.mjs
//   cd nsh && nsh package --target macos --sign -
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../..");
const target = resolve(here, "../worker/openidea-server");
// Release first: the debug binary is several times larger and slower to start.
const candidates = ["release", "debug"].map((profile) =>
  resolve(repo, `target/${profile}/openidea-server${process.platform === "win32" ? ".exe" : ""}`),
);
const source = candidates.find((path) => existsSync(path));
if (!source) {
  console.error(`stage-server: no openidea-server built. Looked in:\n  ${candidates.join("\n  ")}`);
  process.exit(1);
}
mkdirSync(dirname(target), { recursive: true });
copyFileSync(source, target);
const { size } = statSync(target);
console.log(`stage-server: ${source} -> ${target} (${(size / 1024 / 1024).toFixed(0)} MB)`);
