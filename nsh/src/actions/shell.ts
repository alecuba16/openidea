/**
 * The File, View, VCS, GitHub, SSH, Remote and app menu entries, ported from
 * the reference's `features/vcs`, `features/github`, `features/ssh`,
 * `features/remote` and the window/shell registrations, reduced to what this
 * port's surfaces can do: an id either runs a real command chain or stays
 * unregistered, never a fake.
 *
 * Not registered, and why:
 * - file.newProject / openInNewWindow: `file.openProject` is
 *   registered in `openProject.ts` (the folder picker that wave 26 adds) and
 *   `file.openFile` in `openFile.ts` (the file picker that wave 28 adds), but
 *   these still have no honest form: newProject is a wizard, openInNewWindow a
 *   second window (`file.new` is registered
 *   above, acting at the tree's selection, and `file.openRecentProject` too,
 *   because the menu passes the path as `arg`).
 * - file.projectStructure / exportSettings / importSettings /
 *   importJetBrains* / syncSettings: the settings dialog edits scalar
 *   leaves; these need structured editors (a root table, an import wizard)
 *   that it does not generate. `file.settings`, `file.newProjectsSettings`
 *   and `deployment.configure` are registered above.
 * - file.invalidateCaches: the backend scans lazily and exposes no
 *   cache-invalidation command.
 * - file.toggleReadOnly: the reference flips a model flag; on web it would
 *   need `fs_set_writable`, whose default direction is not a toggle's.
 * - view.zoomIn / zoomOut / resetZoom: no webview zoom API.
 * - view.showBytecode: the editor only opens real files.
 * - view.toggleZenMode: no chrome to hide.
 * - window.next / window.previous: the reference cycles open project windows;
 *   this shell has one window, so there is nothing to cycle.
 * - app.installCli / uninstallCli / checkForUpdates: the web backend has no
 *   updater and no CLI install path. The reference registers `checkForUpdates`
 *   only when `BuildInfo.updates` is true, and this build answers `false`; its
 *   `app_check_update` would refuse with `Software updates are managed
 *   externally in web server mode`. The web gear menu does not draw it either.
 * - runAnything.show / vim.toggle / templates.*: no palette, no vim, no template
 *   store. `toolbar.customize` is registered above.
 * - remote.connect / disconnect / reopenInContainer / stopBackend and
 *   ssh.startSession / browseHost: desktop-only, a web window has no
 *   connection to drop.
 * - github.createGist / createPullRequest / shareProject: heavy dialogs
 *   this port keeps out of scope. `github.openInBrowser` is registered above
 *   (the selected PR's or the repository's page, via `openUrl`).
 * - vcs.resolveConflicts / clone / cloneProject: their dialogs
 *   are more than a list pick (a three-way merge view, a remote editor, a
 *   clone wizard). `vcs.operations` is registered above, a picker over the
 *   registered Git entries, and the commit- and patch-picking ids too:
 *   `vcs.log.cherryPick` / `vcs.log.revert` (the Git Log's ids, not menu
 *   ids), `vcs.createPatch`, `vcs.applyPatchFromClipboard`, and
 *   `vcs.applyPatch` in `applyPatch.ts` (the file picker that wave 28
 *   adds).
 * - vcs.localHistory: the history commands exist but there is no history view.
 * - vcs.manageRemotes: the remotes table is a dialog in the reference.
 */
import { registerActions, runAction, getAction, type Action } from "../platform/actions";
import { call, invoke, invokeStream, nextRequestId } from "../platform/ipc";
import { notify } from "../platform/notifications";
import { pickOne } from "../ui/pickOne";
import { openSettings } from "../ui/settingsDialog";
import { openMainToolbarDialog } from "../ui/mainToolbarDialog";
import { openPairMobileDialog } from "../ui/pairMobileDialog";
import { openPageTab } from "../editor/EditorArea";
import { Clipboard, colorScheme, setColorScheme } from "nsh";
import { AlertDialog } from "nsh/base";
import { promptText } from "../editor/promptText";
import { openDocument, openFile, setOpenDocument } from "../editor/EditorArea";
import { appendAndFocus, isPageTab, isViewerDocument, openDocuments, type DocumentInfo } from "../editor/tabs";
import { applyProjectInfo, openRecentProject, projectName } from "../platform/session";
import { projectRoot } from "../panels/projectRoot";
import { showToolWindowById } from "../workbench/Workbench";
import { setStatusDocument } from "../workbench/statusBar";
import { createFileAt, folderForNew, revealInTree, selectedPath } from "../panels/project";
import { selectedPullRequest } from "../panels/pullRequests";
import { openUrl } from "nsh";

type FileStatus = { path: string; staged: string | null; unstaged: string | null };
type Commit = { id: string; shortId: string; summary: string };
type ApplyOutcome = { applied: string[]; conflicts: string[] };
type Branch = { name: string; current: boolean; remote: boolean };
type Stash = { index: number; message: string; timeMs: number | null; id: string };
type Shelf = { name: string };
type Worktree = { branch: string | null; main: boolean };

/** The reference's ENCODING_CHOICES values (`src/platform/editorSettings.ts:559-571`). */
const ENCODING_CHOICES = [
  "utf-8",
  "utf-16le",
  "utf-16be",
  "gbk",
  "gb18030",
  "big5",
  "shift_jis",
  "euc-kr",
  "windows-1252",
  "iso-8859-1",
  "iso-8859-15",
  "koi8-r",
] as const;

type EncodingChoice = (typeof ENCODING_CHOICES)[number];

/** Whether `value` is one of the reference's ENCODING_CHOICES labels. */
function isEncodingChoice(value: string): value is EncodingChoice {
  return (ENCODING_CHOICES as readonly string[]).includes(value);
}

/**
 * Lands a `DocumentEncoding` answer in the open document and the status bar,
 * as the reference's `model.setMeta` does (`StatusItems.tsx:649`); `dirty`
 * marks a converted buffer, which the next save writes in the new encoding.
 */
function applyEncoding(docId: number, encoding: string, hasBom: boolean, dirty: boolean) {
  const doc = openDocuments().find((d) => d.id === docId);
  if (doc) {
    setOpenDocument({ ...doc, encoding, hasBom, dirty: dirty || doc.dirty });
    setStatusDocument({
      lineEnding: doc.lineEnding ?? "",
      encoding,
      hasBom,
      indent: doc.indent ?? null,
      readOnly: doc.readOnly,
    });
  }
}

/** Reveals a tool window, as `navigate.ts` does for its menu ids. */
function showWindow(id: string) {
  showToolWindowById(id);
}

/**
 * `vcs_remote` and `vcs_operation` stream progress; this shell has no progress
 * bar, so the report each returns is what the notification says.
 */
async function runRemote(op: Record<string, unknown>, done: (report: unknown) => string) {
  const report = await call(
    invokeStream<unknown>(
      "vcs_remote",
      { request: nextRequestId(), repo: null, op, shelfBatch: null },
      "onOutput",
      () => {},
    ),
  );
  notify({ kind: "info", text: done(report) });
}

/** Runs a `GitOperation` through the streaming `vcs_operation` command. */
async function runOperation(op: Record<string, unknown>, done: (result: unknown) => string) {
  const result = await call(
    invokeStream<unknown>("vcs_operation", { request: nextRequestId(), repo: null, op }, "onOutput", () => {}),
  );
  notify({ kind: "info", text: done(result) });
}

/** Asks for one line of text; resolves null on cancel (or on empty, unless `allowEmpty`). */
async function askText(title: string, placeholder: string, allowEmpty = false): Promise<string | null> {
  const result = await promptText({
    title,
    actions: [
      { id: "ok", label: "OK", role: "default" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
    input: { placeholder, required: !allowEmpty, selectTextOnFocus: true },
  });
  if (result.action !== "ok") return null;
  const text = result.value?.trim() ?? "";
  return text || allowEmpty ? text : null;
}

/** The working-copy status, which most VCS actions start from. */
async function status(): Promise<FileStatus[]> {
  return call(invoke<FileStatus[]>("vcs_status", {}));
}

const actions: Action[] = [
  {
    id: "file.closeProject",
    title: "Close Project",
    run: async () => {
      await call(invoke("close_project", {}));
      // No welcome screen exists in this port; the shell keeps whatever it
      // was showing, so the closure needs saying.
      notify({ kind: "info", text: "Project closed" });
    },
  },
  {
    id: "file.openRecentProject",
    title: "Open Recent Project",
    run: ({ arg }) => openRecentProject(arg),
  },
  {
    id: "file.new",
    title: "New…",
    // The reference's hidden New menu entry: beginNew(file, folder) at the
    // selection, which its folderFrom(arg)/leadNode() read. A project-less
    // window has no honest target for a new file, so the root-less case says
    // so instead of guessing.
    run: async ({ arg }) => {
      const dir = folderForNew(typeof arg === "string" ? arg : selectedPath());
      if (!dir) {
        notify({ kind: "info", text: "No project open" });
        return;
      }
      const name = await askText("New File", "file name");
      if (!name) return;
      const path = await createFileAt(dir, name);
      if (!path) return;
      if (await revealInTree(path)) showWindow("project");
      await openFile(path);
    },
  },
  {
    id: "file.renameProject",
    title: "Rename Project…",
    // The reference's renameProject: prompt with the current name as the
    // starting text, empty means the folder name, and the server's answer
    // re-titles the window (`menuRefresh` there; the name signal here, which
    // the header reads). The project-less window is refused up front,
    // because a rename without an open project has nothing to rename.
    run: async () => {
      if (!projectRoot()) {
        notify({ kind: "info", text: "No project open" });
        return;
      }
      const name = await askText(
        "Rename Project",
        `${projectName() || "project name"} (empty for the folder name)`,
        true,
      );
      if (name === null) return;
      try {
        const info = await call(
          invoke<{ root: string; name?: string; displayName?: string }>("project_rename", { name }),
        );
        applyProjectInfo(info);
        notify({ kind: "info", text: `Project renamed to ${projectName()}` });
      } catch (e) {
        notify({ kind: "error", text: `Cannot rename project: ${e instanceof Error ? e.message : String(e)}` });
      }
    },
  },
  {
    id: "file.newScratchFile",
    title: "New Scratch File",
    // The reference picks from every language; the dialog this port has takes
    // one text field, so a fixed extension set keeps it a single question.
    run: async () => {
      const ext = await askText("New Scratch File", "md, rs, ts, json, txt…");
      if (!ext) return;
      const dir = await call(invoke<string>("fs_scratches_dir", {}));
      const path = `${dir}/scratch-${Date.now()}.${ext.replace(/[^a-z0-9]/gi, "") || "txt"}`;
      await call(invoke("fs_create_file", { path }));
      await openFile(path);
    },
  },
  {
    id: "file.newUntitled",
    title: "New Untitled File",
    run: async () => {
      // The reference turns a project-less window into LightEdit first; this
      // port has no LightEdit, so the backend's own refusal is shown instead.
      const doc = await call(invoke<DocumentInfo>("doc_open_untitled", { name: null }));
      appendAndFocus(doc);
    },
  },
  {
    id: "file.lineSeparators.lf",
    title: "LF",
    run: () => void setLineEnding("lf"),
  },
  {
    id: "file.lineSeparators.cr",
    title: "CR",
    run: () => void setLineEnding("cr"),
  },
  {
    id: "file.lineSeparators.crLf",
    title: "CRLF",
    run: () => void setLineEnding("crLf"),
  },
  {
    id: "file.setEncoding",
    title: "Set File Encoding",
    // The reference's EncodingPicker has no action id of its own (its popup
    // calls `backend.setEncoding` directly, `StatusItems.tsx:647`), so this
    // carries the port's convention over the same wire command. `arg` is one
    // of the reference's ENCODING_CHOICES labels (editorSettings.ts:559-571);
    // a dirty buffer reloads only after the user saves or reverts, as the
    // backend itself refuses (`commands.rs:57`), so convert is the honest
    // single-step choice and a refused encoding is reported, not guessed.
    run: async ({ arg }) => {
      const doc = openDocument();
      if (!doc || isPageTab(doc) || isViewerDocument(doc)) {
        notify({ kind: "info", text: "No file open" });
        return;
      }
      const encoding = typeof arg === "string" ? arg : "";
      if (!isEncodingChoice(encoding)) return;
      const enc = await call(
        invoke<{ encoding: string; hasBom: boolean }>("doc_set_encoding", {
          doc: doc.id,
          encoding,
          reload: false,
        }),
      );
      applyEncoding(doc.id, enc.encoding, enc.hasBom, true);
      // The reference keeps the chosen encoding for the file's next open
      // (`commands.rs:88`); a refused keep is only warned about, never fatal.
      await call(invoke("doc_remember_encoding", { doc: doc.id })).catch(() =>
        notify({ kind: "warn", text: "The encoding was not saved to the project settings" }),
      );
      notify({ kind: "info", text: `Encoding set to ${enc.encoding}` });
    },
  },
  {
    id: "file.toggleUtf8Bom",
    title: "Add or Remove UTF-8 BOM",
    // The reference's "Add/Remove UTF-8 BOM" command (`StatusItems.tsx:729-741`),
    // over the wire's `doc_set_bom` (`commands.rs:130`), which adds or removes
    // the BOM on a UTF-8 document and is written on save. The backend refuses
    // a non-UTF-8 buffer itself, so the action does not gate it twice.
    run: async () => {
      const doc = openDocument();
      if (!doc || isPageTab(doc) || isViewerDocument(doc)) {
        notify({ kind: "info", text: "No file open" });
        return;
      }
      const enc = await call(
        invoke<{ encoding: string; hasBom: boolean }>("doc_set_bom", { doc: doc.id, hasBom: !doc.hasBom }),
      );
      applyEncoding(doc.id, enc.encoding, enc.hasBom, true);
      notify({ kind: "info", text: enc.hasBom ? "UTF-8 BOM added" : "UTF-8 BOM removed" });
    },
  },
  {
    id: "file.reloadAllFromDisk",
    title: "Reload All from Disk",
    // One buffer per window in this port, so "all" is the open document.
    run: async () => {
      const doc = openDocument();
      if (!doc) return;
      await call(invoke("doc_reload_from_disk", { doc: doc.id }));
      notify({ kind: "info", text: "Reloaded from disk" });
    },
  },
  {
    id: "view.notifications",
    title: "Notifications",
    run: () => showWindow("notifications"),
  },
  {
    id: "view.toggleTheme",
    title: "Toggle Theme",
    run: () => setColorScheme(colorScheme() === "dark" ? "light" : "dark"),
  },
  {
    id: "toolbar.customize",
    title: "Customize Main Toolbar…",
    run: () => openMainToolbarDialog(),
  },
  {
    id: "view.quickSwitchScheme",
    title: "Quick Switch Scheme…",
    run: async () => {
      const scheme = await pickOne({ title: "Switch Scheme", items: schemeChoiceItems(colorScheme()) });
      if (scheme) setColorScheme(scheme);
    },
  },
  {
    id: "app.about",
    title: "About",
    run: async () => {
      const info = await call(invoke<{ version: string; platform: string }>("app_info", {}));
      const build = await call(invoke<{ build: string; profile: string; arch: string }>("app_build_info", {}));
      await AlertDialog.show({
        title: "OpenIDEA",
        description: `Version ${info.version} (${build.build}, ${build.profile}) on ${info.platform} ${build.arch}`,
        actions: [{ id: "ok", label: "OK", role: "default" }],
      });
    },
  },
  {
    id: "app.whatsNew",
    title: "What's New",
    // `app_release_notes` is null on the web backend, so the version is all
    // this can honestly say.
    run: async () => {
      const info = await call(invoke<{ version: string }>("app_build_info", {}));
      await AlertDialog.show({
        title: "What's New",
        description: `OpenIDEA ${info.version}`,
        actions: [{ id: "ok", label: "OK", role: "default" }],
      });
    },
  },
  {
    id: "help.showLog",
    title: "Show Log",
    // Revealing a file is Tauri-only; the location is what this port can give,
    // with the clipboard so it is not just text on a balloon.
    run: async () => {
      const loc = await call(invoke<{ dir: string; file: string | null }>("app_log_location", {}));
      const path = loc.file ?? loc.dir;
      await Clipboard.writeText(path);
      notify({ kind: "info", text: `Log location copied: ${path}` });
    },
  },
  {
    id: "remote.reloadEnvironment",
    title: "Reload Environment",
    run: async () => {
      const reloaded = await call(invoke<{ changed: string[] }>("env_reload", {}));
      notify({
        kind: "info",
        text: reloaded.changed.length
          ? `Environment reloaded, ${reloaded.changed.length} variable(s) changed`
          : "Environment reloaded",
      });
    },
  },
  {
    id: "vcs.commit",
    title: "Commit",
    run: () => showWindow("commit"),
  },
  {
    id: "vcs.addToVcs",
    title: "Add to VCS",
    run: async () => {
      const files = (await status()).filter((f) => f.unstaged);
      if (!files.length) {
        notify({ kind: "info", text: "No unstaged changes" });
        return;
      }
      await call(invoke("vcs_stage", { paths: files.map((f) => f.path) }));
      notify({ kind: "info", text: `Staged ${files.length} file(s)` });
    },
  },
  {
    id: "vcs.rollback",
    title: "Rollback",
    // The reference's rollbackPlan: unstaged first, then unstage, then discard.
    run: async () => {
      const files = await status();
      if (!files.length) {
        notify({ kind: "info", text: "No changes to roll back" });
        return;
      }
      const result = await AlertDialog.show({
        title: "Rollback",
        description: `Discard the changes of ${files.length} file(s)? This cannot be undone.`,
        actions: [
          { id: "rollback", label: "Rollback", role: "destructive" },
          { id: "cancel", label: "Cancel", role: "cancel" },
        ],
      });
      if (result.action !== "rollback") return;
      await call(invoke("vcs_restore_unstaged", { paths: files.map((f) => f.path) }));
      await call(invoke("vcs_unstage", { paths: files.map((f) => f.path) }));
      await call(invoke("vcs_discard", { paths: files.map((f) => f.path) }));
      notify({ kind: "info", text: `Rolled back ${files.length} file(s)` });
    },
  },
  {
    id: "vcs.annotate",
    title: "Annotate with Git Blame",
    // No gutter rendering in this port; the first blamed line is the honest
    // summary of what a full gutter would show.
    run: async () => {
      const doc = openDocument();
      if (!doc) {
        notify({ kind: "info", text: "No file open" });
        return;
      }
      const lines = await call(
        invoke<({ commit: string; author: string; summary: string } | null)[]>("vcs_blame", {
          path: doc.path,
          text: null,
          revision: null,
        }),
      );
      const first = lines.find((l): l is { commit: string; author: string; summary: string } => !!l);
      if (!first) {
        notify({ kind: "info", text: "No blame for this file" });
        return;
      }
      notify({ kind: "info", text: `${first.author}: ${first.summary} (${first.commit.slice(0, 7)})` });
    },
  },
  {
    id: "vcs.fetch",
    title: "Fetch",
    run: () => runRemote({ op: "fetch" }, () => "Fetch finished"),
  },
  {
    id: "vcs.pull",
    title: "Pull",
    run: () => runRemote({ op: "pull", rebase: false }, () => "Pull finished"),
  },
  {
    id: "vcs.update",
    title: "Update Project",
    run: () =>
      runRemote({ op: "updateProjectBranch", rebase: false }, (report) => {
        const files = (report as { updatedFiles?: number } | null)?.updatedFiles;
        return typeof files === "number" ? `Updated ${files} file(s)` : "Update finished";
      }),
  },
  {
    id: "vcs.push",
    title: "Push",
    run: () =>
      runRemote({ op: "push", force_with_lease: false, set_upstream: false }, (report) => {
        const refs = (report as { refs?: { reference: string; status: string }[] } | null)?.refs ?? [];
        return refs.length ? `Pushed ${refs.map((r) => r.reference).join(", ")}` : "Push finished";
      }),
  },
  {
    id: "vcs.operations",
    title: "VCS Operations…",
    // The reference's popup quick list, its Git entries in its own order,
    // reduced to the ids this shell registers: a picker offers the same one
    // choice. Not registered here: vcs.copyBranchName / resolveConflicts /
    // revertResolved / localHistory (no surface) and vcs.createRepository
    // (the port has no repository-creation command), so the without-VCS
    // fallback list would be empty and its case says so below.
    run: async () => {
      let repoAvailable = true;
      try {
        await status();
      } catch {
        repoAvailable = false;
      }
      if (!repoAvailable) {
        notify({
          kind: "info",
          text: "Not a git repository, and Create Repository is not available here",
        });
        return;
      }
      const ordered = [
        "vcs.commit",
        "vcs.rollback",
        "vcs.showHistory",
        "vcs.annotate",
        "vcs.showDiff",
        "vcs.compareWithBranch",
        "vcs.branches",
        "vcs.push",
        "vcs.stash",
        "vcs.unstash",
        "vcs.worktrees",
        "vcs.addToVcs",
      ];
      const items = ordered.flatMap((id) => {
        const action = getAction(id);
        return action ? [{ id, action }] : [];
      });
      if (!items.length) {
        notify({ kind: "info", text: "No VCS operations available" });
        return;
      }
      const picked = await pickOne({
        title: "VCS Operations",
        items: items.map(({ id, action }) => ({
          key: id,
          label: action.title ?? id,
          value: id,
        })),
      });
      if (picked) await runAction(picked);
    },
  },
  {
    id: "vcs.newBranch",
    title: "New Branch",
    run: async () => {
      const name = await askText("New Branch", "branch name");
      if (!name) return;
      await call(
        invoke("vcs_create_branch", {
          repo: null,
          name,
          start: null,
          checkout: true,
          overwrite: null,
          expectedTip: null,
          options: null,
          shelfBatch: null,
        }),
      );
      notify({ kind: "info", text: `Branch ${name} checked out` });
    },
  },
  {
    id: "vcs.newTag",
    title: "New Tag",
    run: async () => {
      const name = await askText("New Tag", "tag name");
      if (!name) return;
      await call(invoke("vcs_create_tag", { repo: null, name, commit: "HEAD", message: null, force: false }));
      notify({ kind: "info", text: `Tag ${name} created` });
    },
  },
  {
    id: "vcs.merge",
    title: "Merge",
    run: async () => {
      const branches = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
      const local = branches.filter((b) => !b.remote && !b.current);
      if (!local.length) {
        notify({ kind: "info", text: "No other local branches" });
        return;
      }
      const name = await pick(
        "Merge which branch",
        local.map((b) => b.name),
      );
      if (!name) return;
      const outcome = await call(
        invoke<{ kind: string }>("vcs_merge_with", { repo: null, branches: [name], options: {} }),
      );
      notify({
        kind: outcome.kind === "conflicts" ? "warn" : "info",
        text:
          outcome.kind === "conflicts"
            ? `Merge produced conflicts; resolve them in the Compare window`
            : `Merge ${name}: ${outcome.kind}`,
      });
    },
  },
  {
    id: "vcs.merge.abort",
    title: "Abort Merge",
    run: () => runOperation({ op: "abort" }, () => "Merge aborted"),
  },
  {
    id: "vcs.rebase",
    title: "Rebase",
    run: async () => {
      const name = await askText("Rebase", "onto branch or revision");
      if (!name) return;
      await call(invoke("vcs_rebase_with", { repo: null, upstream: name, options: {} }));
      notify({ kind: "info", text: `Rebase onto ${name} finished` });
    },
  },
  {
    id: "vcs.rebase.continue",
    title: "Continue Rebase",
    run: () => runOperation({ op: "continue" }, () => "Rebase continued"),
  },
  {
    id: "vcs.rebase.skip",
    title: "Skip Commit",
    run: () => runOperation({ op: "skip" }, () => "Commit skipped"),
  },
  {
    id: "vcs.rebase.abort",
    title: "Abort Rebase",
    run: () => runOperation({ op: "abort" }, () => "Rebase aborted"),
  },
  {
    id: "vcs.resetHead",
    title: "Reset HEAD",
    run: async () => {
      const revision = await askText("Reset HEAD", "revision, e.g. origin/main or HEAD~1");
      if (!revision) return;
      const mode = await pick("Reset mode", ["soft", "mixed", "hard", "keep"]);
      if (!mode) return;
      await runOperation({ op: "reset", commit: revision, mode }, () => `Reset to ${revision} (${mode})`);
    },
  },
  {
    id: "vcs.stash",
    title: "Stash Changes",
    // An empty message is what the reference's dialog allows too.
    run: async () => {
      const message = await askText("Stash Changes", "stash message", true);
      if (message === null) return;
      await call(
        invoke("vcs_stash_push", {
          repo: null,
          message: message || null,
          includeUntracked: false,
          keepIndex: false,
          paths: null,
        }),
      );
      notify({ kind: "info", text: "Changes stashed" });
    },
  },
  {
    id: "vcs.unstash",
    title: "Unstash Changes",
    run: async () => {
      const stashes = await call(invoke<Stash[]>("vcs_stashes", { repo: null }));
      if (!stashes.length) {
        notify({ kind: "info", text: "No stashes" });
        return;
      }
      const chosen = await pickStash("Apply which stash", stashes);
      if (!chosen) return;
      // The backend re-finds the entry by its commit id, message and time, so
      // the whole entry goes back, not a rebuilt one.
      await call(
        invoke("vcs_stash_apply", {
          repo: null,
          stash: chosen,
          pop: false,
          reinstateIndex: false,
          branch: null,
        }),
      );
      notify({ kind: "info", text: `Stash #${chosen.index} applied` });
    },
  },
  {
    id: "vcs.showStashes",
    title: "Show Stashes",
    run: async () => {
      const stashes = await call(invoke<Stash[]>("vcs_stashes", { repo: null }));
      notify({
        kind: "info",
        text: stashes.length ? `${stashes.length} stash(es), latest: ${stashes[0].message}` : "No stashes",
      });
    },
  },
  {
    id: "vcs.shelve",
    title: "Shelve Changes",
    run: async () => {
      const files = (await status()).filter((f) => f.unstaged || f.staged);
      if (!files.length) {
        notify({ kind: "info", text: "No changes to shelve" });
        return;
      }
      const name = await askText("Shelve Changes", "shelf name");
      if (!name) return;
      await call(invoke("vcs_shelve", { name, paths: files.map((f) => f.path) }));
      notify({ kind: "info", text: `Shelved ${files.length} file(s) as ${name}` });
    },
  },
  {
    id: "vcs.showShelf",
    title: "Show Shelf",
    run: async () => {
      const shelves = await call(invoke<Shelf[]>("vcs_shelves", {}));
      notify({
        kind: "info",
        text: shelves.length ? `${shelves.length} shelf item(s), latest: ${shelves[0].name}` : "Shelf is empty",
      });
    },
  },
  {
    id: "vcs.branches",
    title: "Branches",
    // No branch table exists here; the count plus the current branch is the
    // honest minimum the command can report.
    run: async () => {
      const branches = await call(invoke<Branch[]>("vcs_branches", { repo: null }));
      const current = branches.find((b) => b.current)?.name;
      notify({
        kind: "info",
        text: current ? `On ${current}, ${branches.length} branch(es)` : `${branches.length} branch(es)`,
      });
    },
  },
  {
    id: "vcs.compareWithBranch",
    title: "Compare with Branch",
    run: () => showWindow("compare"),
  },
  {
    id: "vcs.showDiff",
    title: "Show Diff",
    run: () => showWindow("compare"),
  },
  {
    id: "vcs.showHistory",
    title: "Show History",
    run: () => showWindow("git"),
  },
  {
    id: "vcs.showHistoryForSelection",
    title: "Show History for Selection",
    run: () => showWindow("git"),
  },
  {
    id: "vcs.showLog",
    title: "Show Log",
    run: () => showWindow("git"),
  },
  {
    id: "vcs.worktrees",
    title: "Worktrees",
    run: async () => {
      const worktrees = await call(invoke<Worktree[]>("vcs_worktrees", { repo: null }));
      const main = worktrees.find((w) => w.main);
      notify({
        kind: "info",
        text: `${worktrees.length} worktree(s), main: ${main?.branch ?? (main ? "detached" : "none")}`,
      });
    },
  },
  {
    id: "vcs.newWorktree",
    title: "New Worktree",
    run: async () => {
      const path = await askText("New Worktree", "absolute path");
      if (!path) return;
      const branch = await askText("New Worktree", "new branch name, empty for detached");
      if (branch === null) return;
      await call(
        invoke("vcs_add_worktree", {
          repo: null,
          path,
          commitish: "HEAD",
          newBranch: branch || null,
          copyConfig: null,
          setup: null,
        }),
      );
      notify({ kind: "info", text: `Worktree added at ${path}` });
    },
  },
  {
    id: "vcs.syncSubmodules",
    title: "Sync Submodule URLs",
    run: () => runRemote({ op: "syncSubmodules" }, () => "Submodule URLs synced"),
  },
  {
    id: "vcs.initSubmodules",
    title: "Initialize Submodules",
    run: () => runRemote({ op: "initSubmodules" }, () => "Submodules initialized"),
  },
  {
    id: "vcs.lfsPull",
    title: "Pull LFS Objects",
    run: () => runRemote({ op: "pullLfs" }, () => "LFS objects pulled"),
  },
  {
    id: "vcs.unshallow",
    title: "Fetch Full History",
    run: () => runRemote({ op: "unshallow" }, () => "Full history fetched"),
  },
  {
    id: "github.pullRequests",
    title: "Pull Requests",
    run: () => showWindow("pullRequests"),
  },
  {
    id: "github.actions.show",
    title: "GitHub Actions",
    run: () => showWindow("githubActions"),
  },
  {
    id: "github.checkoutPullRequest",
    title: "Checkout Pull Request",
    // A row of the Pull Requests window hands its number in as the arg; without
    // one (the menu item) the action asks for the number.
    run: async ({ arg }) => {
      const availability = await call(
        invoke<{ kind: string; login?: string | null }>("gh_availability", { repo: null }),
      );
      if (availability.kind !== "ready") {
        notify({ kind: "warn", text: `GitHub is not available: ${availability.kind}` });
        return;
      }
      const given = typeof arg === "number" && Number.isInteger(arg) && arg > 0 ? arg : null;
      let number = given;
      if (number === null) {
        const numberText = await askText("Checkout Pull Request", "PR number");
        if (!numberText) return;
        number = Number(numberText);
        if (!Number.isInteger(number) || number <= 0) {
          notify({ kind: "error", text: "Not a PR number" });
          return;
        }
      }
      await call(
        invokeStream("gh_pr_checkout", { request: nextRequestId(), repo: null, number }, "onOutput", () => {}),
      );
      notify({ kind: "info", text: `PR #${number} checked out` });
    },
  },
  {
    id: "github.openInBrowser",
    title: "Open on GitHub",
    // The reference opens the selected PR's page, or the repository's when no
    // PR is selected. The panel's selection carries the url the list already
    // answered (`prUrl(n)` there is a detail reload; the summary's url is the
    // same page), and `gh_availability`'s ready answer names the repository.
    run: async () => {
      const availability = await call(
        invoke<{ kind: string; repo?: { url: string } }>("gh_availability", { repo: null }),
      );
      if (availability.kind !== "ready") {
        notify({ kind: "warn", text: `GitHub is not available: ${availability.kind}` });
        return;
      }
      const pr = selectedPullRequest();
      const url = pr?.url ?? availability.repo?.url;
      if (!url) {
        notify({ kind: "warn", text: "No GitHub page to open" });
        return;
      }
      try {
        await openUrl(url);
      } catch (e) {
        notify({ kind: "error", text: e instanceof Error ? e.message : String(e) });
      }
    },
  },
  {
    id: "ssh.configurations",
    title: "SSH Configurations",
    run: () => showWindow("remoteHost"),
  },
  {
    id: "file.settings",
    title: "Settings…",
    // ⌘,. The dialog reads the settings tree and writes leaves back by dotted
    // key; the reference's hand-written pages are what it replaces.
    run: () => openSettings(),
  },
  {
    id: "deployment.configure",
    title: "Deployment Configuration…",
    // The reference executes file.settings at its build.deployment page; the
    // tree's own group key is `deployment` (DeploymentSettings), the page
    // this dialog draws from that group's sections.
    run: () => openSettings("deployment"),
  },
  {
    id: "file.newProjectsSettings",
    title: "Settings for New Projects…",
    // The reference opens its languages.java page with newProjects=true; the
    // global `languages` group is the tree's own key for that page (its
    // sections include java), and `newProjects` reads the global layer the
    // reference edits.
    run: ({ arg }) => openSettings(typeof arg === "string" ? arg : "languages", { newProjects: true }),
  },
  {
    id: "plugins.settings",
    title: "Plugins…",
    // The tree's `plugins` group is empty here: the web backend's `plugin_list`
    // answers `{plugins: [], activeTheme: null, ui: []}`, as the reference's own
    // Plugins page reports over the same backend.
    run: () => openSettings("plugins"),
  },
  {
    id: "mobile.pair",
    title: "Pair Mobile Device…",
    run: () => openPairMobileDialog(),
  },
  {
    id: "agents.newTask",
    title: "New Agent Task",
    // The reference's `agents.newTask` opens its New Task page tab; a session
    // started here is the same `agent_create` the Agents panel sends.
    run: () => openPageTab("newTask"),
  },
  {
    id: "settings.keymap",
    title: "Keymap…",
    // On the `keymap` page, whose value this shell stores and does not apply.
    run: () => openSettings("keymap"),
  },
  {
    id: "settings.appearance",
    title: "Appearance…",
    run: () => openSettings("appearance"),
  },
  {
    id: "vcs.log.cherryPick",
    title: "Cherry-Pick",
    run: async () => {
      const commit = await pickCommit("Cherry-pick which commit");
      if (!commit) return;
      await runOperation(
        { op: "cherryPick", commits: [commit], recordOrigin: false },
        () => `Cherry-picked ${commit.slice(0, 8)}`,
      );
    },
  },
  {
    id: "vcs.log.revert",
    title: "Revert Commit",
    run: async () => {
      const commit = await pickCommit("Revert which commit");
      if (!commit) return;
      await runOperation({ op: "revert", commits: [commit] }, () => `Reverted ${commit.slice(0, 8)}`);
    },
  },
  {
    id: "vcs.createPatch",
    title: "Create Patch",
    run: async () => {
      const changes = await status();
      if (!changes.length) {
        notify({ kind: "info", text: "No changes to put in a patch" });
        return;
      }
      const path = await pickOne({
        title: "Include which file",
        items: changes.map((c) => ({ key: c.path, label: c.path, value: c.path })),
      });
      if (!path) return;
      const patch = await call(
        invoke<string>("vcs_create_patch", {
          repo: null,
          source: { from: "changes", paths: [path], reverse: false },
          base: null,
        }),
      );
      await Clipboard.writeText(patch);
      notify({ kind: "info", text: `Patch for ${path} copied to the clipboard` });
    },
  },
  {
    id: "vcs.applyPatchFromClipboard",
    title: "Apply Patch from Clipboard",
    run: async () => {
      const patch = await Clipboard.readText();
      if (!patch.trim()) {
        notify({ kind: "info", text: "The clipboard holds no patch" });
        return;
      }
      const outcome = await call(invoke<ApplyOutcome>("vcs_apply_patch", { repo: null, patch, paths: null }));
      notify(
        outcome.conflicts.length
          ? { kind: "warn", text: `Applied, with ${outcome.conflicts.length} conflicting file(s)` }
          : { kind: "info", text: `Applied to ${outcome.applied.length} file(s)` },
      );
    },
  },
];

/** The most recent commits, newest first, for the actions that pick one. */
async function pickCommit(title: string): Promise<string | null> {
  const commits = await call(
    invoke<Commit[]>("vcs_log", {
      repo: null,
      query: { branch: "HEAD", path: null, author: null, text: null, skip: 0, limit: 50 },
    }),
  );
  if (!commits.length) {
    notify({ kind: "info", text: "No commits" });
    return null;
  }
  return pickOne({
    title,
    items: commits.map((c) => ({ key: c.id, label: c.shortId, detail: c.summary, value: c.id })),
  });
}

/** Sets the line ending of the open document. */
async function setLineEnding(lineEnding: "lf" | "cr" | "crLf") {
  const doc = openDocument();
  if (!doc) {
    notify({ kind: "info", text: "No file open" });
    return;
  }
  await call(invoke("doc_set_line_ending", { doc: doc.id, lineEnding }));
  notify({ kind: "info", text: `Line separators set to ${lineEnding}` });
}

/** A color scheme this shell can switch to. */
export type SchemeChoice = "light" | "dark" | "system";

/**
 * The reference's Quick Switch reduced to its Theme section: only the
 * effective appearance is readable, so Follow System never carries the marker.
 */
export function schemeChoiceItems(effective: "light" | "dark"): {
  key: SchemeChoice;
  label: string;
  detail?: string;
  value: SchemeChoice;
}[] {
  const rows: [SchemeChoice, string][] = [
    ["light", "Light"],
    ["dark", "Dark"],
    ["system", "Follow System"],
  ];
  return rows.map(([value, label]) => ({
    key: value,
    label,
    detail: value === effective ? "Current" : undefined,
    value,
  }));
}

/** A one-out-of-many choice, in the shell's list picker. */
async function pick(title: string, items: string[]): Promise<string | null> {
  return pickOne({
    title,
    items: items.map((item) => ({ key: item, label: item, value: item })),
  });
}

/** `pick` over stashes, carrying the chosen entry back rather than its label. */
async function pickStash(title: string, stashes: Stash[]): Promise<Stash | null> {
  return pickOne({
    title,
    items: stashes.map((s) => ({ key: String(s.index), label: `#${s.index} ${s.message}`, value: s })),
  });
}

export function registerShellMenuActions(): () => void {
  return registerActions(actions);
}
