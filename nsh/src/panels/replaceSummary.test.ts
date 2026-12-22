/**
 * Replace All's accounting, as the Find panel shows it: the label says what
 * happened, and the reduction says the events got there at all.
 */
import { expect, test } from "nsh/test";
import {
  applyReplaceEvent,
  noProgress,
  replaceProgressLabel,
  replaceSummaryLabel,
  type ReplaceEvent,
} from "./replaceSummary";

const file = (replacements: number, done: number): ReplaceEvent => ({
  type: "file",
  path: "/p/a.rs",
  replacements,
  done,
  total: 3,
});

const summary = { files: 3, replacements: 12, failed: 0, unsaved: 0, cancelled: false, elapsedMs: 40 };

test("file events count replacements and files done", () => {
  const after = [file(4, 1), file(0, 2), file(8, 3)].reduce(applyReplaceEvent, noProgress);
  expect(after.replacements).toBe(12);
  expect(after.done).toBe(3);
  expect(after.total).toBe(3);
});

test("a failed file is kept, and the count still moves", () => {
  const failed: ReplaceEvent = { type: "failed", path: "/p/b.rs", message: "changed on disk", done: 2, total: 4 };
  const after = [file(1, 1), failed].reduce(applyReplaceEvent, noProgress);
  expect(after.failures).toEqual(["changed on disk"]);
  expect(after.done).toBe(2);
});

test("the done event carries the summary, not the progress", () => {
  const after = applyReplaceEvent({ done: 1, total: 2, replacements: 1, failures: [] }, { type: "done", summary });
  expect(after.done).toBe(1);
});

test("the run reports files, not matches, while it goes", () => {
  expect(replaceProgressLabel(noProgress)).toBe("Replacing…");
  expect(replaceProgressLabel({ done: 1, total: 4, replacements: 9, failures: [] })).toBe("Replacing 1 of 4 files");
});

test("a finished run reads as matches in files", () => {
  expect(replaceSummaryLabel(summary)).toBe("Replaced 12 matches in 3 files");
});

test("one replacement reads in the singular", () => {
  expect(replaceSummaryLabel({ ...summary, files: 1, replacements: 1 })).toBe("Replaced 1 match in 1 file");
});

test("a run that found nothing says so plainly", () => {
  expect(replaceSummaryLabel({ ...summary, files: 0, replacements: 0 })).toBe("Nothing to replace");
});

test("failures and unsaved files say themselves in the line", () => {
  expect(replaceSummaryLabel({ ...summary, failed: 2, unsaved: 1 })).toBe(
    "Replaced 12 matches in 3 files, 2 failed, 1 not saved",
  );
});

test("a cancelled run says where it stopped", () => {
  expect(replaceSummaryLabel({ ...summary, cancelled: true })).toBe("Stopped after replacing 12 matches in 3 files");
});
