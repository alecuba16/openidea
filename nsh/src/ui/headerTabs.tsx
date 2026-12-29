/**
 * The header tab strip the tool windows with content tabs share: usages,
 * hierarchy, services and coverage. The reference's `Tabs`
 * (`variant="compact"`, one closable tab per result) over `nsh/base`'s
 * `Tabs`/`Tab` pair, laid out the way the editor's own strip
 * (`EditorArea.tsx`'s `TabStrip`) is.
 *
 * A pinned tab shows a pin button where its close button was, as the
 * reference's does, and every tab's context menu is IDEA's content-tab menu.
 * Middle-click closes the row, as the editor's strip does.
 */
import { Image, Scroll, Text, View } from "nsh";
import { Tab, Tabs, Tooltip } from "nsh/base";
import { iconFor } from "../workbench/icons";
import { showContextMenu, type ContextMenuItem } from "./contextMenu";
import { metrics } from "./metrics";

/** One strip tab, the fields the reference's `TabItem` carries in a header. */
export type HeaderTab = {
  id: string;
  label: string;
  /** The tab is pinned: a pin button where the close button was. */
  pinned?: boolean;
  tooltip?: string | null;
};

/**
 * The strip: `tabs` in order, `activeId` selected, nothing drawn while empty
 * (the reference's header components return null). `onSelect` / `onClose` /
 * `onTogglePin` mirror the reference `Tabs`'s callbacks.
 */
export function HeaderTabs(props: {
  accessibilityLabel: string;
  tabs: readonly HeaderTab[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  onTogglePin?: (id: string) => void;
}) {
  if (props.tabs.length === 0) return null;
  return (
    <Scroll horizontal bounces={false} style={{ height: metrics.row }}>
      <Tabs accessibilityLabel={props.accessibilityLabel} class="flex-row items-center gap-1 px-1 py-1">
        <Each of={props.tabs} key={(t) => t.id}>
          {(t) => <OneTab {...props} tab={t()} active={t().id === props.activeId} />}
        </Each>
      </Tabs>
    </Scroll>
  );
}

type HeaderTabsProps = Parameters<typeof HeaderTabs>[0];

function OneTab(
  props: { tab: HeaderTab; active: boolean } & Pick<HeaderTabsProps, "tabs" | "onSelect" | "onClose" | "onTogglePin">,
) {
  const { tab } = props;
  const pinned = !!tab.pinned;
  const menu = (x: number, y: number) => {
    const items: Array<ContextMenuItem<"close" | "closeOthers" | "closeAll" | "pin">> = [
      { value: "close", label: "Close Tab", disabled: pinned },
      // IDEA dims it with no other tab to close.
      { value: "closeOthers", label: "Close Other Tabs", disabled: props.tabs.length < 2 },
      { value: "closeAll", label: "Close All Tabs" },
      { kind: "separator" },
    ];
    if (props.onTogglePin) items.push({ value: "pin", label: pinned ? "Unpin Tab" : "Pin Tab" });
    void showContextMenu({ x, y, items }).then((picked) => {
      if (picked === "close" && !pinned) props.onClose(tab.id);
      else if (picked === "closeOthers") {
        for (const other of props.tabs) if (other.id !== tab.id && !other.pinned) props.onClose(other.id);
      } else if (picked === "closeAll") {
        for (const other of props.tabs) if (!other.pinned) props.onClose(other.id);
      } else if (picked === "pin" && props.onTogglePin) props.onTogglePin(tab.id);
    });
  };
  return (
    <View
      class="flex-row items-center gap-1 shrink-0"
      // Middle-click closes the row, as the editor's strip does; `Tab` takes no `onAuxClick`.
      onAuxClick={(e) => {
        if (e.button === "middle" && !pinned) props.onClose(tab.id);
      }}
    >
      <Tab
        selected={props.active}
        accessibilityLabel={tab.label}
        class="flex-row items-center rounded-md px-2 hover:bg-bg-hover selected:bg-bg-stripe-selected"
        style={{ height: metrics.row - 6 }}
        tooltip={
          tab.tooltip ? (
            <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
              <Text class="text-[11px] text-fg-tooltip">{tab.tooltip}</Text>
            </Tooltip>
          ) : undefined
        }
        onPress={() => props.onSelect(tab.id)}
        onContextMenu={(e) => menu(e.pagePosition.x, e.pagePosition.y)}
      >
        <Text class="text-[11px] text-fg-secondary selected:text-fg truncate">{tab.label}</Text>
      </Tab>
      <View
        role="button"
        accessibilityLabel={pinned ? `Unpin ${tab.label}` : `Close ${tab.label}`}
        class="items-center justify-center rounded-sm hover:bg-bg-hover"
        style={{ width: 16, height: 16 }}
        onPress={() => (pinned ? props.onTogglePin?.(tab.id) : props.onClose(tab.id))}
      >
        <Image src={iconFor(pinned ? "pin" : "close")} style={{ width: 11, height: 11, tintColor: "fg-icon" }} />
      </View>
    </View>
  );
}
