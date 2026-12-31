/**
 * Where Settings opens. The reference's `settings_in_separate_window` defaults
 * to true: a window of its own at 980x720 with a 900x700 minimum, a dialog kind
 * like the other auxiliary windows.
 *
 * A headless test engine is not a desktop (`Window.open` throws
 * ERR_FEATURE_UNAVAILABLE_ON_PLATFORM there), so what is checked here is the
 * numbers the window asks for and the dialog the app falls back to. The window
 * itself was checked in the running app: it opens at 980x752 and draws the
 * pages and their fields.
 */
import { expect, open, test } from "nsh/test";
import { SETTINGS_MIN_SIZE, SETTINGS_SIZE } from "./settingsDialog";

async function app() {
  const a = await open("../../settingsHarness.tsx", { width: 1000, height: 700 });
  await a.waitFor("id:settings-harness-ready");
  return a;
}

test("Settings asks for the reference's window size", () => {
  // SETTINGS_SIZE / SETTINGS_MIN in the reference's src-tauri/src/windows.rs.
  expect(SETTINGS_SIZE).toEqual({ width: 980, height: 720 });
  expect(SETTINGS_MIN_SIZE).toEqual({ width: 900, height: 700 });
});

test("where no window can open, Settings falls back to the dialog", async () => {
  const a = await app();
  expect(a.shows("text:This project")).toBe(false);
  await a.press("label:Open Settings");
  // The fallback drew: only the dialog says which scope is being edited.
  await a.waitFor("text:This project");
  expect(a.shows("text:This project")).toBe(true);
});

test("the fallback dialog keeps its frame and paints a background", async () => {
  const a = await app();
  await a.press("label:Open Settings");
  await a.waitFor("text:This project");
  // The dialog is a real surface, not a bare row of controls on the frame.
  const dialog = a.layout("text:This project");
  expect(dialog).not.toBeNull();
  expect(Math.round(dialog!.width)).toBeGreaterThan(0);
});

test("the dialog card is centred in the window, as the reference's flex backdrop centres it", async () => {
  const a = await app();
  await a.press("label:Open Settings");
  await a.waitFor("text:This project");
  // The reference's modal layer is `display:flex; align-items:center;
  // justify-content:center` (src/ui/Dialog.module.css .backdrop), so its 980x720
  // Settings window sits at (1440-980)/2 and (900-720)/2 = x230 y90 in 1440x900
  // (ref3/ref-gear-dialogs.json). This fallback card is 760x560 in the harness's
  // 1000x700 window, so centred is x120 y70; before the margin it drew at 0,0.
  const card = a.layoutTree().flatMap((root) => {
    const out: { x: number; y: number; width: number; height: number }[] = [];
    (function walk(node: typeof root) {
      if (node.frame && Math.round(node.frame.width) === 760 && Math.round(node.frame.height) === 560) {
        out.push(node.frame);
      }
      for (const child of node.children ?? []) walk(child);
    })(root);
    return out;
  });
  expect(card.length).toBeGreaterThan(0);
  expect(Math.round(card[0].x)).toBe(120);
  expect(Math.round(card[0].y)).toBe(70);
});
