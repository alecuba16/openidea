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
 * in the header, per-item dismiss, clear all, and a notification's own
 * actions. Not ported, deliberately rather than faked: notification groups
 * and their "Don't Show Again" (no settings live in this shell), a source
 * name per group, and the read-on-view of the reference (a notification is
 * read here when its balloon went away).
 */
import { computed, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import {
  clearNotifications,
  notifications,
  removeNotification,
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

function NotificationRow(props: { item: Notification }) {
  const n = props.item;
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
      {n.actions && n.actions.length > 0 ? (
        <View class="flex-row flex-wrap gap-2 pt-1">
          {n.actions.map((a) => (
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
