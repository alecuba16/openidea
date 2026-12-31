/**
 * The .NET discovery rules, pure: which configurations discovery asks, and the
 * tree its answer draws (namespaces out of class names, case rows, the error
 * row a failed build shows). The panel's own wiring is driven separately over
 * its harness (`unitTests.test.tsx`).
 */
import { expect, test } from "nsh/test";
import { classPath, discoveryProjects, discoveryTree, rowItem, rowStatuses } from "./dotnetDiscovery";
import type { DiscoveryConfig, DotnetTestDiscovery } from "./dotnetDiscovery";

const config = (over: Partial<DiscoveryConfig>): DiscoveryConfig => ({
  id: "x",
  name: "X",
  kind: "dotnet-test",
  detected: true,
  ...over,
});

test("discoveryProjects keeps detected dotnet-test configurations naming a project file, one per project, sorted", () => {
  const configs = [
    config({ id: "b", name: "Tests.B", params: { project: "b/B.Tests.csproj" } }),
    config({ id: "b:again", name: "Tests.B again", params: { project: "b/B.Tests.csproj" } }),
    config({ id: "a", name: "Tests.A", params: { project: "a/A.Tests.fsproj" } }),
    // Not a .NET project file: a solution or a directory is not discovered.
    config({ id: "sln", name: "Solution", params: { project: "App.sln" } }),
    // Other kinds stay in the panel's cross-kind listing; discovery skips them.
    config({ id: "cargo", name: "cargo test", kind: "cargo", params: { project: "Cargo.toml" } }),
    // User configurations of the dotnet-test kind are not detected ones.
    config({ id: "user", name: "User", detected: false, params: { project: "c/C.Tests.vbproj" } }),
  ];
  const projects = discoveryProjects(configs);
  expect(projects.map((p) => p.project)).toEqual(["a/A.Tests.fsproj", "b/B.Tests.csproj"]);
  expect(projects.map((p) => p.name)).toEqual(["A.Tests", "B.Tests"]);
  // The config the panel starts is the one discovery read, not a rebuilt one.
  expect(projects[1]!.config.id).toBe("b");
});

test("discoveryProjects takes the framework param and leaves it empty without one", () => {
  const withFramework = config({ params: { project: "A.Tests.csproj", framework: "net8.0" } });
  const without = config({ id: "y", params: { project: "B.Tests.csproj" } });
  const projects = discoveryProjects([withFramework, without]);
  expect(projects.find((p) => p.project === "A.Tests.csproj")!.framework).toBe("net8.0");
  expect(projects.find((p) => p.project === "B.Tests.csproj")!.framework).toBe("");
});

test("classPath splits namespace and nested classes: no namespace level for the global namespace", () => {
  expect(classPath("Shop.Tests.CartTests")).toEqual(["Shop.Tests", "CartTests"]);
  expect(classPath("Shop.Tests.CartTests+Discounts")).toEqual(["Shop.Tests", "CartTests", "Discounts"]);
  expect(classPath("CartTests")).toEqual(["CartTests"]);
});

test("discoveryTree nests namespace › class › test › case out of the discovered tests", () => {
  const found: DotnetTestDiscovery = {
    targetPath: "/work/a/bin/Debug/A.Tests.dll",
    tests: [
      { className: "Shop.Tests.CartTests", method: "AddsUp", case: null },
      { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(1)" },
      { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(2)" },
      { className: "CartTests", method: "NoNamespace", case: null },
    ],
  };
  const project = discoveryProjects([config({ params: { project: "a/A.Tests.csproj" } })])![0]!;
  const row = discoveryTree(project, found, () => null);
  const tree = rowItem(row);
  const statuses = rowStatuses(row);
  expect(tree.label).toBe("A.Tests");
  // Insertion follows the sorted class names, as the reference's node creation does.
  const shop = tree.children!.find((c) => c.label === "Shop.Tests")!;
  const global = tree.children!.find((c) => c.label === "CartTests")!;
  expect(shop.label).toBe("Shop.Tests");
  const cart = shop.children![0]!;
  expect(cart.label).toBe("CartTests");
  const [addsUp, takes] = cart.children!;
  expect(addsUp.label).toBe("AddsUp");
  expect(addsUp.children).toBeUndefined();
  // A case named as its method is the method row; the others are case rows under the test.
  expect(takes.label).toBe("Takes");
  expect(takes.children!.map((c) => c.label)).toEqual(["Takes(1)", "Takes(2)"]);
  // The global namespace has no level of its own: its classes sit directly under the project.
  expect(global.children![0]!.label).toBe("NoNamespace");
  // No report named anything, so no row carries a status.
  expect([...statuses.values()].every((s) => s === null)).toBe(true);
});

test("discoveryTree puts the statuses the reports named on their test and case rows", () => {
  const found: DotnetTestDiscovery = {
    targetPath: "/dll",
    tests: [
      { className: "Shop.Tests.CartTests", method: "AddsUp" },
      { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(1)" },
      { className: "Shop.Tests.CartTests", method: "Takes", case: "Takes(2)" },
    ],
  };
  const project = discoveryProjects([config({ params: { project: "a/A.Tests.csproj" } })])![0]!;
  const row = discoveryTree(project, found, (className, method, testCase) => {
    if (method === "AddsUp") return "passed";
    if (method === "Takes" && testCase === "Takes(2)") return "failed";
    return null;
  });
  const statuses = rowStatuses(row);
  const cart = rowItem(row).children![0]!.children![0]!;
  const [addsUp, takes] = cart.children!;
  expect(statuses.get(addsUp.id)).toBe("passed");
  // A test whose case failed carries the failure, its passing case its own pass.
  expect(statuses.get(takes.id)).toBe("failed");
  expect(statuses.get(takes.children![0]!.id)).toBeNull();
  expect(statuses.get(takes.children![1]!.id)).toBe("failed");
  // A class folds its tests' statuses, as the reference's classStatus does.
  expect(statuses.get(cart.id)).toBe("failed");
});

test("discoveryTree shows a failed build's error, not a fake empty tree", () => {
  const project = discoveryProjects([config({ params: { project: "a/A.Tests.csproj" } })])![0]!;
  const row = discoveryTree(project, { targetPath: "", error: "MSB1002", tests: [] }, () => null);
  expect(row.item.label).toBe("MSB1002");
  expect(row.item.children).toBeUndefined();
});
