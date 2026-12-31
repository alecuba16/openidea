/**
 * The context menu: the popup every pane, tree and tab asks for, and the
 * reason most menu ids this port leaves unregistered were blocked.
 *
 * `nsh/base`'s `ContextMenu` is trigger-shaped: it wraps children and opens
 * its own menu on right-click, so it cannot serve an imperative call with a
 * position. The core's `Menu.popup` is Rust-only. The popup here is an
 * `Overlay` anchored to the press's point in the root view (`anchor` takes a
 * `{x, y}`), the only native primitive that places content at a point without
 * a trigger; its rows are `nsh/base`'s `MenuItem`s, so disabled, checked and
 * keyboard behaviour come native. One submenu level, where the reference's
 * deeper cascades have no nsh equivalent yet. The row chrome matches the
 * reference's measured popup: 24px rows (`--h-list-row`) with a 6px inset
 * rounded selection and separators inset 14px from the popup edge, 13px
 * labels (`--fs-ui`) whose active row paints `bg-tree-selected` and the
 * 10px popup radius the reference's `Popup` surface draws
 * (`Menu.module.css`: `.item` margin `0 6px`, `.active` background
 * `--bg-tree-selected`, `Popup.module.css`: `--radius-popup-large`).
 */
import { computed, signal, Overlay, Scroll, Text, View, windowSize } from "nsh";
import { MenuItem, MenuSeparator, Submenu } from "nsh/base";
import { metrics } from "./metrics";

export type ContextMenuItem<T> =
  | { kind: "separator" }
  | {
      kind?: "item";
      /** What `showContextMenu` resolves with when chosen. */
      value: T;
      label: string;
      disabled?: boolean;
      checked?: boolean;
      /** One level only, as the header says. */
      submenu?: ContextMenuItem<T>[];
    };

type Pending<T> = {
  x: number;
  y: number;
  items: Array<ContextMenuItem<T>>;
  resolve: (picked: T | null) => void;
};

/**
 * The menu currently open, if any. One at a time: a second `showContextMenu`
 * while one is open replaces it, as the reference's single context menu does.
 */
const pending = signal<Pending<unknown> | null>(null);

/**
 * Opens a menu at `{x, y}` in the root view (a `ContextMenuEvent`'s
 * `pagePosition`).
 *
 * Resolves with the chosen item's `value`, or `null` when the menu is
 * dismissed (Escape, a press outside) or replaced, never rejects, so a caller
 * can write `const picked = await showContextMenu(...); if (picked === null)
 * return;` without a try.
 */
export function showContextMenu<T>(options: {
  x: number;
  y: number;
  items: Array<ContextMenuItem<T>>;
}): Promise<T | null> {
  const previous = pending();
  const next = new Promise<T | null>((resolve) => {
    pending.set({
      x: options.x,
      y: options.y,
      items: options.items,
      resolve: (picked) => resolve(picked as T | null),
    });
  });
  // Release the caller this menu replaced after the swap, so it never waits
  // for a menu that is no longer on screen.
  if (previous) queueMicrotask(() => previous.resolve(null));
  return next;
}

function close(picked: unknown) {
  const current = pending();
  pending.set(null);
  current?.resolve(picked);
}

/** What a non-separator item carries, narrowed for the rows. */
export type ContextMenuChoice<T> = Extract<ContextMenuItem<T>, { value: T }>;

function ItemRow(props: { item: ContextMenuChoice<unknown> }) {
  const row = () => props.item;
  return (
    <If
      when={row().submenu && row().submenu!.length > 0}
      else={
        <MenuItem
          disabled={row().disabled}
          checked={row().checked ?? null}
          onSelect={() => close(row().value)}
          class="flex-row items-center gap-2 rounded-sm px-2 mx-1.5 active:bg-bg-tree-selected hover:bg-bg-tree-selected"
          style={{ height: metrics.listRow }}
          indicator={<View style={{ width: 12, height: 12 }} />}
        >
          <Text class="text-[13px] text-fg disabled:text-fg-secondary">{row().label}</Text>
        </MenuItem>
      }
    >
      <Submenu
        trigger={
          <MenuItem
            class="flex-row items-center gap-2 rounded-sm px-2 mx-1.5 active:bg-bg-tree-selected hover:bg-bg-tree-selected"
            style={{ height: metrics.listRow }}
            indicator={<View style={{ width: 12, height: 12 }} />}
          >
            <Text class="text-[13px] text-fg">{row().label}</Text>
            <Text class="text-[13px] text-fg-secondary">›</Text>
          </MenuItem>
        }
      >
        <Each of={row().submenu ?? []}>{(sub) => <ItemRow item={sub() as ContextMenuChoice<unknown>} />}</Each>
      </Submenu>
    </If>
  );
}

/** Mounted once by the shell; draws whatever `showContextMenu` was asked for. */
export function ContextMenuHost() {
  const open = computed(() => pending() !== null);
  const view = () => pending();
  // The reference's popup goes where it fits (`Popup.tsx`: below the anchor,
  // above it when the window has no room below, capped at the space that side
  // leaves). An anchor near the window's bottom, as the status bar's pickers
  // are, would otherwise scroll its tail rows out of reach.
  const placement = () => (windowSize().height - (view()?.y ?? 0) < windowSize().height / 2 ? "top" : "bottom");
  const maxHeight = () =>
    placement() === "top"
      ? Math.max(120, (view()?.y ?? 0) - 8)
      : Math.max(120, windowSize().height - (view()?.y ?? 0) - 8);
  return (
    <If when={open()}>
      <Overlay
        anchor={view() ? { x: view()!.x, y: view()!.y } : null}
        placement={placement()}
        onPressOutside={() => close(null)}
        onCancel={() => close(null)}
      >
        <View
          role="menu"
          class="bg-bg-tooltip border border-border-tooltip shadow-lg py-1"
          style={{ minWidth: 180, maxHeight: maxHeight(), borderRadius: metrics.radiusPopup }}
        >
          <Scroll class="max-h-full" focusable={false}>
            <Each of={view()?.items ?? []}>
              {(item) => (
                <If when={item().kind === "separator"} else={<ItemRow item={item() as ContextMenuChoice<unknown>} />}>
                  <MenuSeparator class="my-1 mx-3.5 h-px bg-border" />
                </If>
              )}
            </Each>
          </Scroll>
        </View>
      </Overlay>
    </If>
  );
}
