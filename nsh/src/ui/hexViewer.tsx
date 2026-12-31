/**
 * The hex view, from the reference's `features/viewers/HexViewer.tsx`: a
 * read-only offset gutter, 16 hex bytes and an ASCII column per row, over
 * pages the backend returns base64 (`fs_read_range`), plus the size line
 * the reference's toolbar reads.
 *
 * Not ported: byte selection and its keyboard walk, Open as Text and Open
 * in Associated Application, which need the reference's editor service and
 * file-type settings; the port has neither for a binary file. The toolbar
 * carries the reference's lock icon and its column header row (offset spacer,
 * 00..0F, "Decoded text") as measured on both sides.
 */
import { effect, signal, Text, View, List } from "nsh";
import { Image, token } from "nsh";
import { call, invoke } from "../platform/ipc";
import { iconFor } from "../workbench/icons";
import { formatSize } from "./imageViewer";

/** Fixed 16-byte rows, the reference's layout. */
export const BYTES_PER_ROW = 16;
/** Bytes per backend read, a multiple of the row size. */
export const PAGE_SIZE = 64 * 1024;
/** One row's height in points. */
const ROW_H = 20;
/** The reference's `.toolbar` height (`Viewers.module.css`). */
const STRIP_H = 36;
/** The reference's `.hexOffset` padding-right. */
const OFFSET_PAD = 16;
/** The reference's `.hexBytes` padding-right, before the ASCII column. */
const BYTES_PAD = 16;

/** One mono column's width in points at 13px: 7.8, the reference's measured `1ch`. */
export const MONO_CH = 7.8;
/** The offset column's width: its content, `digits` columns plus padding. */
export const offsetWidth = (digits: number) => digits * MONO_CH + OFFSET_PAD;
/** The hex columns' width: `3ch` per byte plus the one-column mid-row gap. */
export const hexWidth = () => BYTES_PER_ROW * 3 * MONO_CH + MONO_CH + BYTES_PAD;
/** The ASCII column's width: one column per byte the row shows. */
export const asciiWidth = (count: number) => count * MONO_CH;

export function decodeBase64(data: string): Uint8Array {
  const bin = atob(data);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
  return out;
}

/** Hex digits for offsets: at least 8, more for files past 4 GiB. */
export function offsetDigits(total: number): number {
  return Math.max(8, Math.max(0, total - 1).toString(16).length);
}

export const formatOffset = (offset: number, digits: number) => offset.toString(16).toUpperCase().padStart(digits, "0");

export const hexByte = (b: number) => b.toString(16).toUpperCase().padStart(2, "0");

/** Printable ASCII as is, everything else as a dot (like IDEA / xxd). */
export const asciiChar = (b: number) => (b >= 0x20 && b < 0x7f ? String.fromCharCode(b) : ".");

export const rowCount = (total: number) => Math.ceil(total / BYTES_PER_ROW);

/** Rows the view scrolls through: every row of the file, not a fixed first page. */
export const shownRows = (total: number) => rowCount(total);

/** The column header's three labels: the offset spacer, the byte columns, the ASCII column. */
export function headerLabels(digits: number): [string, string, string] {
  return [" ".repeat(digits), COLUMNS.map((i) => hexByte(i)).join(" "), "Decoded text"];
}

/** One row's data: where it sits and the bytes it shows, null while pending. */
export interface HexRow {
  readonly index: number;
  readonly bytes: Uint8Array | null;
}

/**
 * The rows as a lazy index source, which `List` reads only at the indices it
 * renders or prefetches. An array of every row would be one entry per 16 bytes,
 * so a 64 MB file would build four million of them to draw a screenful, and the
 * list source itself caps at 4194304 rows (ReadonlyListSource).
 *
 * Each `at` call returns a fresh row: a recycled cell re-renders when its item
 * changes, so the bytes a page brought must reach the row as a new item, or
 * the row stays as blank as it first rendered.
 */
export const rowSource = (
  total: number,
  pages: ReadonlyMap<number, Uint8Array>,
): { length: number; at: (index: number) => HexRow } => ({
  length: shownRows(total),
  at: (index: number) => ({ index, bytes: rowBytes(pages, index, total) }),
});

const pageOf = (offset: number) => Math.floor(offset / PAGE_SIZE);

/** Pages needed to show rows [first, last], the rows the viewport is approaching. */
export function pagesForRows(first: number, last: number): number[] {
  const a = pageOf(Math.max(0, first) * BYTES_PER_ROW);
  const b = pageOf(Math.max(0, last) * BYTES_PER_ROW);
  const out: number[] = [];
  for (let p = a; p <= b; p += 1) out.push(p);
  return out;
}

const COLUMNS = Array.from({ length: BYTES_PER_ROW }, (_, i) => i);

/** Bytes of row `row` from the loaded pages, or null while its page is missing. */
export function rowBytes(pages: ReadonlyMap<number, Uint8Array>, row: number, total: number): Uint8Array | null {
  const start = row * BYTES_PER_ROW;
  const page = pages.get(pageOf(start));
  if (!page) return null;
  const from = start - pageOf(start) * PAGE_SIZE;
  return page.subarray(from, Math.min(from + BYTES_PER_ROW, from + total - start));
}

/** The hex view, mounted by the editor area for a `viewer: "hex"` tab. */
export function HexViewer(props: { path: string }) {
  const binary = signal(false);
  const pages = signal<ReadonlyMap<number, Uint8Array>>(new Map());
  const total = signal(0);
  const error = signal("");
  const requested = new Set<number>();
  effect(() => {
    // The size known when the tab opened may be stale: the probe reports the current one.
    let current = true;
    void call(invoke<{ size: number; binary: boolean; tooLarge: boolean }>("fs_probe", { path: props.path }))
      .then((probe) => {
        if (!current) return;
        total.set(probe.size);
        binary.set(probe.binary);
      })
      .catch((e: unknown) => current && error.set(e instanceof Error ? e.message : String(e)));
    return () => {
      current = false;
    };
  });
  effect(() => {
    if (total()) loadPages(0, 0);
  });
  function load(page: number) {
    if (requested.has(page)) return;
    requested.add(page);
    call(
      invoke<{ offset: number; data: string; total: number }>("fs_read_range", {
        path: props.path,
        offset: page * PAGE_SIZE,
        len: PAGE_SIZE,
      }),
    )
      .then((r) => {
        pages.update((prev) => new Map(prev).set(page, decodeBase64(r.data)));
        total.set(r.total);
      })
      .catch((e: unknown) => {
        requested.delete(page);
        error.set(e instanceof Error ? e.message : String(e));
      });
  }
  function loadPages(first: number, last: number) {
    for (const p of pagesForRows(first, last)) load(p);
  }
  const digits = () => offsetDigits(total());
  /** The reference's column header: the same three columns a row draws, labelled. */
  function headerRow() {
    const [offset, bytes, ascii] = headerLabels(digits());
    return (
      <View class="flex-row border-b border-border" style={{ height: ROW_H, paddingLeft: 12, paddingRight: 12 }}>
        <Text
          class="text-[13px] text-fg-faint"
          style={{ width: offsetWidth(digits()), paddingRight: OFFSET_PAD, fontFamily: token("font-mono") }}
        >
          {offset}
        </Text>
        <Text
          class="text-[13px] text-fg-faint"
          style={{ width: hexWidth(), paddingRight: BYTES_PAD, fontFamily: token("font-mono") }}
        >
          {bytes}
        </Text>
        <Text class="text-[13px] text-fg-faint" style={{ fontFamily: token("font-mono") }}>
          {ascii}
        </Text>
      </View>
    );
  }
  const hexRow = (row: () => HexRow) => {
    const { index, bytes } = row();
    const base = index * BYTES_PER_ROW;
    return (
      <View class="flex-row" style={{ height: ROW_H, paddingLeft: 12, paddingRight: 12 }}>
        <Text
          class="text-[13px] text-fg-gutter"
          style={{ width: offsetWidth(digits()), paddingRight: OFFSET_PAD, fontFamily: token("font-mono") }}
        >
          {formatOffset(base, digits())}
        </Text>
        <Text
          class="text-[13px] text-fg"
          style={{ width: hexWidth(), paddingRight: BYTES_PAD, fontFamily: token("font-mono") }}
        >
          {COLUMNS.map((i) => (bytes && bytes[i] !== undefined ? hexByte(bytes[i]) : "  ")).join(" ")}
        </Text>
        <Text
          class="text-[13px] text-fg-secondary"
          style={{ width: asciiWidth(bytes?.length ?? 0), fontFamily: token("font-mono") }}
        >
          {bytes ? [...bytes].map((b) => asciiChar(b)).join("") : ""}
        </Text>
      </View>
    );
  };
  return (
    <View class="flex-1">
      <View
        class="flex-row items-center gap-2 border-b border-border"
        style={{ height: STRIP_H, paddingLeft: 8, paddingRight: 8 }}
      >
        <Image
          src={iconFor("lock")}
          style={{ width: 14, height: 14, tintColor: token("fg-secondary") }}
          accessibilityLabel="read-only"
        />
        <Text class="text-[12px] text-fg-secondary" testID="hex-size">
          {binary() ? "Binary file" : "Large file"} · {formatSize(total())} · read-only
        </Text>
      </View>
      <If when={!!error()}>
        <View class="flex-1 px-2 py-1">
          <Text class="text-[12px] text-fg-secondary">Cannot read the file: {error()}</Text>
        </View>
      </If>
      <If when={!error()}>
        {headerRow()}
        {/* A new source is made when `pages` changes (see `rowSource`), which
            is what redraws a row once its page arrived. */}
        <List
          class="flex-1"
          each={rowSource(total(), pages())}
          keyExtractor={(r) => String(r.index)}
          estimatedItemSize={ROW_H}
          onViewableItemsChange={(info) => {
            for (const t of info.viewableItems) loadPages(t.index, t.index);
          }}
          onPrefetch={(e) => loadPages(e.first, e.last)}
        >
          {(row) => hexRow(row)}
        </List>
      </If>
    </View>
  );
}
