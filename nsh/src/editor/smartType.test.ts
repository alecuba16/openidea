/**
 * The Smart Type lookup's pure halves: the expected type at the caret (an
 * annotated assignment, else the active parameter's annotation), the type fit
 * rules (promotion, `Any`, inheritance bases), the candidate narrowing and the
 * item type read from a resolved item's documentation.
 */
import { expect, test } from "nsh/test";
import {
  ancestors,
  armSmartType,
  expectedFromSignature,
  expectedFromText,
  itemType,
  mentionedNames,
  parameterAnnotation,
  resolveCandidates,
  takeSmartType,
  typeFit,
  typeParts,
  SMART_TYPE_LANGUAGES,
} from "./smartType";

test("the one-shot flag arms once and the next request takes it", () => {
  expect(takeSmartType()).toBe(false);
  armSmartType();
  expect(takeSmartType()).toBe(true);
  expect(takeSmartType()).toBe(false);
});

test("an annotated assignment names the expected type", () => {
  expect(expectedFromText("priority: Priority = ", 21)).toBe("Priority");
  expect(expectedFromText("x: int=", 7)).toBe("int");
  expect(expectedFromText("x = 1", 5)).toBe(null);
  // A keyword target is not a variable.
  expect(expectedFromText("if: int = ", 9)).toBe(null);
});

test("the active parameter's annotation names the expected type", () => {
  expect(parameterAnnotation("task: Task = ...")).toBe("Task");
  // *args / **kwargs have no single type.
  expect(parameterAnnotation("*args: list")).toBe(null);
  expect(expectedFromSignature("f(a: int, b: str = x)", 2, 8)).toBe("int");
  // The whole label, as one parameter, works too.
  expect(expectedFromSignature("a: int", 0, 6)).toBe("int");
  expect(expectedFromSignature("f(a: int)", 20, 5)).toBe(null);
});

test("typeParts splits unions and optionals into canonical members", () => {
  expect(typeParts("int | None")).toEqual(["int", "None"]);
  expect(typeParts("Optional[str]")).toEqual(["str", "None"]);
  expect(typeParts("typing.Union[int, float]")).toEqual(["int", "float"]);
  expect(typeParts("'Task'")).toEqual(["Task"]);
  expect(typeParts("")).toEqual([]);
});

test("typeFit follows promotion and Any", () => {
  expect(typeFit("int", ["float"])).toBe("yes");
  expect(typeFit("bool", ["int"])).toBe("yes");
  expect(typeFit("str", ["int"])).toBe("no");
  expect(typeFit("Any", ["int"])).toBe("maybe");
  expect(typeFit("list[Unknown]", ["list[int]"])).toBe("maybe");
  expect(typeFit("", ["int"])).toBe("no");
});

test("ancestors walks the base graph transitively without loops", () => {
  const bases = new Map([
    ["Task", ["BaseTask"]],
    ["BaseTask", ["object"]],
    ["A", ["B"]],
    ["B", ["A"]],
  ]);
  expect(ancestors("Task", bases)).toContain("BaseTask");
  expect(ancestors("Task", bases)).toContain("object");
  expect(ancestors("A", bases).sort()).toEqual(["A", "B"]);
  expect(ancestors("Missing", bases)).toEqual([]);
});

test("itemType reads a variable or a def's return annotation", () => {
  expect(itemType("priority", null, "```python\npriority: Priority\n```")).toBe("Priority");
  expect(itemType("make", null, "```python\ndef make() -> Task\n```")).toBe("Task");
  // A detail with no documentation still names the type.
  expect(itemType("x", "x: int", null)).toBe("int");
  // An async def has no synchronous return here.
  expect(itemType("run", null, "```python\nasync def run() -> None:\n```")).toBe(null);
  expect(itemType("y", null, null)).toBe(null);
});

test("resolveCandidates keeps typed kinds the query matches and the file mentions", () => {
  const items = [
    { label: "high", kind: "variable" },
    { label: "hidden", kind: "keyword" },
    { label: "urgent", kind: "variable" },
    { label: "high_priority", kind: "property" },
  ];
  const mentioned = new Set(["high", "high_priority"]);
  expect(resolveCandidates(items, "hi", false, mentioned)).toEqual([0, 3]);
  // A member access resolves every typed match, mention or not.
  expect(resolveCandidates(items, "hi", true, mentioned)).toEqual([0, 3]);
  expect(resolveCandidates(items, "zz", false, mentioned)).toEqual([]);
});

test("mentionedNames collects the file's identifiers", () => {
  const names = mentionedNames("high = HIGH\nrun(high)");
  expect(names.has("high")).toBe(true);
  expect(names.has("run")).toBe(true);
  expect(names.has("HIGH")).toBe(true);
  expect(names.has("missing")).toBe(false);
});

test("the lookup is Python-only, as the reference's language list is", () => {
  expect(SMART_TYPE_LANGUAGES.has("python")).toBe(true);
  expect(SMART_TYPE_LANGUAGES.has("rust")).toBe(false);
});
