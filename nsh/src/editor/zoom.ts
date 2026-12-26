/**
 * The editor's own view settings: the font size the buffer is drawn at, and how
 * it grows and shrinks (`view.zoomIn` / `view.zoomOut` / `view.resetZoom`).
 *
 * A signal of its own because the editor is the only surface zoom applies to
 * here: the reference zooms the whole window, which nsh cannot do to a native
 * surface, so this scopes the same keys to the thing the user is reading.
 */
import { signal } from "nsh";
import { font } from "../ui/metrics";

/** The steps the reference's zoom moves through, from its own editor settings. */
const STEPS = [9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32];
const DEFAULT = font.mono;

/** The editor's font size in points. */
export const editorFontSize = signal<number>(DEFAULT);

/** One step larger, stopping at the largest. */
export function zoomIn() {
  editorFontSize.update((size) => STEPS.find((step) => step > size) ?? size);
}

/** One step smaller, stopping at the smallest. */
export function zoomOut() {
  editorFontSize.update((size) => [...STEPS].reverse().find((step) => step < size) ?? size);
}

/** Back to the reference's default. */
export function resetZoom() {
  editorFontSize.set(DEFAULT);
}
