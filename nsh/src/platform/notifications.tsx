/**
 * In-app notifications, as the desktop app's balloons: a stack of short
 * messages in the corner. Errors carry the backend's text, so a failed command
 * is visible instead of silent.
 */
import { signal, Text, View } from "nsh";

export type Kind = "info" | "warn" | "error";

export type Notification = { id: number; kind: Kind; text: string };

export const notifications = signal<Notification[]>([]);

let next = 1;

/** Shows a message for a few seconds. */
export function notify(props: { kind?: Kind; text: string; timeoutMs?: number }) {
  const id = next++;
  const kind = props.kind ?? "info";
  notifications.update((list) => [...list, { id, kind, text: props.text }]);
  setTimeout(() => dismiss(id), props.timeoutMs ?? (kind === "error" ? 8000 : 4000));
}

export function dismiss(id: number) {
  notifications.update((list) => list.filter((n) => n.id !== id));
}

const tone = (kind: Kind) =>
  kind === "error" ? "text-destructive" : kind === "warn" ? "text-fg" : "text-fg-secondary";

export function NotificationStack() {
  return (
    <View class="absolute bottom-8 right-3 gap-2" style={{ width: 320 }}>
      <Each of={notifications()} key={(n) => String(n.id)}>
        {(n) => (
          <View
            class="bg-popover rounded-md px-3 py-2 border border-border"
            role="button"
            accessibilityLabel="Dismiss"
            onPress={() => dismiss(n().id)}
          >
            <Text class="text-[12px]" style={{ color: undefined }}>
              <Text class={tone(n().kind)}>{n().text}</Text>
            </Text>
          </View>
        )}
      </Each>
    </View>
  );
}
