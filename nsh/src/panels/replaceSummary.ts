/**
 * Replace All's accounting, kept free of ipc so it tests on its own: the
 * backend's `ReplaceEvent` stream reduced to what the Find panel shows while
 * the run goes and once it ends.
 */

/** What `replace_in_files` sends over the channel, as the backend serialises it. */
export type ReplaceEvent =
  | { type: "file"; path: string; replacements: number; done: number; total: number }
  | { type: "failed"; path: string; message: string; done: number; total: number }
  | { type: "done"; summary: ReplaceSummary };

export type ReplaceSummary = {
  files: number;
  replacements: number;
  failed: number;
  unsaved: number;
  cancelled: boolean;
  elapsedMs: number;
};

/** What a run has done so far. */
export type ReplaceProgress = {
  done: number;
  total: number;
  replacements: number;
  failures: string[];
};

export const noProgress: ReplaceProgress = { done: 0, total: 0, replacements: 0, failures: [] };

export function applyReplaceEvent(progress: ReplaceProgress, event: ReplaceEvent): ReplaceProgress {
  if (event.type === "file") {
    return {
      ...progress,
      done: event.done,
      total: event.total,
      replacements: progress.replacements + event.replacements,
    };
  }
  if (event.type === "failed") {
    return { ...progress, done: event.done, total: event.total, failures: [...progress.failures, event.message] };
  }
  return progress;
}

/** What the panel shows while the run goes; the backend counts files, not matches. */
export function replaceProgressLabel(p: ReplaceProgress): string {
  if (!p.total) return "Replacing…";
  return `Replacing ${p.done} of ${p.total} files`;
}

/** The one line the panel keeps after the run: what happened, and what did not. */
export function replaceSummaryLabel(s: ReplaceSummary): string {
  if (!s.replacements) {
    return s.failed ? `Nothing replaced (${s.failed} file${s.failed === 1 ? "" : "s"} failed)` : "Nothing to replace";
  }
  const matches = s.replacements === 1 ? "1 match" : `${s.replacements} matches`;
  const files = s.files === 1 ? "1 file" : `${s.files} files`;
  const lead = s.cancelled ? "Stopped after replacing" : "Replaced";
  const failed = s.failed ? `, ${s.failed} failed` : "";
  const unsaved = s.unsaved ? `, ${s.unsaved} not saved` : "";
  return `${lead} ${matches} in ${files}${failed}${unsaved}`;
}
