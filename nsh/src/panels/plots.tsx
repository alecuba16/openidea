/**
 * The Plots tool window: matplotlib figures that Python runs save.
 *
 * Ported from `src/features/plots`, reduced to what the wire protocol supports.
 * There is no list command: the backend only announces a finished PNG as the
 * `plotAdded` event, so the panel collects paths as they arrive and lists each
 * once. `plots_delete` removes figures, and the dropped tail of the reference's
 * 100-figure window is deleted the same way.
 *
 * Not ported yet, deliberately rather than faked: the zooming image viewer for
 * the selected figure, Save as PNG and Copy to Clipboard (each needs a dialog
 * or clipboard path this port has not built), and the reference bringing its
 * window up without focus when a figure arrives (the shell owns the stripes).
 */
import { cleanup, effect, signal, Image, List, Text, View } from "nsh";
import { Button } from "nsh/base";
import { call, invoke, onEvent } from "../platform/ipc";
import { metrics } from "../ui/metrics";
import type { Panel } from "./types";

/** The reference's `MAX_PLOTS`: the oldest figure is dropped (and deleted) past it. */
const MAX_PLOTS = 100;

const plots = signal<readonly string[]>([]);
const selected = signal<string | null>(null);

/** Shows a new figure; false when it is already listed (the watcher reports a file more than once). */
function addPlot(path: string): boolean {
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
function removePlot(path: string) {
  const at = plots().indexOf(path);
  const rest = plots().filter((p) => p !== path);
  selected.set(selected() === path ? (rest[Math.min(at, rest.length - 1)] ?? null) : selected());
  plots.set(rest);
  void call(invoke<null>("plots_delete", { paths: [path] })).catch(() => {});
}

function clearPlots() {
  const gone = plots();
  plots.set([]);
  selected.set(null);
  if (gone.length) void call(invoke<null>("plots_delete", { paths: [...gone] })).catch(() => {});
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

function PlotsPanel() {
  // The subscription is the panel's own, so an unopened panel costs nothing;
  // the running one unsubscribes when the panel goes away.
  effect(() => {
    cleanup(onEvent("plotAdded", (event) => addPlot((event as { path: string }).path)));
  });
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 px-2" style={{ height: metrics.toolwindowHeader }}>
        <Button accessibilityLabel="Delete All Plots" onPress={clearPlots} class="px-2 rounded-md bg-bg-field">
          <Text class="text-[11px] text-fg-secondary">Delete All</Text>
        </Button>
        <View class="flex-1" />
        <Text class="text-[11px] text-fg-secondary">
          {plots().length ? `${plots().length} plot${plots().length === 1 ? "" : "s"}` : ""}
        </Text>
      </View>
      <List
        class="flex-1"
        each={[...plots()]}
        keyExtractor={(path) => path}
        empty={<EmptyPlots />}
        accessibilityLabel="Plots"
      >
        {(path) => <FigureRow path={path()} index={plots().indexOf(path())} />}
      </List>
    </View>
  );
}

export const panel: Panel = {
  id: "plots",
  render: () => <PlotsPanel />,
};
