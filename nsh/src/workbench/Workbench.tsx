/**
 * The workbench shell: title bar, tool-window stripes, editor island and status
 * bar, in Islands' rounded-island-on-frame layout.
 *
 * Colours come from classes (`bg-card`, `text-fg-secondary`, ...), which nsh
 * resolves from the theme's tokens; only sizes the user drags are inline.
 * Panels are separate modules mounted by id, so each is ported on its own.
 */
import { Image, Scroll, signal, Text, token, View } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { EditorArea } from "../editor/EditorArea";
import { getAction, runAction } from "../platform/actions";
import { panelFor } from "../panels/registry";
import { showContextMenu } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { iconFor } from "./icons";
import {
  byId,
  hasStripeButton,
  hiddenWindows,
  moreSide,
  pinStripeButton,
  stripe,
  unpinStripeButton,
  type Anchor,
  type ToolWindow,
} from "./toolWindows";
import { pressStatusItem, setStatusBranch, setStatusInfo, statusItems, statusText, type StatusItem } from "./statusBar";

/**
 * The layout the shell starts with, and what Restore Current Layout goes back
 * to. Widths are the reference's own: a dot 240px island, and its
 * `--island-gap` of 6 between islands.
 */
export const DEFAULT_ACTIVE: Readonly<Record<Anchor, string | null>> = {
  left: "project",
  right: null,
  bottom: null,
};
export const DEFAULT_SHOWN: Readonly<Record<Anchor, boolean>> = {
  left: true,
  right: false,
  bottom: false,
};
export const DEFAULT_SIZES: Readonly<Record<Anchor, number>> = {
  left: 240,
  right: 300,
  bottom: 260,
};

/** The reference's `--island-gap`: between islands, and never outside them. */
const ISLAND_GAP = metrics.islandGap;

/** Which tool window is active per anchor, and whether the panel is shown. */
export const active = signal<Record<Anchor, string | null>>({ ...DEFAULT_ACTIVE });
export const shown = signal<Record<Anchor, boolean>>({ ...DEFAULT_SHOWN });

/** Sizes the user drags; the dock model replaces them later. */
export const sizes = signal<Record<Anchor, number>>({ ...DEFAULT_SIZES });

export function toggleWindow(window: ToolWindow) {
  const anchor = window.anchor;
  if (active()[anchor] === window.id && shown()[anchor]) {
    shown.update((s) => ({ ...s, [anchor]: false }));
    return;
  }
  active.update((a) => ({ ...a, [anchor]: window.id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
  // Opening a window puts its button on the stripe, as it does in the reference.
  pinStripeButton(window.id);
}

/**
 * The stripe entry's context menu, as the reference's own stripe has: the
 * tool-window actions that already exist, run through the registry so their
 * shortcuts and enablement stay in one place. Titles are the actions' own
 * (data), not strings to translate.
 */
function showStripeMenu(window: ToolWindow, at: { x: number; y: number }) {
  const ids = ["toolwindow.hideSide", "toolwindow.maximize", "toolwindow.focusEditor", "toolwindow.closeContent"];
  void showContextMenu({
    x: at.x,
    y: at.y,
    items: [
      ...ids.map((id) => ({ value: id, label: getAction(id)?.title ?? id })),
      { kind: "separator" as const },
      { value: "stripe.hide", label: hasStripeButton(window) ? "Hide" : "Show" },
    ],
  }).then((picked) => {
    if (picked === "stripe.hide") {
      if (hasStripeButton(window)) {
        if (active()[window.anchor] === window.id) shown.update((s) => ({ ...s, [window.anchor]: false }));
        unpinStripeButton(window.id);
      } else pinStripeButton(window.id);
      return;
    }
    if (picked) void runAction(picked, window.id);
  });
}

/**
 * A stripe entry: the reference's 20px icon (`--stripe-icon-button` is 30, the
 * icon 20), tinted by the theme's stripe ink and by `fg-emphasis` when its panel
 * is showing. A window without an icon asset falls back to the first letter,
 * which is still better than a gap.
 */
function StripeButton(props: { window: ToolWindow }) {
  const selected = () => active()[props.window.anchor] === props.window.id && shown()[props.window.anchor];
  const icon = () => iconFor(props.window.id);
  return (
    <View
      role="button"
      accessibilityLabel={props.window.title}
      accessibilityState={{ selected: selected() }}
      onPress={() => toggleWindow(props.window)}
      onContextMenu={(e) => showStripeMenu(props.window, e.pagePosition)}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">{props.window.title}</Text>
        </Tooltip>
      }
      class="items-center justify-center rounded-md hover:bg-bg-stripe-hover selected:bg-bg-stripe-selected"
      style={{ width: metrics.stripeButton, height: metrics.stripeButton }}
    >
      {icon() ? (
        <Image
          src={icon()}
          style={{
            width: metrics.stripeIcon,
            height: metrics.stripeIcon,
            tintColor: selected() ? token("fg-emphasis") : token("fg-stripe-label"),
          }}
        />
      ) : (
        <Text class="text-[11px] text-fg-stripe-label selected:text-fg-emphasis">{props.window.title.slice(0, 1)}</Text>
      )}
    </View>
  );
}

/**
 * The stripe's "…": the windows with no button of their own. Opening one from
 * here gives it a button, as it does in the reference.
 */
function StripeMore() {
  const hidden = () => hiddenWindows();
  return (
    <View
      role="button"
      accessibilityLabel="More Tool Windows"
      onPress={(e) => {
        const point = e.pagePosition;
        void showContextMenu({
          x: point.x,
          y: point.y,
          items: [...hidden()]
            .sort((a, b) => a.title.localeCompare(b.title))
            .map((w) => ({ value: w.id, label: w.title })),
        }).then((picked) => {
          const window = picked ? byId(picked) : undefined;
          if (window) toggleWindow(window);
        });
      }}
      // As in the reference: the "…" moves to the other stripe from its own menu.
      onContextMenu={(e) => {
        const point = e.pagePosition;
        void showContextMenu({
          x: point.x,
          y: point.y,
          items: [{ value: "move", label: `Move to ${moreSide() === "left" ? "Right" : "Left"}` }],
        }).then((picked) => {
          if (picked) void runAction("toolwindow.moveMore");
        });
      }}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">More Tool Windows</Text>
        </Tooltip>
      }
      class="items-center justify-center rounded-md hover:bg-bg-stripe-hover"
      style={{ width: metrics.stripeButton, height: metrics.stripeButton }}
    >
      <Text class="text-[14px] text-fg-stripe-label">⋮</Text>
    </View>
  );
}

function VerticalStripe(props: { side: "left" | "right" }) {
  // The reference's stripe order: the side's own windows, the separator, its
  // split group, the More button on whichever side holds it, the spacer, then
  // the lower group. The separator marks the boundary between the primary and
  // split groups and shows only while both have a button.
  const primary = () => stripe(props.side).filter((w) => w.anchor !== "bottom" && !w.secondary);
  const split = () => stripe(props.side).filter((w) => w.anchor !== "bottom" && w.secondary);
  const lower = () => stripe(props.side).filter((w) => w.anchor === "bottom");
  return (
    <View
      testID={props.side === "left" ? "stripe-left" : "stripe-right"}
      class="items-center bg-transparent"
      style={{ width: metrics.stripe, gap: metrics.stripeGap, paddingTop: 6, paddingBottom: 6 }}
    >
      <Each of={primary()} key={(w) => w.id}>
        {(w) => <StripeButton window={w()} />}
      </Each>
      <If when={primary().length > 0 && split().length > 0}>
        <View class="bg-border-strong" style={{ height: 1, width: metrics.stripeButton - 6 }} />
      </If>
      <Each of={split()} key={(w) => w.id}>
        {(w) => <StripeButton window={w()} />}
      </Each>
      <If when={props.side === moreSide() && hiddenWindows().length > 0}>
        <StripeMore />
      </If>
      {/* The reference's spacer pushes the lower group to the foot of the stripe.
          It is a scroll view rather than a spacer because fifteen bottom windows
          need more height than a small window has: scrolling keeps every entry
          reachable at any window height instead of hiding the tail under the
          status bar. `grow justify-end` is the spacer's bottom alignment. */}
      <Scroll
        class="flex-1"
        contentClass="grow justify-end items-center"
        style={{ width: metrics.stripe }}
        bounces={false}
      >
        <View class="items-center" style={{ gap: metrics.stripeGap }}>
          <Each of={lower()} key={(w) => w.id}>
            {(w) => <StripeButton window={w()} />}
          </Each>
        </View>
      </Scroll>
    </View>
  );
}

function TitleBar(props: { project: string; branch: string }) {
  return (
    <View
      testID="titlebar"
      class="flex-row items-center gap-3 px-3 bg-background"
      style={{ height: metrics.titlebar }}
      desktop={{ windowDrag: true }}
    >
      <Text class="text-[13px] font-semibold text-fg">{props.project}</Text>
      {/*
       * The main toolbar's two wireable rows, as far as the shell's action
       * registry goes: the VCS branch widget opens the reference's
       * `vcs.branches`, and the gear opens `file.settings`. The reference's
       * search entry (`navigate.searchEverywhere`) and its per-widget
       * customization stay out: neither id is registered here.
       */}
      <Button
        accessibilityLabel="Version Control"
        onPress={() => void runAction("vcs.branches")}
        class="px-2 py-0.5 rounded-md hover:bg-bg-hover"
      >
        <View class="flex-row items-center gap-1">
          <Image src={iconFor("branch")} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} />
          <Text class="text-[12px] text-fg-secondary">{props.branch || "Version Control"}</Text>
        </View>
      </Button>
      <View class="flex-1" />
      <Button
        accessibilityLabel="Settings"
        onPress={() => void runAction("file.settings")}
        class="items-center justify-center rounded-md hover:bg-bg-hover"
        style={{ width: metrics.titlebar - 12, height: metrics.titlebar - 12 }}
      >
        <Image src={iconFor("settings")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
      </Button>
    </View>
  );
}

/**
 * The status bar: one row of registered items per side, as the reference draws
 * them. An item with nothing to say renders nothing, so an empty backend looks
 * like an empty bar rather than a row of dashes.
 */
function StatusBar() {
  const left = statusItems("left");
  const right = statusItems("right");
  return (
    <View
      testID="statusbar"
      class="flex-row items-center gap-3 px-3 bg-background"
      style={{ height: metrics.statusbar }}
    >
      <Each of={left()} key={(item: StatusItem) => item.id}>
        {(item: () => StatusItem) => <StatusEntry item={item()} />}
      </Each>
      <View class="flex-1" />
      <Each of={right()} key={(item: StatusItem) => item.id}>
        {(item: () => StatusItem) => <StatusEntry item={item()} />}
      </Each>
    </View>
  );
}

/** One status item; a pressable one is a button, the rest are plain text. */
function StatusEntry(props: { item: StatusItem }) {
  const text = () => statusText(props.item);
  const tint = () => (props.item.action ? "text-[11px] text-fg" : "text-[11px] text-fg-secondary");
  const icon = () => iconFor(props.item.icon ?? "");
  // The item's hint is its tooltip; a bar with nothing to say about an item
  // shows none.
  const hint = () => props.item.hint?.();
  const tooltip = () =>
    hint() ? (
      <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
        <Text class="text-[11px] text-fg-secondary">{hint()}</Text>
      </Tooltip>
    ) : undefined;
  return (
    <If when={!!text()}>
      <View class="flex-row items-center gap-1" tooltip={tooltip()}>
        {icon() ? <Image src={icon()} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} /> : null}
        <If when={!!props.item.action}>
          <Button
            accessibilityLabel={hint() ?? text()}
            onPress={() => pressStatusItem(props.item)}
            class="rounded-sm px-1"
          >
            <Text class={tint()}>{text()}</Text>
          </Button>
        </If>
        <If when={!props.item.action}>
          <Text class={tint()}>{text()}</Text>
        </If>
      </View>
    </If>
  );
}

/** The active tool window of one anchor, with its title row. */
function ToolWindowPanel(props: { anchor: Anchor }) {
  const id = () => active()[props.anchor] ?? "";
  const title = () => byId(id())?.title ?? id();
  const icon = () => iconFor(id());
  const header = () => panelFor(id())?.header?.() ?? null;
  return (
    <View class="flex-1">
      <View
        testID="toolwindow-header"
        class="flex-row items-center gap-2 px-2"
        style={{ height: metrics.toolwindowHeader }}
      >
        {icon() ? <Image src={icon()} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} /> : null}
        <Text class="text-[12px] font-semibold text-fg">{title()}</Text>
        <View class="flex-1" />
        {/* The actions take what space is left and scroll, as the reference's
            `.headerContributedActions` does: at the 240px island the git row is
            wider than the header, and without `min-w-0` its buttons pushed the
            kebab out of the island where it could not be pressed. */}
        <If when={!!header()}>
          <Scroll class="flex-1 min-w-0" horizontal bounces={false}>
            <View class="flex-row items-center gap-1">{header()}</View>
          </Scroll>
        </If>
        <View
          role="button"
          accessibilityLabel="More tool window actions"
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: metrics.toolwindowHeader - 8, height: metrics.toolwindowHeader - 8 }}
          onPress={(e) => {
            const window = byId(id());
            if (window) showStripeMenu(window, e.pagePosition);
          }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">More actions</Text>
            </Tooltip>
          }
        >
          <Text class="text-[14px] text-fg-secondary">⋮</Text>
        </View>
      </View>
      <View class="flex-1">
        <Each of={[id()]} key={(value) => value}>
          {(value) => <PanelBody id={value()} />}
        </Each>
      </View>
    </View>
  );
}

/** Draws one panel, or says it is not ported yet. */
export function PanelBody(props: { id: string }) {
  const panel = panelFor(props.id);
  if (!panel) return <MissingPanel id={props.id} />;
  return <>{panel.render()}</>;
}

function MissingPanel(props: { id: string }) {
  return (
    <View class="flex-1 p-2">
      <Text class="text-[12px] text-fg-secondary">{`${props.id} is not ported yet`}</Text>
    </View>
  );
}

export function Workbench(props: { project: string; branch: string; info: string }) {
  // The bar reads the registry, so the two texts the shell owns are items too.
  setStatusBranch(props.branch);
  setStatusInfo(props.info);
  return (
    <View class="flex-1 bg-background">
      <TitleBar project={props.project} branch={props.branch} />
      {/* No outer padding: the reference's grid puts the stripes at the window
          edge (x 0 and width - 40). Its gap sits only between islands, so the
          side panel starts right at the stripe's edge, not after a gap. */}
      <View class="flex-1 flex-row">
        <VerticalStripe side="left" />
        {/* The islands keep a 3px block margin, the reference's `--island-edge`:
            IDEA paints each island inside its bounds, so the editor and the
            panels sit that far below the toolbar and above the status bar while
            the stripes run the full height. */}
        <View
          class="flex-1 flex-row"
          style={{ gap: ISLAND_GAP, marginTop: metrics.islandEdge, marginBottom: metrics.islandEdge }}
        >
          <If when={shown().left}>
            <View class="bg-card rounded-lg" style={{ width: sizes().left }}>
              <ToolWindowPanel anchor="left" />
            </View>
          </If>
          <View class="flex-1" style={{ gap: ISLAND_GAP }}>
            <EditorArea />
            <If when={shown().bottom}>
              <View class="bg-card rounded-lg" style={{ height: sizes().bottom }}>
                <ToolWindowPanel anchor="bottom" />
              </View>
            </If>
          </View>
          <If when={shown().right}>
            <View class="bg-card rounded-lg" style={{ width: sizes().right }}>
              <ToolWindowPanel anchor="right" />
            </View>
          </If>
        </View>
        <VerticalStripe side="right" />
      </View>
      <StatusBar />
    </View>
  );
}
