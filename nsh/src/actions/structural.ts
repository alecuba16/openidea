/**
 * Search / Replace Structurally, from the reference's `find.structural` and
 * `find.replaceStructural` (`features/analysis/index.ts`) over its
 * `structural.ts` helpers, reduced to the surfaces this port has.
 *
 * The reference's dialog (a template textarea, a language select, scope
 * fields, a debounced validation error) has no nsh form, so the honest form
 * here is the port's own prompts: a text prompt for the pattern (and the
 * replacement template), a `pickOne` over `structural_languages`, then
 * `structural_validate` before anything runs, exactly the pipeline the dialog
 * runs on its Find button. Results go to the Find Usages window, which is
 * where the reference sends them too (`showStructuralResults` calls
 * `find.showUsageResults` with the matches as locations). A replacement is
 * previewed as one confirmation naming what would change, then applied
 * through `prepare_workspace_edit` + `apply_workspace_edit`, the same write
 * path `refactor.rename` uses here; per-match include/exclude checkboxes are
 * left out because no nsh surface lists them.
 */
import { registerActions, type Action } from "../platform/actions";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { pickOne } from "../ui/pickOne";
import { promptText } from "../editor/promptText";
import { openDocument } from "../editor/EditorArea";
import { showUsages } from "../panels/usages";
import { active, shown } from "../workbench/Workbench";
import { byId } from "../workbench/toolWindows";
import {
  buildReplaceEdit,
  buildStructuralQuery,
  matchLocations,
  summarizeStructural,
  structuralTabLabel,
  type StructuralEvent,
  type StructuralFile,
  type StructuralLanguage,
  type StructuralQuery,
  type StructuralState,
} from "../panels/structuralSearch";

type WorkspaceEdit = {
  files: Array<{ kind: "edit"; path: string; edits: Array<{ range: unknown; new_text: string }> }>;
};

/** Asks for one line of text; null on cancel or empty input. */
async function askText(title: string, placeholder: string, defaultValue?: string): Promise<string | null> {
  const result = await promptText({
    title,
    actions: [
      { id: "ok", label: "Find", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: {
      placeholder,
      required: true,
      selectTextOnFocus: true,
      ...(defaultValue ? { defaultValue } : {}),
    },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || null;
}

/** The languages whose grammar the backend bundles, as `structural_languages` answers them. */
async function structuralLanguages(): Promise<StructuralLanguage[]> {
  try {
    return await call(invoke<StructuralLanguage[]>("structural_languages", {}));
  } catch {
    return [];
  }
}

/**
 * The language a search starts from: the open document's when a bundled
 * grammar backs it, else the first of the wire's own list, as the reference's
 * dialog resolves its select's value.
 */
export function pickLanguage(openLanguage: string | null, langs: readonly StructuralLanguage[]): string | null {
  if (openLanguage && langs.some((l) => l.id === openLanguage)) return openLanguage;
  return langs[0]?.id ?? null;
}

/** The picker's rows, the open document's language first so one Enter keeps it. */
function languageRows(langs: readonly StructuralLanguage[], preferred: string | null) {
  return [...langs]
    .sort((a, b) => (a.id === preferred ? -1 : b.id === preferred ? 1 : 0))
    .map((l) => ({ key: l.id, label: l.name, value: l.id }));
}

/** Reveals the Find Usages window, as the reference's `find.showUsageResults` does. */
function showUsagesWindow() {
  const window = byId("usages");
  if (!window) return;
  active.update((a) => ({ ...a, [window.anchor]: "usages" }));
  shown.update((s) => ({ ...s, [window.anchor]: true }));
}

/**
 * Runs the query over the project and answers its files and summary, or null
 * when it was cancelled, failed or validated invalid.
 */
export async function runStructural(query: StructuralQuery): Promise<StructuralState | null> {
  try {
    // Validation needs no match limit, and 0 is the wire's own "do not cap".
    await call(invoke<null>("structural_validate", { query: { ...query, maxMatches: 0 } }));
  } catch (e) {
    notify({ kind: "warn", text: `Invalid search template: ${failure(e)}` });
    return null;
  }
  // The channel frames arrive during the await below, so the reduction lives
  // in a holder the callback fills (TS cannot track a closure's assignment).
  const acc: { state: StructuralState | null } = { state: null };
  const result = await invokeStream<null>(
    "structural_search",
    { request: nextRequestId(), scope: { kind: "project" }, query },
    "onEvent",
    (frame) => {
      acc.state = summarizeStructural(acc.state, frame as StructuralEvent);
    },
  );
  if (result.status === "error") {
    notify({ kind: "error", text: `Cannot search structurally: ${result.error.message}` });
    return null;
  }
  const finished = acc.state;
  if (!finished?.summary) return null;
  if (finished.summary.cancelled) return null;
  return finished;
}

/** The error message from a refused command, without the wire's shape leaking into the notification. */
function failure(e: unknown): string {
  const message = e instanceof Error ? e.message : String(e);
  return message || "the pattern is not valid code in this language";
}

/**
 * Asks pattern (and replacement template when `replace`), then validates and
 * streams the search, then shows the matches in the Usages window; a replace
 * previews the count and applies one workspace edit.
 */
async function structuralSearch(replace: boolean): Promise<void> {
  const langs = await structuralLanguages();
  if (!langs.length) {
    notify({ kind: "info", text: "No language with a bundled grammar to search structurally" });
    return;
  }
  const preferred = pickLanguage(openDocument()?.language ?? null, langs);
  const language = await pickOne<string>({
    title: "Search Structurally",
    empty: "No languages",
    items: languageRows(langs, preferred),
  });
  if (!language) return;
  const pattern = await askText(
    replace ? "Replace Structurally" : "Search Structurally",
    "Search template, e.g. $a$.equals($b$)",
  );
  if (!pattern) return;
  let replacement: string | null = null;
  if (replace) {
    const text = await askText("Replace Structurally", "Replacement template, e.g. Objects.equals($a$, $b$)");
    if (text === null) return;
    replacement = text;
  }
  const query = buildStructuralQuery({ pattern, language, replacement });
  const result = await runStructural(query);
  // `runStructural` answers null rather than a summary-less state.
  if (!result?.summary) return;
  const summary = result.summary;
  if (!result.files.length) {
    notify({ kind: "info", text: "No occurrences found" });
    return;
  }
  const label = structuralTabLabel(pattern);
  // The Usages summary renders its second arg as "may be incomplete", so the
  // pattern's label cannot go there; the notification below carries it instead.
  if (!replace || result.files.every((f) => f.matches.every((m) => m.replacement == null))) {
    showUsages(matchLocations(result.files), null);
    showUsagesWindow();
    notify({ kind: "info", text: `Structural search: ${label} (${summary.matches} matches)` });
  } else {
    await applyReplace(result.files, label);
  }
  if (summary.limitHit) {
    notify({ kind: "warn", text: `Stopped after ${summary.matches} matches` });
  }
}

/** Previews the replacements as one confirmation, then applies the edit the preview counted. */
async function applyReplace(files: readonly StructuralFile[], label: string): Promise<void> {
  const edit = buildReplaceEdit(files, new Set());
  const count = edit.files.reduce((n, f) => n + f.edits.length, 0);
  const fileCount = edit.files.length;
  const confirmed = await promptText({
    title: "Replace Structurally",
    description: `Replace ${count} match${count === 1 ? "" : "es"} in ${fileCount} file${fileCount === 1 ? "" : "s"} (${label})?`,
    actions: [
      { id: "replace", label: "Replace", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (confirmed.action !== "replace") return;
  try {
    const prepared = await call(invoke<WorkspaceEdit>("prepare_workspace_edit", { edit }));
    await call(invoke<null>("apply_workspace_edit", { edit: prepared }));
  } catch (e) {
    notify({ kind: "error", text: `Cannot replace structurally: ${failure(e)}` });
    return;
  }
  notify({ kind: "info", text: `Replaced ${count} match${count === 1 ? "" : "es"}` });
}

const actions: Action[] = [
  {
    id: "find.structural",
    title: "Search Structurally…",
    run: () => void structuralSearch(false),
  },
  {
    id: "find.replaceStructural",
    title: "Replace Structurally…",
    run: () => void structuralSearch(true),
  },
];

export function registerStructuralActions(): () => void {
  return registerActions(actions);
}
