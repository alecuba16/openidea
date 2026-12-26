/**
 * Related Symbol's C-family header/source pairs, ported from the reference's
 * `editor/navigation/headerSource.ts` cases.
 */
import { expect, test } from "nsh/test";
import { counterpartNames, rankCounterparts, relatedItems } from "./relatedFiles";

test("a header asks for every source extension and a source for every header one", () => {
  expect(counterpartNames("/p/src/order.hpp")).toEqual({
    names: ["order.c", "order.cc", "order.cpp", "order.cxx", "order.c++", "order.m", "order.mm", "order.cu"],
    group: "Source",
  });
  expect(counterpartNames("/p/src/order.cpp")?.names).toContain("order.h");
  expect(counterpartNames("/p/src/order.cpp")?.group).toBe("Header");
  expect(counterpartNames("/p/src/order.mm")?.group).toBe("Header");
  expect(counterpartNames("/p/src/order.cuh")?.group).toBe("Source");
  // A language whose files have no second side, and a name with no extension.
  expect(counterpartNames("/p/src/main.rs")).toBeNull();
  expect(counterpartNames("/p/src/Makefile")).toBeNull();
});

test("the same folder wins, else the nearest folders come first", () => {
  expect(rankCounterparts("/p/src/order.cpp", ["/p/src/order.h", "/p/other/order.h"])).toEqual(["/p/src/order.h"]);
  // `/p/a/order.h` and `/p/a/c/order.h` share the same three segments with the
  // source, so the tie falls to the name, as the reference's comparator does.
  expect(
    rankCounterparts("/p/a/b/order.cpp", ["/p/x/order.h", "/p/a/order.h", "/p/a/c/order.h", "/p/a/b/order.cpp"]),
  ).toEqual(["/p/a/c/order.h", "/p/a/order.h", "/p/x/order.h"]);
  expect(rankCounterparts("/p/src/order.cpp", ["/p/src/order.cpp"])).toEqual([]);
});

test("relatedItems looks up each candidate name and reports the other side", async () => {
  const seen: string[] = [];
  const items = await relatedItems("/p/src/order.cpp", async (name) => {
    seen.push(name);
    return name === "order.hpp" ? ["/p/src/order.hpp"] : [];
  });
  expect(items).toEqual([{ path: "/p/src/order.hpp", group: "Header" }]);
  expect(seen).toContain("order.h");
  // A failed lookup is not a failure of the whole query.
  expect(await relatedItems("/p/src/order.cpp", async () => Promise.reject(new Error("indexing")))).toEqual([]);
  expect(await relatedItems("/p/src/main.rs", async () => ["/p/src/main.h"])).toEqual([]);
});
