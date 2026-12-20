/**
 * The notification history behind the Notifications tool window, and the balloon
 * stack that shares it.
 *
 * The window has no backend: it lists `src/platform/notifications.tsx`. These
 * tests cover the store rules that are easy to get wrong, that a balloon going
 * away keeps the record (the window still lists it), that the store is newest
 * first and bounded, and that the window's own dismiss is the one that deletes.
 *
 * What is not here: drawing a balloon and pressing its action. A test's `notify`
 * call reaches the store in the test's own bundle, not the app `open` started, so
 * a balloon cannot be raised from the test process; that is verified in the
 * served bundle instead (`docs/panel-audit.md`).
 */
import { expect, test } from "nsh/test";
import {
  clearNotifications,
  dismiss,
  notify,
  notifications,
  removeNotification,
  unreadCount,
} from "./src/platform/notifications";

test("keeps a notification after its balloon goes away", async () => {
  clearNotifications();
  notify({ kind: "error", text: "term_spawn failed" });
  expect(notifications().length).toBe(1);
  expect(notifications()[0]!.balloon).toBe(true);
  expect(unreadCount()).toBe(1);

  dismiss(notifications()[0]!.id);
  expect(notifications().length).toBe(1);
  expect(notifications()[0]!.balloon).toBe(false);
  expect(notifications()[0]!.read).toBe(true);
  expect(unreadCount()).toBe(0);
});

test("newest first, and the window's dismiss deletes the record", async () => {
  clearNotifications();
  notify({ text: "first" });
  notify({ text: "second" });
  expect(notifications().map((n) => n.text)).toEqual(["second", "first"]);

  removeNotification(notifications()[0]!.id);
  expect(notifications().map((n) => n.text)).toEqual(["first"]);
});

test("history is bounded", async () => {
  clearNotifications();
  for (let i = 0; i < 205; i++) notify({ text: `n${i}` });
  expect(notifications().length).toBe(200);
  expect(notifications()[0]!.text).toBe("n204");
});
