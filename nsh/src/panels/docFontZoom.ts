/**
 * The Documentation tool window's font zoom, ported from the reference's
 * `src/editor/lsp/fontZoom.ts`: the same bounds (MIN -6, MAX 36), the same
 * persistence (a single entry, absent at 0), the same reset on a step of 0.
 * The wheel trigger is the reference's own gate: `editor.general.wheelZoom` in
 * the settings tree (default off, "Change font size with Ctrl/Command+Mouse
 * Wheel"), read through `settings_get` as the other panels read their keys.
 */
import { signal } from "nsh";
import { Storage } from "nsh";
import { call, invoke } from "../platform/ipc";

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

/**
 * Reads the wheel-zoom gate out of a settings tree: `editor.general.wheelZoom`,
 * the reference's own path (`src/platform/editorSettings.ts:196`, the wire's
 * `EditorGeneralSettings.wheel_zoom`, crates/ide-core/src/editor_settings.rs:14).
 */
export function wheelZoomFrom(tree: unknown): boolean {
  const editor = field(field(tree, "editor"), "general");
  return field(editor, "wheelZoom") === true;
}

function field(value: unknown, key: string): unknown {
  return typeof value === "object" && value !== null ? (value as Record<string, unknown>)[key] : undefined;
}

/** Reads the wheel-zoom gate from the project settings tree, the reference's gate on the wheel zoom. */
export async function loadWheelZoomPreference(): Promise<boolean> {
  wheelZoomEnabled.set(false);
  try {
    const tree = await call(invoke<Record<string, unknown>>("settings_get", { scope: "project" }));
    wheelZoomEnabled.set(wheelZoomFrom(tree));
  } catch {
    // No answer (no project, socket opening): the default stands, off.
  }
  return wheelZoomEnabled();
}

/** The wheel zoom's gate, reread whenever a settings write may have changed it. */
export const wheelZoomEnabled = signal(false);
