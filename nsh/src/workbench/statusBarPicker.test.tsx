/**
 * The status bar's Line Separator and File Encoding pickers: the reference's
 * LineEndingStatus and EncodingStatus are buttons that open menus
 * (`src/editor/core/view/StatusItems.tsx:588-624` and `628-785`). This port
 * drew the labels as plain text; the Line Separator item is pressable over
 * the shell's file.lineSeparators.* actions, and the File Encoding item opens
 * the reference's twelve ENCODING_CHOICES plus its Add/Remove UTF-8 BOM
 * command, over `doc_set_encoding` / `doc_set_bom` / `doc_remember_encoding`.
 *
 * The harness scripts the wire, so a pick's wire call is asserted from the
 * frames the app sent, as `compareRevisions.test.tsx` does.
 */
import { expect, open, test } from "nsh/test";

/** The reference's twelve display names (`editorSettings.ts:559-571`). */
const ENCODING_LABELS = [
  "UTF-8",
  "UTF-16LE",
  "UTF-16BE",
  "GBK",
  "GB18030",
  "Big5",
  "Shift_JIS",
  "EUC-KR",
  "windows-1252",
  "ISO-8859-1",
  "ISO-8859-15",
  "KOI8-R",
];

async function harness() {
  const app = await open("../../statusBarPickerHarness.tsx", { width: 1200, height: 800, platform: "macos" });
  await app.waitFor("id:picker-ready");
  await app.waitFor("id:statusbar");
  return app;
}

/** The JSON args of every `cmd` frame the app sent, in send order. */
function sent(app: Awaited<ReturnType<typeof harness>>, cmd: string): unknown[] {
  return app
    .texts()
    .filter((text) => text.startsWith(`${cmd} `))
    .map((text) => JSON.parse(text.slice(cmd.length + 1)));
}

test("the line-ending item is pressable and opens the reference's menu", async () => {
  const app = await harness();

  // A pressable item, not plain text: the reference's own widget is a button.
  await app.press("label:Line Separator");
  await app.waitFor("text:Windows (\\r\\n)");
  expect(app.shows("text:Unix and macOS (\\n)")).toBe(true);
  expect(app.shows("text:Classic Mac OS (\\r)")).toBe(true);
});

test("the encoding item is pressable and opens the reference's twelve choices plus the BOM command", async () => {
  const app = await harness();

  // The item shows the reference's display name for the current encoding.
  expect(app.shows("text:UTF-8")).toBe(true);
  await app.press("label:File Encoding");
  await app.waitFor(`text:${ENCODING_LABELS[0]}`);
  for (const label of ENCODING_LABELS) expect(app.shows(`text:${label}`)).toBe(true);
  // The reference's Add UTF-8 BOM command, offered on a UTF-8 buffer.
  expect(app.shows("text:Add UTF-8 BOM")).toBe(true);
});

test("picking an encoding calls doc_set_encoding and keeps the choice for the file", async () => {
  const app = await harness();

  await app.press("label:File Encoding");
  await app.waitFor("text:ISO-8859-15");
  await app.press("text:ISO-8859-15");
  // The item relabels from the answer, as the reference's model.setMeta does.
  await app.waitUntil(() => !app.shows("text:UTF-8") || app.shows("text:ISO-8859-15"));
  // The wire call the pick made: convert (not reload), then the keep.
  const calls = sent(app, "doc_set_encoding");
  expect(calls[calls.length - 1]).toMatchObject({ doc: 3, encoding: "iso-8859-15", reload: false });
  expect(sent(app, "doc_remember_encoding").length).toBeGreaterThan(0);
});

test("the BOM command calls doc_set_bom with the buffer's BOM state", async () => {
  const app = await harness();

  await app.press("label:File Encoding");
  await app.waitFor("text:Add UTF-8 BOM");
  await app.press("text:Add UTF-8 BOM");
  await app.waitFor("text:UTF-8 BOM");
  const calls = sent(app, "doc_set_bom");
  expect(calls[calls.length - 1]).toMatchObject({ doc: 3, hasBom: true });
});
