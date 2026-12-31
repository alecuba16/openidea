/**
 * In-app notifications, as the desktop app's balloons: a stack of short
 * messages in the corner. Every notification is also kept, newest first, as
 * the history the Notifications tool window lists. Errors carry the backend's
 * text, so a failed command is visible instead of silent.
 *
 * "Don't Show Again" (app-wide and for this project) mutes one notification
 * by its key, else its text, through `settings_set` on the wire both sides
 * share (`notifications.muted`, as the reference's `suppressKey` does), so a
 * muted notification never shows again. The per-project list lives in this
 * shell's session memory, as the reference keeps its own in `localStorage`.
 */
import { computed, signal, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke } from "./ipc";

export type Kind = "info" | "warn" | "error";

export type NotificationAction = { label: string; run: () => void };

export type Notification = {
  id: number;
  kind: Kind;
  text: string;
  /** When it arrived, as `Date.now()`. */
  time: number;
  /** Read once its balloon went away or the window listed it; the window lists the record either way. */
  read: boolean;
  /** Currently shown as a balloon. */
  balloon: boolean;
  /** Offered on the notification; the window runs them. */
  actions?: NotificationAction[];
  /** What "Don't Show Again" mutes: the key when the caller gave one, else the text. */
  key?: string;
  /** The notification's group, as the reference's `groupOf` assigns one. */
  group?: string;
};

/** History, newest first; the balloon stack and the window read the same list. */
export const notifications = signal<Notification[]>([]);

export const unreadCount = computed(() => notifications().filter((n) => !n.read).length);

const MAX_BALLOONS = 3;
const MAX_HISTORY = 200;
let next = 1;

/** Shows a message as a balloon for a few seconds, and files it in the history. */
export function notify(props: {
  kind?: Kind;
  text: string;
  timeoutMs?: number;
  actions?: NotificationAction[];
  key?: string;
  group?: string;
}) {
  // A muted notification never shows: the reference drops it in `notify` before it files.
  if (isMuted({ key: props.key, text: props.text })) return;
  const id = next++;
  const kind = props.kind ?? "info";
  notifications.update((list) =>
    [
      {
        id,
        kind,
        text: props.text,
        time: Date.now(),
        read: false,
        balloon: true,
        actions: props.actions,
        key: props.key,
        group: props.group ?? groupOf({ key: props.key }),
      },
      ...list,
    ].slice(0, MAX_HISTORY),
  );
  setTimeout(() => dismiss(id), props.timeoutMs ?? (kind === "error" ? 8000 : 4000));
}

/** The reference's `groupOf`: the caller's group, else the key's prefix, else system. */
function groupOf(n: { key?: string }): string {
  if (n.key?.startsWith("app.update")) return "updates";
  if (n.key?.startsWith("lsp")) return "lsp";
  return "system";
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

/** The reference's read-on-view (Notifications.tsx:148-150): a visible window marks everything read. */
export function markAllRead() {
  // The reference's own map keeps an entry that needs no change, so the list
  // stays the same objects when everything is read already: a read-on-view
  // effect that re-reads the list must not see fresh references forever.
  let changed = false;
  const next = notifications().map((n) => (n.read ? n : ((changed = true), { ...n, read: true })));
  if (changed) notifications.set(next);
}

/** A notification muted with "Don't Show Again": matched by `id`, listed by `title`. */
export type MutedNotification = { id: string; title: string; verbatim: boolean };

/** The muted list as the last `settings_get_global` answer filled it. */
const muted = signal<MutedNotification[]>([]);

/**
 * Loads the app-wide muted list, as the reference reads it from its settings.
 * Called after the connection is up (never from `notify`, so an action's own
 * wire trace stays exact), and again whenever the settings change.
 */
export async function refreshMuted(): Promise<void> {
  try {
    const settings = await call(invoke<{ notifications?: { muted?: MutedNotification[] } }>("settings_get_global"));
    muted.set((settings.notifications?.muted ?? []).filter((m) => !!m.id));
  } catch {
    muted.set([]);
  }
}

/** The app-wide muted list. */
function mutedList(): MutedNotification[] {
  return muted();
}

/** Stable identifier used when muting a single notification, as `notificationSuppressionId`. */
export function suppressionId(n: { key?: string; text?: string }): string {
  return n.key ?? n.text ?? "";
}

/**
 * The per-project muted list. The reference keeps it in `localStorage` per
 * project root; this shell has no storage of its own, so the list lives in
 * memory for this session, which is what the pair needs to mute a
 * notification here and now.
 */
let projectMutedList: MutedNotification[] = [];

function projectMuted(): MutedNotification[] {
  return projectMutedList;
}

function storeProjectMuted(list: MutedNotification[]) {
  projectMutedList = list;
}

/** Muted everywhere or in this shell, as the reference's `isMuted`. */
export function isMuted(n: { key?: string; text?: string }): boolean {
  const id = suppressionId(n);
  if (!id) return false;
  return [...mutedList(), ...projectMuted()].some((m) => m.id === id);
}

/**
 * "Don't Show Again" (notificationStore.ts:163-175): mutes this notification by
 * its key, else its text, in the app-wide `notifications.muted` setting.
 */
export async function suppressEverywhere(n: { key?: string; text?: string }): Promise<void> {
  const id = suppressionId(n);
  if (!id) return;
  const list = [...mutedList().filter((m) => m.id !== id), { id, title: n.text || id, verbatim: true }].sort((a, b) =>
    a.id.localeCompare(b.id),
  );
  await call(invoke("settings_set", { scope: "global", key: "notifications.muted", value: JSON.stringify(list) }));
  muted.set(list);
  dismissMuted(id);
}

/** "Don't Show Again for This Project", as `suppressKeyInProject`: this shell's session list only. */
export function suppressInProject(n: { key?: string; text?: string }): void {
  const id = suppressionId(n);
  if (!id) return;
  storeProjectMuted([...projectMuted().filter((m) => m.id !== id), { id, title: n.text || id, verbatim: true }]);
  dismissMuted(id);
}

/** Closes the balloons of a notification just muted; the history keeps its entries. */
function dismissMuted(id: string) {
  notifications.update((list) =>
    list.flatMap((x) => (suppressionId(x) !== id || !x.balloon ? [x] : [{ ...x, balloon: false }])),
  );
}

/** Errors always show; others offer Don't Show Again, as `canSuppress`. */
export function canSuppress(n: Notification): boolean {
  return n.kind !== "error" && !isMuted(n);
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
