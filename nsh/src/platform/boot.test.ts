import { expect, test } from "nsh/test";
import { newestRecentPath, parseListeningPort, welcomeText, within } from "./boot";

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

// The window stayed on its welcome screen for good when one boot command never
// answered: macOS holds the project read while it asks about the folder. Boot
// now gives up waiting, so the shell paints.
test("within gives up on work that never answers, and passes an answer through", async () => {
  const never = new Promise<string>(() => {});
  expect(await within(never, 20)).toBe(null);
  expect(await within(Promise.resolve("answered"), 5_000)).toBe("answered");
});

test("a connected backend says nothing is open, not that it is still connecting", () => {
  expect(welcomeText("connecting", false)).toBe("Connecting to openidea-server…");
  expect(welcomeText("idle", false)).toBe("Connecting to openidea-server…");
  expect(welcomeText("reconnecting", false)).toBe("Connecting to openidea-server…");
  expect(welcomeText("connected", false)).toBe("No project open");
  // A boot error is an answer too: the error line below carries the detail.
  expect(welcomeText("connecting", true)).toBe("No project open");
});
