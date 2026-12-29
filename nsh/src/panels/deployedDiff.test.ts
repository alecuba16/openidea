/**
 * The deployed comparison's pure rules: the entry lookup, the relative path,
 * the size gate, the binary sniff on the decoded remote head, and the text
 * decode, each pinned against the reference's own numbers and names.
 */
import { expect, test } from "nsh/test";
import {
  PREVIEW_LIMIT,
  decodeRemoteText,
  defaultSyncAction,
  deployedTitle,
  findSyncEntry,
  hasRemote,
  initialSyncChoices,
  localLabel,
  looksBinary,
  relativePath,
  remoteLabel,
  syncChoices,
  syncSteps,
  tooLarge,
  type SyncEntry,
} from "./deployedDiff";

const entry = (over: Partial<SyncEntry> = {}): SyncEntry => ({
  path: "src/main.rs",
  remotePath: "/srv/src/main.rs",
  local: { size: 12, mtime: 100 },
  remote: { size: 12, mtime: 90 },
  status: "different",
  ...over,
});

test("the entry lookup matches the relative path on a local side, as compareWithServer does", () => {
  const entries = [
    entry({ path: "src/lib.rs" }),
    entry({ path: "src/main.rs", local: null, status: "remoteOnly" }),
    entry({ path: "src/main.rs" }),
  ];
  // The remoteOnly row has no local side, so the second src/main.rs is the match.
  expect(findSyncEntry(entries, "src/main.rs")?.local?.size).toBe(12);
  expect(findSyncEntry(entries, "src/other.rs")).toBe(null);
});

test("relativePath keeps an outside path whole, as the reference's helper does", () => {
  expect(relativePath("/p", "/p/src/a.rs")).toBe("src/a.rs");
  expect(relativePath("/p", "/elsewhere/a.rs")).toBe("/elsewhere/a.rs");
});

test("the size gate refuses a side over the reference's 8 MiB preview limit", () => {
  expect(tooLarge(entry({ local: { size: PREVIEW_LIMIT, mtime: null } }))).toBe(false);
  expect(tooLarge(entry({ local: { size: PREVIEW_LIMIT + 1, mtime: null } }))).toBe(true);
  expect(tooLarge(entry({ remote: { size: PREVIEW_LIMIT + 1, mtime: null } }))).toBe(true);
});

test("the binary sniff mirrors the backend's looks_binary on the remote head", () => {
  const text = new TextEncoder().encode('fn main() {}\nlet s = "a\\u{0}b";');
  expect(looksBinary(text)).toBe(false);
  // A NUL byte inside the first 8 KiB marks binary, the backend's own probe case.
  const binary = new Uint8Array([0x00, 0x01, 0x02, 0x03, 0x00, 0x00, 0xff, 0x10]);
  expect(looksBinary(binary)).toBe(true);
  // A UTF-16 LE BOM is text, not binary.
  expect(looksBinary(new Uint8Array([0xff, 0xfe, 0x41, 0x00]))).toBe(false);
  // ASCII-heavy UTF-16 without a BOM sniffs as UTF-16, not binary.
  const utf16 = new Uint8Array(64);
  for (let i = 0; i < 64; i += 2) utf16[i] = 0x41;
  expect(looksBinary(utf16)).toBe(false);
  // A NUL only past the 8 KiB sniff window does not decide the head.
  const long = new TextEncoder().encode("A".repeat(9 * 1024));
  long[9 * 1024 - 1] = 0;
  expect(looksBinary(long)).toBe(false);
});

test("the labels keep the reference's Local/server naming, including the missing sides", () => {
  expect(localLabel(entry())).toBe("Local: src/main.rs");
  expect(localLabel(entry({ local: null }))).toBe("Local: (does not exist)");
  expect(remoteLabel(entry(), "Production")).toBe("Production: /srv/src/main.rs");
  expect(remoteLabel(entry(), "")).toBe("/srv/src/main.rs: /srv/src/main.rs");
  expect(remoteLabel(entry({ remote: null }), "Production")).toBe("Production: (does not exist)");
});

test("the caption and the remote gate read the entry as the reference does", () => {
  expect(deployedTitle(entry())).toBe("src/main.rs");
  expect(hasRemote(entry())).toBe(true);
  expect(hasRemote(entry({ remote: null }))).toBe(false);
});

test("decodeRemoteText keeps valid UTF-8 and honours the BOMs the backend honours", () => {
  expect(decodeRemoteText(new TextEncoder().encode("fn main() {}"))).toBe("fn main() {}");
  // The backend's decode strips a UTF-8 BOM; so does the shell's decode.
  expect(decodeRemoteText(new Uint8Array([0xef, 0xbb, 0xbf, 0x41, 0x42]))).toBe("AB");
  // UTF-16 LE with its BOM decodes as text, the same sniff the binary gate uses.
  expect(decodeRemoteText(new Uint8Array([0xff, 0xfe, 0x41, 0x00, 0x42, 0x00]))).toBe("AB");
});

test("the sync rules read each status as the reference's model does", () => {
  const side = (path: string, status: SyncEntry["status"], local: boolean, remote: boolean): SyncEntry => ({
    path,
    remotePath: `/srv/${path}`,
    local: local ? { size: 1, mtime: 1 } : null,
    remote: remote ? { size: 2, mtime: 2 } : null,
    status,
  });
  expect(defaultSyncAction("localOnly")).toBe("upload");
  expect(defaultSyncAction("localNewer")).toBe("upload");
  expect(defaultSyncAction("different")).toBe("upload");
  expect(defaultSyncAction("remoteOnly")).toBe("download");
  expect(defaultSyncAction("remoteNewer")).toBe("download");
  expect(defaultSyncAction("same")).toBe("skip");
  expect(syncChoices(side("a", "localOnly", true, false))).toEqual(["skip", "upload", "deleteLocal"]);
  expect(syncChoices(side("b", "remoteOnly", false, true))).toEqual(["skip", "download", "deleteRemote"]);
  expect(initialSyncChoices([side("a", "localOnly", true, false), side("b", "same", true, true)])).toEqual({
    a: "upload",
    b: "skip",
  });
  expect(
    syncSteps({
      ...initialSyncChoices([side("a", "localOnly", true, false), side("b", "same", true, true)]),
      b: "deleteRemote",
    }),
  ).toEqual([
    { path: "a", action: "upload" },
    { path: "b", action: "deleteRemote" },
  ]);
});
