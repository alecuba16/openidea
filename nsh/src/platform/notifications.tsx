/**
 * In-app notifications, as the desktop app's balloons: a stack of short
 * messages in the corner. Every notification is also kept, newest first, as
 * the history the Notifications tool window lists. Errors carry the backend's
 * text, so a failed command is visible instead of silent.
 */
import { computed, signal, Text, View } from "nsh";
import { Button } from "nsh/base";

export type Kind = "info" | "warn" | "error";

export type NotificationAction = { label: string; run: () => void };

export type Notification = {
  id: number;
  kind: Kind;
  text: string;
  /** When it arrived, as `Date.now()`. */
  time: number;
  /** Read once its balloon went away; the window lists the record either way. */
  read: boolean;
  /** Currently shown as a balloon. */
  balloon: boolean;
  /** Offered on the notification; the window runs them. */
  actions?: NotificationAction[];
};

/** History, newest first; the balloon stack and the window read the same list. */
export const notifications = signal<Notification[]>([]);

export const unreadCount = computed(() => notifications().filter((n) => !n.read).length);

const MAX_BALLOONS = 3;
const MAX_HISTORY = 200;
let next = 1;

/** Shows a message as a balloon for a few seconds, and files it in the history. */
export function notify(props: { kind?: Kind; text: string; timeoutMs?: number; actions?: NotificationAction[] }) {
  const id = next++;
  const kind = props.kind ?? "info";
  notifications.update((list) =>
    [
      { id, kind, text: props.text, time: Date.now(), read: false, balloon: true, actions: props.actions },
      ...list,
    ].slice(0, MAX_HISTORY),
  );
  setTimeout(() => dismiss(id), props.timeoutMs ?? (kind === "error" ? 8000 : 4000));
}

/** Drops the balloon; the record stays in the history, now read. */
export function dismiss(id: number) {
  notifications.update((list) => list.map((n) => (n.id === id ? { ...n, balloon: false, read: true } : n)));
}

/** Deletes the record: the window's per-item dismiss. */
export function removeNotification(id: number) {
  notifications.update((list) => list.filter((n) => n.id !== id));
}

export function clearNotifications() {
  notifications.set([]);
}

/** The balloons, newest at the bottom, as the reference stacks them. */
const balloons = computed(() =>
  notifications()
    .filter((n) => n.balloon)
    .slice(0, MAX_BALLOONS)
    .reverse(),
);

const tone = (kind: Kind) =>
  kind === "error" ? "text-destructive" : kind === "warn" ? "text-fg" : "text-fg-secondary";

/** One balloon: the message, its dismiss button, and its own actions. */
function Balloon(props: { notification: Notification }) {
  const n = () => props.notification;
  const actions = n().actions ?? [];
  return (
    <View class="bg-popover rounded-md px-3 py-2 border border-border gap-1">
      <View class="flex-row items-start gap-2">
        <Text class={`flex-1 text-[12px] ${tone(n().kind)}`}>{n().text}</Text>
        {/* The balloon itself is not the dismiss target: it carries actions. */}
        <Button accessibilityLabel="Dismiss notification" onPress={() => dismiss(n().id)} class="px-1 rounded-sm">
          <Text class="text-[11px] text-fg-secondary">✕</Text>
        </Button>
      </View>
      <If when={actions.length > 0}>
        <View class="flex-row gap-2">
          {actions.map((a) => (
            <Button
              accessibilityLabel={a.label}
              onPress={() => {
                a.run();
                dismiss(n().id);
              }}
              class="px-2 py-1 rounded-sm border border-border"
            >
              <Text class="text-[11px] text-fg">{a.label}</Text>
            </Button>
          ))}
        </View>
      </If>
    </View>
  );
}

export function NotificationStack() {
  return (
    <View class="absolute bottom-8 right-3 gap-2" style={{ width: 320 }}>
      <Each of={balloons()} key={(n: Notification) => String(n.id)}>
        {(n: () => Notification) => <Balloon notification={n()} />}
      </Each>
    </View>
  );
}
