/**
 * The backend's `appearance.theme` mapped onto nsh's own light/dark switch.
 *
 * The reference's five built-in themes carry a kind, and the whole palette hangs
 * off it, so a port that ignored the setting drew Islands Light while the
 * reference drew Islands Dark. nsh has two appearances, not five themes: this
 * checks each id lands on the reference's kind.
 */
import { expect, test } from "nsh/test";
import { appearanceOf, schemeOf } from "./theme";

test("the built-in themes split into the reference's two kinds", () => {
  // `src/platform/themes.ts`: light, dark, dark-hc, solarized-light, solarized-dark.
  expect(schemeOf("light")).toBe("light");
  expect(schemeOf("solarized-light")).toBe("light");
  expect(schemeOf("dark")).toBe("dark");
  expect(schemeOf("dark-hc")).toBe("dark");
  expect(schemeOf("solarized-dark")).toBe("dark");
});

test("an unknown or missing theme keeps the light appearance", () => {
  expect(schemeOf("")).toBe("light");
});

test("syncWithOs and the system theme both mean Follow System, as in the reference", () => {
  // `resolveThemeChoice` returns the preferred theme while `syncWithOs` or
  // `theme === "system"`: nsh answers that itself, so the setting is passed on
  // instead of being flattened to one palette.
  expect(appearanceOf("dark", true)).toBe("system");
  expect(appearanceOf("system", false)).toBe("system");
  expect(appearanceOf("dark", false)).toBe("dark");
  expect(appearanceOf("light", false)).toBe("light");
});
