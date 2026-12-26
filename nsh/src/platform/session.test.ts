import { expect, test } from "nsh/test";
import { nameForPath, sameRoot } from "./session";

test("nameForPath takes the last segment and tolerates trailing slashes", () => {
  expect(nameForPath(null)).toBe("");
  expect(nameForPath("/home/me/openidea")).toBe("openidea");
  expect(nameForPath("/home/me/openidea/")).toBe("openidea");
  expect(nameForPath("/")).toBe("/");
});

test("sameRoot treats a trailing slash as the same folder, and null as no match", () => {
  expect(sameRoot("/p/rust-app", "/p/rust-app")).toBe(true);
  expect(sameRoot("/p/rust-app/", "/p/rust-app")).toBe(true);
  expect(sameRoot("/p/rust-app", "/p/python-app")).toBe(false);
  expect(sameRoot("/p/rust-app", null)).toBe(false);
  expect(sameRoot(null, null)).toBe(false);
});
