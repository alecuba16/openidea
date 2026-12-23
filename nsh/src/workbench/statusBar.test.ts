/**
 * The status bar's document items, tested without a backend: the indent and
 * read-only items show what the focused document carries and nothing when it
 * does not, and they sort where the reference puts them on the right side.
 */
import { expect, test } from "nsh/test";
import { setCaret, setStatusDocument, statusItems, statusText } from "./statusBar";

const item = (id: string) => statusItems("right")().find((entry) => entry.id === id);

test("the indent item shows the document's indentation, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.indent")!)).toBe("");

  setStatusDocument({ indent: { style: "space", size: 4 } });
  expect(statusText(item("editor.indent")!)).toBe("4 spaces");

  setStatusDocument({ indent: { style: "space", size: 1 } });
  expect(statusText(item("editor.indent")!)).toBe("1 space");

  setStatusDocument({ indent: { style: "tab", size: 2 } });
  expect(statusText(item("editor.indent")!)).toBe("Tab (2)");
});

test("the read-only item shows only while the focused document is read-only", () => {
  setStatusDocument({ readOnly: false });
  expect(statusText(item("editor.readOnly")!)).toBe("");

  setStatusDocument({ readOnly: true });
  expect(statusText(item("editor.readOnly")!)).toBe("Read-only");

  setStatusDocument(null);
  expect(statusText(item("editor.readOnly")!)).toBe("");
});

test("the line ending item shows the document's separator, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.lineEnding")!)).toBe("");

  setStatusDocument({ lineEnding: "lf" });
  expect(statusText(item("editor.lineEnding")!)).toBe("LF");

  setStatusDocument({ lineEnding: "crLf" });
  expect(statusText(item("editor.lineEnding")!)).toBe("CRLF");

  setStatusDocument({ lineEnding: "cr" });
  expect(statusText(item("editor.lineEnding")!)).toBe("CR");

  setStatusDocument({ lineEnding: "lf" });
  expect(item("editor.lineEnding")!.action).toBeUndefined();
});

test("the encoding item shows the document's encoding, or nothing without one", () => {
  setStatusDocument(null);
  expect(statusText(item("editor.encoding")!)).toBe("");

  setStatusDocument({ encoding: "UTF-8" });
  expect(statusText(item("editor.encoding")!)).toBe("UTF-8");
});

test("the position item words a selection as the reference does: chars, then line breaks", () => {
  setCaret(null);
  expect(statusText(item("editor.position")!)).toBe("");

  setCaret({ line: 2, col: 4, selected: 0 });
  expect(statusText(item("editor.position")!)).toBe("3:5");

  setCaret({ line: 2, col: 4, selected: 7 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (7 chars)");

  setCaret({ line: 2, col: 4, selected: 12, breaks: 1 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (12 chars, 1 line break)");

  setCaret({ line: 2, col: 4, selected: 30, breaks: 3 });
  expect(statusText(item("editor.position")!)).toBe("3:5 (30 chars, 3 line breaks)");

  setCaret(null);
});

test("both items sit on the right after the position, as the reference orders them", () => {
  const ids = statusItems("right")().map((entry) => entry.id);
  const indentAt = ids.indexOf("editor.indent");
  const readOnlyAt = ids.indexOf("editor.readOnly");
  expect(indentAt).toBeGreaterThan(-1);
  expect(readOnlyAt).toBe(indentAt + 1);
  expect(ids.indexOf("editor.position")).toBeLessThan(indentAt);
  expect(statusItems("left")().some((entry) => entry.id === "editor.indent")).toBe(false);
});
