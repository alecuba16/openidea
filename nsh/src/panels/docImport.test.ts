/**
 * `docImport`'s own tests, over the reference's
 * `src/editor/lsp/semantic/python/importStatement.test.ts` cases: the module
 * the file already imports the symbol from, the project module that declares
 * it otherwise, and the declarations no import can name.
 */
import { expect, test } from "nsh/test";
import { importableNameAt, pythonImportStatement } from "./docImport";

/** A declaration location, as `lsp_goto` answers it. */
const loc = (path: string, line = 0, col = 4): { path: string; range: { start: { line: number; col: number } } } => ({
  path,
  range: { start: { line, col } },
});

/** The position of `|` in `text`, as an offset the caret would report. */
const posOf = (text: string) => text.indexOf("|");
/** `text` without its `|` marker, the source the editor holds. */
const src = (text: string) => text.replace("|", "");

test("names the module this file imports the symbol from", async () => {
  const run = (
    text: string,
    declaration: { path: string; range: { start: { line: number; col: number } } },
    name: string,
  ) =>
    pythonImportStatement(
      "/app.py",
      src(text),
      posOf(text),
      async () => declaration,
      async () => [name === "array" ? "def array(x): ..." : name === "join" ? "def join(a): ..." : "def total(x): ..."],
      async () => null,
    );
  expect(await run("from shop import total\nto|tal(1)", loc("/shop/pricing.py"), "total")).toBe(
    "from shop import total",
  );
  expect(await run("from shop import total as t\n|t(1)", loc("/shop/pricing.py"), "total")).toBe(
    "from shop import total",
  );
  expect(await run("import numpy as np\nnp.arr|ay([1])", loc("/numpy/__init__.py", 0, 0), "array")).toBe(
    "from numpy import array",
  );
  expect(await run("import os\nos.path.jo|in('a')", loc("/os/path.py", 0, 0), "join")).toBe("from os.path import join");
});

test("names the project module that declares it otherwise", async () => {
  const read = async (path: string) => (path === "/shop/pricing.py" ? ["def total(x): ..."] : null);
  const module = async (path: string) => (path === "/shop/pricing.py" ? "shop.pricing" : null);
  expect(
    await pythonImportStatement(
      "/app.py",
      src("def to|tal(x): ..."),
      posOf("def to|tal(x): ..."),
      async () => loc("/shop/pricing.py"),
      read,
      module,
    ),
  ).toBe("from shop.pricing import total");
  expect(
    await pythonImportStatement(
      "/app.py",
      src("from .pricing import total\nto|tal(1)"),
      posOf("from .pricing import total\nto|tal(1)"),
      async () => loc("/shop/pricing.py"),
      read,
      module,
    ),
  ).toBe("from shop.pricing import total");
  expect(
    await pythonImportStatement(
      "/app.py",
      src("from .pricing import total as t\n|t(1)"),
      posOf("from .pricing import total as t\n|t(1)"),
      async () => loc("/shop/pricing.py"),
      read,
      module,
    ),
  ).toBe("from shop.pricing import total");
});

test("does not take an import of the same name for the declared symbol", async () => {
  // The reference's own trick: the declaration is in this same file, so the
  // file's own `from fastlib import total` is not what it binds.
  const fallback = "try:\n    from fastlib import total\nexcept ImportError:\n    def |total(x): ...";
  expect(
    await pythonImportStatement(
      "/app.py",
      src(fallback),
      posOf(fallback),
      async () => loc("/app.py", 3, 4),
      async () => src(fallback).split("\n"),
      async () => "shop.pricing",
    ),
  ).toBe("from shop.pricing import total");
  const either = "try:\n    from tomllib import loads\nexcept ImportError:\n    from tomli import loads\nlo|ads('')";
  expect(
    await pythonImportStatement(
      "/app.py",
      src(either),
      posOf(either),
      async () => loc("/shop/a.py"),
      async () => ["def loads(s): ..."],
      async () => null,
    ),
  ).toBe(null);
});

test("is absent for a symbol no project module declares", async () => {
  expect(
    await pythonImportStatement(
      "/app.py",
      src("pri|nt(1)"),
      posOf("pri|nt(1)"),
      async () => null,
      async () => null,
      async () => null,
    ),
  ).toBe(null);
});

test("is absent for members, parameters and unresolved names", async () => {
  // A member: the declaration's name is inside a class body.
  const member = "class Order:\n    def |total(self): ...";
  expect(
    await pythonImportStatement(
      "/app.py",
      src("order.to|tal()"),
      posOf("order.to|tal()"),
      async () => loc("/shop/order.py", 1, 4),
      async () => member.replace("|", "").split("\n"),
      async () => "shop.order",
    ),
  ).toBe(null);
  // A parameter.
  expect(
    await pythonImportStatement(
      "/app.py",
      src("def f(ra|te): ..."),
      posOf("def f(ra|te): ..."),
      async () => loc("/app.py", 0, 6),
      async () => ["def f(rate): ..."],
      async () => null,
    ),
  ).toBe(null);
  // No chain under the caret and no declaration at all.
  expect(
    await pythonImportStatement(
      "/app.py",
      "1 + 2",
      1,
      async () => null,
      async () => null,
      async () => null,
    ),
  ).toBe(null);
});

test("importableNameAt finds and rejects the declarations the reference lists", () => {
  const at = (text: string) => {
    const before = text.slice(0, text.indexOf("|")).split("\n");
    return importableNameAt(text.replace("|", "").split("\n"), before.length - 1, before.at(-1)!.length);
  };
  expect(at("class |Order(Base):")).toBe("Order");
  expect(at("|def total():")).toBe("total");
  expect(at("type |Rows = list[int]")).toBe("Rows");
  expect(at("|größe = 1")).toBe("größe");
  expect(at("try:\n    import a\nexcept ImportError:\n\n    # none\n    |a = None")).toBe("a");
  expect(at("if A:\n    x = 1\nelse:\n    if B:\n        def |f(): ...")).toBe("f");

  expect(at("def f():\n    |x = 1")).toBe(null);
  expect(at("class A:\n    if B:\n        def |f(self): ...")).toBe(null);
  expect(at("if __name__ == '__main__':\n    |args = 1")).toBe(null);
  expect(at("|x == 1")).toBe(null);
  expect(at("|print(1)")).toBe(null);
  expect(at("from a import |b")).toBe(null);
});
