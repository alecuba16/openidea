/**
 * The image viewer, from the reference's `features/viewers/ImageViewer.tsx`:
 * zoom in / out / fit / actual size, transparency chessboard, pixel grid,
 * dimensions, file size and reload from disk. The image comes from the
 * backend as a `data:` URL (`fs_read_image`), its size from `fs_image_size`,
 * the file's from `fs_probe`.
 *
 * Not ported: the colour picker, Copy Image, ⌘/Ctrl+wheel zoom, panning and
 * the SVG live preview, which need the reference's clipboard, pixel access
 * and editor wrappers. The actions keep the reference's ids
 * (`image.zoomIn`, ... `image.toggleGrid`) registered in `actions/viewers.ts`.
 */
import { effect, signal, Text, View } from "nsh";
import { Image, token } from "nsh";
import { Tooltip } from "nsh/base";
import { call, invoke } from "../platform/ipc";
import { iconFor } from "../workbench/icons";

/** The reference's zoom bounds (`imageZoom.ts`). */
export const MIN_ZOOM = 1 / 32;
export const MAX_ZOOM = 64;
const STEP = 1.25;

const clampZoom = (z: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));

/** Next zoom step; snaps to 100% when crossing it so actual size stays reachable. */
export function stepZoom(zoom: number, dir: 1 | -1): number {
  const next = dir > 0 ? zoom * STEP : zoom / STEP;
  if ((zoom < 1 && next > 1) || (zoom > 1 && next < 1)) return 1;
  return clampZoom(next);
}

/** Largest zoom showing the whole image inside `availW × availH`. */
export function fitZoom(width: number, height: number, availW: number, availH: number): number {
  if (width <= 0 || height <= 0 || availW <= 0 || availH <= 0) return 1;
  return clampZoom(Math.min(availW / width, availH / height));
}

/** Initial zoom: actual size, unless the image does not fit. */
export function initialZoom(width: number, height: number, availW: number, availH: number): number {
  return Math.min(1, fitZoom(width, height, availW, availH));
}

export const zoomLabel = (zoom: number) => `${Math.round(zoom * 100)}%`;

/** A file size as the reference's `formatSize` reads it. */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

/** IDEA's default: grid lines show from 300% zoom on, where pixels are big enough to tell apart. */
export const GRID_MIN_ZOOM = 3;

interface ViewerState {
  /** The focused viewer, target of the `image.*` actions. */
  active: ViewerHandle | null;
  chessboard: boolean;
  grid: boolean;
}

export interface ViewerHandle {
  zoom(dir: 1 | -1): void;
  actualSize(): void;
  fit(): void;
  reload(): void;
}

export const viewerState = signal<ViewerState>({ active: null, chessboard: true, grid: false });

/** The reference's `.imageToolbar` padding (`Viewers.module.css`). */
const TOOLBAR_PAD_V = 4;
const TOOLBAR_PAD_H = 8;
/** The reference's `.imageActions` gap and `.imageActionGroup` pitch. */
const GROUP_GAP = 4;
const BUTTON_GAP = 2;

/** The toolbar's toggles and the actions share this state. */
export function toggleChessboard() {
  viewerState.update((s) => ({ ...s, chessboard: !s.chessboard }));
}

export function toggleGrid() {
  viewerState.update((s) => ({ ...s, grid: !s.grid }));
}

/** One toolbar button: the reference's 20x20 `IconButton` (size="small"), a 14px glyph. */
function ToolButton(props: { label: string; icon: string; onPress: () => void; pressed?: boolean; testID?: string }) {
  return (
    <View
      role="button"
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityState={props.pressed === undefined ? undefined : { pressed: props.pressed }}
      onPress={props.onPress}
      tooltip={
        <Tooltip class="bg-bg-tooltip border border-border-tooltip rounded-md px-2 py-1">
          <Text class="text-[11px] text-fg-tooltip">{props.label}</Text>
        </Tooltip>
      }
      class={
        props.pressed
          ? "flex items-center justify-center rounded-sm bg-bg-toolbar-selected hover:bg-bg-toolbar-selected-hover"
          : "flex items-center justify-center rounded-sm hover:bg-bg-hover"
      }
      style={{ width: 20, height: 20 }}
    >
      <Image src={iconFor(props.icon)} style={{ width: 14, height: 14, tintColor: token("fg-icon") }} />
    </View>
  );
}

/** The transparency chessboard, the reference's 16px two-tone squares. */
function chessboardBackground(): string {
  const squares = "linear-gradient(45deg, var(--bg-hover) 25%, transparent 25%, transparent 75%, var(--bg-hover) 75%)";
  return `${squares}, ${squares}`;
}

/** Lines on the image's pixel edges, one image pixel wide at any zoom. */
function gridBackground(zoom: number): string {
  return [
    `repeating-linear-gradient(to right, ${token("border-strong")} 0 1px, transparent 1px ${zoom}px)`,
    `repeating-linear-gradient(to bottom, ${token("border-strong")} 0 1px, transparent 1px ${zoom}px)`,
  ].join(", ");
}

/** The image viewer, mounted by the editor area for a `viewer: "image"` tab. */
export function ImageViewer(props: { path: string }) {
  const path = props.path;
  const src = signal<string | null>(null);
  const fileSize = signal(0);
  const natural = signal<{ w: number; h: number } | null>(null);
  const zoom = signal(1);
  const error = signal("");
  const reload = signal(0);
  const avail = signal({ w: 0, h: 0 });
  effect(() => {
    // Reload from Disk reruns the reads; the tab path is fixed for a viewer tab.
    void reload();
    let current = true;
    Promise.all([
      call(invoke<string>("fs_read_image", { path })),
      call(invoke<{ size: number; binary: boolean; tooLarge: boolean }>("fs_probe", { path })),
      call(invoke<[number, number] | null>("fs_image_size", { path })),
    ])
      .then(([url, probe, dims]) => {
        if (!current) return;
        src.set(url);
        fileSize.set(probe.size);
        if (dims) natural.set({ w: dims[0], h: dims[1] });
      })
      .catch((e: unknown) => current && error.set(e instanceof Error ? e.message : String(e)));
    return () => {
      current = false;
    };
  });
  const handle: ViewerHandle = {
    zoom: (dir) => zoom.update((z) => stepZoom(z, dir)),
    actualSize: () => zoom.set(1),
    fit: () => {
      const n = natural();
      const a = avail();
      if (n) zoom.set(fitZoom(n.w, n.h, a.w - 32, a.h - 32));
    },
    reload: () => {
      error.set("");
      reload.update((n) => n + 1);
    },
  };
  effect(() => {
    // The focused viewer is the target the image.* actions run on.
    viewerState.update((s) => ({ ...s, active: handle }));
    return () => {
      viewerState.update((s) => (s.active === handle ? { ...s, active: null } : s));
    };
  });
  const state = () => viewerState();
  const z = () => zoom();
  const n = () => natural();
  const info = () => {
    const parts: string[] = [];
    if (n()) parts.push(`${n()!.w} × ${n()!.h}`);
    if (fileSize()) parts.push(formatSize(fileSize()));
    parts.push(zoomLabel(z()));
    return parts;
  };
  return (
    <View class="flex-1">
      <View
        class="flex-row items-center border-b border-border"
        style={{
          paddingTop: TOOLBAR_PAD_V,
          paddingBottom: TOOLBAR_PAD_V,
          paddingLeft: TOOLBAR_PAD_H,
          paddingRight: TOOLBAR_PAD_H,
          height: 32,
          flexWrap: "wrap",
          columnGap: 8,
          rowGap: 4,
        }}
        role="toolbar"
      >
        {/* The reference's `.imageActions`: both groups, 4px apart. */}
        <View class="flex-row items-center" style={{ columnGap: GROUP_GAP, height: 24 }}>
          <View class="flex-row items-center" style={{ columnGap: BUTTON_GAP }}>
            <ToolButton
              testID="image-chessboard"
              label="Show Chessboard"
              icon="chessboard"
              pressed={state().chessboard}
              onPress={toggleChessboard}
            />
            <ToolButton testID="image-grid" label="Show Grid" icon="grid" pressed={state().grid} onPress={toggleGrid} />
            <ToolButton testID="image-reload" label="Reload from Disk" icon="refresh" onPress={handle.reload} />
          </View>
          {/* The reference's `.imageActionGroup + .imageActionGroup`: a left rule, then the group. */}
          <View
            class="flex-row items-center"
            style={{
              columnGap: BUTTON_GAP,
              borderLeftWidth: 1,
              borderLeftColor: token("border-strong"),
              paddingLeft: GROUP_GAP,
            }}
          >
            <ToolButton testID="image-zoom-in" label="Zoom In" icon="zoom-in" onPress={() => handle.zoom(1)} />
            <ToolButton testID="image-zoom-out" label="Zoom Out" icon="zoom-out" onPress={() => handle.zoom(-1)} />
            <ToolButton testID="image-actual-size" label="Actual Size" icon="actual-size" onPress={handle.actualSize} />
            <ToolButton testID="image-fit" label="Fit Zoom to Window" icon="maximize" onPress={handle.fit} />
          </View>
        </View>
        <View class="flex-1" />
        {/* The reference's `.imageInfo`: three right-aligned spans, 8px apart. */}
        <View
          class="flex-row items-center justify-end"
          style={{ columnGap: 8, marginLeft: "auto", height: 24 }}
          testID="image-info"
        >
          <Each of={info()} key={(part: string) => part}>
            {(part: () => string) => (
              <Text class="text-[13px] text-fg-secondary" style={{ numberOfLines: 1 }}>
                {part()}
              </Text>
            )}
          </Each>
        </View>
      </View>
      <View
        class="flex-1 items-center justify-center overflow-hidden"
        onLayout={(e) => avail.set({ w: e.bounds.size.width, h: e.bounds.size.height })}
      >
        <If when={!!error()}>
          <Text class="text-[12px] text-fg-secondary">Cannot show the image: {error()}</Text>
        </If>
        <If when={!error()}>
          <If when={!!src()}>
            <View
              style={{
                width: (n()?.w ?? 0) * z(),
                height: (n()?.h ?? 0) * z(),
                backgroundColor: state().chessboard ? token("bg-elev") : undefined,
                backgroundImage: state().chessboard
                  ? chessboardBackground()
                  : state().grid && z() >= GRID_MIN_ZOOM
                    ? gridBackground(z())
                    : undefined,
              }}
            >
              <Image
                src={src()!}
                accessibilityLabel={path.split("/").pop() ?? path}
                style={{ width: "100%", height: "100%", imageRendering: z() >= 4 ? "pixelated" : "auto" }}
                onLoad={(e) => natural() || natural.set({ w: e.size.width, h: e.size.height })}
                onError={(e) => error.set(e.message)}
              />
            </View>
          </If>
        </If>
      </View>
    </View>
  );
}
