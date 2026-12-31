/**
 * Customize Main Toolbar, from the reference's `MainToolbarDialog.tsx`: each
 * side's entries, reorderable, plus Add… for the widgets removed. Saving writes
 * `appearance.mainToolbar` through `saveToolbar`.
 *
 * Not ported: the per-entry icon chooser and other shells' contributed actions,
 * neither of which this shell draws.
 */
import { computed, signal, Text, Scroll, View } from "nsh";
import { Button, Dialog } from "nsh/base";
import { centreMargin } from "./dialogPlacement";
import { bindDialogEscape } from "./dialogEscape";
import {
  addEntry,
  editableLayout,
  hiddenEntries,
  moveEntry,
  moveToGroup,
  newSeparator,
  removeEntry,
  saveToolbar,
  TOOLBAR_SIDES,
  toolbarLayout,
  widgetTitle,
  type ToolbarLayout,
  type ToolbarSide,
} from "../workbench/mainToolbar";

const open = signal(false);
const draft = signal<ToolbarLayout>(editableLayout(null));
// Escape: the default keymap binds the key to `toolwindow.focusEditor`, so
// the dialog holds it itself while it is open (dialogEscape.ts says why).
bindDialogEscape(
  () => open(),
  () => open.set(false),
);

/** A side and an index in it: the entry the actions apply to. */
const selected = signal<{ side: ToolbarSide; index: number }>({ side: "left", index: 0 });
const adding = signal(false);

const SIDE_TITLES: Record<ToolbarSide, string> = { left: "Left", center: "Center", right: "Right" };
const GROUP_LABELS: Record<ToolbarSide, string> = {
  left: "Left group",
  center: "Center group",
  right: "Right group",
};

/** The entry the actions act on, or undefined on an empty side. */
const selectedEntry = computed(() => draft()[selected().side][selected().index]);

/** Opens the dialog on the layout the bar currently shows. */
export function openMainToolbarDialog(): void {
  draft.set(editableLayout(toolbarLayout()));
  selected.set({ side: "left", index: 0 });
  adding.set(false);
  open.set(true);
}

/** One labelled row, titled by the entry's own name. */
function Row(props: { id: string; active: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={widgetTitle(props.id)}
      onPress={props.onPress}
      class={props.active ? "rounded-sm bg-accent-soft px-2 py-1" : "rounded-sm px-2 py-1"}
    >
      <Text class="text-[12px] text-fg truncate">{widgetTitle(props.id)}</Text>
    </Button>
  );
}

/** A dialog control, as the port's other dialogs draw them. */
function Tool(props: { label: string; disabled?: boolean; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={props.disabled ?? false}
      onPress={props.onPress}
      class="px-2 py-1 rounded-md bg-bg-control"
    >
      <Text class="text-[11px] text-fg">{props.label}</Text>
    </Button>
  );
}

export function MainToolbarDialog() {
  const index = () => selected().index;
  const side = () => selected().side;
  const set = (layout: ToolbarLayout, next?: { side: ToolbarSide; index: number }) => {
    draft.set(layout);
    if (next) selected.set(next);
  };
  const step = (to: ToolbarSide) => {
    const layout = moveToGroup(draft(), side(), index(), to);
    set(layout, { side: to, index: layout[to].length - 1 });
  };
  const add = (id: string) => {
    const at = selectedEntry() === undefined ? -1 : index();
    set(addEntry(draft(), side(), at, id), { side: side(), index: at + 1 });
    adding.set(false);
  };
  const restore = () => {
    // `editableLayout(null)` resolves to the default toolbar, so the reset shows at once.
    draft.set(editableLayout(null));
    selected.set({ side: "left", index: 0 });
  };
  const save = async () => {
    // The dialog's own buttons close it; the bar follows the saved layout.
    const layout = draft();
    open.set(false);
    await saveToolbar(layout);
  };
  return (
    <Dialog
      open={open()}
      onOpenChange={(e) => {
        if (!e.open) open.set(false);
      }}
      accessibilityLabel="Customize Main Toolbar"
      class="bg-popover rounded-md border border-border"
      style={{ width: 760, height: 520, ...centreMargin(760, 520) }}
    >
      <View class="gap-2 p-3" style={{ width: 740, height: 500 }}>
        <Text class="text-[13px] font-semibold text-fg">Customize Main Toolbar</Text>
        <View class="flex-row items-center gap-1">
          <Tool label="Add…" onPress={() => adding.set(!adding())} />
          <Tool
            label="Move Up"
            disabled={selectedEntry() === undefined || index() <= 0}
            onPress={() => set(moveEntry(draft(), side(), index(), -1), { side: side(), index: index() - 1 })}
          />
          <Tool
            label="Move Down"
            disabled={selectedEntry() === undefined || index() >= draft()[side()].length - 1}
            onPress={() => set(moveEntry(draft(), side(), index(), 1), { side: side(), index: index() + 1 })}
          />
          <Tool
            label="Move to Left"
            disabled={selectedEntry() === undefined || side() === "left"}
            onPress={() => step("left")}
          />
          <Tool
            label="Move to Center"
            disabled={selectedEntry() === undefined || side() === "center"}
            onPress={() => step("center")}
          />
          <Tool
            label="Move to Right"
            disabled={selectedEntry() === undefined || side() === "right"}
            onPress={() => step("right")}
          />
          <Tool
            label="Remove"
            disabled={selectedEntry() === undefined}
            onPress={() =>
              set(removeEntry(draft(), side(), index()), { side: side(), index: Math.max(0, index() - 1) })
            }
          />
          <Tool label="Restore Defaults" onPress={restore} />
          <Tool label="Add Separator" onPress={() => add(newSeparator(draft()))} />
        </View>
        <If when={adding()}>
          <View class="gap-0.5 rounded-md border border-border p-2">
            <Each of={hiddenEntries(draft())} key={(id: string) => id}>
              {(id: () => string) => <Row id={id()} active={false} onPress={() => add(id())} />}
            </Each>
            <If when={hiddenEntries(draft()).length === 0}>
              <Text class="text-[11px] text-fg-secondary">Every widget is on the toolbar</Text>
            </If>
          </View>
        </If>
        <View class="flex-1 flex-row gap-3">
          <Each of={TOOLBAR_SIDES} key={(s: ToolbarSide) => s}>
            {(s: () => ToolbarSide) => (
              <View class="flex-1 gap-1" accessibilityLabel={SIDE_TITLES[s()]}>
                <Text class="text-[12px] text-fg-secondary">{SIDE_TITLES[s()]}</Text>
                <Scroll class="flex-1" accessibilityLabel={GROUP_LABELS[s()]}>
                  <View class="gap-0.5">
                    <Each of={draft()[s()]} key={(id: string) => id}>
                      {(id: () => string, at: () => number) => (
                        <Row
                          id={id()}
                          active={selected().side === s() && selected().index === at()}
                          onPress={() => selected.set({ side: s(), index: at() })}
                        />
                      )}
                    </Each>
                  </View>
                </Scroll>
              </View>
            )}
          </Each>
        </View>
        <View class="flex-row gap-2 justify-end">
          <Tool label="Cancel" onPress={() => open.set(false)} />
          <Tool label="OK" onPress={() => void save()} />
        </View>
      </View>
    </Dialog>
  );
}
