/**
 * Expression Type Info's extraction from hover markup, ported from the
 * reference's `editor/lsp/typeInfo.test.ts` (nsh's hover text is always
 * markdown, so the plaintext markup branch is not ported).
 */
import { expect, test } from "nsh/test";
import { extractTypeInfo, typeFromSignature } from "./typeInfo";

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
  expect(extractTypeInfo("```rust\ncrate::util\n```\n\n```rust\nlet n: usize\n```\n---\nDocs")).toEqual({
    text: "usize",
    language: "rust",
  });
  expect(extractTypeInfo("```typescript\nconst a: string[]\n```")).toEqual({
    text: "string[]",
    language: "typescript",
  });
  expect(extractTypeInfo("Just prose with `T` inline")).toEqual({ text: "T", language: null });
  expect(extractTypeInfo("   ")).toBeNull();
  expect(extractTypeInfo(null)).toBeNull();
});
