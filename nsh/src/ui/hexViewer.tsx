/**
 * The hex view, from the reference's `features/viewers/HexViewer.tsx`: a
 * read-only offset gutter, 16 hex bytes and an ASCII column per row, over
 * pages the backend returns base64 (`fs_read_range`), plus the size line
 * the reference's toolbar reads.
 *
 * Not ported: byte selection and its keyboard walk, Open as Text and Open
 * in Associated Application, which need the reference's editor service and
 * file-type settings; the port has neither for a binary file.
 */
import { effect, signal, Text, View, Scroll } from "nsh";
import { token } from "nsh";
import { call, invoke } from "../platform/ipc";
import { formatSize } from "./imageViewer";

/** Fixed 16-byte rows, the reference's layout. */
export const BYTES_PER_ROW = 16;
/** Bytes per backend read, a multiple of the row size. */
export const PAGE_SIZE = 64 * 1024;
/** One row's height in points. */
const ROW_H = 20;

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

const pageOf = (offset: number) => Math.floor(offset / PAGE_SIZE);

const COLUMNS = Array.from({ length: BYTES_PER_ROW }, (_, i) => i);

/** Bytes of row `row` from the loaded pages, or null while its page is missing. */
export function rowBytes(pages: ReadonlyMap<number, Uint8Array>, row: number, total: number): Uint8Array | null {
  const start = row * BYTES_PER_ROW;
  const page = pages.get(pageOf(start));
  if (!page) return null;
  const from = start - pageOf(start) * PAGE_SIZE;
  return page.subarray(from, Math.min(from + BYTES_PER_ROW, from + total - start));
}

/** The first rows of a page-loaded view: what fits on screen without virtualisation. */
const VISIBLE_ROWS = 64;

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
    const rows = Math.min(rowCount(total()), VISIBLE_ROWS);
    for (const p of new Set(Array.from({ length: rows }, (_, r) => pageOf(r * BYTES_PER_ROW)))) load(p);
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
  const digits = () => offsetDigits(total());
  const loaded = () => pages();
  const rowOffset = () => {
    const rows = Math.min(rowCount(total()), VISIBLE_ROWS);
    return Array.from({ length: rows }, (_, r) => r);
  };
  const hexRow = (row: () => number) => {
    const r = row();
    const bytes = rowBytes(loaded(), r, total());
    const base = r * BYTES_PER_ROW;
    return (
      <View class="flex-row gap-2" style={{ height: ROW_H }}>
        <Text class="text-[12px] text-fg-secondary" style={{ width: 96, fontFamily: token("font-mono") }}>
          {formatOffset(base, digits())}
        </Text>
        <Text class="text-[12px] text-fg" style={{ width: 380, fontFamily: token("font-mono") }}>
          {COLUMNS.map((i) => (bytes && bytes[i] !== undefined ? hexByte(bytes[i]) : "  ")).join(" ")}
        </Text>
        <Text class="text-[12px] text-fg-secondary" style={{ width: 160, fontFamily: token("font-mono") }}>
          {bytes ? [...bytes].map((b) => asciiChar(b)).join("") : ""}
        </Text>
      </View>
    );
  };
  return (
    <View class="flex-1">
      <View class="flex-row items-center gap-2 border-b border-border px-2" style={{ height: 34 }}>
        <Text class="text-[12px] text-fg-secondary" testID="hex-size">
          {binary() ? "Binary file" : "Large file"} · {formatSize(total())} · read-only
        </Text>
      </View>
      <Scroll class="flex-1">
        <View class="px-2 py-1">
          <If when={!!error()}>
            <Text class="text-[12px] text-fg-secondary">Cannot read the file: {error()}</Text>
          </If>
          <If when={!error()}>
            <Each of={rowOffset()} key="index">
              {(row) => hexRow(row)}
            </Each>
          </If>
        </View>
      </Scroll>
    </View>
  );
}
