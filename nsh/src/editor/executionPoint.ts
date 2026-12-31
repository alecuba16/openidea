/**
 * The execution point, alone on purpose: `src/panels/debug.tsx` writes it
 * (the selected frame of the live session) and `src/editor/EditorArea.tsx`
 * reads it into its gutter decorations, so keeping the signal here keeps the
 * import graph free of the cycle `panels/debug` → `editor/EditorArea` →
 * `panels/debug` would otherwise close.
 */
import { signal } from "nsh";

/** The selected frame's source position while a session is suspended, else null. */
export const executionPoint = signal<{ path: string; line: number } | null>(null);
