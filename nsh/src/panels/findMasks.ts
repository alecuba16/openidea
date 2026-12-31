/**
 * The file mask's companions in the Find window: the masks menu (recent
 * masks, then the project's own file types) and the search context filter,
 * ported from the reference's `src/features/search/find` (`store.ts`).
 *
 * The reference keeps recent masks in localStorage under
 * `openidea.search.fileMasks.v1` and the project's file types under its
 * `useProjectMasks`, fed by `index_file_extensions` (which this port's
 * backend answers, `crates/ide-host/src/ops/nav.rs`) filtered to extensions
 * the IDE's languages know (`languages`). nsh's `Storage` is the same
 * key-value store, so the reference's own key string is reused and a desktop
 * install's saved masks read here too.
 *
 * The search contexts are the reference's `SEARCH_CONTEXTS`
 * (`src/platform/search.ts`): anywhere, only / except comments and string
 * literals, the backend's `SearchQuery.context`
 * (`crates/ide-search/src/lib.rs`).
 */
import { effect, signal, Storage } from "nsh";
import { call, invoke } from "../platform/ipc";

/** The reference's own localStorage key for masks used recently (`store.ts` MASKS_KEY). */
const MASKS_KEY = "openidea.search.fileMasks.v1";

/** How many masks the history keeps, as the reference's `rememberMask` caps it. */
const MAX_MASKS = 10;

/** A `*.ext` mask the languages dialog knows, with the count the index reports. */
export type ProjectMask = { mask: string; files: number };

const recentMasks = signal<readonly string[]>([]);
const projectMasks = signal<readonly ProjectMask[]>([]);

/** Reads the stored history once per project, as the reference reads its localStorage. */
export function loadRecentMasks(): void {
  effect(() => {
    void (async () => {
      try {
        const raw = await Storage.getItem(MASKS_KEY);
        const parsed: unknown = raw ? JSON.parse(raw) : [];
        recentMasks.set(Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : []);
      } catch {
        recentMasks.set([]);
      }
    })();
  });
}

/** The masks the menu offers: the recent ones, then the project's file types, as `recentMasks` in the reference. */
export function maskSuggestions(): string[] {
  const project = projectMasks().map((p) => p.mask);
  return [...recentMasks(), ...project.filter((m) => !recentMasks().includes(m))];
}

/** The most recent mask, what the reference enables the checkbox with. */
export function latestMask(): string | null {
  return recentMasks()[0] ?? null;
}

/** Remembers `mask` as used, newest first, deduped, capped, as `rememberMask` in the reference. */
export async function rememberMask(mask: string): Promise<void> {
  const m = mask.trim();
  if (!m) return;
  const next = [m, ...recentMasks().filter((x) => x !== m)].slice(0, MAX_MASKS);
  recentMasks.set(next);
  try {
    await Storage.setItem(MASKS_KEY, JSON.stringify(next));
  } catch {
    /* storage unavailable; the in-memory list still serves this session */
  }
}

/**
 * The project's file types, most common first, as the reference's
 * `refreshProjectMasks`: `index_file_extensions` filtered to extensions the
 * IDE's own languages declare.
 */
export async function refreshProjectMasks(): Promise<void> {
  try {
    const [counts, languages] = await Promise.all([
      call(invoke<Array<{ extension: string; files: number }>>("index_file_extensions")),
      call(invoke<Array<{ extensions: string[] }>>("languages")),
    ]);
    const known = new Set(languages.flatMap((l) => l.extensions.map((e) => e.toLowerCase())));
    projectMasks.set(
      counts
        .filter((c) => known.has(c.extension.toLowerCase()))
        .map((c) => ({ mask: `*.${c.extension}`, files: c.files })),
    );
  } catch {
    /* no project index yet; the menu keeps the recent masks */
  }
}

/** The search contexts, the reference's `SEARCH_CONTEXTS` (`src/platform/search.ts`). */
export const SEARCH_CONTEXTS = [
  { value: "any", label: "Anywhere" },
  { value: "inComments", label: "In Comments" },
  { value: "inStringLiterals", label: "In String Literals" },
  { value: "exceptComments", label: "Except Comments" },
  { value: "exceptStringLiterals", label: "Except String Literals" },
  { value: "exceptCommentsAndStringLiterals", label: "Except Comments and String Literals" },
] as const;

export type SearchContextValue = (typeof SEARCH_CONTEXTS)[number]["value"];
