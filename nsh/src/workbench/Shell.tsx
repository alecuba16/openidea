/**
 * Layout by idiom: the desktop workbench, or the phone shell.
 *
 * The same screens serve both. Compact (a phone, or a window under 600pt) shows
 * one page at a time with a bottom tab bar, as the desktop app's `narrowWindow`
 * and phone client do; the tool windows become pages, the editor takes the rest.
 */
import { horizontalSizeClass, platform, signal, Text, View } from "nsh";
import { EditorArea } from "../editor/EditorArea";
import { metrics } from "../ui/metrics";
import { PanelBody, toggleWindow, Workbench } from "./Workbench";
import { byId, stripe, type ToolWindow } from "./toolWindows";

/**
 * Whether this device gets the compact composition: a phone, or a window too
 * narrow for side panels and the editor together (the desktop app's
 * `narrowWindow.ts` switches at the same point).
 */
export const isCompact = () => platform.idiom === "phone" || horizontalSizeClass() === "compact";

/** The compact shell's current page: the editor, or one tool window. */
const page = signal<"editor" | "project" | "search" | "git" | "more">("editor");

const tabs: Array<{ id: "editor" | "project" | "search" | "git" | "more"; label: string }> = [
  { id: "editor", label: "Editor" },
  { id: "project", label: "Project" },
  { id: "search", label: "Search" },
  { id: "git", label: "Git" },
  { id: "more", label: "More" },
];

/** The tool window one tab shows, if any. */
function windowOfTab(id: string): ToolWindow | undefined {
  switch (id) {
    case "project":
      return stripe("left").find((w) => w.id === "project");
    case "search":
      return byId("find");
    case "git":
      return byId("git");
    default:
      return undefined;
  }
}

function TabBar() {
  return (
    <View
      class="flex-row items-center justify-around bg-card border-t border-border"
      style={{ height: 52, paddingBottom: "env(safe-area-inset-bottom)" }}
    >
      <Each of={tabs} key={(t) => t.id}>
        {(t) => (
          <View
            class="flex-1 items-center justify-center h-full"
            role="button"
            accessibilityLabel={t().label}
            accessibilityState={{ selected: page() === t().id }}
            onPress={() => {
              page.set(t().id);
              const window = windowOfTab(t().id);
              if (window) toggleWindow(window);
            }}
          >
            <Text class="text-[11px] text-fg-secondary selected:text-accent">{t().label}</Text>
          </View>
        )}
      </Each>
    </View>
  );
}

function CompactPage() {
  const id = () => page();
  const window = () => windowOfTab(id());
  return (
    <View class="flex-1 bg-background">
      <If when={id() === "editor"} else={<CompactToolWindow toolWindow={window()} />}>
        <EditorArea />
      </If>
    </View>
  );
}

function CompactToolWindow(props: { toolWindow: ToolWindow | undefined }) {
  const id = () => props.toolWindow?.id ?? "";
  return (
    <View class="flex-1 bg-card">
      <View class="flex-1">
        <Each of={[id()]} key={(value) => value}>
          {(value) => <PanelBody id={value()} />}
        </Each>
      </View>
    </View>
  );
}

/** The shell: desktop workbench, or the compact composition. */
export function Shell(props: { project: string; branch: string; ahead?: number; behind?: number; info: string }) {
  return (
    <If
      when={isCompact()}
      else={
        <Workbench
          project={props.project}
          branch={props.branch}
          ahead={props.ahead}
          behind={props.behind}
          info={props.info}
        />
      }
    >
      <CompactShell project={props.project} branch={props.branch} />
    </If>
  );
}

function CompactShell(props: { project: string; branch: string }) {
  return (
    <View class="flex-1 bg-background">
      <View
        class="flex-row items-center px-3 bg-background"
        style={{ height: metrics.titlebar }}
        desktop={{ windowDrag: true }}
      >
        <Text class="text-[13px] font-semibold text-fg">{props.project}</Text>
        <Text class="ml-2 text-[12px] text-fg-secondary">{props.branch}</Text>
      </View>
      <CompactPage />
      <TabBar />
    </View>
  );
}
