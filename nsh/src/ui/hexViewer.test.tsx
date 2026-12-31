/**
 * The hex view's rendering: a row must show the bytes its offset names, and a
 * page that arrives after the rows were drawn must fill them. The live app
 * kept rows 0 to 31 blank while showing 32 on, because the rows were drawn
 * before the answer and never redrawn with it.
 */
import { expect, test } from "nsh/test";
import {
  decodeBase64,
  formatOffset,
  headerLabels,
  hexByte,
  offsetDigits,
  rowBytes,
  asciiChar,
  shownRows,
  pagesForRows,
  rowSource,
} from "./hexViewer";

const BYTES_PER_ROW = 16;
const PAGE_SIZE = 64 * 1024;

test("rowBytes reads the row's own bytes out of its page", () => {
  const page = new Uint8Array(PAGE_SIZE);
  for (let i = 0; i < 1024; i += 1) page[i] = i % 256;
  const pages = new Map([[0, page]]);
  const row = rowBytes(pages, 2, 1024)!;
  expect([...row].slice(0, 4).map(hexByte)).toEqual(["20", "21", "22", "23"]);
  expect([...row].length).toBe(BYTES_PER_ROW);
});

test("a row whose page has not arrived says nothing rather than zeros", () => {
  expect(rowBytes(new Map(), 0, 1024)).toBe(null);
});

test("a short last row stops at the file's end", () => {
  const page = new Uint8Array(PAGE_SIZE);
  const pages = new Map([[0, page]]);
  const row = rowBytes(pages, 1, 20)!;
  expect([...row].length).toBe(4);
});

test("offsets are at least 8 hex digits and grow for large files", () => {
  expect(formatOffset(0, offsetDigits(1024))).toBe("00000000");
  expect(formatOffset(32, offsetDigits(1024))).toBe("00000020");
  // Past 4 GiB the last offset needs a ninth digit.
  expect(offsetDigits(0x1_0000_0000_0)).toBe(9);
});

test("a byte is two upper-case hex digits and ascii keeps only the printable", () => {
  expect(hexByte(0x0a)).toBe("0A");
  expect(asciiChar(0x41)).toBe("A");
  expect(asciiChar(0x00)).toBe(".");
});

test("decodeBase64 returns the bytes the backend sent", () => {
  const bytes = decodeBase64("AAECAw==");
  expect([...bytes]).toEqual([0, 1, 2, 3]);
});

test("a 2048-byte file shows all 128 rows, not a capped first page", () => {
  expect(shownRows(2048)).toBe(128);
  // The short last row still counts.
  expect(shownRows(2049)).toBe(129);
  expect(shownRows(0)).toBe(0);
});

test("the column header labels the offset spacer, the 16 byte columns and the ASCII column", () => {
  const [offset, bytes, ascii] = headerLabels(8);
  // The reference's hexHeader: an offset-width spacer, 00..0F, "Decoded text".
  expect(offset).toBe("        ");
  expect(bytes).toBe("00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F");
  expect(ascii).toBe("Decoded text");
  // A past-4-GiB file widens the spacer with its ninth offset digit.
  expect(headerLabels(9)[0]).toBe("         ");
});

test("pagesForRows loads the pages of the rows the viewport approaches", () => {
  // Rows in page 0.
  expect(pagesForRows(0, 31)).toEqual([0]);
  // 4096 rows per page: rows straddling the first page boundary need both.
  expect(pagesForRows(4090, 4100)).toEqual([0, 1]);
  // A look-ahead deep in the file maps straight to its page.
  expect(pagesForRows(10000, 10050)).toEqual([Math.floor((10000 * 16) / PAGE_SIZE)]);
  expect(pagesForRows(-5, 0)).toEqual([0]);
});

test("the rows are a lazy source, so a large file is never materialized row by row", () => {
  const source = rowSource(64 * 1024 * 1024, new Map());
  // Four million rows exist by index without an array holding them.
  expect(source.length).toBe(4 * 1024 * 1024);
  expect(source.at(3_000_000).index).toBe(3_000_000);
  expect(Array.isArray(source)).toBe(false);
});

test("a page arriving gives every row a new item, so a recycled cell redraws", () => {
  const page = new Uint8Array(32);
  const before = rowSource(32, new Map());
  const after = rowSource(32, new Map([[0, page]]));
  // The same two rows, same keys, but new item identities carrying the bytes.
  expect(after.length).toBe(before.length);
  expect(before.at(0).bytes).toBe(null);
  expect(after.at(0).bytes).not.toBe(null);
  expect(after.at(1).index).toBe(before.at(1).index);
  expect(after.at(0)).not.toBe(before.at(0));
});
