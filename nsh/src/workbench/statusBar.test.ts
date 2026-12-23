/**
 * The status bar's document items, tested without a backend: the indent and
 * read-only items show what the focused document carries and nothing when it
 * does not, and they sort where the reference puts them on the right side.
 */
import { expect, test } from "nsh/test";
import { setStatusDocument, statusItems, statusText } from "./statusBar";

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

test("both items sit on the right after the position, as the reference orders them", () => {
  const ids = statusItems("right")().map((entry) => entry.id);
  const indentAt = ids.indexOf("editor.indent");
  const readOnlyAt = ids.indexOf("editor.readOnly");
  expect(indentAt).toBeGreaterThan(-1);
  expect(readOnlyAt).toBe(indentAt + 1);
  expect(ids.indexOf("editor.position")).toBeLessThan(indentAt);
  expect(statusItems("left")().some((entry) => entry.id === "editor.indent")).toBe(false);
});
