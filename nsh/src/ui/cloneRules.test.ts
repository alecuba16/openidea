/**
 * The clone rules the reference's `clone.tsx` owns, pinned before the
 * dialog: the folder name git picks from a URL, the destination join,
 * the form validation and the parent remembering, because a clone into
 * the wrong folder is the one mistake this port cannot undo for the user.
 */
import { expect, test } from "nsh/test";
import { cloneDirName, destinationOf, parentOf, progressFraction, validateClone } from "./cloneRules";

test("cloneDirName picks git's folder name from the URL", () => {
  // The reference's own examples: https and ssh, the .git suffix dropped.
  expect(cloneDirName("https://h/o/repo.git")).toBe("repo");
  expect(cloneDirName("git@h:o/r")).toBe("r");
  expect(cloneDirName("  https://h/o/repo.git/  ")).toBe("repo");
  // A query string is not part of the name; trailing separators are trimmed.
  expect(cloneDirName("https://h/o/repo.git?x=1")).toBe("repo");
  expect(cloneDirName("https://h/o/repo/")).toBe("repo");
  // Backslashes separate as slashes do on a Windows-looking URL.
  expect(cloneDirName("https://h/o\\repo.git")).toBe("repo");
  // Odd characters become dashes, leading dots and dashes go.
  expect(cloneDirName("https://h/o/odd name.git")).toBe("odd-name");
  expect(cloneDirName("https://h/o/.hidden")).toBe("hidden");
  expect(cloneDirName("")).toBe("");
});

test("joinPath keeps one separator and an absolute parent absolute", () => {
  expect(destinationOf("/home/u", "repo")).toBe("/home/u/repo");
  expect(destinationOf("/home/u/", "repo")).toBe("/home/u/repo");
  expect(destinationOf("/home/u///", "repo")).toBe("/home/u/repo");
  // An empty name means the parent alone; an empty parent is just the name.
  expect(destinationOf("/home/u", "")).toBe("/home/u");
  expect(destinationOf("", "repo")).toBe("repo");
});

test("parentOf trims the child off, keeping / as /", () => {
  expect(parentOf("/home/u/repo")).toBe("/home/u");
  expect(parentOf("/home/u/repo/")).toBe("/home/u");
  expect(parentOf("/repo")).toBe("");
  expect(parentOf("/")).toBe("");
});

test("validateClone refuses the values the reference refuses", () => {
  expect(validateClone("", "/d")).toBe("Enter a repository URL");
  expect(validateClone("https://h/o/r.git", "")).toBe("Choose a directory");
  expect(validateClone("has spaces.git", "/d")).toBe("The URL must not contain spaces");
  expect(validateClone("-rf", "/d")).toBe("Invalid repository URL");
  expect(validateClone("repo.git", "relative/path")).toBe("The directory must be an absolute path");
  expect(validateClone("https://h/o/r.git", "/d/r")).toBeNull();
  // Whitespace is the user's, not the wire's: the trimmed URL passes.
  expect(validateClone("  https://h/o/r.git  ", "/d/r")).toBeNull();
});

test("progressFraction reads git's own percentage lines", () => {
  expect(progressFraction("Receiving objects:  45% (9/20)")).toBe(0.45);
  expect(progressFraction("Counting objects: 100% (20/20), done.")).toBe(1);
  expect(progressFraction("Resolving deltas: 0%")).toBe(0);
  // A line without a percentage carries no fraction, however long.
  expect(progressFraction("Cloning into 'repo'...")).toBeNull();
  expect(progressFraction("done 101%")).toBeNull();
});
