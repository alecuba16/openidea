/**
 * The NuGet tree, as `buildPackageTree` nests it: each project, its packages
 * under it.
 */
import { expect, test } from "nsh/test";
import { buildPackageTree } from "./nuget";

test("buildPackageTree nests each project's packages under it", () => {
  const tree = buildPackageTree([
    {
      path: "/p/App/App.csproj",
      name: "App",
      packages: [
        { id: "Serilog", version: "4.0.0", transitive: false },
        { id: "Newtonsoft.Json", version: "13.0.3", transitive: true },
      ],
    },
    { path: "/p/Lib/Lib.fsproj", name: "Lib", packages: [{ id: "FSharp.Data", version: "6.0.0", transitive: false }] },
  ]);
  expect(tree.map((p) => p.id)).toEqual(["/p/App/App.csproj", "/p/Lib/Lib.fsproj"]);
  expect(tree[0]?.label).toBe("App");
  expect(tree[0]?.children?.map((c) => c.id)).toEqual([
    "/p/App/App.csproj:Serilog",
    "/p/App/App.csproj:Newtonsoft.Json",
  ]);
  expect(tree[0]?.children?.[1]?.label).toBe("Newtonsoft.Json");
  expect(tree[1]?.children?.[0]?.id).toBe("/p/Lib/Lib.fsproj:FSharp.Data");
});

test("buildPackageTree leaves a project with no packages a folder", () => {
  const tree = buildPackageTree([{ path: "/p/Empty/Empty.vbproj", name: "Empty", packages: [] }]);
  expect(tree[0]?.children).toEqual([]);
});
