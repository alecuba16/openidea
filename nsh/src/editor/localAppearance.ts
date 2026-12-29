/**
 * The active editor's appearance switches, ported from the reference's
 * `localAppearanceSwitches` (`src/editor/core/gutterMenu.ts:58`): the
 * `editor.toggleLocal*` menu ids flip the flags below, and EditorArea reads
 * each into the native `Editor`'s matching prop.
 *
 * The reference keeps these per editor slot; this shell has one editor
 * surface, so one signal per flag is the same scope.
 */

import { signal } from "nsh";

/** The gutter's line numbers, on as the editor draws them before any toggle. */
export const lineNumbers = signal(true);

/** Spaces and tabs shown as marks, off as the editor draws them by default. */
export const whitespaceMarks = signal(false);

/** The indentation guides, on as the editor draws them before any toggle. */
export const indentGuides = signal(true);

/** Flips the line numbers; the editor reads the signal, so it redraws. */
export function toggleLineNumbers() {
  lineNumbers.update((on) => !on);
}

/** Flips the whitespace marks; the editor redraws with or without them. */
export function toggleWhitespaceMarks() {
  whitespaceMarks.update((on) => !on);
}

/** Flips the indent guides; the editor redraws with or without them. */
export function toggleIndentGuides() {
  indentGuides.update((on) => !on);
}
