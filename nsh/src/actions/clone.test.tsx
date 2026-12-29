/**
 * The two clone ids, pinned as the reference registers them: their titles
 * are its own words ("Get from Version Control…", "Project from Version
 * Control…") and `vcs.clone` takes the URL the caller passes, as its
 * `run(c)` reads `c.arg`. The registry is pure, so this suite runs without
 * lane 0's folder picker; the dialog's mounted end to end is
 * `cloneDialog.test.tsx`'s, inert until that lane lands.
 */
import { expect, test } from "nsh/test";
import { getAction, runAction } from "../platform/actions";
import { registerCloneActions } from "./clone";
import { currentCloneForm, showCloneDialog } from "../ui/cloneDialog";

test("registers both ids with the reference's titles", () => {
  const off = registerCloneActions();
  expect(getAction("vcs.clone")?.title).toBe("Get from Version Control…");
  expect(getAction("vcs.cloneProject")?.title).toBe("Project from Version Control…");
  off();
  expect(getAction("vcs.clone")).toBeUndefined();
  expect(getAction("vcs.cloneProject")).toBeUndefined();
});

test("vcs.clone passes the caller's URL to the dialog, vcs.cloneProject does not", async () => {
  const off = registerCloneActions();
  await runAction("vcs.clone", "https://h/o/repo.git");
  expect(currentCloneForm().url).toBe("https://h/o/repo.git");
  await runAction("vcs.cloneProject", "ignored");
  expect(currentCloneForm().url).toBe("");
  off();
  // Close what the two openers left open.
  await showCloneDialog();
  void showCloneDialog;
});
