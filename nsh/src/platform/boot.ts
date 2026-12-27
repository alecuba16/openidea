/**
 * Starts the `openidea-server` a packaged app ships, so a double-click on the
 * app brings up the whole IDE. `nsh.json` `assets` puts the binary and the web
 * directory inside the bundle, and `process.spawn` runs what the app ships
 * without a grant. A server someone else named (`OPENIDEA_SERVER`, the host's
 * params) is used as it is, and a development build ships no assets, so it
 * starts none.
 *
 * The web directory needs no flag: `default_web_dir` takes a `dist` beside the
 * executable, which is where the bundle's `worker/dist` lands. An `asset:/`
 * argument would not do, as those name files, not directories.
 */
import process, { type ChildProcess } from "process";
import { appInfo } from "nsh";
import { namedServer, setBundledServer } from "./ipc";

const SERVER = "asset:/worker/openidea-server";
/** The line the server prints once it listens, with the port `--port 0` picked. */
const LISTENING = /listening on http:\/\/\S+:(\d+)/;
const START_MS = 20000;
/** Start-up output kept for the error a server that dies gets. */
const TAIL = 20;

/** The port in the server's start-up line, or `null` for any other line. */
export function parseListeningPort(line: string): number | null {
  const match = LISTENING.exec(line);
  if (!match) return null;
  const port = Number(match[1]);
  return Number.isInteger(port) && port > 0 ? port : null;
}

/** A recent project as `recent_projects` lists it. */
export type RecentEntry = {
  path?: string | null;
  openedAtMs?: number | null;
  missing?: boolean | null;
};

/** The newest recent project still on disk, or `null` when there is none. */
export function newestRecentPath(items: RecentEntry[]): string | null {
  const live = items.filter((p) => typeof p.path === "string" && p.path && !p.missing);
  live.sort((a, b) => (b.openedAtMs ?? 0) - (a.openedAtMs ?? 0));
  return live[0]?.path ?? null;
}

/** The welcome screen's one line: the connection is not up yet, or nothing is open. */
export function welcomeText(connection: string, failed: boolean): string {
  // A connected backend whose project answer is still pending (a macOS privacy
  // prompt on the folder, say) is not `connecting`: nothing is open yet.
  if (failed || connection === "connected") return "No project open";
  return "Connecting to openidea-server…";
}

/**
 * Waits for boot work that must not hold the window, and gives up after `ms`.
 *
 * The shell paints nothing until its boot steps answer, so one command the
 * backend never answers left the window on its welcome screen for good. Work
 * that outlives the wait keeps its own promise: a later answer still reaches
 * its continuation (the project opens once the prompt is answered). A real
 * failure still reaches the caller; only the wait gives up.
 */
export async function within<T>(work: Promise<T>, ms: number): Promise<T | null> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const timer = setTimeout(() => {
      if (settled) return;
      settled = true;
      resolve(null);
    }, ms);
    work.then(
      (value) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolve(value);
      },
      (e) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        reject(e);
      },
    );
  });
}

/** Waits for the port the server picked, or rejects with its output. */
function listeningPort(child: ChildProcess): Promise<number> {
  return new Promise((resolve, reject) => {
    const tail: string[] = [];
    let settled = false;
    const stop = () => {
      settled = true;
      clearTimeout(timer);
    };
    const timer = setTimeout(() => {
      if (settled) return;
      stop();
      child.kill();
      reject(new Error(`openidea-server did not listen within ${START_MS / 1000}s: ${tail.join(" | ")}`));
    }, START_MS);
    child.on("stderr", (line) => {
      if (settled) {
        console.log(`openidea-server: ${line}`);
        return;
      }
      const port = parseListeningPort(line);
      if (port !== null) {
        stop();
        resolve(port);
        return;
      }
      tail.push(line);
      if (tail.length > TAIL) tail.shift();
    });
    child.on("stdout", (line) => console.log(`openidea-server: ${line}`));
    child.on("exit", (result) => {
      if (settled) return;
      stop();
      const status = result.error ?? result.code ?? result.signal ?? "no status";
      reject(new Error(`openidea-server stopped (${status}): ${tail.join(" | ")}`));
    });
  });
}

/**
 * Starts the bundled server and points the client at it; resolves `true` when
 * this app runs its own backend, so it may also reopen the last project.
 */
export async function ensureBundledServer(): Promise<boolean> {
  if (namedServer() || appInfo().development) return false;
  // The token is this launch's: the port is ephemeral and nothing else may
  // talk to the backend the window is using.
  const token = crypto.randomUUID();
  let child: ChildProcess;
  try {
    child = process.spawn(SERVER, ["--web", "--host", "127.0.0.1", "--port", "0", "--token", token], {
      stdin: "null",
      lines: true,
    });
  } catch (e) {
    // `nsh run` and tests have no assets: the app then reports the server it
    // finds missing instead of failing here.
    console.warn(`openidea-server: cannot start the bundled server: ${e instanceof Error ? e.message : String(e)}`);
    return false;
  }
  const port = await listeningPort(child);
  setBundledServer(`http://127.0.0.1:${port}`, token);
  return true;
}
