/**
 * The title predicates that narrow the server's code actions for the two member
 * menus, as the reference's `IMPLEMENT_TITLE` / `OVERRIDE_TITLE` do.
 */
import { expect, test } from "nsh/test";
import { getAction } from "../platform/actions";
import { hasImplementMethodsId, IMPLEMENT_TITLE, OVERRIDE_TITLE, registerEditorSurfaceActions } from "./editorSurface";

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

test("registers both member menus", () => {
  const undo = registerEditorSurfaceActions();
  expect(getAction("code.implementMethods")?.id).toBe("code.implementMethods");
  expect(getAction("code.overrideMethods")?.id).toBe("code.overrideMethods");
  undo();
  expect(getAction("code.implementMethods")).toBeUndefined();
  expect(getAction("code.overrideMethods")).toBeUndefined();
});
