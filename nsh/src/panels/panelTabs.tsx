/**
 * The tool window header tab strip, the one shape the panels with header
 * tabs share: the reference draws each with its own `Tabs` (`variant="compact"`)
 * in the tool window header, and `nsh/base`'s `Tabs` is a list of `Tab`
 * children the app styles itself. One module so the strip looks and behaves
 * the same everywhere, as the reference's header tabs do.
 *
 * `TabStrip` renders `items` left-aligned in a `Tabs` row (the tabs are
 * keyboard-reachable as WAI-ARIA's tab list pattern: one Tab stop, arrows
 * moving between the tabs, each press reporting `onSelect`); the caller owns
 * the tab set as a signal in its panel module, as the brief has it.
 */
import { Image, Text, token, View, type JSX } from "nsh";
import { Tab, Tabs, Tooltip } from "nsh/base";
import { iconFor } from "../workbench/icons";
import { showContextMenu, type ContextMenuItem } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";

export type HeaderTab = {
  id: string;
  /** What the tab says; the reference's header tabs carry only a label. */
  label: string;
  /** Pinned: the close button becomes the reference's unpin one, and a new result opens beside the tab rather than in it. */
  pinned?: boolean;
  /** What the tab's tooltip says, when it has one. */
  tooltip?: string | null;
};

/**
 * One header tab: the label at the reference's `--fs-chrome` 13px in
 * --fg-strong (Tabs.module.css:21 .compact fs-chrome, :41-51 .tab fg-strong;
 * tokens.css:395). The tab is the compact strip 28 minus 6 tall, as the
 * reference's .tab (height calc(100% - 6px), min-height 22px, Tabs.module.css:41-51,
 * metrics.headerTabStrip minus 6). Muted until selected. `onSelect` is the tab's own
 * press, not the strip's, so a tab without a handler still draws but does
 * nothing. The Tab owns the role and the selected state; the classes are
 * computed here because `selected:` variants on the content do not follow the
 * Tab's state. A pinned tab's button unpins, as the reference's pinned tab
 * swaps its close button for a pin one.
 */
function StripTab(props: {
  tab: HeaderTab;
  selected: boolean;
  onSelect?: (id: string) => void;
  onClose?: (id: string) => void;
  onTogglePin?: (id: string) => void;
  siblings?: readonly HeaderTab[];
}) {
  const { tab } = props;
  const pinned = !!tab.pinned;
  // IDEA's content-tab menu, the one the reference's header tabs open.
  const menu = (x: number, y: number) => {
    const siblings = props.siblings ?? [tab];
    const items: Array<ContextMenuItem<"close" | "closeOthers" | "closeAll" | "pin">> = [
      { value: "close", label: "Close Tab", disabled: !props.onClose || pinned },
      { value: "closeOthers", label: "Close Other Tabs", disabled: !props.onClose || siblings.length < 2 },
      { value: "closeAll", label: "Close All Tabs", disabled: !props.onClose },
      { kind: "separator" },
    ];
    if (props.onTogglePin) items.push({ value: "pin", label: pinned ? "Unpin Tab" : "Pin Tab" });
    void showContextMenu({ x, y, items }).then((picked: "close" | "closeOthers" | "closeAll" | "pin" | null) => {
      if (!props.onClose) return;
      if (picked === "close" && !pinned) {
        props.onClose(tab.id);
      } else if (picked === "closeOthers") {
        for (const other of siblings) if (other.id !== tab.id && !other.pinned) props.onClose(other.id);
      } else if (picked === "closeAll") {
        for (const other of siblings) if (!other.pinned) props.onClose(other.id);
      } else if (picked === "pin" && props.onTogglePin) {
        props.onTogglePin(tab.id);
      }
    });
  };
  return (
    <View
      class="flex-row items-center shrink-0"
      style={{ height: metrics.headerTab, minHeight: metrics.headerTab, borderRadius: metrics.radiusTab }}
      // Middle-click closes the row, as the editor's strip does; `Tab` takes no `onAuxClick`.
      onAuxClick={(e) => {
        if (e.button === "middle" && props.onClose && !pinned) props.onClose(tab.id);
      }}
    >
      <Tab
        selected={props.selected}
        onPress={() => props.onSelect?.(tab.id)}
        accessibilityLabel={tab.label}
        tooltip={
          tab.tooltip ? (
            <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
              <Text class="text-[11px] text-fg-tooltip">{tab.tooltip}</Text>
            </Tooltip>
          ) : undefined
        }
        onContextMenu={(e) => menu(e.pagePosition.x, e.pagePosition.y)}
      >
        <Text
          class={`self-stretch flex items-center text-[13px] ${
            props.selected ? "bg-bg-selected text-fg" : "text-fg-strong hover:bg-bg-hover"
          }`}
          style={{ paddingLeft: 10, paddingRight: 2, borderRadius: metrics.radiusTab }}
        >
          {tab.label}
        </Text>
      </Tab>
      <If when={!!props.onClose || (!!props.onTogglePin && pinned)}>
        <View
          role="button"
          accessibilityLabel={pinned ? `Unpin ${tab.label}` : `Close ${tab.label}`}
          class="items-center justify-center rounded-sm hover:bg-bg-hover"
          style={{ width: 14, height: 14 }}
          onPress={() => (pinned ? props.onTogglePin?.(tab.id) : props.onClose?.(tab.id))}
        >
          <Image
            src={iconFor(pinned ? "pin" : "close")}
            style={{ width: 10, height: 10, tintColor: token("fg-icon") }}
          />
        </View>
      </If>
    </View>
  );
}

/**
 * The strip: `items` in order, `activeId` selected. Give it a `testID` the
 * layout tests measure the strip's frame by, and an `accessibilityLabel`
 * screen readers hear entering the list. `onClose` adds the reference's close
 * button to every tab, for the windows whose header tabs are one per session
 * or result; `onTogglePin` adds the reference's Pin Tab to the tab's menu and
 * turns a pinned tab's button into an unpin one.
 */
export function TabStrip(props: {
  items: readonly HeaderTab[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onClose?: (id: string) => void;
  onTogglePin?: (id: string) => void;
  testID?: string;
  accessibilityLabel?: string;
  children?: JSX.Element;
}) {
  return (
    <Tabs orientation="horizontal" testID={props.testID} accessibilityLabel={props.accessibilityLabel}>
      <View class="flex-row items-center gap-0.5" style={{ height: metrics.headerTabStrip }}>
        <Each of={props.items} key={(t: HeaderTab) => t.id}>
          {(tab) => (
            <StripTab
              tab={tab()}
              selected={tab().id === props.activeId}
              onSelect={props.onSelect}
              onClose={props.onClose}
              onTogglePin={props.onTogglePin}
              siblings={props.items}
            />
          )}
        </Each>
        {props.children}
      </View>
    </Tabs>
  );
}
