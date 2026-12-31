/**
 * Quick Evaluate's expression at the caret, ported from the reference's
 * `features/debugger/__tests__/expressionAt.test.ts`. The operator-expression
 * cases (`a > 1 && !flag`, `!flag`, `c ? 1 : 2`) are not ported: they read a
 * parse tree nsh's editor does not expose.
 */
import { expect, test } from "nsh/test";
import { expressionAt } from "./expressionAt";

/** The expression around the `|` in `line`. */
function at(line: string, calls: boolean) {
  const pos = line.indexOf("|");
  return expressionAt(line.replace("|", ""), pos, calls)?.text ?? null;
}

test("takes the call of the clicked method, arguments included", () => {
  expect(at("String n = vo.getChd|rnum();", true)).toBe("vo.getChdrnum()");
  expect(at('x = f|(a, g(b), "c)");', true)).toBe('f(a, g(b), "c)")');
  expect(at("x = list.g|et (i);", true)).toBe("list.get (i)");
});

test("keeps supplementary-plane letters in the name", () => {
  expect(at("x = 𠮷|v + 1;", false)).toBe("𠮷v");
  expect(at("x = 𠮷.𠮷|v;", false)).toBe("𠮷.𠮷v");
  expect(at("x = 吉.吉|v;", false)).toBe("吉.吉v");
  expect(at("x = a|𝟙 + 1;", false)).toBe("a𝟙");
});

test("follows member chains through calls and indexing to the clicked member", () => {
  expect(at("a.getB().c|()", true)).toBe("a.getB().c()");
  expect(at("a.get|B().c()", true)).toBe("a.getB()");
  expect(at("items[i + 1].na|me", true)).toBe("items[i + 1].name");
  expect(at("a.b()[0].c|", true)).toBe("a.b()[0].c");
});

test("leaves an unbalanced call as the bare member", () => {
  expect(at("vo.getChd|rnum(a,", true)).toBe("vo.getChdrnum");
});

test("keeps plain hovers free of calls", () => {
  expect(at("String n = vo.getChd|rnum();", false)).toBe("vo.getChdrnum");
  expect(at("a.getB().c|()", false)).toBe("c");
});

test("whitespace and a number answer nothing", () => {
  expect(expressionAt("   ", 1)).toBeNull();
  expect(expressionAt("  42", 3)).toBeNull();
  expect(expressionAt("", 0)).toBeNull();
});
