import { expect, test } from "nsh/test";
import { newestRecentPath, parseListeningPort } from "./boot";

test("parseListeningPort reads the port of the start-up line and nothing else", () => {
  expect(parseListeningPort("OpenIDEA Web IDE listening on http://127.0.0.1:51342/")).toBe(51342);
  expect(parseListeningPort("Access URL with token: http://127.0.0.1:51342/?token=x")).toBe(null);
  expect(parseListeningPort("openidea-server 0.1.62 web mode listening on http://127.0.0.1:8080/")).toBe(8080);
  expect(parseListeningPort("listening on http://127.0.0.1:0/")).toBe(null);
});

test("newestRecentPath takes the newest project that is still on disk", () => {
  expect(
    newestRecentPath([
      { path: "/p/old", openedAtMs: 100, missing: false },
      { path: "/p/new", openedAtMs: 300, missing: false },
      { path: "/p/gone", openedAtMs: 400, missing: true },
    ]),
  ).toBe("/p/new");
  expect(newestRecentPath([])).toBe(null);
  expect(newestRecentPath([{ path: null, openedAtMs: 10 }])).toBe(null);
});
