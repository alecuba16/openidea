/**
 * The refactor catalog's mapping from server code actions to IDEA's
 * refactorings, ported from the reference's `refactorThis.test.ts` cases that
 * name refactorings this port registers.
 */
import { expect, test } from "nsh/test";
import { cannotPerform, classifyAction, REFACTORINGS, refactoring } from "./refactorCatalog";

const c = (title: string, kind: string | null) => classifyAction({ title, kind });

test("maps server kinds and titles to IDEA refactorings", () => {
  expect(c("Extract to function in module scope", "refactor.extract.function")).toBe("extractMethod");
  expect(c("Extract into function", "refactor.extract")).toBe("extractMethod");
  expect(c("Extract into variable", "refactor.extract")).toBe("extractVariable");
  // TypeScript: "in enclosing scope" is a local, as IDEA's Introduce Variable.
  expect(c("Extract to constant in enclosing scope", "refactor.extract.constant")).toBe("extractVariable");
  expect(c("Extract to constant in module scope", "refactor.extract.constant")).toBe("extractConstant");
  expect(c("Extract field", "refactor.extract.field")).toBe("extractField");
  expect(c("Introduce parameter", "refactor.extract.parameter")).toBe("extractParameter");
  expect(c("Inline variable", "refactor.inline")).toBe("inline");
  expect(c("Move to a new file", "refactor.move.newFile")).toBe("move");
  expect(c("Change signature", "refactor.changeSignature")).toBe("changeSignature");
  // typescript-language-server reports plain `refactor` for everything.
  expect(c("Extract to inner function in function 'formatMoney'", "refactor")).toBe("extractMethod");
  expect(c("Extract to constant in enclosing scope", "refactor")).toBe("extractVariable");
  expect(c("Move to a new file", "refactor")).toBe("move");
  expect(c("Inline variable", "refactor")).toBe("inline");
  expect(c("Introduce parameter", "refactor")).toBe("extractParameter");
});

test("leaves alone what is not an IDEA refactoring", () => {
  expect(c("Convert parameters to destructured object", "refactor.rewrite.parameters.toDestructured")).toBeNull();
  // Type-level extractions are other actions in the reference, so never one of these.
  expect(c("Extract type alias", "refactor.extract.type")).toBeNull();
  expect(c("Extract struct from enum variant", "refactor.extract")).toBeNull();
  expect(c("Extract interface...", "refactor.extract.interface")).toBeNull();
  expect(c("Convert to template string", "refactor")).toBeNull();
  expect(c("To method object", "refactor.rewrite")).toBeNull();
  expect(c("Remove unused", "quickfix")).toBeNull();
  // pylsp-rope: a module-level method has no IDEA counterpart.
  expect(c("Extract global method", "refactor.extract")).toBeNull();
});

test("maps pylsp-rope and java-analyzer wordings", () => {
  expect(c("Extract method including similar statements", "refactor.extract")).toBe("extractMethod");
  expect(c("Extract variable", "refactor.extract")).toBe("extractVariable");
  expect(c("Extract global variable including similar statements", "refactor.extract")).toBe("extractConstant");
  expect(c("Inline method/variable/parameter", "refactor.inline")).toBe("inline");
  // java-analyzer localizes the title; its kind suffix still names the refactoring.
  expect(c("提取为局部变量", "refactor.extract.variable")).toBe("extractVariable");
  expect(c("提取为方法", "refactor.extract.method")).toBe("extractMethod");
  expect(c("提取为字段", "refactor.extract.field")).toBe("extractField");
  expect(c("提取为常量", "refactor.extract.constant")).toBe("extractConstant");
  // With a bare extract kind the localized title says nothing, so nothing is claimed.
  expect(c("提取为局部变量", "refactor.extract")).toBeNull();
});

test("java-analyzer's bare extract kind is resolved by its stable id", () => {
  const byId = (id: string) => classifyAction({ title: "提取", kind: "refactor.extract", data: { id } });
  expect(byId("extract_variable")).toBe("extractVariable");
  expect(byId("extract_constant")).toBe("extractConstant");
  expect(byId("extract_field")).toBe("extractField");
  expect(byId("extract_method")).toBe("extractMethod");
  expect(byId("introduce_parameter")).toBe("extractParameter");
  expect(byId("unknown_id")).toBeNull();
  // A more specific kind still decides, and a non-string id is ignored.
  expect(
    classifyAction({ title: "Extract", kind: "refactor.extract.variable", data: { id: "extract_constant" } }),
  ).toBe("extractVariable");
  expect(classifyAction({ title: "Extract method", kind: "refactor.extract", data: { id: 1 } })).toBe("extractMethod");
});

test("every registered refactoring has its own action id and a reason", () => {
  const ids = REFACTORINGS.map((r) => r.action);
  expect(new Set(ids).size).toBe(ids.length);
  for (const r of REFACTORINGS) {
    expect(refactoring(r.id)?.action).toBe(r.action);
    expect(r.reason(false).length).toBeGreaterThan(0);
    expect(r.reason(true).length).toBeGreaterThan(0);
  }
  expect(cannotPerform("Caret should be on a symbol.")).toBe("Cannot perform refactoring. Caret should be on a symbol");
});
