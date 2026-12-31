/**
 * The Plots tool window: matplotlib figures that Python runs save.
 *
 * Ported from `src/features/plots`, reduced to what the wire protocol supports.
 * There is no list command: the backend only announces a finished PNG as the
 * `plotAdded` event, so the panel collects paths as they arrive and lists each
 * once. `plots_delete` removes figures, and the dropped tail of the reference's
 * 100-figure window is deleted the same way.
 *
 * The reference brings its window up without focus when a figure arrives; the
 * shell's `showToolWindowById` has no focus control, so it just reveals the
 * window (the reference's `show(ID, false)` with no focus to steal).
 */
import { cleanup, effect, signal, Clipboard, Image, List, Text, View, token, type Accessor } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { ImageViewer } from "../ui/imageViewer";
import { joinPath } from "../ui/folderBrowse";
import { pickFolder } from "../ui/folderPicker";
import { metrics } from "../ui/metrics";
import { iconFor } from "../workbench/icons";
import { showToolWindowById } from "../workbench/Workbench";
import type { Panel } from "./types";

/** The reference's `MAX_PLOTS`: the oldest figure is dropped (and deleted) past it. */
const MAX_PLOTS = 100;

export const plots = signal<readonly string[]>([]);
export const selected = signal<string | null>(null);

/** Shows a new figure; false when it is already listed (the watcher reports a file more than once). */
export function addPlot(path: string): boolean {
  const all = plots();
  if (all.includes(path)) return false;
  const kept = [...all, path];
  const dropped = kept.slice(0, Math.max(0, kept.length - MAX_PLOTS));
  plots.set(kept.slice(dropped.length));
  selected.set(path);
  if (dropped.length) void call(invoke<null>("plots_delete", { paths: dropped })).catch(() => {});
  return true;
}

/** Deletes a figure and selects its neighbour, as the reference's `removePlot` does. */
export function removePlot(path: string) {
  const at = plots().indexOf(path);
  const rest = plots().filter((p) => p !== path);
  selected.set(selected() === path ? (rest[Math.min(at, rest.length - 1)] ?? null) : selected());
  plots.set(rest);
  void call(invoke<null>("plots_delete", { paths: [path] })).catch(() => {});
}

export function clearPlots() {
  const gone = plots();
  plots.set([]);
  selected.set(null);
  if (gone.length) void call(invoke<null>("plots_delete", { paths: [...gone] })).catch(() => {});
}

const failed = (what: string) => (e: unknown) =>
  notify({ kind: "error", text: `${what}: ${e instanceof Error ? e.message : String(e)}` });

/**
 * The reference's `savePlot`, minus its OS save dialog: nsh has no save dialog,
 * so the folder picker names the directory and the file is always `plot.png`
 * (the reference's own default). The bytes after the data URL's comma are
 * standard base64, which is what `fs_replace_file_bytes` takes.
 */
export async function savePlot(path: string) {
  const dir = await pickFolder("Save Plot");
  if (!dir) return;
  await call(invoke<string>("fs_read_image", { path }))
    .then((url) =>
      call(
        invoke<null>("fs_replace_file_bytes", {
          path: joinPath(dir, "plot.png"),
          data: url.slice(url.indexOf(",") + 1),
        }),
      ),
    )
    .catch(failed("Cannot save the plot"));
}

/** The reference's `copyPlot`: the data URL `fs_read_image` returns is what the clipboard takes. */
export function copyPlot(path: string) {
  void call(invoke<string>("fs_read_image", { path }))
    .then((url) => Clipboard.writeImage(url))
    .catch(failed("Cannot copy the plot"));
}

function FigureRow(props: { path: string; index: number }) {
  const name = () => props.path.split("/").pop() ?? props.path;
  return (
    <View
      class="flex-row items-center gap-2 px-2 rounded-sm hover:bg-bg-tree-hover selected:bg-bg-selected"
      style={{ height: metrics.toolwindowHeader }}
      accessibilityState={{ selected: selected() === props.path }}
      onPress={() => selected.set(props.path)}
    >
      <Image
        src={`file://${props.path}`}
        accessibilityLabel={`Plot ${props.index + 1}`}
        style={{ width: 24, height: 24 }}
        class="object-contain rounded-sm border border-border bg-bg-field"
      />
      <Text class="flex-1 text-[12px] text-fg truncate" style={{ fontFamily: "var(--font-mono)" }}>
        {name()}
      </Text>
      <Button
        accessibilityLabel={`Delete Plot ${props.index + 1}`}
        onPress={() => removePlot(props.path)}
        class="px-2 rounded-md bg-bg-field"
      >
        <Text class="text-[11px] text-fg-secondary">Delete</Text>
      </Button>
    </View>
  );
}

function EmptyPlots() {
  return (
    <View class="flex-1 items-center justify-center px-4">
      <Text class="text-[12px] text-fg-secondary text-center">
        Figures that Python code shows with plt.show() appear here.
      </Text>
    </View>
  );
}

/** The reference's `PlotsView`: the selected figure in the image viewer beside a column of thumbnails. */
function PlotsPanel() {
  // The subscription is the panel's own, so an unopened panel costs nothing;
  // the running one unsubscribes when the panel goes away. A new figure also
  // brings the tool window up, as the reference's activation does
  // (`src/features/plots/index.ts:25-27`).
  effect(() => {
    cleanup(
      onEvent("plotAdded", (event) => {
        if (addPlot((event as { path: string }).path)) showToolWindowById("plots");
      }),
    );
  });
  return (
    <View class="flex-1 flex-row">
      <View class="flex-1 min-w-0">
        {/* `Each` keyed by the path remounts the viewer when the selection moves, as the reference's `key` does. */}
        <Each of={selected() ? [selected()!] : []} key={(path: string) => path}>
          {(path: () => string) => <ImageViewer path={path()} />}
        </Each>
        <If when={!selected()}>
          <EmptyPlots />
        </If>
      </View>
      <View class="border-l border-border" style={{ width: 152 }}>
        <List class="flex-1" each={[...plots()]} keyExtractor={(path) => path} empty={null} accessibilityLabel="Plots">
          {(path) => <FigureRow path={path()} index={plots().indexOf(path())} />}
        </List>
      </View>
    </View>
  );
}

/** One header button, as the reference's `IconButton`: an icon, its label, a tooltip. */
function HeaderButton(props: { label: string; icon: string; disabled: Accessor<boolean>; onPress: () => void }) {
  return (
    <Button
      accessibilityLabel={props.label}
      disabled={props.disabled()}
      onPress={props.onPress}
      class="items-center justify-center rounded-md hover:bg-bg-hover disabled:opacity-50"
      style={{ width: metrics.toolwindowHeader - 8, height: metrics.toolwindowHeader - 8 }}
      tooltip={
        <Tooltip class="rounded-md bg-card px-2 py-1 shadow-lg">
          <Text class="text-[11px] text-fg-secondary">{props.label}</Text>
        </Tooltip>
      }
    >
      <Image src={iconFor(props.icon)} style={{ width: 16, height: 16, tintColor: token("fg-icon") }} />
    </Button>
  );
}

/** The reference's `PlotsHeaderActions`: the same four buttons, the same disabled rules. */
function PlotsHeaderActions() {
  // Accessors, not values: the header draws once, so the buttons read the
  // signals live to follow the selection and the list.
  const chosen = () => selected();
  const has = () => !!chosen();
  const any = () => plots().length > 0;
  const count = () => (any() ? `${plots().length} plot${plots().length === 1 ? "" : "s"}` : "");
  return (
    <View class="flex-row items-center gap-1">
      <HeaderButton
        label="Save as PNG"
        icon="download"
        disabled={() => !has()}
        onPress={() => chosen() && void savePlot(chosen()!)}
      />
      <HeaderButton
        label="Copy to Clipboard"
        icon="copy"
        disabled={() => !has()}
        onPress={() => chosen() && copyPlot(chosen()!)}
      />
      <HeaderButton
        label="Delete Plot"
        icon="close"
        disabled={() => !has()}
        onPress={() => chosen() && removePlot(chosen()!)}
      />
      <HeaderButton label="Delete All Plots" icon="trash" disabled={() => !any()} onPress={clearPlots} />
      <Text class="text-[11px] text-fg-secondary">{count()}</Text>
    </View>
  );
}

export const panel: Panel = {
  id: "plots",
  render: () => <PlotsPanel />,
  header: () => <PlotsHeaderActions />,
};
