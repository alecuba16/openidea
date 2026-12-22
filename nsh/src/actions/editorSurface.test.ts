/**
 * The title predicates that narrow the server's code actions for the two member
 * menus, as the reference's `IMPLEMENT_TITLE` / `OVERRIDE_TITLE` do.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import {
  GENERATE_KIND,
  GENERATE_TITLE,
  hasImplementMethodsId,
  IMPLEMENT_TITLE,
  isGenerateAction,
  OVERRIDE_TITLE,
  registerEditorSurfaceActions,
} from "./editorSurface";

test("Implement Methods keeps the server's implement and missing-member actions", () => {
  for (const title of [
    "Implement methods",
    "Implement missing members",
    "Add missing methods",
    "Generate missing trait items",
    "Implement interface",
  ])
    expect(IMPLEMENT_TITLE.test(title)).toBe(true);
  for (const title of ["Extract method", "Introduce variable", "Organize imports"])
    expect(IMPLEMENT_TITLE.test(title)).toBe(false);
  // java-analyzer names its assist in `data.id` instead of the title.
  expect(hasImplementMethodsId({ data: { id: "implement_methods" } })).toBe(true);
  expect(hasImplementMethodsId({ data: { id: "other" } })).toBe(false);
  expect(hasImplementMethodsId({ data: null })).toBe(false);
  expect(hasImplementMethodsId({})).toBe(false);
});

test("Override Methods keeps only the actions that say override", () => {
  expect(OVERRIDE_TITLE.test("Override methods")).toBe(true);
  expect(OVERRIDE_TITLE.test("Implement interface")).toBe(false);
});

test("Generate keeps the generate family, by kind, data id or title", () => {
  for (const action of [
    { title: "anything", kind: "source.generate" },
    { title: "anything", kind: "source.addTest" },
    { title: "anything", kind: null, data: { id: "implement_methods" } },
    { title: "Generate constructor" },
    { title: "Add getter" },
    { title: "Override methods" },
    { title: "Declare missing methods" },
  ])
    expect(isGenerateAction(action)).toBe(true);
  for (const action of [
    { title: "Extract method", kind: "refactor.extract" },
    { title: "Organize imports", kind: "source.organizeImports" },
    { title: "Quick Fix", kind: "quickfix" },
  ])
    expect(isGenerateAction(action)).toBe(false);
  expect(GENERATE_KIND.test("source.generate.impl")).toBe(true);
  expect(GENERATE_TITLE.test("generate test")).toBe(true);
});

test("registers both member menus", () => {
  const undo = registerEditorSurfaceActions();
  expect(getAction("code.implementMethods")?.id).toBe("code.implementMethods");
  expect(getAction("code.overrideMethods")?.id).toBe("code.overrideMethods");
  expect(getAction("code.generate")?.id).toBe("code.generate");
  undo();
  expect(getAction("code.implementMethods")).toBeUndefined();
  expect(getAction("code.overrideMethods")).toBeUndefined();
  expect(getAction("code.generate")).toBeUndefined();
});
