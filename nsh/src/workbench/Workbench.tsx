/**
 * The workbench shell: title bar, tool-window stripes, editor island and status
 * bar, in Islands' rounded-island-on-frame layout.
 *
 * Colours come from classes (`bg-card`, `text-fg-secondary`, ...), which nsh
 * resolves from the theme's tokens; only sizes the user drags are inline.
 * Panels are separate modules mounted by id, so each is ported on its own.
 */
import { Image, platform, Scroll, signal, Text, token, View, type JSX } from "nsh";
import { Button, Menu, MenuItem, MenuSeparator, Submenu, Tooltip } from "nsh/base";
import { EditorArea } from "../editor/EditorArea";
import { getAction, runAction } from "../platform/actions";
import { agentChoices } from "../panels/agents";
import { panelFor } from "../panels/registry";
import { showContextMenu } from "../ui/contextMenu";
import { metrics } from "../ui/metrics";
import { iconFor } from "./icons";
import { popupMenu } from "./MenuBar";
import {
  BUILD_WIDGET,
  customizeItems,
  isSeparatorEntry,
  NEW_TASK_WIDGET,
  PROJECT_WIDGET,
  resolveToolbar,
  RUN_WIDGET,
  saveToolbar,
  SEARCH_ENTRY,
  toggleEntry,
  toolbarLayout,
  VCS_WIDGET,
  type CustomizeItem,
} from "./mainToolbar";
import { openMainToolbarDialog } from "../ui/mainToolbarDialog";
import { appearanceFlag, widescreenToolWindows } from "./appearance";
import { projectColorIndex, projectInitials } from "./projectBadge";
import { RunWidget, BuildWidget } from "./runWidget";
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
import {
  breadcrumbs,
  pressStatusItem,
  setStatusBranch,
  setStatusInfo,
  statusItems,
  statusText,
  type StatusItem,
} from "./statusBar";
import { navigationBarPosition } from "./navigationBar";

/**
 * The layout the shell starts with, and what Restore Current Layout goes back
 * to. Widths are the reference's own: a 240px left island, and its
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
  // The reference's `DEFAULT_SIZES.bottom` is 280; at 260 the Git window's
  // branch tree fell below the fold under its branch bar, filters and box.
  bottom: 280,
};

/** The side anchors, the two that carry a split slot below the primary one. */
export type SideAnchor = "left" | "right";

/** The reference's `left-split` / `right-split`: empty until a secondary window opens. */
export const DEFAULT_SPLIT_ACTIVE: Readonly<Record<SideAnchor, string | null>> = { left: null, right: null };
export const DEFAULT_SPLIT_SHOWN: Readonly<Record<SideAnchor, boolean>> = { left: false, right: false };

/** The reference's `--island-gap`: between islands, and never outside them. */
const ISLAND_GAP = metrics.islandGap;

/** Which tool window is active per anchor, and whether the panel is shown. */
export const active = signal<Record<Anchor, string | null>>({ ...DEFAULT_ACTIVE });
export const shown = signal<Record<Anchor, boolean>>({ ...DEFAULT_SHOWN });

/** Sizes the user drags; the dock model replaces them later. */
export const sizes = signal<Record<Anchor, number>>({ ...DEFAULT_SIZES });

/** The split slot of each side dock, the reference's second `SidePanel`. */
export const splitActive = signal<Record<SideAnchor, string | null>>({ ...DEFAULT_SPLIT_ACTIVE });
export const splitShown = signal<Record<SideAnchor, boolean>>({ ...DEFAULT_SPLIT_SHOWN });

/** The two slots an anchor's dock stacks; the bottom anchor has only the primary one. */
export type Slot = "primary" | "split";

/** A secondary side window takes its anchor's split slot, every other window the primary one. */
export function slotOf(window: ToolWindow): Slot {
  return window.anchor !== "bottom" && !!window.secondary ? "split" : "primary";
}

/** The window one slot of an anchor shows. */
export function activeInSlot(anchor: Anchor, slot: Slot): string | null {
  return slot === "split" && anchor !== "bottom" ? splitActive()[anchor] : active()[anchor];
}

/** Whether one slot of an anchor is showing its panel. */
export function slotIsShown(anchor: Anchor, slot: Slot): boolean {
  return slot === "split" && anchor !== "bottom" ? splitShown()[anchor] : shown()[anchor];
}

/** Reveals a window in its own slot, as the reference's `toolWindowService().show` does. */
export function showToolWindow(window: ToolWindow) {
  if (window.anchor !== "bottom" && window.secondary) {
    const anchor = window.anchor;
    splitActive.update((a) => ({ ...a, [anchor]: window.id }));
    splitShown.update((s) => ({ ...s, [anchor]: true }));
    return;
  }
  active.update((a) => ({ ...a, [window.anchor]: window.id }));
  shown.update((s) => ({ ...s, [window.anchor]: true }));
}

/** Reveals a tool window by id, routed to its slot; false when no window has the id. */
export function showToolWindowById(id: string): boolean {
  const window = byId(id);
  if (!window) return false;
  showToolWindow(window);
  return true;
}

/** Hides one slot of an anchor without touching the other. */
export function hideSlot(anchor: Anchor, slot: Slot) {
  if (slot === "split" && anchor !== "bottom") {
    splitShown.update((s) => ({ ...s, [anchor]: false }));
    return;
  }
  shown.update((s) => ({ ...s, [anchor]: false }));
}

/** Whether any of the anchor's slots is showing a panel. */
export function anchorShown(anchor: Anchor): boolean {
  return shown()[anchor] || (anchor !== "bottom" && splitShown()[anchor]);
}

/** Hides both slots of an anchor, as the hide ids do without focused-window tracking. */
export function hideAnchor(anchor: Anchor) {
  shown.update((s) => ({ ...s, [anchor]: false }));
  if (anchor !== "bottom") splitShown.update((s) => ({ ...s, [anchor]: false }));
}

export function toggleWindow(window: ToolWindow) {
  const slot = slotOf(window);
  if (activeInSlot(window.anchor, slot) === window.id && slotIsShown(window.anchor, slot)) {
    hideSlot(window.anchor, slot);
    return;
  }
  showToolWindow(window);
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
        if (activeInSlot(window.anchor, slotOf(window)) === window.id) hideSlot(window.anchor, slotOf(window));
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
  const slot = () => slotOf(props.window);
  const selected = () =>
    activeInSlot(props.window.anchor, slot()) === props.window.id && slotIsShown(props.window.anchor, slot());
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
  // The reference's stripe order: primary group, separator, split group, More,
  // spacer, lower group. The separator shows only while both groups have a button.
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

/**
 * Whether the title bar draws the frameless Main Menu button.
 *
 * The reference's rule is `showMainMenu = framelessTitleBar || isWebMode()`, and
 * `framelessTitleBar` is Windows/Linux desktop only: macOS has a native menu bar,
 * so it draws no second one. This port's desktop targets use nsh's own window menu
 * bar (from `Menu.setApplicationMenu`), which covers the same ground, so only the
 * web target, where nothing else shows the menu, draws the button.
 */
export const showsMainMenu = (os: string): boolean => os === "web";

/** A title bar dropdown: nsh's `Menu` takes the trigger, so focus and Escape are the platform's. */
function TitleMenu(props: { trigger: JSX.Element; children: JSX.Element }) {
  return (
    <Menu
      placement="bottom"
      align="start"
      trigger={props.trigger}
      popupClass="rounded-md bg-bg-tooltip border border-border-tooltip py-1"
      popupStyle={{ minWidth: 180 }}
    >
      {props.children}
    </Menu>
  );
}

/** One menu row, styled as the reference's own items. */
function TitleMenuItem(props: { label: string; checked?: boolean; onSelect: () => void }) {
  return (
    <MenuItem
      checked={props.checked ?? null}
      onSelect={props.onSelect}
      class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
      indicator={<View style={{ width: 12, height: 12 }} />}
    >
      <Text class="text-[12px] text-fg">{props.label}</Text>
    </MenuItem>
  );
}

/** The avatar's background: one of the reference's nine colour slots. */
function projectAvatarColor(name: string): string {
  const slot = projectColorIndex(name);
  if (slot === 1) return token("project-color-1");
  if (slot === 2) return token("project-color-2");
  if (slot === 3) return token("project-color-3");
  if (slot === 4) return token("project-color-4");
  if (slot === 5) return token("project-color-5");
  if (slot === 6) return token("project-color-6");
  if (slot === 7) return token("project-color-7");
  if (slot === 8) return token("project-color-8");
  return token("project-color-9");
}

/**
 * The reference's project widget: a 20px avatar in a colour slot plus the name
 * and a chevron, 30 tall (`TitleBar.tsx:99`), opening its own menu.
 */
function ProjectWidget(props: { project: string }) {
  return (
    <TitleMenu
      trigger={
        <Button
          accessibilityLabel={props.project}
          class="flex-row items-center rounded-md hover:bg-bg-hover"
          style={{ height: metrics.toolbarWidget, paddingLeft: 10, paddingRight: 6, gap: 6 }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">{props.project}</Text>
            </Tooltip>
          }
        >
          <View
            class="items-center justify-center"
            style={{
              width: metrics.projectAvatar,
              height: metrics.projectAvatar,
              borderRadius: metrics.radiusControl,
              backgroundColor: projectAvatarColor(props.project),
            }}
          >
            <Text class="text-[10px] text-fg-button-primary" style={{ fontFamily: token("font-mono") }}>
              {projectInitials(props.project)}
            </Text>
          </View>
          <Text class="text-[13px] text-fg-strong" style={{ numberOfLines: 1 }}>
            {props.project}
          </Text>
          <Image
            src={iconFor("chevronDown")}
            style={{ width: 16, height: 16, marginLeft: -4, tintColor: token("fg-muted") }}
          />
        </Button>
      }
    >
      <>
        <TitleMenuItem label="Close Project" onSelect={() => void runAction("file.closeProject")} />
        <MenuSeparator class="my-1 h-px bg-border" />
        <TitleMenuItem label="About" onSelect={() => void runAction("app.about")} />
      </>
    </TitleMenu>
  );
}

/**
 * The reference's New Task entry: the label plus its 24px Choose Agent chevron
 * (`NewTaskTitleItem.tsx`). It opens the New Task page tab, as the reference's
 * `agents.newTask` does.
 */
function NewTaskWidget() {
  const installed = () => agentChoices.providers().filter((p) => p.installed);
  const current = () =>
    installed().find((p) => p.id === agentChoices.selected()) ?? installed()[0] ?? agentChoices.providers()[0];
  return (
    <View class="flex-row items-center" style={{ gap: 2, marginLeft: 12 }}>
      <Button
        accessibilityLabel="New Task"
        onPress={() => void runAction("agents.newTask")}
        class="flex-row items-center rounded-md hover:bg-bg-hover"
        style={{ height: metrics.toolbarWidget, paddingLeft: 10, paddingRight: 6, gap: 6 }}
        tooltip={
          <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
            <Text class="text-[11px] text-fg-secondary">
              {current() ? `New Agent Task with ${current()!.name}` : "New Agent Task"}
            </Text>
          </Tooltip>
        }
      >
        <Image src={iconFor("agents")} style={{ width: 20, height: 20, tintColor: token("fg-icon") }} />
        <Text class="text-[13px] text-fg-strong">New Task</Text>
      </Button>
      {/* The reference's `::after` split: 1px `--border-strong`, `--space-4` tall. */}
      <View style={{ width: 1, height: 16, backgroundColor: token("border-strong") }} />
      <TitleMenu
        trigger={
          <Button
            accessibilityLabel="Choose Agent"
            class="items-center justify-center rounded-md hover:bg-bg-hover"
            style={{ width: metrics.toolbarChevron, height: metrics.toolbarWidget }}
          >
            <Image src={iconFor("chevronDown")} style={{ width: 16, height: 16, tintColor: token("fg-muted") }} />
          </Button>
        }
      >
        <Each of={installed()} key={(p) => p.id}>
          {(provider) => (
            <TitleMenuItem
              label={provider().name}
              checked={provider().id === current()?.id}
              onSelect={() => agentChoices.choose(provider().id)}
            />
          )}
        </Each>
      </TitleMenu>
    </View>
  );
}

/**
 * The reference's gear: `IDE and Project Settings`, 30x30, opening its menu
 * (`TitleBar.tsx:202`) over the ids this shell registers.
 */
function SettingsMenu() {
  // The reference's Customize Main Toolbar submenu: its widgets as checkable
  // items, then the dialog and the reset, in that order.
  const customize = () => {
    const saved = toolbarLayout();
    return customizeItems(resolveToolbar(saved), saved?.hidden ?? []);
  };
  return (
    <TitleMenu
      trigger={
        <Button
          accessibilityLabel="IDE and Project Settings"
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: metrics.titlebarButton, height: metrics.titlebarButton }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">IDE and Project Settings</Text>
            </Tooltip>
          }
        >
          <Image src={iconFor("settings")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
        </Button>
      }
    >
      <>
        <TitleMenuItem label="Settings…" onSelect={() => void runAction("file.settings")} />
        <TitleMenuItem label="Plugins…" onSelect={() => void runAction("plugins.settings")} />
        <TitleMenuItem label="Pair Mobile Device…" onSelect={() => void runAction("mobile.pair")} />
        <TitleMenuItem label="Notifications" onSelect={() => void runAction("view.notifications")} />
        <MenuSeparator class="my-1 h-px bg-border" />
        <Submenu
          trigger={
            <MenuItem
              class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
              indicator={<View style={{ width: 12, height: 12 }} />}
            >
              <Text class="text-[12px] text-fg">Theme</Text>
            </MenuItem>
          }
        >
          <>
            <TitleMenuItem label="Toggle Theme" onSelect={() => void runAction("view.toggleTheme")} />
            <TitleMenuItem label="Quick Switch Scheme…" onSelect={() => void runAction("view.quickSwitchScheme")} />
            <MenuSeparator class="my-1 h-px bg-border" />
            <TitleMenuItem label="Appearance…" onSelect={() => void runAction("settings.appearance")} />
          </>
        </Submenu>
        {/* The reference lists its 13 presets here; this shell binds one, so only
            the entry that opens the page is drawn, as with the Theme submenu. */}
        <Submenu
          trigger={
            <MenuItem
              class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
              indicator={<View style={{ width: 12, height: 12 }} />}
            >
              <Text class="text-[12px] text-fg">Keymap</Text>
            </MenuItem>
          }
        >
          <TitleMenuItem label="Configure Keymap…" onSelect={() => void runAction("settings.keymap")} />
        </Submenu>
        {/* The reference's View > Appearance > Navigation Bar picker: three
            radio rows, checked against the position the settings hold. */}
        <Submenu
          trigger={
            <MenuItem
              class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
              indicator={<View style={{ width: 12, height: 12 }} />}
            >
              <Text class="text-[12px] text-fg">Navigation Bar</Text>
            </MenuItem>
          }
        >
          <>
            <TitleMenuItem
              label="Top"
              checked={navigationBarPosition() === "top"}
              onSelect={() => void runAction("view.navigationBarTop")}
            />
            <TitleMenuItem
              label="Status Bar"
              checked={navigationBarPosition() === "statusBar"}
              onSelect={() => void runAction("view.navigationBarStatusBar")}
            />
            <TitleMenuItem
              label="Don't Show"
              checked={navigationBarPosition() === "hidden"}
              onSelect={() => void runAction("view.navigationBarHidden")}
            />
          </>
        </Submenu>
        <TitleMenuItem label="Distraction Free Mode" onSelect={() => void runAction("editor.toggleZen")} />
        <MenuSeparator class="my-1 h-px bg-border" />
        <Submenu
          trigger={
            <MenuItem
              class="flex-row items-center gap-2 rounded-sm px-2 hover:bg-bg-tree-hover"
              indicator={<View style={{ width: 12, height: 12 }} />}
            >
              <Text class="text-[12px] text-fg">Customize Main Toolbar</Text>
            </MenuItem>
          }
        >
          <>
            <Each of={customize()} key={(item: CustomizeItem) => item.id}>
              {(item: () => CustomizeItem) => (
                <TitleMenuItem
                  label={item().label}
                  checked={item().checked}
                  onSelect={() => void toggleEntry(item().id)}
                />
              )}
            </Each>
            <MenuSeparator class="my-1 h-px bg-border" />
            <TitleMenuItem label="Customize Toolbar…" onSelect={() => openMainToolbarDialog()} />
            <TitleMenuItem label="Restore Default Toolbar" onSelect={() => void saveToolbar(null)} />
          </>
        </Submenu>
        <MenuSeparator class="my-1 h-px bg-border" />
        <TitleMenuItem label="About" onSelect={() => void runAction("app.about")} />
      </>
    </TitleMenu>
  );
}

/** The reference's Search Everywhere button: 30x30 in the right group, last before the gear. */
function SearchWidget() {
  return (
    <Button
      accessibilityLabel="Search Everywhere"
      onPress={() => void runAction("navigate.searchEverywhere")}
      class="items-center justify-center rounded-md hover:bg-bg-hover"
      style={{ width: metrics.titlebarButton, height: metrics.titlebarButton }}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">Search Everywhere (⇧⇧)</Text>
        </Tooltip>
      }
    >
      <Image src={iconFor("search")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
    </Button>
  );
}

/** The VCS branch widget, opening the reference's `vcs.branches`. */
function VcsWidget(props: { branch: string; ahead?: number; behind?: number }) {
  const ahead = props.ahead ?? 0;
  const behind = props.behind ?? 0;
  return (
    <Button
      accessibilityLabel="Version Control"
      onPress={() => void runAction("vcs.branches")}
      class="flex-row items-center rounded-md hover:bg-bg-hover"
      style={{ height: metrics.toolbarWidget, paddingLeft: 10, paddingRight: 6, gap: 6, maxWidth: 280 }}
    >
      <Image src={iconFor("branch")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
      <Text class="text-[13px] text-fg-strong" style={{ numberOfLines: 1 }}>
        {props.branch || "Version Control"}
      </Text>
      {/* The reference's incoming / outgoing markers, icons only, while either
          count is above zero (`BranchSync.tsx`: counts stay in the tooltip). */}
      <If when={behind > 0}>
        <Image
          src={iconFor("vcsIncoming")}
          style={{ width: 12, height: 12, tintColor: token("accent") }}
          accessibilityLabel={`${behind} incoming commits`}
        />
      </If>
      <If when={ahead > 0}>
        <Image
          src={iconFor("vcsOutgoing")}
          style={{ width: 12, height: 12, tintColor: token("success") }}
          accessibilityLabel={`${ahead} outgoing commits`}
        />
      </If>
      <Image
        src={iconFor("chevronDown")}
        style={{ width: 16, height: 16, marginLeft: -4, tintColor: token("fg-subtle") }}
      />
    </Button>
  );
}

/**
 * One main toolbar entry, by id: a widget of this shell, or a separator. An id
 * another shell saved draws nothing, as the reference's `ToolbarEntry` does.
 */
function ToolbarEntry(props: { id: string; project: string; branch: string; ahead?: number; behind?: number }) {
  if (isSeparatorEntry(props.id)) {
    return <View style={{ width: 1, height: 16, backgroundColor: token("border-strong") }} />;
  }
  if (props.id === PROJECT_WIDGET) return <ProjectWidget project={props.project} />;
  if (props.id === VCS_WIDGET) return <VcsWidget branch={props.branch} ahead={props.ahead} behind={props.behind} />;
  if (props.id === BUILD_WIDGET) return <BuildWidget />;
  if (props.id === RUN_WIDGET) return <RunWidget />;
  if (props.id === NEW_TASK_WIDGET) return <NewTaskWidget />;
  if (props.id === SEARCH_ENTRY) return <SearchWidget />;
  return null;
}

function TitleBar(props: { project: string; branch: string; ahead?: number; behind?: number }) {
  // The saved layout, resolved against the widgets this shell draws. An
  // accessor, so a change to `appearance.mainToolbar` redraws the bar.
  const shown = () => resolveToolbar(toolbarLayout());
  return (
    <View
      testID="titlebar"
      class="flex-row items-center bg-background"
      style={{
        height: metrics.titlebar,
        gap: metrics.stripeGap,
        paddingTop: 2,
        paddingRight: 8,
        paddingLeft: 10,
      }}
      desktop={{ windowDrag: true }}
    >
      {/* The backend's whole menu model as a native popup, so its three levels
          are the platform's own cascade rather than a redrawn one. */}
      <If when={showsMainMenu(platform.os)}>
        <View
          role="button"
          accessibilityLabel="Main Menu"
          onPress={(e) => void popupMenu(e.pagePosition)}
          class="items-center justify-center rounded-md hover:bg-bg-hover"
          style={{ width: metrics.titlebarButton, height: metrics.titlebarButton, marginRight: 4 }}
          tooltip={
            <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
              <Text class="text-[11px] text-fg-secondary">Main Menu</Text>
            </Tooltip>
          }
        >
          <Image src={iconFor("main-menu")} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
        </View>
      </If>
      <Each of={shown().left} key={(id: string) => id}>
        {(id: () => string) => (
          <ToolbarEntry
            id={id()}
            project={props.project}
            branch={props.branch}
            ahead={props.ahead}
            behind={props.behind}
          />
        )}
      </Each>
      <View class="flex-1" />
      {/* The reference's right group in its own order: build, run, New Task,
          Search Everywhere, then the gear last. */}
      <Each of={shown().right} key={(id: string) => id}>
        {(id: () => string) => (
          <ToolbarEntry
            id={id()}
            project={props.project}
            branch={props.branch}
            ahead={props.ahead}
            behind={props.behind}
          />
        )}
      </Each>
      <SettingsMenu />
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
      class="flex-row items-center bg-background"
      style={{ height: metrics.statusbar, paddingHorizontal: 10, paddingBottom: metrics.islandEdge }}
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
  // An item that anchors a picker is pressable too, as the reference's own
  // LineEndingStatus and EncodingStatus are buttons.
  const pressable = () => !!(props.item.action || props.item.onPress);
  // The reference's `.item` is `--fg-muted` with a 4px inset per side and the
  // chrome font (`--fs-chrome` = `--fs-ui` = 13px), whatever the item's own font.
  const tint = () => (pressable() ? "text-[13px] text-fg-emphasis" : "text-[13px] text-fg-muted");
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
      <View class="flex-row items-center gap-1 px-1" tooltip={tooltip()}>
        {icon() ? <Image src={icon()} style={{ width: 13, height: 13, tintColor: token("fg-icon") }} /> : null}
        <If when={!!props.item.onPress}>
          {/* A picker needs the press's position, which Button.onPress does not
              carry, so an anchoring item is a pressable view as the header
              buttons are. */}
          <View
            role="button"
            accessibilityLabel={hint() ?? text()}
            onPress={(e) => pressStatusItem(props.item, e.pagePosition)}
            class="rounded-sm px-1"
          >
            <Text class={tint()}>{text()}</Text>
          </View>
        </If>
        <If when={!props.item.onPress && !!props.item.action}>
          <Button
            accessibilityLabel={hint() ?? text()}
            onPress={() => pressStatusItem(props.item)}
            class="rounded-sm px-1"
          >
            <Text class={tint()}>{text()}</Text>
          </Button>
        </If>
        <If when={!props.item.onPress && !props.item.action}>
          <Text class={tint()}>{text()}</Text>
        </If>
      </View>
    </If>
  );
}

/** The window one slot of an anchor shows, with its title row. */
function ToolWindowPanel(props: { anchor: Anchor; slot: Slot }) {
  const id = () => activeInSlot(props.anchor, props.slot) ?? "";
  const title = () => byId(id())?.title ?? id();
  const icon = () => iconFor(id());
  const header = () => panelFor(id())?.header?.() ?? null;
  return (
    <View class="flex-1">
      <View
        testID="toolwindow-header"
        class="flex-row items-center px-2"
        style={{ height: metrics.toolwindowHeader, gap: 4 }}
      >
        {icon() ? <Image src={icon()} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} /> : null}
        <Text class="text-[13px] text-fg-strong">{title()}</Text>
        <View class="flex-1" />
        {/* The actions size to their content and scroll when they run out,
            as the reference's `.headerContributedActions` does (`flex: none`,
            `min-width: 0`, overflow-x auto): nsh shrinks nothing unless
            `flexShrink` says so, and the row overlays the kebab without it —
            at the 240px island the git row is wider than the header. */}
        <If when={!!header()}>
          <Scroll class="min-w-0" horizontal bounces={false} style={{ flexShrink: 1 }}>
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

export function Workbench(props: { project: string; branch: string; ahead?: number; behind?: number; info: string }) {
  // The bar reads the registry, so the two texts the shell owns are items too.
  setStatusBranch(props.branch);
  setStatusInfo(props.info);
  return (
    <View class="flex-1 bg-background">
      {/* The reference's `View > Appearance > Toolbar`: the bar's widgets and
          gear go, the drag strip stays, because macOS has no native bar here. */}
      <If
        when={appearanceFlag("showMainToolbar")}
        else={<View style={{ height: metrics.titlebar }} desktop={{ windowDrag: true }} />}
      >
        <TitleBar project={props.project} branch={props.branch} ahead={props.ahead} behind={props.behind} />
      </If>
      {/* No outer padding: the reference's grid puts the stripes at the window
          edge (x 0 and width - 40). Its gap sits only between islands, so the
          side panel starts right at the stripe's edge, not after a gap. */}
      <View class="flex-1 flex-row">
        <If when={appearanceFlag("showToolWindowBars")}>
          <VerticalStripe side="left" />
        </If>
        {/* The reference's `.frame` is a row of stripe, grid, stripe, so the
            stripes run the whole height while the islands inside the grid keep
            the 3px block margin (`--island-edge`): below the toolbar and above
            the status bar. This column is that grid: the docks row, then the
            bottom dock when it spans. */}
        <View
          class="flex-1"
          style={{
            gap: ISLAND_GAP,
            marginTop: metrics.islandEdge,
            marginBottom: metrics.islandEdge,
          }}
        >
          <View class="flex-1 flex-row" style={{ gap: ISLAND_GAP }}>
            <If when={anchorShown("left")}>
              {/* The reference's `left` area: a column of its two slots, the
                  primary island above the split one, each half the dock when
                  both show (its `DEFAULT_SPLIT` 50/50, with no drag handle).
                  The column shows while either slot does, as its `sideVisible`
                  does: a split window alone keeps the dock open. */}
              <View class="flex-col" style={{ width: sizes().left, gap: ISLAND_GAP }}>
                <If when={shown().left}>
                  <View class="bg-card rounded-lg flex-1">
                    <ToolWindowPanel anchor="left" slot="primary" />
                  </View>
                </If>
                <If when={splitShown().left}>
                  <View class="bg-card rounded-lg flex-1">
                    <ToolWindowPanel anchor="left" slot="split" />
                  </View>
                </If>
              </View>
            </If>
            <View class="flex-1" style={{ gap: ISLAND_GAP }}>
              {/* The reference's Navigation Bar at "top": the same chain the
                  status item shows, drawn above the editor island instead. */}
              <If when={navigationBarPosition() === "top"}>
                <View
                  testID="navigationbar"
                  class="flex-row items-center"
                  style={{ height: metrics.navigationBar, gap: 2, paddingLeft: 10, paddingRight: 10 }}
                >
                  <Text class="text-[13px] text-fg">{breadcrumbs()}</Text>
                </View>
              </If>
              <EditorArea />
              {/* Wide-screen tool windows (the reference's `widescreenToolWindows`,
                  default off) keeps the bottom dock between the side docks, which
                  take the full height. With it off the default grid areas span the
                  bottom dock under both, drawn below this row instead. */}
              <If when={shown().bottom && widescreenToolWindows()}>
                <View class="bg-card rounded-lg" style={{ height: sizes().bottom }}>
                  <ToolWindowPanel anchor="bottom" slot="primary" />
                </View>
              </If>
            </View>
            <If when={anchorShown("right")}>
              <View class="flex-col" style={{ width: sizes().right, gap: ISLAND_GAP }}>
                <If when={shown().right}>
                  <View class="bg-card rounded-lg flex-1">
                    <ToolWindowPanel anchor="right" slot="primary" />
                  </View>
                </If>
                <If when={splitShown().right}>
                  <View class="bg-card rounded-lg flex-1">
                    <ToolWindowPanel anchor="right" slot="split" />
                  </View>
                </If>
              </View>
            </If>
          </View>
          <If when={shown().bottom && !widescreenToolWindows()}>
            <View class="bg-card rounded-lg" style={{ height: sizes().bottom }}>
              <ToolWindowPanel anchor="bottom" slot="primary" />
            </View>
          </If>
        </View>
        <If when={appearanceFlag("showToolWindowBars")}>
          <VerticalStripe side="right" />
        </If>
      </View>
      <If when={appearanceFlag("showStatusBar")}>
        <StatusBar />
      </If>
    </View>
  );
}
