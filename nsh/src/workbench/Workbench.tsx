/**
 * The workbench shell: title bar, tool-window stripes, editor island and status
 * bar, in Islands' rounded-island-on-frame layout.
 *
 * Colours come from classes (`bg-card`, `text-fg-secondary`, ...), which nsh
 * resolves from the theme's tokens; only sizes the user drags are inline.
 * Panels are separate modules mounted by id, so each is ported on its own.
 */
import { signal, Text, View } from "nsh";
import { metrics } from "../ui/metrics";
import { stripe, type Anchor, type ToolWindow } from "./toolWindows";

/** Which tool window is active per anchor, and whether the panel is shown. */
export const active = signal<Record<Anchor, string | null>>({
  left: "project",
  right: null,
  bottom: null,
});
export const shown = signal<Record<Anchor, boolean>>({
  left: true,
  right: false,
  bottom: false,
});

/** Sizes the user drags; the dock model replaces them later. */
export const sizes = signal<Record<Anchor, number>>({
  left: 300,
  right: 300,
  bottom: 260,
});

export function toggleWindow(window: ToolWindow) {
  const anchor = window.anchor;
  if (active()[anchor] === window.id && shown()[anchor]) {
    shown.update((s) => ({ ...s, [anchor]: false }));
    return;
  }
  active.update((a) => ({ ...a, [anchor]: window.id }));
  shown.update((s) => ({ ...s, [anchor]: true }));
}

function StripeButton(props: { window: ToolWindow }) {
  const selected = () => active()[props.window.anchor] === props.window.id && shown()[props.window.anchor];
  return (
    <View
      role="button"
      accessibilityLabel={props.window.title}
      accessibilityState={{ selected: selected() }}
      onPress={() => toggleWindow(props.window)}
      class="h-8 w-8 items-center justify-center rounded-md hover:bg-bg-stripe-hover selected:bg-bg-stripe-selected"
    >
      <Text class="text-[11px] text-fg-stripe-label selected:text-accent">{props.window.title.slice(0, 2)}</Text>
    </View>
  );
}

function VerticalStripe(props: { anchor: "left" | "right" }) {
  return (
    <View class="items-center gap-1 py-1 bg-background" style={{ width: metrics.stripe }}>
      <Each of={stripe(props.anchor)} key={(w) => w.id}>
        {(w) => <StripeButton window={w()} />}
      </Each>
    </View>
  );
}

function TitleBar(props: { project: string; branch: string }) {
  return (
    <View
      class="flex-row items-center gap-3 px-3 bg-background"
      style={{ height: metrics.titlebar }}
      desktop={{ windowDrag: true }}
    >
      <Text class="text-[13px] font-semibold text-fg">{props.project}</Text>
      <Text class="text-[12px] text-fg-secondary">{props.branch}</Text>
    </View>
  );
}

function StatusBar(props: { branch: string; info: string }) {
  return (
    <View class="flex-row items-center gap-4 px-3 bg-background" style={{ height: metrics.statusbar }}>
      <Text class="text-[11px] text-fg-secondary">{props.branch}</Text>
      <View class="flex-1" />
      <Text class="text-[11px] text-fg-secondary">{props.info}</Text>
    </View>
  );
}

/** The editor area's placeholder; the editor port replaces it. */
function EmptyEditor() {
  return (
    <View class="flex-1 items-center justify-center bg-card rounded-lg">
      <Text class="text-[13px] text-fg-secondary">No file open</Text>
    </View>
  );
}

/** Draws the active tool window of one anchor. Panels register themselves. */
const panels = signal<Record<string, unknown>>({});

export function registerPanel(id: string, panel: unknown) {
  panels.update((p) => ({ ...p, [id]: panel }));
}

function PanelHost(props: { anchor: Anchor }) {
  const id = () => active()[props.anchor];
  return (
    <View class="flex-1">
      <If when={!!panels()[id() ?? ""]} else={<PlaceholderPanel id={id()} />}>
        <Text class="p-2 text-[12px] text-fg-secondary">{id()}</Text>
      </If>
    </View>
  );
}

function PlaceholderPanel(props: { id: string | null }) {
  return (
    <View class="flex-1 p-2">
      <Text class="text-[12px] text-fg-secondary">{props.id ?? "no tool window"}</Text>
    </View>
  );
}

export function Workbench(props: { project: string; branch: string; info: string }) {
  return (
    <View class="flex-1 bg-background">
      <TitleBar project={props.project} branch={props.branch} />
      <View class="flex-1 flex-row gap-1 p-1">
        <VerticalStripe anchor="left" />
        <View class="flex-1 flex-row gap-1">
          <If when={shown().left}>
            <View class="bg-card rounded-lg" style={{ width: sizes().left }}>
              <PanelHost anchor="left" />
            </View>
          </If>
          <View class="flex-1 gap-1">
            <EmptyEditor />
            <If when={shown().bottom}>
              <View class="bg-card rounded-lg" style={{ height: sizes().bottom }}>
                <PanelHost anchor="bottom" />
              </View>
            </If>
          </View>
          <If when={shown().right}>
            <View class="bg-card rounded-lg" style={{ width: sizes().right }}>
              <PanelHost anchor="right" />
            </View>
          </If>
        </View>
        <VerticalStripe anchor="right" />
      </View>
      <StatusBar branch={props.branch} info={props.info} />
    </View>
  );
}
