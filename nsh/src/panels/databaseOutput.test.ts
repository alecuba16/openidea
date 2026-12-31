/**
 * The follow rule's pure half: what a focus move does to the panel's console
 * choice, tested without the backend, as `jupyterVariables.test.ts` tests its
 * follow. A focus move to a listed SQL document that differs from the last
 * followed one clears a manual pick and selects it; every other focus changes
 * nothing, so a pick stands until another console is focused, as the
 * reference's `prev.editor === path` check does. The editor is not in a
 * harness, so the driven half of the rule lives in `databaseOutput.test.tsx`.
 */
import { expect, test } from "nsh/test";
import { followedConsole } from "./databaseOutput";

const CONSOLES = [
  { path: "/proj/consoles/db/shop/console.sql", id: "db:shop", label: "console.sql · shop" },
  { path: "/proj/scratch/notes.sql", id: "db:shop", label: "notes.sql · shop" },
];

function doc(language: string, path: string) {
  return { id: 1, path, text: "", version: 1, language, dirty: false, readOnly: false };
}

test("followedConsole: a focus move to a listed SQL document clears the pick and selects it", () => {
  expect(
    followedConsole(doc("sql", "/proj/scratch/notes.sql"), CONSOLES, {
      lastFollowed: null,
      manual: "/proj/consoles/db/shop/console.sql",
      selected: "/proj/consoles/db/shop/console.sql",
    }),
  ).toEqual({ lastFollowed: "/proj/scratch/notes.sql", manual: null, selected: "/proj/scratch/notes.sql" });
});

test("followedConsole: the same console focused again keeps the manual pick", () => {
  expect(
    followedConsole(doc("sql", "/proj/scratch/notes.sql"), CONSOLES, {
      lastFollowed: "/proj/scratch/notes.sql",
      manual: "/proj/consoles/db/shop/console.sql",
      selected: "/proj/consoles/db/shop/console.sql",
    }),
  ).toEqual({
    lastFollowed: "/proj/scratch/notes.sql",
    manual: "/proj/consoles/db/shop/console.sql",
    selected: "/proj/consoles/db/shop/console.sql",
  });
});

test("followedConsole: a SQL document the consoles do not list changes nothing", () => {
  expect(
    followedConsole(doc("sql", "/proj/elsewhere/query.sql"), CONSOLES, {
      lastFollowed: "/proj/scratch/notes.sql",
      manual: null,
      selected: "/proj/scratch/notes.sql",
    }),
  ).toEqual({ lastFollowed: "/proj/scratch/notes.sql", manual: null, selected: "/proj/scratch/notes.sql" });
});

test("followedConsole: a non-SQL focus, and none, keep the console and the pick", () => {
  expect(
    followedConsole(doc("rust", "/proj/main.rs"), CONSOLES, {
      lastFollowed: "/proj/scratch/notes.sql",
      manual: "/proj/consoles/db/shop/console.sql",
      selected: "/proj/consoles/db/shop/console.sql",
    }),
  ).toEqual({
    lastFollowed: "/proj/scratch/notes.sql",
    manual: "/proj/consoles/db/shop/console.sql",
    selected: "/proj/consoles/db/shop/console.sql",
  });
  expect(followedConsole(null, CONSOLES, { lastFollowed: null, manual: null, selected: null })).toEqual({
    lastFollowed: null,
    manual: null,
    selected: null,
  });
});
