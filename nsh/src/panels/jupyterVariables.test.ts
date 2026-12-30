/** The follow rule's pure half: which notebook the focus names, tested without the backend. */
import { expect, test } from "nsh/test";
import { followedNotebook } from "./jupyterVariables";

test("followedNotebook: the focused .ipynb tab wins, even one the walk never listed", () => {
  expect(followedNotebook("/proj/a.ipynb", null)).toBe("/proj/a.ipynb");
  expect(followedNotebook("/proj/NotEbook.IPYNB", "/proj/kept.ipynb")).toBe("/proj/NotEbook.IPYNB");
  // The editor opens what it opens; the walked list has no say in the follow.
  expect(followedNotebook("/proj/nested/c.ipynb", null)).toBe("/proj/nested/c.ipynb");
});

test("followedNotebook: a focused non-notebook tab keeps the last followed one", () => {
  expect(followedNotebook("/proj/main.rs", "/proj/b.ipynb")).toBe("/proj/b.ipynb");
  expect(followedNotebook("/proj/main.rs", null)).toBe(null);
});

test("followedNotebook: no open document keeps the last followed one too", () => {
  expect(followedNotebook(null, "/proj/b.ipynb")).toBe("/proj/b.ipynb");
  expect(followedNotebook(null, null)).toBe(null);
});
