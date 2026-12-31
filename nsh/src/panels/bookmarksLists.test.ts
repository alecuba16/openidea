/**
 * The list logic ported from the reference's bookmarks view: name validation
 * (`validateListName`) and the toggle semantics of `togglePathBookmark` on
 * the persisted store. The store runs against the real `Storage` module, as
 * the reference's own tests exercise `localStorage` itself.
 */
import { expect, test } from "nsh/test";
import { Storage } from "nsh";
import {
  defaultList,
  lists,
  pathBookmarks,
  togglePathBookmark,
  validateListName,
  type BookmarkList,
} from "./bookmarks";
import { projectRoot } from "./projectRoot";

const LISTS_PREFIX = "openidea.bookmarkLists.v1:";

test("validateListName rejects empty and duplicate names, the reference's own rules", () => {
  const all: BookmarkList[] = [
    { id: "default", name: "rust-app" },
    { id: "list2", name: "Bugfix" },
  ];
  expect(validateListName(all, "")).toBe("Name cannot be empty");
  expect(validateListName(all, "  ")).toBe("Name cannot be empty");
  expect(validateListName(all, "Bugfix")).toBe("A list named 'Bugfix' already exists");
  expect(validateListName(all, "bugfix")).toBe(null);
  expect(validateListName(all, "Bugfix", "list2")).toBe(null);
  expect(validateListName(all, "Rust-app")).toBe(null);
});

test("togglePathBookmark adds to the default list, then removes when every target is bookmarked", async () => {
  const key = `${LISTS_PREFIX}${projectRoot() ?? ""}`;
  await Storage.removeItem(key);
  await togglePathBookmark([{ path: "/tmp/nsh-bookmark-test/src", dir: true }]);
  const [added] = pathBookmarks();
  expect(added?.path).toBe("/tmp/nsh-bookmark-test/src");
  expect(added?.dir).toBe(true);
  expect(added?.list).toBe(defaultList());
  expect(typeof added?.created).toBe("number");
  await togglePathBookmark([{ path: "/tmp/nsh-bookmark-test/src", dir: true }]);
  expect(pathBookmarks()).toEqual([]);
  expect(lists().length).toBe(1);
  await Storage.removeItem(key);
});
