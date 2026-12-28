/**
 * The hex view's rendering: a row must show the bytes its offset names, and a
 * page that arrives after the rows were drawn must fill them. The live app
 * kept rows 0 to 31 blank while showing 32 on, because the rows were drawn
 * before the answer and never redrawn with it.
 */
import { expect, test } from "nsh/test";
import { decodeBase64, formatOffset, hexByte, offsetDigits, rowBytes, asciiChar } from "./hexViewer";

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
