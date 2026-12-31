import { expect, test } from "nsh/test";
import { fragmentLine, linkAt, openLink, type BackendLink } from "./documentLinks";

// The lookup and the fragment parsing are the module's own logic; the fetch is
// one backend command wrapped in a promise.

const file: BackendLink = {
  range: { start: { line: 3, col: 8 }, end: { line: 3, col: 18 } },
  path: "/a/b.rs",
  fragment: null,
  url: null,
};
const url: BackendLink = {
  range: { start: { line: 5, col: 1 }, end: { line: 5, col: 29 } },
  path: null,
  fragment: null,
  url: "https://openidea.dev",
};

test("the link covering a position is found, on its edges too", () => {
  const links = [file, url];
  expect(linkAt(links, { line: 3, col: 8 })?.path).toBe("/a/b.rs");
  expect(linkAt(links, { line: 3, col: 17 })?.path).toBe("/a/b.rs");
  expect(linkAt(links, { line: 3, col: 18 })).toBeNull();
  expect(linkAt(links, { line: 5, col: 12 })?.url).toBe("https://openidea.dev");
  expect(linkAt(links, { line: 4, col: 12 })).toBeNull();
});

test("an #L fragment names its line, 0-based", () => {
  expect(fragmentLine("L12")).toBe(11);
  expect(fragmentLine("L12,5")).toBe(11);
  expect(fragmentLine(null)).toBeNull();
  expect(fragmentLine("heading")).toBeNull();
});

test("a file link opens its path and reveals its fragment's line", async () => {
  const opened: string[] = [];
  const revealed: number[] = [];
  await openLink(
    { range: file.range, path: "/a/b.rs", fragment: "L12", url: null },
    async (path) => {
      opened.push(path);
    },
    (line) => revealed.push(line),
  );
  expect(opened).toEqual(["/a/b.rs"]);
  expect(revealed).toEqual([11]);
});
