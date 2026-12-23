import { expect, test } from "nsh/test";
import { elementSwap, listElements } from "./moveElement";

/** Applies the swap Move Element would make, for before/after assertions. */
function apply(src: string, pos: number, dir: -1 | 1) {
  const s = elementSwap(src, pos, dir);
  if (!s) return null;
  const a = src.slice(s.a.from, s.a.to);
  const b = src.slice(s.b.from, s.b.to);
  const out =
    dir === 1
      ? src.slice(0, s.a.from) + b + src.slice(s.a.to, s.b.from) + a + src.slice(s.b.to)
      : src.slice(0, s.b.from) + b + src.slice(s.b.to, s.a.from) + a + src.slice(s.a.to);
  return { out, caret: s.caret };
}

test("f(a, b, c): right swaps a and b, left has no neighbour", () => {
  const src = "f(a, b, c)";
  const right = apply(src, 2, 1)!;
  expect(right.out).toBe("f(b, a, c)");
  expect(right.out.slice(right.caret, right.caret + 1)).toBe("a");
  expect(elementSwap(src, 2, -1)).toBe(null);
});

test("f(g(x), y): at x the one-element inner list walks outward", () => {
  const src = "f(g(x), y)";
  const pos = src.indexOf("x");
  const s = elementSwap(src, pos, 1)!;
  expect(src.slice(s.a.from, s.a.to)).toBe("g(x)");
  expect(src.slice(s.b.from, s.b.to)).toBe("y");
  const moved = apply(src, pos, 1)!;
  expect(moved.out).toBe("f(y, g(x))");
  expect(moved.out.slice(moved.caret, moved.caret + 1)).toBe("x");
});

test("array and object literals list whole entries", () => {
  const arr = "[1, 22, 333]";
  const moved = apply(arr, 2, 1)!;
  expect(moved.out).toBe("[22, 1, 333]");
  const obj = "{ a: 1, b: 2 }";
  const s = elementSwap(obj, obj.indexOf("a"), 1)!;
  expect(obj.slice(s.a.from, s.a.to)).toBe("a: 1");
  expect(obj.slice(s.b.from, s.b.to)).toBe("b: 2");
});

test("listElements trims and returns UTF-16 offsets", () => {
  expect(listElements("1, 22, 333").map((e) => [e.from, e.to])).toEqual([
    [0, 1],
    [3, 5],
    [7, 10],
  ]);
  expect(listElements(" a: 1 , b: 2 ").map((e) => e.from)).toEqual([1, 8]);
});

test("a comma inside a string is not a separator", () => {
  const src = 'f("x,y", z)';
  const s = elementSwap(src, src.indexOf('"'), 1)!;
  expect(src.slice(s.a.from, s.a.to)).toBe('"x,y"');
  expect(src.slice(s.b.from, s.b.to)).toBe("z");
  expect(listElements('"x,y", z')).toHaveLength(2);
});

test("caret mid-identifier keeps its offset inside the element", () => {
  const src = "f(long, b)";
  const pos = src.indexOf("long") + 2;
  const moved = apply(src, pos, 1)!;
  expect(moved.out).toBe("f(b, long)");
  expect(moved.out.slice(moved.caret, moved.caret + 1)).toBe("n");
});

test("no enclosing list, single-element list, and caret before the first element", () => {
  expect(elementSwap("let x = 1;", 5, 1)).toBe(null);
  expect(elementSwap("f(a)", 2, 1)).toBe(null);
  expect(elementSwap("f(a, b)", 1, -1)).toBe(null);
});

test("caret right after a comma picks the element before it", () => {
  const src = "f(a, b)";
  const s = elementSwap(src, 4, 1)!;
  expect(src.slice(s.a.from, s.a.to)).toBe("a");
  expect(src.slice(s.b.from, s.b.to)).toBe("b");
});
