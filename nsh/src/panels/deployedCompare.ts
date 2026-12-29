/**
 * The reads of the deployed comparison: the settings' server record, the
 * `FsConnection` it maps to, and the remote copy's bytes through
 * `remote_read_bytes`, the reference's `compareWithServer` + `openPreview`
 * reduced to the wire. Everything that can be judged without a request lives
 * in `deployedDiff.ts`.
 *
 * The reference reads its remote copy through `remote_open` + `fs_read_text`,
 * which downloads into the Remote Host edit cache; `remote_read_bytes` is the
 * same read without that write and without a save race, so it is the one used
 * here. The reference's `withSsh` host-key prompt has no surface in this shell,
 * so an unanswered host key fails the comparison with the server's error.
 */
import { call, invoke, nextRequestId } from "../platform/ipc";
import {
  PREVIEW_LIMIT,
  decodeRemoteText,
  deployedTitle,
  findSyncEntry,
  looksBinary,
  relativePath,
  tooLarge,
  type SyncEntry,
} from "./deployedDiff";

export type FsConnection =
  | { kind: "sftp"; ssh: string }
  | { kind: "ftp"; server: string; secure: boolean; ftp: FtpConnection }
  | { kind: "local" };

/** The backend's `FtpConnection`, as the settings carry it. */
export type FtpConnection = { host: string; port: number | null; user: string; passive: boolean };

/** A deployment server the settings answer, the record the reference validates. */
export type DeployServer = {
  id: string;
  name: string;
  kind: "sftp" | "ftp" | "ftps" | "local";
  sshConfig: string;
  ftp: FtpConnection;
};

export type DeploymentSettings = {
  servers: DeployServer[];
  defaultServer?: string | null;
};

/** The settings' deployment block, as `settings_get` answers it. */
export async function deploymentSettings(): Promise<DeploymentSettings> {
  const settings = await call(invoke<{ deployment: DeploymentSettings }>("settings_get"));
  return settings.deployment;
}

/**
 * The connection a server's settings mean, the reference's `deploymentConnection`:
 * an SSH configuration for SFTP, the server's own login for FTP/FTPS (the
 * backend reads the saved password by that id), this machine for local.
 */
export function deploymentConnection(server: DeployServer): FsConnection | null {
  switch (server.kind) {
    case "local":
      return { kind: "local" };
    case "sftp":
      return server.sshConfig ? { kind: "sftp", ssh: server.sshConfig } : null;
    case "ftp":
    case "ftps":
      return server.ftp.host.trim()
        ? { kind: "ftp", server: server.id, secure: server.kind === "ftps", ftp: server.ftp }
        : null;
  }
}

/** `fs_probe`'s answer for a local file. */
type FileProbe = { size: number; binary: boolean; tooLarge: boolean };

/**
 * The comparison of one local file with `server`, as the reference's
 * `compareWithServer` + `openPreview` run it, answering the texts the diff
 * draws plus the labels the reference names. The refusal shapes carry the
 * reference's own notices.
 */
export type DeployedPreview =
  | {
      kind: "text";
      local: string;
      remote: string;
      localLabel: string;
      remoteLabel: string;
      /** The entry's project-relative path, the reference's diff title. */
      title: string;
    }
  | { kind: "noCoverage" }
  | { kind: "binary" }
  | { kind: "tooLarge" }
  | { kind: "noConnection" };

/**
 * Compares `path` with its copy on `server`: the entry `deploy_compare`
 * answers for it, both files' binary and size gates, then the remote text
 * through `remote_read_bytes`. Every part is the real wire; a server whose
 * settings carry no usable connection answers `noConnection` rather than a
 * comparison against invented text.
 */
export async function compareWithServer(server: DeployServer, root: string, path: string): Promise<DeployedPreview> {
  const connection = deploymentConnection(server);
  if (!connection) return { kind: "noConnection" };
  const entries = await call(
    invoke<SyncEntry[]>("deploy_compare", { path, server: server.id, request: nextRequestId() }),
  );
  const entry = findSyncEntry(entries, relativePath(root, path));
  if (!entry) return { kind: "noCoverage" };
  if (tooLarge(entry)) return { kind: "tooLarge" };
  const probe = await call(invoke<FileProbe>("fs_probe", { path }));
  if (probe.binary) return { kind: "binary" };
  if (probe.tooLarge || probe.size > PREVIEW_LIMIT) return { kind: "tooLarge" };
  let remote = "";
  if (entry.remote) {
    const base64 = await call(
      invoke<string>("remote_read_bytes", { connection, path: entry.remotePath, maxBytes: PREVIEW_LIMIT }),
    );
    const bytes = decodeBase64(base64);
    if (looksBinary(bytes)) return { kind: "binary" };
    const decoded = decodeRemoteText(bytes);
    if (decoded === null) return { kind: "binary" };
    remote = decoded;
  }
  const local = await call(invoke<string>("fs_read_text", { path }));
  return {
    kind: "text",
    local,
    remote,
    localLabel: entry.local ? `Local: ${entry.path}` : "Local: (does not exist)",
    remoteLabel: `${server.name || server.id}: ${entry.remote ? entry.remotePath : "(does not exist)"}`,
    title: deployedTitle(entry),
  };
}

/** `remote_read_bytes`' base64, decoded the same way the hex viewer decodes pages. */
function decodeBase64(data: string): Uint8Array {
  const bin = atob(data);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}
