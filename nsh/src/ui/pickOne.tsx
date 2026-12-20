/**
 * A list picker: the dialog the reference opens whenever an action needs one of
 * several things chosen before it can run (a branch, a commit, a configuration,
 * a data source, a server).
 *
 * Most of the menu ids this port leaves unregistered are blocked on exactly
 * this, not on a missing command: the backend already answers the list, and the
 * action only needs the user's pick. `Dialog` hosts arbitrary children, so the
 * picker is a `List` of labels in a dialog, with the caller's own render for a
 * row and its own closing behaviour left alone.
 */
import { computed, signal, List, Text, View } from "nsh";
import { Button, Dialog } from "nsh/base";

export type PickItem<T> = {
  /** Stable key for the list. */
  key: string;
  /** The row's own text: a branch name, a commit subject, a configuration name. */
  label: string;
  /** A second line, when the picker has something more to say (an author, a date). */
  detail?: string;
  value: T;
};

type Pending<T> = {
  title: string;
  items: Array<PickItem<T>>;
  /** Empty-state text, for a list that turns out to have nothing in it. */
  empty: string;
  resolve: (picked: T | null) => void;
};

/*
 * The web host places a `Dialog` at the window's top-left rather than centring
 * it (an AlertDialog centres, because it is a native imperative panel). The
 * frame still reads as a dialog: it has its own size, border and scrim. Noted
 * here so the placement is a known host limitation, not a surprise.
 */

/**
 * The picker currently open, if any. One at a time: a second `pickOne` while a
 * dialog is open replaces it, which is what the reference does too (its pickers
 * are single dialogs, not a stack).
 */
const pending = signal<Pending<unknown> | null>(null);

/**
 * Asks the user to choose one of `items`.
 *
 * Resolves with the chosen value, or `null` when the dialog is dismissed
 * (Escape, a backdrop press, or Cancel) — never rejects, so a caller can write
 * `const picked = await pickOne(...); if (!picked) return;` without a try.
 */
export function pickOne<T>(options: { title: string; items: Array<PickItem<T>>; empty?: string }): Promise<T | null> {
  const previous = pending();
  const next = new Promise<T | null>((resolve) => {
    pending.set({
      title: options.title,
      items: options.items,
      empty: options.empty ?? "Nothing to choose from",
      resolve: (picked) => resolve(picked as T | null),
    });
  });
  // Release the picker this one replaced after the swap, so a caller awaiting it
  // never waits for a dialog that is no longer on screen.
  if (previous) queueMicrotask(() => previous.resolve(null));
  return next;
}

function close(picked: unknown) {
  const current = pending();
  pending.set(null);
  current?.resolve(picked);
}

/** Mounted once by the shell; draws whatever `pickOne` was asked for. */
export function PickDialog() {
  const open = computed(() => pending() !== null);
  const view = () => pending();
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) close(null);
      }}
      class="bg-popover rounded-md border border-border"
      style={{ width: 420, maxHeight: 480 }}
    >
      <If when={!!view()}>
        <View class="gap-2 px-3 py-3" style={{ width: 420, height: 300 }}>
          <Text class="text-[12px] font-medium text-fg">{view()?.title ?? ""}</Text>
          <List
            class="flex-1"
            each={view()?.items ?? []}
            keyExtractor={(item: PickItem<unknown>) => item.key}
            empty={<Text class="py-2 text-[12px] text-fg-secondary">{view()?.empty ?? ""}</Text>}
            accessibilityLabel={view()?.title ?? "Choose"}
          >
            {(item: () => PickItem<unknown>) => (
              <Button
                accessibilityLabel={item().label}
                onPress={() => close(item().value)}
                class="flex-row items-baseline gap-2 rounded-sm px-2 py-1 hover:bg-popover"
              >
                <Text class="text-[12px] text-fg">{item().label}</Text>
                <If when={!!item().detail}>
                  <Text class="text-[11px] text-fg-secondary truncate">{item().detail ?? ""}</Text>
                </If>
              </Button>
            )}
          </List>
          <View class="flex-row justify-end pt-1">
            <Button accessibilityLabel="Cancel" onPress={() => close(null)} class="rounded-sm px-2 py-1">
              <Text class="text-[11px] text-fg-secondary">Cancel</Text>
            </Button>
          </View>
        </View>
      </If>
    </Dialog>
  );
}
