/**
 * `docLinks`' own tests, over the reference's `sourceLink` cases: which
 * markdown links exist in a line, what a `file://…#L12,5` href resolves to,
 * and which links are neither source nor web and so open nothing.
 */
import { expect, test } from "nsh/test";
import { docTarget, markdownLinks } from "./docLinks";

test("markdownLinks finds every link of a line, in order", () => {
  const links = markdownLinks("See [fmt::Display](file:///src/main.rs#L12,5) and [docs](https://example.com/a).");
  expect(links).toEqual([
    { label: "fmt::Display", href: "file:///src/main.rs#L12,5" },
    { label: "docs", href: "https://example.com/a" },
  ]);
});

test("markdownLinks skips images and bare URLs, which are not this markup", () => {
  expect(markdownLinks("![icon](file:///icon.png) https://example.com/b")).toEqual([]);
});

test("docTarget resolves a file link's line and column, 0-based", () => {
  expect(docTarget("file:///src/main.rs#L12,5", "/proj")).toEqual({ path: "/src/main.rs", line: 11, col: 4 });
  expect(docTarget("file:///src/main.rs", "/proj")).toEqual({ path: "/src/main.rs", line: 0, col: 0 });
  // The reference decodes %2C (typescript-language-server's fragment).
  expect(docTarget("file:///a%20b.rs#L3%2C7", "/proj")).toEqual({ path: "/a b.rs", line: 2, col: 6 });
});

test("docTarget keeps a Windows drive path and refuses another share", () => {
  expect(docTarget("file:///C:/src/main.rs#L2", "/proj")).toEqual({ path: "C:/src/main.rs", line: 1, col: 0 });
  expect(docTarget("file:///Volumes/other/src/main.rs", "/Volumes/proj")).toBe(null);
  expect(docTarget("file:///Volumes/proj/src/main.rs", "/Volumes/proj")).toEqual({
    path: "/Volumes/proj/src/main.rs",
    line: 0,
    col: 0,
  });
});

test("docTarget answers a web URL and refuses every other scheme", () => {
  expect(docTarget("https://docs.python.org/3/library/os.html", "/proj")).toEqual({
    url: "https://docs.python.org/3/library/os.html",
  });
  expect(docTarget("http://example.com", "/proj")).toBe(null);
  // The reference's `jdt://` virtual URIs need the server's metadata.
  expect(docTarget("jdt://contents/java.base/java.lang/String.class", "/proj")).toBe(null);
});
