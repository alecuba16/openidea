/**
 * Expression Type Info's extraction from hover markup, ported from the
 * reference's `editor/lsp/typeInfo.test.ts`, including the plaintext hover
 * whose first line is the type.
 */
import { expect, test } from "nsh/test";
import { extractTypeInfo, typeFromSignature } from "./typeInfo";

const md = (value: string) => ({ kind: "markdown", value });

test("splits the type off variable signatures", () => {
  expect(typeFromSignature("(local var) x: number")).toBe("number");
  expect(typeFromSignature("let mut v: Vec<i32>")).toBe("Vec<i32>");
  expect(typeFromSignature("(property) a.b?: string")).toBe("string");
  expect(typeFromSignature("const f: (a: number) => void")).toBe("(a: number) => void");
  expect(typeFromSignature("x: int = 3")).toBe("int");
  expect(typeFromSignature("var count int")).toBe("int");
  expect(typeFromSignature("field cfg *Config")).toBe("*Config");
  expect(typeFromSignature("const max untyped int = 10")).toBe("untyped int");
  expect(typeFromSignature("fn add(a: i32, b: i32) -> i32")).toBe("fn add(a: i32, b: i32) -> i32");
  expect(typeFromSignature("String name")).toBe("String name");
});

test("reads the signature block of a hover, skipping module paths", () => {
  expect(extractTypeInfo(md("```rust\ncrate::util\n```\n\n```rust\nlet n: usize\n```\n---\nDocs"))).toEqual({
    text: "usize",
    language: "rust",
  });
  expect(extractTypeInfo(md("```typescript\nconst a: string[]\n```"))).toEqual({
    text: "string[]",
    language: "typescript",
  });
  expect(extractTypeInfo(md("Just prose with `T` inline"))).toEqual({ text: "T", language: null });
  expect(extractTypeInfo(md("   "))).toBeNull();
  expect(extractTypeInfo(null)).toBeNull();
});

test("a plaintext hover takes its first non-empty line", () => {
  expect(extractTypeInfo({ kind: "plaintext", value: "\nint x\nmore" })).toEqual({ text: "int x", language: null });
  expect(extractTypeInfo({ kind: "plaintext", value: "  x: bool  \n" })).toEqual({ text: "bool", language: null });
  expect(extractTypeInfo({ kind: "plaintext", value: "\n\n" })).toBeNull();
});
