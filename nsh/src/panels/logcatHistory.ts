/**
 * Recent filter expressions of the Logcat tool window, ported from the
 * reference's `src/features/logcat/history.ts`: kept in nsh's `Storage` where
 * the reference keeps them in `localStorage` (its own `KEY`), so they survive
 * a restart. Newest first.
 */
import { Storage } from "nsh";

const KEY = "openidea.logcat.filters";
const MAX = 20;

async function load(): Promise<string[]> {
  try {
    const raw = await Storage.getItem(KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((v): v is string => typeof v === "string" && v.trim() !== "").slice(0, MAX);
  } catch {
    return [];
  }
}

/** Puts `query` at the front (an empty one is not worth remembering) and returns the new list. */
export async function rememberFilter(query: string): Promise<string[]> {
  const text = query.trim();
  const rest = (await load()).filter((q) => q !== text);
  const list = text ? [text, ...rest].slice(0, MAX) : rest;
  try {
    await Storage.setItem(KEY, JSON.stringify(list));
  } catch {
    /* Storage disabled or full: the history is a convenience, not state to lose sleep over. */
  }
  return list;
}

/** Clears the remembered filters, as the history menu's Clear History does. */
export async function forgetFilters(): Promise<string[]> {
  try {
    await Storage.removeItem(KEY);
  } catch {
    /* same as above */
  }
  return [];
}
