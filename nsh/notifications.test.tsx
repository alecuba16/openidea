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
  canSuppress,
  clearNotifications,
  dismiss,
  isMuted,
  markAllRead,
  notify,
  notifications,
  removeNotification,
  suppressInProject,
  suppressionId,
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

/*
 * Don't Show Again, the reference's store rules (notificationStore.ts): the
 * key identifies a notification when it has one, else its text; a muted
 * notification never reaches the history; errors are never offered the
 * action. The app-wide list goes through `settings_set`, so it is covered
 * by the served bundle; the per-project list is this shell's own state and
 * the store rules around it are testable here.
 */
test("suppressionId is the key, else the text", async () => {
  expect(suppressionId({ key: "update.available", text: "OpenIDEA 1.2 is out" })).toBe("update.available");
  expect(suppressionId({ text: "OpenIDEA 1.2 is out" })).toBe("OpenIDEA 1.2 is out");
});

test("Don't Show Again for This Project mutes and drops the notification", async () => {
  clearNotifications();
  notify({ text: "a verbose thing happened" });
  notify({ text: "another one" });
  suppressInProject({ text: "a verbose thing happened" });
  // The balloon of the muted one closed; its history entry stays, newest first.
  expect(notifications().map((n) => [n.text, n.balloon])).toEqual([
    ["another one", true],
    ["a verbose thing happened", false],
  ]);
  // And the next one of the same text never arrives.
  notify({ text: "a verbose thing happened" });
  expect(notifications().map((n) => n.text)).toEqual(["another one", "a verbose thing happened"]);
});

test("a keyed notification mutes by its key", async () => {
  clearNotifications();
  notify({ key: "update.available", text: "OpenIDEA 1.2 is out" });
  expect(isMuted({ key: "update.available" })).toBe(false);
  suppressInProject({ key: "update.available", text: "OpenIDEA 1.2 is out" });
  expect(isMuted({ key: "update.available" })).toBe(true);
  // A different text under the same key is the same notification.
  notify({ key: "update.available", text: "OpenIDEA 1.3 is out" });
  expect(notifications().length).toBe(1);
});

test("errors never offer Don't Show Again", async () => {
  clearNotifications();
  notify({ kind: "error", text: "term_spawn failed" });
  notify({ text: "an info thing" });
  // Newest first: the info notification is index 0, the error below it.
  expect(canSuppress(notifications()[0]!)).toBe(true);
  expect(canSuppress(notifications()[1]!)).toBe(false);
});

/*
 * Read-on-view, as the window's effect drives it (panels/notifications.tsx):
 * once everything is read, marking everything read again must not replace the
 * list, or an effect that reads the store and calls markAllRead never settles
 * ("an effect keeps changing what it reads", seen live opening the bell).
 */
test("marking all read twice keeps the same list objects", async () => {
  clearNotifications();
  notify({ text: "a" });
  notify({ text: "b" });
  markAllRead();
  expect(unreadCount()).toBe(0);
  const before = notifications();
  markAllRead();
  expect(notifications()).toBe(before);
});
