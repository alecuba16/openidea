/**
 * The port's soft-wrap state: the reference keeps it per document model
 * (`model.softWrapOn()`), while this shell has one shared flag over a single
 * native editor surface EditorArea reads it into.
 */

import { signal } from "nsh";

/** Whether the editor wraps long lines; off by default, as the reference's model is. */
export const softWrap = signal(false);

/** Flips the wrap state; the editor reads it, so the flip redraws the buffer. */
export function toggleSoftWrap() {
  softWrap.update((on) => !on);
}
