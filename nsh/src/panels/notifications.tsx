/**
 * The Notifications tool window: the history of everything the balloons
 * showed, newest first.
 *
 * The reference's window (`src/workbench/Notifications.tsx`) reads the same
 * in-process store its balloons read (`src/workbench/notificationStore.ts`);
 * there is no notification command or event on the wire, so this port reads
 * `platform/notifications.tsx` the same way and calls no backend. The store
 * retains every notification after its balloon went away, as the reference
 * does: the balloon's dismissal reads the record, it does not delete it.
 *
 * Ported: the newest-first list with level, text and time, the unread count
 * in the header, per-item dismiss, clear all, a notification's own actions,
 * the reference's read-on-view (a visible window marks everything read,
 * `Notifications.tsx:148-150`), and the Don't Show Again pair
 * (`Notifications.tsx:46-60`): Don't Show Again mutes the notification
 * app-wide through the shared settings wire, Don't Show Again for This Project
 * in this session's list (the reference keeps it in `localStorage`; this shell
 * has no storage). Not ported, deliberately rather than faked:
 * the Settings › Notifications group list itself (this shell draws no settings
 * pages; the group a notification belongs to still drives its muting).
 */
import { computed, effect, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import {
  canSuppress,
  clearNotifications,
  markAllRead,
  notifications,
  removeNotification,
  suppressEverywhere,
  suppressInProject,
  unreadCount,
  type Kind,
  type Notification,
} from "../platform/notifications";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

const LEVEL_LABEL: Record<Kind, string> = { info: "Info", warn: "Warning", error: "Error" };

/** The reference's tone, word first so colour is never the only cue. */
const LEVEL_CLASS: Record<Kind, string> = {
  info: "text-fg-secondary",
  warn: "text-fg",
  error: "text-destructive",
};

function timeLabel(t: number): string {
  const d = new Date(t);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

/** The header's unread line: a count only while one is unread. */
function unreadLabel(): string {
  const n = unreadCount();
  return n === 0 ? "" : n === 1 ? "1 unread" : `${n} unread`;
}

/**
 * The notification's own actions, then the Don't Show Again pair, as the
 * reference's `notificationActions` (Notifications.tsx:46-60): the pair mutes
 * this notification only, and errors never offer it.
 */
function actionsOf(n: Notification): Array<{ label: string; run: () => void }> {
  const own = n.actions ?? [];
  if (!canSuppress(n)) return own;
  return [
    ...own,
    { label: "Don't Show Again", run: () => void suppressEverywhere(n).catch(() => {}) },
    { label: "Don't Show Again for This Project", run: () => suppressInProject(n) },
  ];
}

function NotificationRow(props: { item: Notification }) {
  const n = props.item;
  const actions = actionsOf(n);
  return (
    <View class="px-2 py-1.5">
      <View class="flex-row items-center gap-2">
        <Text class={`text-[11px] font-medium ${LEVEL_CLASS[n.kind]}`}>{LEVEL_LABEL[n.kind]}</Text>
        <Text class="text-[11px] text-fg-secondary">{timeLabel(n.time)}</Text>
        <View class="flex-1" />
        {!n.read ? <Text class="text-[11px] text-accent">unread</Text> : null}
        <Button
          accessibilityLabel="Dismiss notification"
          onPress={() => removeNotification(n.id)}
          class="rounded-md px-1.5 py-0.5 hover:bg-popover"
        >
          <Text class="text-[11px] text-fg-secondary">✕</Text>
        </Button>
      </View>
      <Text class="text-[12px] text-fg">{n.text}</Text>
      {actions.length > 0 ? (
        <View class="flex-row flex-wrap gap-2 pt-1">
          {actions.map((a) => (
            <Button
              accessibilityLabel={a.label}
              onPress={a.run}
              class="rounded-md bg-popover border border-border px-2 py-0.5"
            >
              <Text class="text-[11px] text-fg">{a.label}</Text>
            </Button>
          ))}
        </View>
      ) : null}
    </View>
  );
}

function NotificationsPanel() {
  const empty = computed(() => notifications().length === 0);
  // The reference's read-on-view (Notifications.tsx:148-150): the window
  // being open marks everything read, so the unread count is the balloons'.
  effect(() => {
    if (notifications().length) markAllRead();
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Text class="flex-1 text-[11px] text-fg-secondary">{unreadLabel()}</Text>
        <Button
          accessibilityLabel="Clear all notifications"
          disabled={empty()}
          onPress={clearNotifications}
          class="rounded-md px-2 py-1 hover:bg-popover disabled:text-fg-secondary"
        >
          <Text class="text-[11px] text-fg-secondary">Clear All</Text>
        </Button>
      </View>
      <List
        class="flex-1"
        each={notifications()}
        keyExtractor={(n) => String(n.id)}
        empty={<Text class="px-2 py-2 text-[12px] text-fg-secondary">No notifications</Text>}
        accessibilityLabel="Notifications"
      >
        {(n) => <NotificationRow item={n()} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "notifications",
  render: () => <NotificationsPanel />,
};
