/**
 * The reference's title bar run widget: the build button, the configuration
 * combo and the Run / Debug buttons beside it.
 *
 * Measured on the reference's title bar at 1440: Build at x 1021.8, the combo at
 * 1061.8 (176 wide), then Run, Debug and More Actions, each 30x30. The port drew
 * none of them: its title bar had the project name, the VCS branch and the gear.
 *
 * Every part is backed by something the port already had: `run_configs` lists the
 * configurations, and each button runs the same action id the menus do, so a
 * click and a shortcut take one path.
 */
import { effect, Image, signal, Text, token, View } from "nsh";
import { runAction } from "../platform/actions";
import { call, invoke, onEvent, status } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import { showContextMenu } from "../ui/contextMenu";
import { iconFor } from "./icons";
import { configs, reloadConfigs, selectedConfig, stopRun } from "../panels/run";
import { projectRoot } from "../panels/projectRoot";

/** A live session as `run_list` reports it. */
type LiveRun = { id: number; running: boolean };

/** Whether anything is running: the reference shows Stop only while it is. */
export const liveRuns = signal<number>(0);

/** Reads the live session count: `run_list` is the only source. */
async function refreshRunCount(): Promise<void> {
  try {
    const list = await call(invoke<LiveRun[]>("run_list"));
    liveRuns.set(list.filter((run) => run.running).length);
  } catch {
    // No answer leaves the count as it was; the next event refreshes it.
  }
}

/**
 * Keeps the live session count, which the reference's Stop button keys off
 * (`count > 0`): read when the connection comes up and again whenever a run
 * session exits. The panel keeps its own single session, and a debug session
 * or a build is not in it.
 */
export function installRunCount(): void {
  effect(() => {
    if (status() !== "connected") return;
    void refreshRunCount();
  });
  effect(() => {
    onEvent("runExited", () => void refreshRunCount());
  });
}

/**
 * Reads the run configurations once a project is open and the socket is up, so
 * the combo shows a real configuration name at boot rather than the reference's
 * "Current File" fallback. The reference does the same on activate:
 * `if (hasProject()) void loadConfigs()` (`src/features/run/index.ts:1795`).
 * Without it the configuration list stayed empty until the Run panel mounted,
 * which is an onUse window: the title bar measured the fallback label on a
 * project that has a detected configuration.
 */
export function installRunConfigs(): void {
  effect(() => {
    if (status() !== "connected") return;
    if (!projectRoot()) return;
    void reloadConfigs();
  });
}

/** The reference's `configIcon` cases the port can hit (`configs.ts:123`), on this shell's icon ids. */
const KIND_ICONS: Record<string, string> = {
  cargo: "cargo",
  gradle: "gradle",
  maven: "maven",
  npm: "npm",
  python: "python",
  pytest: "python",
  unittest: "python",
  shell: "shell",
  rustc: "rust",
};

/** The configuration's type icon, as the reference's combo draws it. */
function configIconFor(kind: string | undefined): string {
  return (kind && KIND_ICONS[kind]) || "binary";
}

/** The name the combo shows: the chosen configuration, else the reference's
 * "Current File" (`RunWidget.tsx:113`), which runs the file's own context.
 */
export function configLabel(): string {
  return selectedConfig()?.name ?? configs()[0]?.name ?? "Current File";
}

/** Whether the widget is in the reference's Current File state: nothing selected. */
export function currentFileMode(): boolean {
  return !selectedConfig() && configs().length === 0;
}

/** One title bar tool button: the reference's 30x30, 6px radius, 20px glyph. */
function ToolButton(props: {
  label: string;
  icon: string;
  onPress: (at: { x: number; y: number }) => void;
  hint?: string;
}) {
  return (
    <View
      role="button"
      accessibilityLabel={props.label}
      onPress={(e) => props.onPress(e.pagePosition)}
      class="items-center justify-center rounded-md hover:bg-bg-hover"
      style={{ width: metrics.titlebarButton, height: metrics.titlebarButton }}
      tooltip={
        <View class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">{props.hint ?? props.label}</Text>
        </View>
      }
    >
      <Image src={iconFor(props.icon)} style={{ width: 20, height: 20, tintColor: token("fg-icon") }} />
    </View>
  );
}

/** The reference's More Actions menu, in its own order. */
const MORE_ACTIONS: Array<{ value: string; label?: string; separator?: boolean }> = [
  { value: "run.coverage", label: "Run with Coverage" },
  { value: "run.profile", label: "Profile" },
  { value: "", separator: true },
  { value: "run.runContext", label: "Run Context Configuration" },
  { value: "run.debugContext", label: "Debug Context Configuration" },
  { value: "", separator: true },
  { value: "run.editConfigs", label: "Edit Configurations…" },
  { value: "run.reloadConfigs", label: "Reload Run Configurations" },
];

/** The reference's hammer: its own title bar entry (`build.project`), not part of the run group. */
export function BuildWidget() {
  // Measured on the reference: the hammer is absent on tinyproj (no build
  // system, no configuration) and present on rust-app as `Build 'cargo run
  // inventory'` (`BuildTitleItem.tsx:21`), so it follows the configuration.
  const hint = () => {
    const name = selectedConfig()?.name;
    return name ? `Build '${name}'` : "Build Project";
  };
  return (
    <If when={!currentFileMode()}>
      <ToolButton label={hint()} icon="build" onPress={() => void runAction("build.buildProject")} />
    </If>
  );
}

/** The title bar's run group, right-aligned as the reference puts it. */
export function RunWidget() {
  // The reference's Current File state runs the file's own context through
  // `run.runContext` / `run.debugContext` `RunWidget.tsx:182`; a configuration's
  // Run and Debug go through `run.run` / `run.debug`.
  const runSelected = () => {
    void runAction(currentFileMode() ? "run.runContext" : "run.run");
  };
  const stopSelected = () => {
    void stopRun().then((stopped) => {
      if (!stopped) void runAction("run.stop");
    });
  };
  const openMore = (at: { x: number; y: number }) => {
    void showContextMenu({
      x: at.x,
      y: at.y,
      items: MORE_ACTIONS.map((action) =>
        action.separator
          ? ({ kind: "separator" } as const)
          : { value: action.value, label: action.label ?? action.value },
      ),
    }).then((picked) => {
      if (picked) void runAction(picked);
    });
  };
  const hint = (word: string) => {
    const name = selectedConfig()?.name;
    if (name) return `${word} '${name}'`;
    return currentFileMode() ? `${word} Current File` : word;
  };
  return (
    <View class="flex-row items-center" style={{ gap: 4 }}>
      {/* The reference's combo: 30 tall, at most 260 wide, the configuration's
          type icon then the name then a 16px chevron, 6 apart; pressing it opens
          the picker (`run.chooseConfig`). */}
      <View
        role="button"
        accessibilityLabel={configLabel()}
        onPress={() => void runAction("run.chooseConfig")}
        class="flex-row items-center rounded-md hover:bg-bg-hover"
        style={{ height: metrics.titlebarButton, paddingLeft: 10, paddingRight: 6, gap: 6, maxWidth: 260 }}
        tooltip={
          <View class="rounded-md bg-card px-2 py-1 shadow-lg">
            <Text class="text-[11px] text-fg-secondary">Run/Debug Configurations</Text>
          </View>
        }
      >
        <Image
          src={iconFor(configIconFor(selectedConfig()?.kind))}
          style={{ width: 16, height: 16, tintColor: token("fg-icon") }}
        />
        <Text class="text-[13px] text-fg-strong" style={{ numberOfLines: 1 }}>
          {configLabel()}
        </Text>
        <Image
          src={iconFor("chevronDown")}
          style={{ width: 16, height: 16, marginLeft: -4, tintColor: token("fg-subtle") }}
        />
      </View>
      {/* The reference's `.widgetButtons`: Run, Debug and More keep the main
          toolbar's 40px pitch (`--toolbar-item-gap` 10), 4 after the combo. */}
      <View class="flex-row items-center" style={{ gap: metrics.stripeGap }}>
        <ToolButton label={hint("Run")} icon="action.run" onPress={runSelected} hint={hint("Run")} />
        <ToolButton
          label={hint("Debug")}
          icon="action.debug"
          onPress={() => void runAction(currentFileMode() ? "run.debugContext" : "run.debug")}
          hint={hint("Debug")}
        />
        {/* The reference's Stop, shown only while something runs (`count > 0`). */}
        <If when={liveRuns() > 0}>
          <ToolButton label="Stop" icon="action.stop" onPress={stopSelected} />
        </If>
        <ToolButton label="More Actions" icon="moreHorizontal" onPress={openMore} />
      </View>
    </View>
  );
}
