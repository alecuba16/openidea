/**
 * The Compare window's deployed comparison: one local file against its copy on
 * a deployment server, the reference's `compareWithServer` + `openPreview`
 * without the wire. This module owns the pure rules; the reads live in
 * `deployedCompare.ts`, the tab in `compare.tsx`.
 *
 * The reference downloads the remote copy into an edit-cache file
 * (`remote_open` + `fs_read_text`); this port reads it atomically through
 * `remote_read_bytes` (base64, no cache write, no save race), so the base64
 * decode and the binary sniff of the decoded head belong here too.
 */

/** The reference's preview limit (`comparison.ts`): larger files are refused. */
export const PREVIEW_LIMIT = 8 * 1024 * 1024;

/** The backend's own binary sniff window (`ide-vfs/src/encoding.rs` `SNIFF_LEN`). */
const SNIFF_LEN = 8 * 1024;

type FileStamp = { size: number; mtime: number | null } | null;

/** One file of a `deploy_compare` answer, the wire's `SyncEntry`. */
export type SyncEntry = {
  /** Project-relative, `/`-separated. */
  path: string;
  remotePath: string;
  local: FileStamp;
  remote: FileStamp;
  status: "localOnly" | "remoteOnly" | "localNewer" | "remoteNewer" | "different" | "same";
};

/** The entry a file's comparison uses, as the reference's `compareWithServer` finds it. */
export function findSyncEntry(entries: readonly SyncEntry[], relPath: string): SyncEntry | null {
  return entries.find((entry) => entry.path === relPath && entry.local) ?? null;
}

/** `path` relative to `root`, as the reference's `relativePath` reads it. */
export function relativePath(root: string, path: string): string {
  return path.startsWith(`${root}/`) ? path.slice(root.length + 1) : path;
}

/** The preview's first gate, the reference's own: either side over the limit. */
export function tooLarge(entry: SyncEntry): boolean {
  return Math.max(entry.local?.size ?? 0, entry.remote?.size ?? 0) > PREVIEW_LIMIT;
}

/**
 * Whether `bytes` looks binary: the backend's `looks_binary` head test, so the
 * remote side is judged by the same rule that gates the local side's `fs_probe`.
 * A BOM wins, a NUL byte in the first 8 KiB loses it, and an ASCII-heavy even
 * NUL pattern is UTF-16, not binary.
 */
export function looksBinary(bytes: Uint8Array): boolean {
  const sample = bytes.subarray(0, Math.min(bytes.length, SNIFF_LEN));
  if (bomEncoding(sample) !== null) return false;
  if (!sample.includes(0)) return false;
  return utf16Encoding(sample) === null;
}

/** The label of the local side, the reference's `Local: …` naming. */
export function localLabel(entry: SyncEntry): string {
  return entry.local ? `Local: ${entry.path}` : "Local: (does not exist)";
}

/** The label of the remote side, the reference's `<server>: <remotePath>` naming. */
export function remoteLabel(entry: SyncEntry, serverName: string): string {
  const name = serverName || entry.remotePath;
  return `${name}: ${entry.remote ? entry.remotePath : "(does not exist)"}`;
}

/** The tab's caption, `entry.path` in the reference's diff title. */
export function deployedTitle(entry: SyncEntry): string {
  return entry.path;
}

/** The choice a row starts with, the reference's `defaultSyncAction`. */
export type SyncChoice = "skip" | "upload" | "download" | "deleteRemote" | "deleteLocal";

/** The step `deploy_sync` takes, the wire's `SyncStep`. */
export type SyncStep = { path: string; action: Exclude<SyncChoice, "skip"> };

/** The choice each status means, as the reference's `defaultSyncAction` reads it. */
export function defaultSyncAction(status: SyncEntry["status"]): SyncChoice {
  switch (status) {
    case "localOnly":
    case "localNewer":
    case "different":
      return "upload";
    case "remoteOnly":
    case "remoteNewer":
      return "download";
    case "same":
      return "skip";
  }
}

/** The actions a row offers, deleting needs the file on that side. */
export function syncChoices(entry: Pick<SyncEntry, "local" | "remote">): SyncChoice[] {
  const out: SyncChoice[] = ["skip"];
  if (entry.local) out.push("upload");
  if (entry.remote) out.push("download");
  if (entry.remote) out.push("deleteRemote");
  if (entry.local) out.push("deleteLocal");
  return out;
}

/** Every row's first choice, the reference's `initialSyncChoices`. */
export function initialSyncChoices(entries: readonly SyncEntry[]): Record<string, SyncChoice> {
  return Object.fromEntries(entries.map((e) => [e.path, defaultSyncAction(e.status)]));
}

/** The steps to send to `deploy_sync`, skipped rows left out, as the reference's `syncSteps`. */
export function syncSteps(choices: Record<string, SyncChoice>): SyncStep[] {
  return Object.entries(choices)
    .filter((choice): choice is [string, SyncStep["action"]] => choice[1] !== "skip")
    .map(([path, action]) => ({ path, action }));
}

/** Whether the comparison can read the remote side at all. */
export function hasRemote(entry: SyncEntry): boolean {
  return entry.remote !== null;
}

/**
 * Decodes the remote copy's bytes the way `fs_read_text` decodes a local file:
 * BOM-aware, UTF-16 when its head sniffs as UTF-16, else UTF-8. Binary heads
 * answer null, the preview's binary notice instead of mojibake.
 */
export function decodeRemoteText(bytes: Uint8Array): string | null {
  const bom = bomEncoding(bytes);
  if (bom === "utf-8") return new TextDecoder("utf-8").decode(bytes.subarray(3));
  if (bom === "utf-16be") return new TextDecoder("utf-16be").decode(bytes.subarray(2));
  if (bom === "utf-16le") return new TextDecoder("utf-16le").decode(bytes.subarray(2));
  const sample = bytes.subarray(0, Math.min(bytes.length, SNIFF_LEN));
  if (sample.includes(0)) {
    const sniffed = utf16Encoding(sample);
    if (!sniffed) return null;
    return new TextDecoder(sniffed).decode(bytes);
  }
  return new TextDecoder("utf-8").decode(bytes);
}

function bomEncoding(head: Uint8Array): string | null {
  if (head.length >= 3 && head[0] === 0xef && head[1] === 0xbb && head[2] === 0xbf) return "utf-8";
  if (head.length >= 2 && head[0] === 0xfe && head[1] === 0xff) return "utf-16be";
  if (head.length >= 2 && head[0] === 0xff && head[1] === 0xfe) return "utf-16le";
  return null;
}

/**
 * The backend's `sniff_utf16`: an ASCII-heavy UTF-16 sample has most high bytes
 * zero and essentially no low byte zero, in either byte order.
 */
function utf16Encoding(sample: Uint8Array): string | null {
  if (sample.length < 4) return null;
  const pairs = Math.floor(sample.length / 2);
  let even = 0;
  let odd = 0;
  for (let i = 0; i < pairs * 2; i += 1) {
    if (sample[i] === 0) {
      if (i % 2 === 0) even += 1;
      else odd += 1;
    }
  }
  const threshold = Math.floor((pairs * 3) / 5);
  if (odd >= threshold && even * 50 <= pairs) return "utf-16le";
  if (even >= threshold && odd * 50 <= pairs) return "utf-16be";
  return null;
}
