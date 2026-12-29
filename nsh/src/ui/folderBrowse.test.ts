/**
 * The folder browser's pure rules, pinned before the view exists: the path
 * algebra the picker draws with (a parent, a joined child, breadcrumb
 * segments), the row filtering the reference's `hidden` option stands for, and
 * the honest message a refused read shows. Pure so a headless run can pin each
 * one with no engine and no wire.
 */
import { expect, test } from "nsh/test";
import { breadcrumb, browserError, joinPath, parentOf, visibleFolders } from "./folderBrowse";

test("parentOf climbs one directory and stops at the root", () => {
  expect(parentOf("/Users/me/projects")).toBe("/Users/me");
  expect(parentOf("/Users/me/projects/")).toBe("/Users/me");
  expect(parentOf("/Users")).toBe("/");
  expect(parentOf("/")).toBe("/");
});

test("joinPath appends without doubling the slash and keeps absolute paths absolute", () => {
  expect(joinPath("/Users/me", "src")).toBe("/Users/me/src");
  expect(joinPath("/Users/me/", "src")).toBe("/Users/me/src");
  expect(joinPath("/", "Users")).toBe("/Users");
});

test("breadcrumb walks from the root segment down to the path", () => {
  expect(breadcrumb("/")).toEqual([{ label: "/", path: "/" }]);
  expect(breadcrumb("/Users/me/projects")).toEqual([
    { label: "/", path: "/" },
    { label: "Users", path: "/Users" },
    { label: "me", path: "/Users/me" },
    { label: "projects", path: "/Users/me/projects" },
  ]);
  expect(breadcrumb("/Users/me/projects/").map((s) => s.path)).toEqual([
    "/",
    "/Users",
    "/Users/me",
    "/Users/me/projects",
  ]);
});

test("visibleFolders lists directories only, sorted case-insensitively", () => {
  const entries = [
    entry("main.rs", "file"),
    entry("src", "dir"),
    entry("Applications", "dir"),
    entry("Notes.txt", "file"),
  ];
  expect(visibleFolders(entries, false).map((e) => e.name)).toEqual(["Applications", "src"]);
});

test("visibleFolders hides dot-folders unless the hidden option is on", () => {
  const entries = [entry(".git", "dir"), entry("src", "dir"), entry(".cache", "dir")];
  expect(visibleFolders(entries, false).map((e) => e.name)).toEqual(["src"]);
  expect(visibleFolders(entries, true).map((e) => e.name)).toEqual([".cache", ".git", "src"]);
});

test("visibleFolders never offers .. as a row", () => {
  const entries = [entry("..", "dir"), entry("src", "dir")];
  expect(visibleFolders(entries, false).map((e) => e.name)).toEqual(["src"]);
  expect(visibleFolders(entries, true).map((e) => e.name)).toEqual(["src"]);
});

test("browserError shows the wire's own message", () => {
  expect(browserError(new Error("No such file or directory (os error 2)"))).toBe(
    "No such file or directory (os error 2)",
  );
  // A non-Error throw still says something honest instead of swallowing.
  expect(browserError("refused")).toBe("refused");
  expect(browserError(null)).toBe("The folder could not be read");
});

function entry(name: string, kind: string) {
  return { name, kind, path: `/p/${name}` };
}
