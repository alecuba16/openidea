/**
 * The Documentation tool window's font zoom, ported from the reference's
 * `src/editor/lsp/fontZoom.ts`: the same bounds (MIN -6, MAX 36), the same
 * persistence (a single entry, absent at 0), the same reset on a step of 0.
 * The reference gates wheel zoom behind an editor preference and shares its
 * step with a global wheelZoom helper; this shell has neither preference nor
 * a window-wide wheel listener, so the panel binds its own wheel handling
 * and always zooms on its modifier+wheel, as the reference's setting allows.
 */
import { signal } from "nsh";
import { Storage } from "nsh";

/** The reference's `DOCUMENTATION_FONT_ZOOM_KEY`, kept stable so existing installs keep their zoom. */
export const DOCUMENTATION_FONT_ZOOM_KEY = "openidea.lsp.documentationFontZoom";
const MIN_FONT_ZOOM = -6;
const MAX_FONT_ZOOM = 36;

function clampFontZoom(value: number): number {
  return Math.max(MIN_FONT_ZOOM, Math.min(MAX_FONT_ZOOM, Math.round(value)));
}

async function loadFontZoom(): Promise<number> {
  try {
    const raw = await Storage.getItem(DOCUMENTATION_FONT_ZOOM_KEY);
    if (raw == null) return 0;
    const value = Number(raw);
    return Number.isFinite(value) ? clampFontZoom(value) : 0;
  } catch {
    return 0;
  }
}

async function persistFontZoom(zoom: number): Promise<void> {
  try {
    if (zoom === 0) await Storage.removeItem(DOCUMENTATION_FONT_ZOOM_KEY);
    else await Storage.setItem(DOCUMENTATION_FONT_ZOOM_KEY, String(zoom));
  } catch {
    // The live view still shares zoom when storage is unavailable.
  }
}

/** The zoom in points added to the panel's font size, shared by every doc view. */
export const documentationFontZoom = signal(0);

/** The one-time storage read; the panel runs it while mounting. */
export async function initDocumentationFontZoom(): Promise<number> {
  const zoom = await loadFontZoom();
  if (zoom) documentationFontZoom.set(zoom);
  return zoom;
}

/** One step of zoom (delta points), or a reset to 0 when `delta` is 0, as the reference's `stepDocumentationFontZoom` does. */
export function stepDocumentationFontZoom(delta: number): void {
  if (!Number.isFinite(delta)) return;
  const current = documentationFontZoom();
  const next = delta === 0 ? 0 : clampFontZoom(current + delta);
  if (next === current) return;
  void persistFontZoom(next);
  documentationFontZoom.set(next);
}
