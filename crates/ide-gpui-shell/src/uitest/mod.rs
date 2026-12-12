//! In-app UI test action queue, bear's ANALYSIS.md option 6 and the round-8
//! harness pivot. The CGEventPostToPid spike (SPIKE-RESULT.md in the round-8
//! scratch) proved macOS 26 drops posted events to non-frontmost apps, so the
//! only focus-free input route is dispatching through GPUI's own app loop.
//!
//! Script format, one action per line, `#` comments and blank lines skipped:
//!
//! ```text
//! open_file <path>            open the file in the editor pane
//! click_tree <name>           select the visible tree row named <name>
//!                             (first visible match; dirs also expand)
//! expand_tree <name>          expand the dir row named <name> without selecting
//! editor_type <text>          insert text at the editor caret (one line)
//! key <name>                  dispatch a key through the shell's own key path;
//!                             bare names: up down left right enter esc backspace
//!                             tab home end pageup pagedown space, or a literal char;
//!                             modifiers: `key cmd+f`, `key ctrl+shift+p`,
//!                             `key secondary+d` (mac cmd), `-` also works
//!                             (gpui's native separator, same parse).
//!                             `meta` is not a gpui modifier word (it would
//!                             be the key itself), so it is rejected; use
//!                             `cmd` (mac), `super`, or `win`.
//! click_vcs <name>            activate the visible VCS change row named <name>
//!                             (last path segment), same routing as a click
//! commit_amend_on/off          flip the commit panel's Amend checkbox
//! amend_target_open            open the commit panel's amend-target picker
//! amend_target_select_last     pick "Amend Last Commit" (picker row 0)
//! amend_target_select_n <n>    pick picker row <n> (1-based over earlier)
//! expect_amend_target <label>  assert the amend strip's target label
//! amend_keep                   accept the standing amend-conflict recovery
//! se_open                     open Search Everywhere
//! settings_page <title>       switch the open settings overlay to the page
//!                             named <title> (the page-list click path)
//! scroll <row>                scroll the settings page so row <row> (0-based)
//!                             is the first visible row (the kit's public
//!                             scroll-into-view path)
//! theme <light|dark|dark-hc|system>
//!                             swap the workbench theme mid-run, the same
//!                             path the settings switch uses
//! wait <ms>                   pause the runner <ms> before the next action
//!                             (an explicit sleep on top of the per-action
//!                             1ms yield; A10-f1: adjacent actions otherwise
//!                             land ~1-3ms apart, too fast for time-based
//!                             UI guards like the picker's 250ms window)
//! expect_status_bar <substr>  assert the status bar contains <substr>
//! expect_status_bar_not <sub> assert it does not contain <substr>
//! expect_overlay <name>       assert an overlay surface is rendered; polls
//!                             up to ~2s (kit popovers arrive after a host
//!                             round-trip), fails with a timeout diagnostic
//! expect_overlay_not <name>    assert it is not rendered
//!                             names: gotoLine definitionChooser settings
//!                             searchEverywhere runAnything projectTrustDialog
//!                             scratchChooser diff (shell overlays),
//!                             quickDocumentation completion codeActions
//!                             (kit popovers), breakpointDialog attachPopup
//!                             (debugger surfaces)
//! expect_signature_help <0|1> assert the parameter-info popup is open (1)
//!                             or closed (0); polls up to ~2s (the answer
//!                             arrives after a host round-trip)
//! expect_inline_completion <0|1> assert a ghost-text suggestion shows (1)
//!                             or not (0); polls up to ~2s
//! press_modifier <name>        synthesize a modifiers-changed transition for
//!                             shift|ctrl|alt|cmd, the only route a bare
//!                             modifier can take (no key-down exists for it);
//!                             runner tracks held state per script, a press
//!                             while held or an unreleased modifier at script
//!                             end is a failure
//! release_modifier <name>     release a held modifier (same pairing rule)
//! preset_switch <name>        swap the live keymap preset in place
//!                             (intellij-macos, vscode-windows, …, the twelve
//!                             bundled presets); COMMIT-B arm: inert until the
//!                             dispatcher wiring lands, the verb parses now
//! dispatch_suspend             +1 the dispatch suspension count; keys pass
//!                             through while held — COMMIT-B arm, pairs with
//!                             dispatch_resume, an unbalanced suspend at
//!                             script end fails the run
//! dispatch_resume              -1 the suspension count
//! action <id>                  execute a registered action by id through the
//!                             palette route (registry.execute with the live
//!                             context); for palette-only actions with no
//!                             keystroke (vcs.accept*), the honest input
//!                             path a script can take
//! expect_dispatch_inert <key>  dispatch <key> and require it to be a
//!                             no-op at the dispatch layer: PASS when the
//!                             keystroke comes back unhandled, FAIL when a
//!                             dispatcher that should be inert consumed it.
//!                             The commit-A gate's inertness probe (the
//!                             runbook's hand-check, scripted)
//! expect_context <key> <value>  assert a published context key's current
//!                             value (plainInputFocus true, …); the value
//!                             is bool|number|string|null or absent (a
//!                             missing key's assert). COMMIT-B arm: the
//!                             publishers are what it reads, so it is
//!                             expected-red until the publisher wiring
//!                             lands (runbook Step 9's scripted form)
//! dump_png <name>             write <name>.png under the uitest dump dir
//! open_pr_diff <n>            open PR <n>'s canned file diff with the review
//!                             rail (review mode, local.ts
//!                             openPullRequestFileDiff; no host hop)
//! review_toolbar              assert the review rail renders with the diff
//! no_review_toolbar           assert it does not
//! ```
//!
//! remote verbs (A5-5, the remote overlay — vcs.fetch / vcs.push / vcs.pull):
//! remote_open <fetch|push|pull>  open the overlay on the fetch op (it
//!                               starts at once) or the Push / Pull dialog
//! remote_set_remote <name>      set the Push dialog's Remote field
//! remote_set_target <branch>    set the Push dialog's Target branch field
//! remote_toggle_force          toggle the Push dialog's Force push
//! remote_toggle_upstream       toggle the Push dialog's Set upstream
//! remote_toggle_rebase         toggle the Pull dialog's Rebase
//! remote_submit                submit the open dialog (Push / Pull)
//! remote_cancel                cancel the running op (Esc's seam)
//!
//! merge verbs (A5-6, the merge overlay — vcs.merge / vcs.rebase):
//! merge_open <merge|rebase|banner>  open the overlay on the Merge
//!                                  dialog, the Rebase dialog or the
//!                                  stopped-operation banner
//! merge_select <branch>        select the dialog's branch row
//! merge_submit                 submit the open dialog
//! merge_control <continue|skip|abort>  run the banner's control
//! merge_cancel                 the overlay's Esc seam
//!
//! stash verbs (A6-1, the Stashes overlay — vcs.stash / vcs.unstash):
//! stash_open <create|list>  open the Stashes overlay on the Stash
//!                            Changes dialog (create) or the list (list)
//! stash_set_message <text>  set the create dialog's message field
//! stash_toggle_keep         toggle Keep index
//! stash_toggle_untracked    toggle Include untracked files
//! stash_submit_create       submit the create dialog (Create Stash)
//! stash_open_unstash        open the Unstash dialog on the selected row
//! stash_select_entry <n>    select the unstash dialog's entry n
//! stash_toggle_pop          toggle Pop stash
//! stash_toggle_reinstate    toggle Reinstate index
//! stash_set_branch <name>   set the As new branch field
//! stash_submit_unstash      submit (Apply Stash / Pop Stash)
//!
//! log verbs (slice 3, the history pane — vcs.log.*):
//! log_select <n>              select the history row n
//! log_run <action>            run one vcs.log.* row action over the
//!                              selected commit (cherryPick, revert,
//!                              resetToHere, undoCommit, editMessage,
//!                              dropCommit, squashCommits, fixup,
//!                              squashInto, pushUpToHere,
//!                              rebaseOntoCommit, goToChild, goToParent,
//!                              copyRevision, copyCommitSubject)
//! log_filter <text>           set the text filter without the debounce
//! log_expect_dialog <k>        assert the pending dialog kind (0 none,
//!                              1 reset, 2 reword, 3 drop, 4 push-up-to,
//!                              5 undo-confirm)
//! stash_select_row <n>      select list row n (or answer a pending
//!                            confirm: 0 = ok, 1 = cancel via
//!                            stash_select_confirm)
//! stash_drop                ask Drop Stash on the selected row
//! stash_clear                ask Clear Stashes
//! expect_stash_rows <n>     assert the overlay's row count
//! expect_stash_view <1|2|3> assert the view (list/create/unstash)
//! expect_stash_question <0|1|2|3>  assert the confirm kind
//!                            (none/drop/clear/conflicted)
//!
//! svn verbs (the svn.* slice — the Subversion overlay):
//! svn_open <view>  open the overlay on a dialog: updateOptions, cleanup,
//!                  lock, unlock, relocate, properties, merge, browser,
//!                  export, switch, compare or branches
//! svn_cancel       the overlay's Esc seam
//! expect_svn_view <n>  assert the open dialog: 0 updateOptions, 1 cleanup,
//!                  2 lock, 3 unlock, 4 relocate, 5 properties, 6 merge,
//!                  7 browser, 8 export, 9 switch, 10 compare, 11 branches
//!
//! The runner lives in main.rs's splice: it needs the Shell entity and its
//! window, which this module never touches, so everything here is pure and
//! unit-testable. `dump_png` needs gpui's `test-support` feature
//! (`Window::render_to_image`, gpui-pre window.rs:3269); the action parses
//! regardless and the runner reports a clear error if the build lacks it.

use std::path::PathBuf;

/// One parsed script line. Paths stay strings until the runner resolves them
/// against the project root, so the parser needs no filesystem access.
// PartialEq only: ContextExpectation::Num(f64) makes Eq unimplementable, and
// nothing keys Action or its payloads in an Eq-bound container (Vec storage,
// assert_eq! checks — PartialEq covers both).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    OpenFile(String),
    ClickTree(String),
    ClickVcs(String),
    ExpandTree(String),
    EditorType(String),
    Key(String),
    SeOpen,
    Theme(String),
    WaitMs(u64),
    ExpectStatusBar(String),
    ExpectStatusBarNot(String),
    ExpectOverlay(String),
    ExpectOverlayNot(String),
    /// The branches-popup row count assert (A5-1): how many filtered rows
    /// the popup shows right now.
    ExpectBranchRows(usize),
    /// The branches-popup row select (A5-1): index into the visible rows,
    /// the same activation a click takes (checkout + guard question).
    ClickBranchRow(usize),
    /// The branches-popup guard assert (A5-1): 1 = the dirty-tree guard
    /// question is up, 0 = it is not.
    ExpectBranchGuard(u8),
    /// The branches-popup row context action (A5-2): the branchMenu.ts
    /// entry for a row (rename / newFrom / copy).
    BranchRowAction(usize, String),
    /// The branches-popup form name field set (A5-2).
    BranchFormSet(String),
    /// The branches-popup Create form checkout checkbox toggle (A5-2).
    BranchFormCheckout,
    /// The branches-popup form submit (A5-2).
    BranchFormSubmit,
    /// Run the popup's pending Restore/Undo offer.
    BranchUndo,
    /// Drop the pending Restore/Undo offer.
    BranchUndoDismiss,
    /// Assert the undo offer: 0 none, 1 Restore, 2 Undo.
    ExpectBranchUndo(u8),
    /// The branches-popup form assert (A5-2): 1 = the Create form, 2 =
    /// the Rename form, 0 = no form.
    ExpectBranchForm(u8),
    /// The Stashes overlay open (A6-1): on the create dialog (vcs.stash)
    /// or the list (vcs.unstash).
    StashOpen(bool),
    /// The Stash Changes dialog's message field set (A6-1).
    StashSetMessage(String),
    /// The Stash Changes dialog's Keep index / Include untracked toggle.
    StashToggleKeep,
    StashToggleUntracked,
    /// The Stash Changes dialog's Create Stash submit.
    StashSubmitCreate,
    /// The Unstash dialog open from the list's selected row.
    StashOpenUnstash,
    /// The Unstash dialog's entry select (its radio list).
    StashSelectEntry(usize),
    /// The Unstash dialog's Pop stash / Reinstate index toggles.
    StashTogglePop,
    StashToggleReinstate,
    /// The Unstash dialog's As new branch field set.
    StashSetBranch(String),
    /// The Unstash dialog's submit (Apply Stash / Pop Stash).
    StashSubmitUnstash,
    /// The history pane's row select (slice 3, log_select verb).
    LogSelect(usize),
    /// Run one vcs.log.* row action over the history pane's selected
    /// commit (slice 3, log_run verb); the arg is the LogRowAction name
    /// (cherryPick, revert, …).
    LogRun(String),
    /// Set the history pane's filter fields without the debounce
    /// (log_filter verb).
    LogFilter(String),
    /// Assert the history pane's pending dialog kind (log_expect_dialog).
    LogExpectDialog(u8),
    /// The unavailable-repos banner's root count (0 = absent), from the
    /// commit tool window's last refresh.
    ExpectUnavailableBanner(usize),
    /// The banner's Retry on the commit tool window.
    UnavailableRetry,
    /// The list's selected row change.
    StashSelectRow(usize),
    /// The list's pending confirm select: 0 = the danger confirm's ok,
    /// 1 = its cancel.
    StashSelectConfirm(u8),
    /// The list's Drop Stash / Clear Stashes toolbar asks.
    StashDrop,
    StashClear,
    /// The Stashes overlay rows assert (A6-1).
    ExpectStashRows(usize),
    /// The remote overlay open (A5-5): on the fetch op, the Push dialog
    /// or the Pull dialog.
    RemoteOpen(u8),
    /// The remote overlay's push dialog fields (A5-5).
    RemoteSetRemote(String),
    RemoteSetTarget(String),
    /// The push dialog's Force push / Set upstream toggles (A5-5).
    RemoteToggleForce,
    RemoteToggleUpstream,
    /// The pull dialog's Rebase toggle (A5-5).
    RemoteToggleRebase,
    /// The open dialog's submit / the running op's cancel (A5-5).
    RemoteSubmit,
    RemoteCancel,
    /// The merge overlay open (A5-6): 1 Merge dialog, 2 Rebase
    /// dialog, 3 the stopped-operation banner.
    MergeOpen(u8),
    /// The merge dialog's branch selection (A5-6).
    MergeSelect(String),
    /// The merge dialog's submit (A5-6).
    MergeSubmit,
    /// The banner's control run: continue | skip | abort (A5-6).
    MergeControl(String),
    /// The merge overlay's Esc seam (A5-6).
    MergeCancel,
    /// The interactive-rebase overlay's row action: rebase_row_action
    /// <key> <pick|reword|edit|squash|fixup|fixupReplace|fixupEdit|drop>
    RebaseRowAction(String, String),
    /// The plan's Move Up / Move Down on the selected row:
    /// rebase_move_row <up|down>.
    RebaseMoveRow(i8),
    /// The plan / message / raw view's submit (Start Rebasing / Save
    /// Commit Message / the raw todo's Start).
    RebaseSubmit,
    /// The overlay's Esc seam (Cancel: replies None, the host cancels).
    RebaseCancel,
    /// The plan's Edit as Text swap.
    RebaseEditAsText,
    /// The raw view's back-to-plan swap.
    RebaseBackToPlan,
    /// The overlay state assert: plan | message | raw | running.
    ExpectRebaseView(String),
    /// The pending prompt kind assert: plan | message.
    ExpectRebasePrompt(String),
    /// The Stashes overlay view assert: 1 list, 2 create, 3 unstash.
    ExpectStashView(u8),
    /// The Stashes overlay confirm assert: 0 none, 1 drop, 2 clear,
    /// 3 the conflicted disclosure.
    ExpectStashQuestion(u8),
    /// The Shelf overlay open (b.md #28): on the Shelve dialog (vcs.shelve)
    /// or the list (vcs.showShelf).
    ShelfOpen(bool),
    /// The Shelve dialog's name field set (b.md #28).
    ShelfSetName(String),
    /// The Shelve dialog's file toggle (b.md #28).
    ShelfToggleCreateFile(String),
    /// The Shelve dialog's submit (Shelve Changes).
    ShelfSubmitCreate,
    /// The Unshelve dialog open on the selected row (b.md #28).
    ShelfOpenUnshelve,
    /// The Unshelve dialog's file toggle (b.md #28).
    ShelfToggleUnshelveFile(String),
    /// The Unshelve dialog's remove-applied toggle (b.md #28).
    ShelfToggleRemove,
    /// The Unshelve dialog's submit (Unshelve).
    ShelfSubmitUnshelve,
    /// Unshelve Silently on the selected row (b.md #28).
    ShelfUnshelveSilently(bool),
    /// The list's selected row change (b.md #28).
    ShelfSelectRow(usize),
    /// The list's pending confirm select: 0 ok, 1 cancel (b.md #28).
    ShelfSelectConfirm(u8),
    /// The list's rename open/submit (b.md #28).
    ShelfOpenRename,
    ShelfSubmitRename,
    /// The list's Show Diff / Compare with Local (b.md #28).
    ShelfShowDiff(bool),
    /// The Changelists overlay open (b.md #29).
    ChangelistOpen,
    /// The changelist list's selected row change (b.md #29).
    ChangelistSelectRow(usize),
    /// The New / Edit / Move form open (b.md #29).
    ChangelistOpenForm(u8),
    /// The form's name field set (b.md #29).
    ChangelistSetName(String),
    /// The form's Set active toggle (b.md #29).
    ChangelistToggleActive,
    /// The form's submit (b.md #29).
    ChangelistSubmit,
    /// Set Active / Delete on the selected list (b.md #29).
    ChangelistSetActive,
    ChangelistAskDelete,
    /// Commit Changelist on the selected list (fix-brief D3): the list's
    /// paths become the commit panel's checks and the Commit window opens.
    ChangelistCommit,
    /// The commit panel's Amend checkbox flip (this lane): 1 on, 0 off.
    CommitAmend(bool),
    /// Opens the commit panel's amend-target picker (this lane).
    AmendTargetOpen,
    /// Picks picker row <n> (0 = "Amend Last Commit"); "last" also means 0.
    AmendTargetSelect(u8),
    /// Asserts the amend strip's target label (the chosen summary, or the
    /// action title when no target stands).
    ExpectAmendTarget(String),
    /// Accepts the standing amend-conflict recovery offer, if any.
    AmendKeep,
    /// The list's pending confirm select: 0 ok, 1 cancel (b.md #29).
    ChangelistSelectConfirm(u8),
    /// The Patch overlay open (b.md #30): 1 Create, 2 Apply.
    PatchOpen(u8),
    /// The Create form's file toggle (b.md #30).
    PatchToggleCreateFile(String),
    /// The Create form's reverse toggle (b.md #30).
    PatchToggleReverse,
    /// The Create form's destination (b.md #30): 0 clipboard, 1 file.
    PatchSetDestination(u8),
    /// The Create form's file path set (b.md #30).
    PatchSetFilePath(String),
    /// The Create form's submit (b.md #30).
    PatchSubmitCreate,
    /// vcs.copyRepositoryPath on the commit panel's first checked row.
    VcsCopyRepositoryPath,
    /// vcs.copyRemoteLink on the commit panel's first checked row.
    VcsCopyRemoteLink,
    /// vcs.openOnRemote on the commit panel's first checked row.
    VcsOpenOnRemote,
    /// vcs.copyBranchName on the current branch.
    VcsCopyBranchName,
    /// vcs.log.openInBrowser on history row <n> (0-based).
    VcsLogOpenInBrowser(u32),
    /// The Apply preview's file toggle (b.md #30).
    PatchTogglePreviewFile(String),
    /// The Apply form's submit (b.md #30).
    PatchSubmitApply,
    /// The Shelf overlay rows assert (b.md #28).
    ExpectShelfRows(usize),
    /// The Shelf overlay view assert: 1 list, 2 create, 3 unshelve, 4 rename.
    ExpectShelfView(u8),
    /// The Shelf overlay confirm assert: 0 none, 1 delete pending.
    ExpectShelfQuestion(u8),
    /// The changelists list count assert (b.md #29).
    ExpectChangelistCount(usize),
    /// The Changelists overlay view assert: 1 list, 2 new, 3 edit, 4 move.
    ExpectChangelistView(u8),
    /// The commit panel's staged set count assert (fix-brief D3): how many
    /// change paths are checked after changelist_commit.
    ExpectCommitChecked(usize),
    /// The Patch overlay preview rows assert (b.md #30).
    ExpectPatchPreview(usize),
    /// The Tags overlay open (round-2, vcs.newTag / vcs.mergeTag's
    /// list): on the create dialog (new) or the list (list).
    TagOpen(bool),
    /// The tag create form's name field set.
    TagSetName(String),
    /// The tag create form's optional branch / message fields set.
    TagSetBranch(String),
    TagSetMessage(String),
    /// The tag create form's Force toggle / submit.
    TagToggleForce,
    TagSubmitCreate,
    /// The list's selected row change, the Delete Tag ask and its
    /// pending confirm (0 none, 1 delete, 2 delete-on-remotes).
    TagSelectRow(usize),
    TagDelete,
    TagUndo,
    TagDeleteOnRemotes,
    /// The Tags overlay asserts: rows, view (1 list, 2 create),
    /// question kind.
    ExpectTagRows(usize),
    ExpectTagView(u8),
    ExpectTagQuestion(u8),
    /// The Worktrees overlay open (round-2, vcs.worktrees / vcs.newWorktree):
    /// on the list (list) or the New Worktree form (new).
    WorktreeOpen(bool),
    /// The New Worktree form's name / location / branch / source fields.
    WorktreeSetName(String),
    WorktreeSetLocation(String),
    WorktreeSetBranch(String),
    WorktreeSetSource(String),
    /// The New Worktree form's submit.
    WorktreeSubmitCreate,
    /// The list's selected row change, the Remove ask, its confirm
    /// (accept/cancel) and the Move seam.
    WorktreeSelectRow(usize),
    WorktreeAskRemove,
    WorktreeAcceptQuestion,
    WorktreeCancelQuestion,
    WorktreeMove,
    /// The Worktrees overlay asserts: rows, view (1 list, 2 create),
    /// question kind (0 none, 1 remove, 2 force).
    ExpectWorktreeRows(usize),
    ExpectWorktreeView(u8),
    ExpectWorktreeQuestion(u8),
    /// The Remotes overlay open (round-2, vcs.manageRemotes / vcs.defineRemote):
    /// the list (manage) or straight into the add form (define).
    RemotesOpen(bool),
    /// The remote form open on a row (add when None) + its name / url
    /// fields + submit.
    RemotesOpenForm(Option<usize>),
    RemotesSetName(String),
    RemotesSetUrl(String),
    RemotesSubmitForm,
    /// The list's selected row change, the Remove ask and its confirm.
    RemotesSelectRow(usize),
    RemotesAskRemove,
    RemotesAcceptRemove,
    /// The Remotes overlay asserts: rows, view (1 list, 2 form,
    /// 3 confirm-remove).
    ExpectRemotesRows(usize),
    ExpectRemotesView(u8),
    /// The Clone overlay open (round-2, vcs.clone) and its url /
    /// directory / name fields, submit and cancel.
    CloneOpen,
    CloneSetUrl(String),
    CloneSetParent(String),
    CloneSetDir(String),
    CloneSubmit,
    CloneCancel,
    /// The Clone overlay asserts: view (1 form, 2 running) and the
    /// streamed output line count.
    ExpectCloneView(u8),
    ExpectCloneOutput(usize),
    /// The SVN overlay open (the svn.* slice): the argument names the
    /// dialog to land on, one per SvnView.
    SvnOpen(String),
    /// The SVN overlay's Esc seam.
    SvnCancel,
    /// The SVN overlay view assert: the uitest_view number
    /// (0 updateOptions … 11 branches).
    ExpectSvnView(usize),
    /// The gutter-marks count assert: how many diagnostic marks the pane
    /// paints right now (S4's highlighting-level gate surface).
    ExpectGutterMarks(usize),
    /// The breakpoint-marks count assert: how many line breakpoints the
    /// pane's gutter provider would paint (C5's store→marks surface).
    ExpectBreakpointMarks(usize),
    /// The semantic-token count assert: how many tokens the last completed
    /// provider answer carried (S5's push surface).
    ExpectSemanticTokens(usize),
    /// The merge-state assert: the toolbar's remaining conflict count
    /// (S9's merge summary surface).
    ExpectMergePending(usize),
    /// The signature-popup assert: 1 = open, 0 = closed (C1's surface).
    /// A u8 gate, not the usize min-count shape the gutter/semantic/merge
    /// verbs use — only 0 and 1 are meaningful for a presence assert.
    ExpectSignatureHelp(u8),
    /// The ghost-text assert: 1 = a suggestion shows, 0 = none
    /// (S7's inline completion surface).
    ExpectInlineCompletion(u8),
    /// The change-marker count assert: at least N marked hunks in the
    /// gutter (VCS slice 1's editorHunks surface, gutter.ts).
    ExpectChangeMarks(usize),
    /// The blame-popup assert: 1 = open at the caret, 0 = closed
    /// (VCS slice 1's BlamePopup surface).
    ExpectBlamePopup(u8),
    /// The line-diff popup assert: 1 = the hunk popup shows, 0 = closed
    /// (VCS slice 1's HunkPopup surface).
    ExpectLineDiffPopup(u8),
    PressModifier(String),
    ReleaseModifier(String),
    PresetSwitch(String),
    DispatchSuspend,
    DispatchResume,
    ExpectDispatchInert(String),
    ExpectContext(String, ContextExpectation),
    DumpPng(String),
    /// The negative passthrough probe: the key must land UNHANDLED (no
    /// binding fires, no surface consumes it) without aborting the run —
    /// TS's unclaimed document keydown, which reaches the page and dies.
    ExpectKeyUnhandled(String),
    /// The palette route: execute a registered action by id (the same
    /// `registry.execute(id, ctx)` the keymap's resolved bindings and any
    /// palette surface take). For palette-only actions with no binding
    /// (vcs.accept*, vcs.nextConflict): there is no honest keystroke for
    /// them, and toolbar buttons need real focus, which key synthesis
    /// cannot give (the 23-merge probe: tab stays in the editor).
    RunAction(String),
    /// The settings page switch: drive the live overlay's `select_page`,
    /// the exact path a page-list click takes. Not a keystroke: the kit
    /// input binds tab/shift-tab to IndentInline/OutdentInline in its own
    /// context (input/base/state.rs:225, kit issue #4069), so keyboard
    /// traversal from a focused row input is impossible and the runner
    /// has no mouse verb. Same honesty class as RunAction.
    SettingsPage(String),
    /// The Keymap page's search field: drive the live page's `set_query`, the
    /// exact state a typed query lands in (the InputState is the same
    /// entity the field renders). Same honesty class as RunAction.
    KeymapSearch(String),
    /// The Keymap page's row actions, the exact entity methods the row
    /// menus call: add/remove/reset a binding, restore the keymap's
    /// defaults, or duplicate the keymap under a copy name.
    KeymapSelectAction(String),
    KeymapAddBinding(String, String),
    KeymapRemoveBinding(String, String),
    KeymapResetAction(String),
    KeymapRestoreDefaults,
    KeymapDuplicate,
    /// The settings page scroll: drive the live overlay's `page_scroll`
    /// through the kit's public `scroll_to_top_of_item`, the same
    /// mechanism the app's own scroll-into-view uses. A wheel event needs
    /// the platform pointer state a headless uitest run never has (the
    /// fast layers carry no real mouse history, so `should_handle_scroll`
    /// starves); this route needs none. Same honesty class as RunAction.
    Scroll(u32),
    /// Starts the project's default debug configuration (C6's launch
    /// surface, the `run.debug` action's route through the Debug pane).
    /// The session's life is asserted with `expect_debug_session`.
    DebugStart,
    /// Stops the live debug session (C6, the `debug.stop` action's route).
    DebugStop,
    /// The live-session presence assert (C6): 0 = no session, 1 = a live
    /// session, 2 = a live PAUSED session (the Stopped event folded).
    ExpectDebugSession(u8),
    /// The debug console line-count assert (C6): how many lines the Debug
    /// pane's console carries right now. Output events feed it, so a
    /// started session shows adapter/system lines.
    ExpectDebugConsoleLines(usize),
    /// The REPL evaluate verb (C7): types the expression into the Debug
    /// pane's input and submits, the DebugConsole.tsx:341 enter path —
    /// echo plus evaluate fold into the console lines.
    DebugEvaluate(String),
    /// The variables section assert (C7): the row count the Debug pane
    /// shows right now (the paused session's scope rows).
    ExpectDebugVariables(usize),
    /// Shows the Agents tool window (B2): the stripe's activate path,
    /// what agents.showToolWindow runs.
    AgentsOpenWindow,
    /// The Agents list assert (B2): the task row count the pane's store
    /// carries right now.
    ExpectAgentTasks(usize),
    /// Shows the Pull Requests tool window (B9): the github.pullRequests
    /// activate path.
    GithubOpenWindow,
    /// The connection gate assert (B9): which arm the gate renders —
    /// missing-binary, unauthenticated, not-github, error or ready.
    ExpectGhGate(String),
    /// The PR list assert (B9): the row count the pane's filter shows.
    ExpectGhRows(usize),
    /// The Database tool window verbs (B7): db.showToolWindow opens the
    /// left slot's window; the schema tree's visible rows are the asserts
    /// (exact-label match, the pane's `visible_rows()` order).
    DatabaseOpenWindow,
    ExpectDbTree(usize),
    ExpandDbTree(String),
    /// Opens an agent session tab (the `agent-session` kind, the
    /// `agents.openTaskInEditor` route): the canned task id is the tab's
    /// data, the synthetic path `agents://session/<task>` its key.
    OpenAgentTask(String),
    /// Opens a PR timeline tab (the `github.timeline` kind, the
    /// `github.pullRequest.showTimeline` route): the canned PR number is
    /// the tab's data, `github://timeline/<number>` its key.
    OpenTimeline(u32),
    /// The session tab's conversation-row assert: how many rows the open
    /// session stream paints right now.
    ExpectConversationRows(usize),
    /// The timeline tab's row assert: how many items the open timeline
    /// editor paints right now.
    ExpectTimelineRows(usize),
    /// Opens a PR's canned file diff (the `github.review` diff-viewer
    /// surface, local.ts openPullRequestFileDiff): the review hook seeds
    /// canned texts, no host hop.
    OpenPrDiff(u32),
    /// The review rail assert: the review hook renders with the diff (1)
    /// or not (0).
    ExpectReviewToolbar(bool),
    /// Feeds raw bytes into the live terminal pane's grid (the pane's own
    /// grid.feed, the PTY output path without a PTY) — the terminal link
    /// verbs' seeding step.
    TerminalFeedRaw(String),
    /// Asserts the terminal cell at (row, col) holds a link whose URI
    /// contains `substr` (OSC 8 target or regex URL).
    ExpectTerminalCellLink(u32, u32, String),
    /// Synthesizes a plain left click on the terminal cell at (row, col)
    /// and asserts the pane emitted OpenUrl (intercepted at the event, the
    /// OS browser never launches in a uitest run).
    TerminalClickLink(u32, u32, String),
    /// Opens the Run/Debug Configurations editor (the run.editConfigs
    /// action's route through the shell's drain).
    EditDialogOpen,
    /// Closes the editor the way Cancel does (no save).
    EditDialogCancel,
    /// Selects the sidebar row whose label matches (config, group or
    /// folder name).
    EditDialogSelect(String),
    /// Adds a configuration of the kind (the Add popup's row click).
    EditDialogAdd(String),
    /// Sets a form field of the selected config (name, folder, or a param
    /// key), then re-derives the command line.
    EditDialogSet(String, String),
    /// Saves through OK (the host save + close path).
    EditDialogSave,
    /// The visible sidebar row count assert.
    ExpectEditDialogRows(usize),
    /// The selected config's error count assert.
    ExpectEditDialogErrors(usize),
    /// Opens the templates sidebar (the footer link).
    EditDialogTemplates,
    /// Clicks an import link by source name (vscode/jetbrains).
    EditDialogImport(String),
    /// The footer's Run/Debug on the selected config (save then launch).
    EditDialogLaunch {
        debug: bool,
    },
    /// Opens the env editor (the config form's env button).
    EditDialogEnvOpen,
    /// Sets env row `index`'s key/value, or adds a row when out of range.
    EditDialogEnvSet(usize, String, String),
    /// Applies the env editor (its OK).
    EditDialogEnvOk,
    /// Adds a before-launch task of the kind (the add popup's row).
    EditDialogBeforeAdd(String),
    /// Removes before-launch task `index`.
    EditDialogBeforeRemove(usize),
    /// The selected config's before-launch task count assert.
    ExpectEditDialogBefore(usize),
    /// The env row count assert.
    ExpectEditDialogEnvRows(usize),
    /// The stored-template count assert (templates marked Modified).
    ExpectEditDialogTemplates(usize),
}

impl Action {
    /// The action's own word, for error messages.
    pub fn name(&self) -> &'static str {
        match self {
            Action::OpenFile(_) => "open_file",
            Action::ClickTree(_) => "click_tree",
            Action::ClickVcs(_) => "click_vcs",
            Action::ExpandTree(_) => "expand_tree",
            Action::EditorType(_) => "editor_type",
            Action::Key(_) => "key",
            Action::SeOpen => "se_open",
            Action::Theme(_) => "theme",
            Action::WaitMs(_) => "wait",
            Action::ExpectStatusBar(_) => "expect_status_bar",
            Action::ExpectStatusBarNot(_) => "expect_status_bar_not",
            Action::ExpectOverlay(_) => "expect_overlay",
            Action::ExpectOverlayNot(_) => "expect_overlay_not",
            Action::ExpectBranchRows(_) => "expect_branch_rows",
            Action::ClickBranchRow(_) => "click_branch_row",
            Action::ExpectBranchGuard(_) => "expect_branch_guard",
            Action::BranchRowAction(_, _) => "branch_row_action",
            Action::BranchFormSet(_) => "branch_form_set",
            Action::BranchFormCheckout => "branch_form_checkout",
            Action::BranchFormSubmit => "branch_form_submit",
            Action::BranchUndo => "branch_undo",
            Action::BranchUndoDismiss => "branch_undo_dismiss",
            Action::ExpectBranchUndo(_) => "expect_branch_undo",
            Action::ExpectBranchForm(_) => "expect_branch_form",
            Action::StashOpen(_) => "stash_open",
            Action::ShelfOpen(_) => "shelf_open",
            Action::ShelfSetName(_) => "shelf_set_name",
            Action::ShelfToggleCreateFile(_) => "shelf_toggle_create_file",
            Action::ShelfSubmitCreate => "shelf_submit_create",
            Action::ShelfOpenUnshelve => "shelf_open_unshelve",
            Action::ShelfToggleUnshelveFile(_) => "shelf_toggle_unshelve_file",
            Action::ShelfToggleRemove => "shelf_toggle_remove",
            Action::ShelfSubmitUnshelve => "shelf_submit_unshelve",
            Action::ShelfUnshelveSilently(_) => "shelf_unshelve_silently",
            Action::ShelfSelectRow(_) => "shelf_select_row",
            Action::ShelfSelectConfirm(_) => "shelf_select_confirm",
            Action::ShelfOpenRename => "shelf_open_rename",
            Action::ShelfSubmitRename => "shelf_submit_rename",
            Action::ShelfShowDiff(_) => "shelf_show_diff",
            Action::ChangelistOpen => "changelist_open",
            Action::ChangelistSelectRow(_) => "changelist_select_row",
            Action::ChangelistOpenForm(_) => "changelist_open_form",
            Action::ChangelistSetName(_) => "changelist_set_name",
            Action::ChangelistToggleActive => "changelist_toggle_active",
            Action::ChangelistSubmit => "changelist_submit",
            Action::ChangelistSetActive => "changelist_set_active",
            Action::ChangelistAskDelete => "changelist_ask_delete",
            Action::ChangelistCommit => "changelist_commit",
            Action::CommitAmend(on) => {
                if *on {
                    "commit_amend_on"
                } else {
                    "commit_amend_off"
                }
            }
            Action::AmendTargetOpen => "amend_target_open",
            Action::AmendTargetSelect(n) => {
                if *n == 0 {
                    "amend_target_select_last"
                } else {
                    "amend_target_select_n"
                }
            }
            Action::ExpectAmendTarget(_) => "expect_amend_target",
            Action::AmendKeep => "amend_keep",
            Action::ChangelistSelectConfirm(_) => "changelist_select_confirm",
            Action::PatchOpen(_) => "patch_open",
            Action::VcsCopyRepositoryPath => "vcs_copy_repository_path",
            Action::VcsCopyRemoteLink => "vcs_copy_remote_link",
            Action::VcsOpenOnRemote => "vcs_open_on_remote",
            Action::VcsCopyBranchName => "vcs_copy_branch_name",
            Action::VcsLogOpenInBrowser(_) => "vcs_log_open_in_browser",
            Action::PatchToggleCreateFile(_) => "patch_toggle_create_file",
            Action::PatchToggleReverse => "patch_toggle_reverse",
            Action::PatchSetDestination(_) => "patch_set_destination",
            Action::PatchSetFilePath(_) => "patch_set_file_path",
            Action::PatchSubmitCreate => "patch_submit_create",
            Action::PatchTogglePreviewFile(_) => "patch_toggle_preview_file",
            Action::PatchSubmitApply => "patch_submit_apply",
            Action::ExpectShelfRows(_) => "expect_shelf_rows",
            Action::ExpectShelfView(_) => "expect_shelf_view",
            Action::ExpectShelfQuestion(_) => "expect_shelf_question",
            Action::ExpectChangelistCount(_) => "expect_changelist_count",
            Action::ExpectChangelistView(_) => "expect_changelist_view",
            Action::ExpectCommitChecked(_) => "expect_commit_checked",
            Action::ExpectPatchPreview(_) => "expect_patch_preview",
            Action::SvnOpen(_) => "svn_open",
            Action::SvnCancel => "svn_cancel",
            Action::ExpectSvnView(_) => "expect_svn_view",
            Action::RemoteOpen(_) => "remote_open",
            Action::RemoteSetRemote(_) => "remote_set_remote",
            Action::RemoteSetTarget(_) => "remote_set_target",
            Action::RemoteToggleForce => "remote_toggle_force",
            Action::RemoteToggleUpstream => "remote_toggle_upstream",
            Action::RemoteToggleRebase => "remote_toggle_rebase",
            Action::RemoteSubmit => "remote_submit",
            Action::RemoteCancel => "remote_cancel",
            Action::MergeOpen(_) => "merge_open",
            Action::MergeSelect(_) => "merge_select",
            Action::MergeSubmit => "merge_submit",
            Action::MergeControl(_) => "merge_control",
            Action::MergeCancel => "merge_cancel",
            Action::RebaseRowAction(..) => "rebase_row_action",
            Action::RebaseMoveRow(_) => "rebase_move_row",
            Action::RebaseSubmit => "rebase_submit",
            Action::RebaseCancel => "rebase_cancel",
            Action::RebaseEditAsText => "rebase_edit_as_text",
            Action::RebaseBackToPlan => "rebase_back_to_plan",
            Action::ExpectRebaseView(_) => "expect_rebase_view",
            Action::ExpectRebasePrompt(_) => "expect_rebase_prompt",
            Action::StashSetMessage(_) => "stash_set_message",
            Action::StashToggleKeep => "stash_toggle_keep",
            Action::StashToggleUntracked => "stash_toggle_untracked",
            Action::StashSubmitCreate => "stash_submit_create",
            Action::StashOpenUnstash => "stash_open_unstash",
            Action::StashSelectEntry(_) => "stash_select_entry",
            Action::StashTogglePop => "stash_toggle_pop",
            Action::StashToggleReinstate => "stash_toggle_reinstate",
            Action::StashSetBranch(_) => "stash_set_branch",
            Action::StashSubmitUnstash => "stash_submit_unstash",
            Action::LogSelect(_) => "log_select",
            Action::ExpectUnavailableBanner(_) => "expect_unavailable_banner",
            Action::UnavailableRetry => "unavailable_retry",
            Action::LogRun(_) => "log_run",
            Action::LogFilter(_) => "log_filter",
            Action::LogExpectDialog(_) => "log_expect_dialog",
            Action::StashSelectRow(_) => "stash_select_row",
            Action::StashSelectConfirm(_) => "stash_select_confirm",
            Action::StashDrop => "stash_drop",
            Action::StashClear => "stash_clear",
            Action::ExpectStashRows(_) => "expect_stash_rows",
            Action::ExpectStashView(_) => "expect_stash_view",
            Action::ExpectStashQuestion(_) => "expect_stash_question",
            Action::TagOpen(_) => "tag_open",
            Action::TagSetName(_) => "tag_set_name",
            Action::TagSetBranch(_) => "tag_set_branch",
            Action::TagSetMessage(_) => "tag_set_message",
            Action::TagToggleForce => "tag_toggle_force",
            Action::TagSubmitCreate => "tag_submit_create",
            Action::TagSelectRow(_) => "tag_select_row",
            Action::TagDelete => "tag_delete",
            Action::TagUndo => "tag_undo",
            Action::TagDeleteOnRemotes => "tag_delete_on_remotes",
            Action::ExpectTagRows(_) => "expect_tag_rows",
            Action::ExpectTagView(_) => "expect_tag_view",
            Action::ExpectTagQuestion(_) => "expect_tag_question",
            Action::WorktreeOpen(_) => "worktree_open",
            Action::WorktreeSetName(_) => "worktree_set_name",
            Action::WorktreeSetLocation(_) => "worktree_set_location",
            Action::WorktreeSetBranch(_) => "worktree_set_branch",
            Action::WorktreeSetSource(_) => "worktree_set_source",
            Action::WorktreeSubmitCreate => "worktree_submit_create",
            Action::WorktreeSelectRow(_) => "worktree_select_row",
            Action::WorktreeAskRemove => "worktree_ask_remove",
            Action::WorktreeAcceptQuestion => "worktree_accept_question",
            Action::WorktreeCancelQuestion => "worktree_cancel_question",
            Action::WorktreeMove => "worktree_move",
            Action::ExpectWorktreeRows(_) => "expect_worktree_rows",
            Action::ExpectWorktreeView(_) => "expect_worktree_view",
            Action::ExpectWorktreeQuestion(_) => "expect_worktree_question",
            Action::RemotesOpen(_) => "remotes_open",
            Action::RemotesOpenForm(_) => "remotes_open_form",
            Action::RemotesSetName(_) => "remotes_set_name",
            Action::RemotesSetUrl(_) => "remotes_set_url",
            Action::RemotesSubmitForm => "remotes_submit_form",
            Action::RemotesSelectRow(_) => "remotes_select_row",
            Action::RemotesAskRemove => "remotes_ask_remove",
            Action::RemotesAcceptRemove => "remotes_accept_remove",
            Action::ExpectRemotesRows(_) => "expect_remotes_rows",
            Action::ExpectRemotesView(_) => "expect_remotes_view",
            Action::CloneOpen => "clone_open",
            Action::CloneSetUrl(_) => "clone_set_url",
            Action::CloneSetParent(_) => "clone_set_parent",
            Action::CloneSetDir(_) => "clone_set_dir",
            Action::CloneSubmit => "clone_submit",
            Action::CloneCancel => "clone_cancel",
            Action::ExpectCloneView(_) => "expect_clone_view",
            Action::ExpectCloneOutput(_) => "expect_clone_output",
            Action::ExpectGutterMarks(_) => "expect_gutter_marks",
            Action::ExpectBreakpointMarks(_) => "expect_breakpoint_marks",
            Action::ExpectSemanticTokens(_) => "expect_semantic_tokens",
            Action::ExpectMergePending(_) => "expect_merge_pending",
            Action::ExpectSignatureHelp(_) => "expect_signature_help",
            Action::ExpectInlineCompletion(_) => "expect_inline_completion",
            Action::ExpectChangeMarks(_) => "expect_change_marks",
            Action::ExpectBlamePopup(_) => "expect_blame_popup",
            Action::ExpectLineDiffPopup(_) => "expect_line_diff_popup",
            Action::PressModifier(_) => "press_modifier",
            Action::ReleaseModifier(_) => "release_modifier",
            Action::PresetSwitch(_) => "preset_switch",
            Action::DispatchSuspend => "dispatch_suspend",
            Action::DispatchResume => "dispatch_resume",
            Action::ExpectDispatchInert(_) => "expect_dispatch_inert",
            Action::ExpectContext(_, _) => "expect_context",
            Action::DumpPng(_) => "dump_png",
            Action::ExpectKeyUnhandled(_) => "expect_key_unhandled",
            Action::RunAction(_) => "action",
            Action::SettingsPage(_) => "settings_page",
            Action::KeymapSearch(_) => "keymap_search",
            Action::KeymapSelectAction(_) => "keymap_select_action",
            Action::KeymapAddBinding(_, _) => "keymap_add_binding",
            Action::KeymapRemoveBinding(_, _) => "keymap_remove_binding",
            Action::KeymapResetAction(_) => "keymap_reset_action",
            Action::KeymapRestoreDefaults => "keymap_restore_defaults",
            Action::KeymapDuplicate => "keymap_duplicate",
            Action::Scroll(_) => "scroll",
            Action::DebugStart => "debug_start",
            Action::DebugStop => "debug_stop",
            Action::ExpectDebugSession(_) => "expect_debug_session",
            Action::ExpectDebugConsoleLines(_) => "expect_debug_console_lines",
            Action::DebugEvaluate(_) => "debug_evaluate",
            Action::ExpectDebugVariables(_) => "expect_debug_variables",
            Action::AgentsOpenWindow => "agents_open_window",
            Action::ExpectAgentTasks(_) => "expect_agent_tasks",
            Action::GithubOpenWindow => "github_open_window",
            Action::ExpectGhGate(_) => "expect_gh_gate",
            Action::ExpectGhRows(_) => "expect_gh_rows",
            Action::DatabaseOpenWindow => "database_open_window",
            Action::ExpectDbTree(_) => "expect_db_tree",
            Action::ExpandDbTree(_) => "expand_db_tree",
            Action::OpenAgentTask(_) => "open_agent_task",
            Action::OpenTimeline(_) => "open_timeline",
            Action::ExpectConversationRows(_) => "expect_conversation_rows",
            Action::ExpectTimelineRows(_) => "expect_timeline_rows",
            Action::OpenPrDiff(_) => "open_pr_diff",
            Action::ExpectReviewToolbar(_) => "expect_review_toolbar",
            Action::TerminalFeedRaw(_) => "terminal_feed_raw",
            Action::ExpectTerminalCellLink(_, _, _) => "expect_terminal_cell_link",
            Action::TerminalClickLink(_, _, _) => "terminal_click_link",
            Action::EditDialogOpen => "edit_dialog_open",
            Action::EditDialogCancel => "edit_dialog_cancel",
            Action::EditDialogSelect(_) => "edit_dialog_select",
            Action::EditDialogAdd(_) => "edit_dialog_add",
            Action::EditDialogSet(_, _) => "edit_dialog_set",
            Action::EditDialogSave => "edit_dialog_save",
            Action::ExpectEditDialogRows(_) => "expect_edit_dialog_rows",
            Action::ExpectEditDialogErrors(_) => "expect_edit_dialog_errors",
            Action::EditDialogTemplates => "edit_dialog_templates",
            Action::EditDialogImport(_) => "edit_dialog_import",
            Action::EditDialogLaunch { debug } => {
                if *debug {
                    "edit_dialog_debug"
                } else {
                    "edit_dialog_run"
                }
            }
            Action::EditDialogEnvOpen => "edit_dialog_env_open",
            Action::EditDialogEnvSet(..) => "edit_dialog_env_set",
            Action::EditDialogEnvOk => "edit_dialog_env_ok",
            Action::EditDialogBeforeAdd(_) => "edit_dialog_before_add",
            Action::EditDialogBeforeRemove(_) => "edit_dialog_before_remove",
            Action::ExpectEditDialogBefore(_) => "expect_edit_dialog_before",
            Action::ExpectEditDialogEnvRows(_) => "expect_edit_dialog_env_rows",
            Action::ExpectEditDialogTemplates(_) => "expect_edit_dialog_templates",
        }
    }
}

/// Parses a script. Unknown actions, missing arguments, and arguments on
/// argument-less verbs are errors with line numbers; the runner aborts on
/// the first one rather than running a half-parsed script.
pub fn parse(script: &str) -> Result<Vec<Action>, String> {
    let mut out = Vec::new();
    for (idx, raw) in script.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (verb, rest) = match line.split_once(' ') {
            Some((verb, rest)) => (verb, rest.trim()),
            None => (line, ""),
        };
        let action = match verb {
            "open_file" => Action::OpenFile(arg(verb, rest, idx)?),
            "click_tree" => Action::ClickTree(arg(verb, rest, idx)?),
            "click_vcs" => Action::ClickVcs(arg(verb, rest, idx)?),
            "expand_tree" => Action::ExpandTree(arg(verb, rest, idx)?),
            // The typed text is the rest of the line as written, inner
            // spacing included; the parser trims only the seam after the verb.
            "editor_type" => Action::EditorType(rest.to_string()),
            "key" => {
                let key = arg(verb, rest, idx)?;
                if !known_key(&key) {
                    return Err(format!("line {}: unknown key '{}'", idx + 1, key));
                }
                Action::Key(key)
            }
            "se_open" => {
                no_arg(verb, rest, idx)?;
                Action::SeOpen
            }
            "settings_page" => {
                let title = arg(verb, rest, idx)?;
                if !known_settings_page(&title) {
                    return Err(format!(
                        "line {}: settings_page needs a page title ({}), got '{}'",
                        idx + 1,
                        settings_page_titles().join("|"),
                        title
                    ));
                }
                Action::SettingsPage(title)
            }
            "keymap_search" => {
                let text = arg(verb, rest, idx)?;
                Action::KeymapSearch(text)
            }
            "keymap_select_action" => {
                let id = arg(verb, rest, idx)?;
                Action::KeymapSelectAction(id)
            }
            "keymap_add_binding" => {
                // `<id> <binding>`: one-word id, the binding is the rest
                // (bindings contain no spaces unless a chord, which scripts
                // write with the `+`-free comma form or one chord stroke).
                let rest = arg(verb, rest, idx)?;
                match rest.split_once(' ') {
                    Some((id, binding)) => Action::KeymapAddBinding(id.to_string(), binding.to_string()),
                    None => return Err(format!("line {}: keymap_add_binding needs <id> <binding>", idx + 1)),
                }
            }
            "keymap_remove_binding" => {
                let rest = arg(verb, rest, idx)?;
                match rest.split_once(' ') {
                    Some((id, binding)) => Action::KeymapRemoveBinding(id.to_string(), binding.to_string()),
                    None => return Err(format!("line {}: keymap_remove_binding needs <id> <binding>", idx + 1)),
                }
            }
            "keymap_reset_action" => {
                let id = arg(verb, rest, idx)?;
                Action::KeymapResetAction(id)
            }
            "keymap_restore_defaults" => {
                no_arg(verb, rest, idx)?;
                Action::KeymapRestoreDefaults
            }
            "keymap_duplicate" => {
                no_arg(verb, rest, idx)?;
                Action::KeymapDuplicate
            }
            "scroll" => {
                let row = arg(verb, rest, idx)?;
                match row.parse::<u32>() {
                    Ok(row) => Action::Scroll(row),
                    _ => return Err(format!("line {}: scroll needs a 0-based row number, got '{}'", idx + 1, row)),
                }
            }
            "theme" => {
                let mode = arg(verb, rest, idx)?;
                if !matches!(mode.as_str(), "light" | "dark" | "dark-hc" | "system") {
                    return Err(format!("line {}: theme needs light|dark|dark-hc|system, got '{}'", idx + 1, mode));
                }
                Action::Theme(mode)
            }
            "wait" => {
                let ms = arg(verb, rest, idx)?;
                match ms.parse::<u64>() {
                    Ok(ms) => Action::WaitMs(ms),
                    Err(_) => return Err(format!("line {}: wait needs milliseconds, got '{}'", idx + 1, ms)),
                }
            }
            "expect_status_bar" => Action::ExpectStatusBar(arg(verb, rest, idx)?),
            "expect_status_bar_not" => Action::ExpectStatusBarNot(arg(verb, rest, idx)?),
            "expect_gutter_marks" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectGutterMarks(n),
                    Err(_) => return Err(format!("line {}: expect_gutter_marks needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_breakpoint_marks" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectBreakpointMarks(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_breakpoint_marks needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_semantic_tokens" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectSemanticTokens(n),
                    Err(_) => {
                        return Err(format!(
                            "line {}: expect_semantic_tokens needs a minimum count, got '{}'",
                            idx + 1,
                            n
                        ));
                    }
                }
            }
            "expect_merge_pending" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectMergePending(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_merge_pending needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_signature_help" => {
                // Presence, not count: 0 = closed, 1 = open. Anything else
                // is a parse error (the n <= 1 gate keeps the u8 honest).
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectSignatureHelp(n),
                    _ => {
                        return Err(format!("line {}: expect_signature_help needs 0 or 1, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_inline_completion" => {
                // Same presence class as expect_signature_help: 0 = none,
                // 1 = a ghost shows.
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectInlineCompletion(n),
                    _ => {
                        return Err(format!("line {}: expect_inline_completion needs 0 or 1, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_change_marks" => {
                // Min-count like expect_semantic_tokens: the marked hunks
                // arrive after the vcs_line_hunks round-trip, and a test
                // cares that the gutter painted at least its hunk count.
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectChangeMarks(n),
                    Err(_) => {
                        return Err(format!(
                            "line {}: expect_change_marks needs a minimum count, got '{}'",
                            idx + 1,
                            n
                        ));
                    }
                }
            }
            "expect_blame_popup" => {
                // Presence class: 0 = closed, 1 = open.
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectBlamePopup(n),
                    _ => {
                        return Err(format!("line {}: expect_blame_popup needs 0 or 1, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_line_diff_popup" => {
                // Presence class: 0 = closed, 1 = open.
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectLineDiffPopup(n),
                    _ => {
                        return Err(format!("line {}: expect_line_diff_popup needs 0 or 1, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_overlay" => {
                let name = arg(verb, rest, idx)?;
                if !known_overlay(&name) {
                    return Err(format!(
                        "line {}: expect_overlay needs gotoLine|definitionChooser|highlightingLevelMenu|settings|searchEverywhere|runAnything|projectTrustDialog|scratchChooser|diff|quickDocumentation|completion|codeActions|breakpointDialog|attachPopup|branchesPopup|revisionChooser|localHistoryPrompt|aboutDialog|multiPushDialog|pathFilterDialog|dateRangeDialog, got '{}'",
                        idx + 1,
                        name
                    ));
                }
                Action::ExpectOverlay(name)
            }
            "expect_overlay_not" => {
                let name = arg(verb, rest, idx)?;
                if !known_overlay(&name) {
                    return Err(format!(
                        "line {}: expect_overlay_not needs gotoLine|definitionChooser|highlightingLevelMenu|settings|searchEverywhere|runAnything|projectTrustDialog|scratchChooser|diff|quickDocumentation|completion|codeActions|breakpointDialog|attachPopup|branchesPopup|revisionChooser|localHistoryPrompt|aboutDialog|multiPushDialog|pathFilterDialog|dateRangeDialog, got '{}'",
                        idx + 1,
                        name
                    ));
                }
                Action::ExpectOverlayNot(name)
            }
            "expect_branch_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectBranchRows(n),
                    Err(_) => return Err(format!("line {}: expect_branch_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "click_branch_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ClickBranchRow(n),
                    Err(_) => return Err(format!("line {}: click_branch_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "expect_branch_guard" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectBranchGuard(n),
                    _ => return Err(format!("line {}: expect_branch_guard needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "branch_row_action" => {
                let rest = rest.trim();
                let mut parts = rest.splitn(2, char::is_whitespace);
                let n = parts.next().unwrap_or("");
                let action = parts.next().unwrap_or("").trim().to_string();
                match n.parse::<usize>() {
                    Ok(n) if ["rename", "newFrom", "copy", "new", "delete"].contains(&action.as_str()) => {
                        Action::BranchRowAction(n, action)
                    }
                    _ => {
                        return Err(format!(
                            "line {}: branch_row_action needs a row index and new|rename|newFrom|copy|delete, got '{}'",
                            idx + 1,
                            rest
                        ));
                    }
                }
            }
            "branch_form_set" => {
                let value = arg(verb, rest, idx)?;
                Action::BranchFormSet(value.to_string())
            }
            "branch_form_checkout" => Action::BranchFormCheckout,
            "branch_form_submit" => Action::BranchFormSubmit,
            "branch_undo" => Action::BranchUndo,
            "branch_undo_dismiss" => Action::BranchUndoDismiss,
            "expect_branch_undo" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 2 => Action::ExpectBranchUndo(n),
                    _ => return Err(format!("line {}: expect_branch_undo needs 0|1|2, got '{}'", idx + 1, n)),
                }
            }
            "expect_branch_form" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 2 => Action::ExpectBranchForm(n),
                    _ => return Err(format!("line {}: expect_branch_form needs 0|1|2, got '{}'", idx + 1, n)),
                }
            }
            "press_modifier" => {
                let name = arg(verb, rest, idx)?;
                if !known_modifier(&name) {
                    return Err(format!("line {}: press_modifier needs shift|ctrl|alt|cmd, got '{}'", idx + 1, name));
                }
                Action::PressModifier(name)
            }
            "stash_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "create" => Action::StashOpen(true),
                    "list" => Action::StashOpen(false),
                    _ => return Err(format!("line {}: stash_open needs create|list, got '{}'", idx + 1, which)),
                }
            }
            "remote_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "fetch" => Action::RemoteOpen(1),
                    "push" => Action::RemoteOpen(2),
                    "pull" => Action::RemoteOpen(3),
                    _ => return Err(format!("line {}: remote_open needs fetch|push|pull, got '{}'", idx + 1, which)),
                }
            }
            "remote_set_remote" => Action::RemoteSetRemote(arg(verb, rest, idx)?.to_string()),
            "remote_set_target" => Action::RemoteSetTarget(arg(verb, rest, idx)?.to_string()),
            "remote_toggle_force" => Action::RemoteToggleForce,
            "remote_toggle_upstream" => Action::RemoteToggleUpstream,
            "remote_toggle_rebase" => Action::RemoteToggleRebase,
            "remote_submit" => Action::RemoteSubmit,
            "remote_cancel" => Action::RemoteCancel,
            "merge_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "merge" => Action::MergeOpen(1),
                    "rebase" => Action::MergeOpen(2),
                    "banner" => Action::MergeOpen(3),
                    _ => {
                        return Err(format!("line {}: merge_open needs merge|rebase|banner, got '{}'", idx + 1, which));
                    }
                }
            }
            "merge_select" => Action::MergeSelect(arg(verb, rest, idx)?.to_string()),
            "merge_submit" => Action::MergeSubmit,
            "merge_control" => Action::MergeControl(arg(verb, rest, idx)?.to_string()),
            "merge_cancel" => Action::MergeCancel,
            "rebase_row_action" => {
                let rest = rest.trim();
                let (key, action) = rest
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| format!("line {}: rebase_row_action needs <key> <action>", idx + 1))?;
                let action = action.trim().to_string();
                if !matches!(
                    action.as_str(),
                    "pick" | "reword" | "edit" | "squash" | "fixup" | "fixupReplace" | "fixupEdit" | "drop"
                ) {
                    return Err(format!("line {}: rebase_row_action needs a valid action, got '{action}'", idx + 1));
                }
                Action::RebaseRowAction(key.trim().to_string(), action)
            }
            "rebase_move_row" => match arg(verb, rest, idx)?.as_str() {
                "up" => Action::RebaseMoveRow(-1),
                "down" => Action::RebaseMoveRow(1),
                other => {
                    return Err(format!("line {}: rebase_move_row needs up|down, got '{other}'", idx + 1));
                }
            },
            "rebase_submit" => Action::RebaseSubmit,
            "rebase_cancel" => Action::RebaseCancel,
            "rebase_edit_as_text" => Action::RebaseEditAsText,
            "rebase_back_to_plan" => Action::RebaseBackToPlan,
            "expect_rebase_view" => {
                let view = arg(verb, rest, idx)?.to_string();
                if !matches!(view.as_str(), "plan" | "message" | "raw" | "running") {
                    return Err(format!(
                        "line {}: expect_rebase_view needs plan|message|raw|running, got '{view}'",
                        idx + 1
                    ));
                }
                Action::ExpectRebaseView(view)
            }
            "expect_rebase_prompt" => {
                let kind = arg(verb, rest, idx)?.to_string();
                if !matches!(kind.as_str(), "plan" | "message") {
                    return Err(format!("line {}: expect_rebase_prompt needs plan|message, got '{kind}'", idx + 1));
                }
                Action::ExpectRebasePrompt(kind)
            }
            "stash_set_message" => Action::StashSetMessage(arg(verb, rest, idx)?.to_string()),
            "log_select" => Action::LogSelect(
                arg(verb, rest, idx)?
                    .parse()
                    .map_err(|_| format!("line {}: log_select needs a row index, got '{}'", idx + 1, rest))?,
            ),
            "log_run" => Action::LogRun(arg(verb, rest, idx)?.to_string()),
            "log_filter" => Action::LogFilter(arg(verb, rest, idx)?.to_string()),
            "log_expect_dialog" => Action::LogExpectDialog(
                arg(verb, rest, idx)?
                    .parse()
                    .map_err(|_| format!("line {}: log_expect_dialog needs a kind 0-5, got '{}'", idx + 1, rest))?,
            ),
            "expect_unavailable_banner" => {
                Action::ExpectUnavailableBanner(arg(verb, rest, idx)?.parse().map_err(|_| {
                    format!("line {}: expect_unavailable_banner needs a count, got '{}'", idx + 1, rest)
                })?)
            }
            "unavailable_retry" => Action::UnavailableRetry,
            "stash_toggle_keep" => Action::StashToggleKeep,
            "stash_toggle_untracked" => Action::StashToggleUntracked,
            "stash_submit_create" => Action::StashSubmitCreate,
            "stash_open_unstash" => Action::StashOpenUnstash,
            "stash_select_entry" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::StashSelectEntry(n),
                    _ => return Err(format!("line {}: stash_select_entry needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "stash_toggle_pop" => Action::StashTogglePop,
            "stash_toggle_reinstate" => Action::StashToggleReinstate,
            "stash_set_branch" => Action::StashSetBranch(arg(verb, rest, idx)?.to_string()),
            "stash_submit_unstash" => Action::StashSubmitUnstash,
            "stash_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::StashSelectRow(n),
                    _ => return Err(format!("line {}: stash_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "stash_select_confirm" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::StashSelectConfirm(n),
                    _ => return Err(format!("line {}: stash_select_confirm needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "stash_drop" => Action::StashDrop,
            "stash_clear" => Action::StashClear,
            "expect_stash_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectStashRows(n),
                    _ => return Err(format!("line {}: expect_stash_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_stash_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=3).contains(&n) => Action::ExpectStashView(n),
                    _ => return Err(format!("line {}: expect_stash_view needs 1|2|3, got '{}'", idx + 1, n)),
                }
            }
            "expect_stash_question" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 3 => Action::ExpectStashQuestion(n),
                    _ => return Err(format!("line {}: expect_stash_question needs 0|1|2|3, got '{}'", idx + 1, n)),
                }
            }
            "shelf_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "create" => Action::ShelfOpen(true),
                    "list" => Action::ShelfOpen(false),
                    _ => return Err(format!("line {}: shelf_open needs create|list, got '{}'", idx + 1, which)),
                }
            }
            "shelf_set_name" => Action::ShelfSetName(arg(verb, rest, idx)?.to_string()),
            "shelf_toggle_create_file" => Action::ShelfToggleCreateFile(arg(verb, rest, idx)?.to_string()),
            "shelf_submit_create" => Action::ShelfSubmitCreate,
            "shelf_open_unshelve" => Action::ShelfOpenUnshelve,
            "shelf_toggle_unshelve_file" => Action::ShelfToggleUnshelveFile(arg(verb, rest, idx)?.to_string()),
            "shelf_toggle_remove" => Action::ShelfToggleRemove,
            "shelf_submit_unshelve" => Action::ShelfSubmitUnshelve,
            "shelf_unshelve_silently" => {
                let flag = arg(verb, rest, idx)?;
                match flag.parse::<bool>() {
                    Ok(flag) => Action::ShelfUnshelveSilently(flag),
                    _ => {
                        return Err(format!(
                            "line {}: shelf_unshelve_silently needs true|false, got '{}'",
                            idx + 1,
                            flag
                        ));
                    }
                }
            }
            "shelf_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ShelfSelectRow(n),
                    _ => return Err(format!("line {}: shelf_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "shelf_select_confirm" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ShelfSelectConfirm(n),
                    _ => return Err(format!("line {}: shelf_select_confirm needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "shelf_open_rename" => Action::ShelfOpenRename,
            "shelf_submit_rename" => Action::ShelfSubmitRename,
            "shelf_show_diff" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "shelved" => Action::ShelfShowDiff(false),
                    "local" => Action::ShelfShowDiff(true),
                    _ => return Err(format!("line {}: shelf_show_diff needs shelved|local, got '{}'", idx + 1, which)),
                }
            }
            "expect_shelf_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectShelfRows(n),
                    _ => return Err(format!("line {}: expect_shelf_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_shelf_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=4).contains(&n) => Action::ExpectShelfView(n),
                    _ => return Err(format!("line {}: expect_shelf_view needs 1|2|3|4, got '{}'", idx + 1, n)),
                }
            }
            "expect_shelf_question" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ExpectShelfQuestion(n),
                    _ => return Err(format!("line {}: expect_shelf_question needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "changelist_open" => Action::ChangelistOpen,
            "changelist_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ChangelistSelectRow(n),
                    _ => return Err(format!("line {}: changelist_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "changelist_open_form" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "new" => Action::ChangelistOpenForm(1),
                    "edit" => Action::ChangelistOpenForm(2),
                    "move" => Action::ChangelistOpenForm(3),
                    _ => {
                        return Err(format!(
                            "line {}: changelist_open_form needs new|edit|move, got '{}'",
                            idx + 1,
                            which
                        ));
                    }
                }
            }
            "changelist_set_name" => Action::ChangelistSetName(arg(verb, rest, idx)?.to_string()),
            "changelist_toggle_active" => Action::ChangelistToggleActive,
            "changelist_submit" => Action::ChangelistSubmit,
            "changelist_set_active" => Action::ChangelistSetActive,
            "changelist_ask_delete" => Action::ChangelistAskDelete,
            "changelist_commit" => Action::ChangelistCommit,
            "commit_amend_on" => Action::CommitAmend(true),
            "commit_amend_off" => Action::CommitAmend(false),
            "amend_target_open" => Action::AmendTargetOpen,
            "amend_target_select_last" => Action::AmendTargetSelect(0),
            "amend_target_select_n" => Action::AmendTargetSelect(
                arg(verb, rest, idx)?
                    .parse::<u8>()
                    .map_err(|_| format!("line {}: amend_target_select_n needs a row number", idx + 1))?,
            ),
            "expect_amend_target" => Action::ExpectAmendTarget(arg(verb, rest, idx)?.to_string()),
            "amend_keep" => Action::AmendKeep,
            "changelist_select_confirm" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::ChangelistSelectConfirm(n),
                    _ => return Err(format!("line {}: changelist_select_confirm needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "expect_changelist_count" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectChangelistCount(n),
                    _ => return Err(format!("line {}: expect_changelist_count needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_changelist_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=4).contains(&n) => Action::ExpectChangelistView(n),
                    _ => return Err(format!("line {}: expect_changelist_view needs 1|2|3|4, got '{}'", idx + 1, n)),
                }
            }
            "expect_commit_checked" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectCommitChecked(n),
                    _ => return Err(format!("line {}: expect_commit_checked needs a count, got '{}'", idx + 1, n)),
                }
            }
            "patch_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "create" => Action::PatchOpen(1),
                    "apply" => Action::PatchOpen(2),
                    _ => return Err(format!("line {}: patch_open needs create|apply, got '{}'", idx + 1, which)),
                }
            }
            "patch_toggle_create_file" => Action::PatchToggleCreateFile(arg(verb, rest, idx)?.to_string()),
            "vcs_copy_repository_path" => Action::VcsCopyRepositoryPath,
            "vcs_copy_remote_link" => Action::VcsCopyRemoteLink,
            "vcs_open_on_remote" => Action::VcsOpenOnRemote,
            "vcs_copy_branch_name" => Action::VcsCopyBranchName,
            "vcs_log_open_in_browser" => {
                let row = arg(verb, rest, idx)?;
                Action::VcsLogOpenInBrowser(row.parse().map_err(|_| {
                    format!("line {}: vcs_log_open_in_browser needs a row index, got '{}'", idx + 1, row)
                })?)
            }
            "patch_toggle_reverse" => Action::PatchToggleReverse,
            "patch_set_destination" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 1 => Action::PatchSetDestination(n),
                    _ => return Err(format!("line {}: patch_set_destination needs 0|1, got '{}'", idx + 1, n)),
                }
            }
            "patch_set_file_path" => Action::PatchSetFilePath(arg(verb, rest, idx)?.to_string()),
            "patch_submit_create" => Action::PatchSubmitCreate,
            "patch_toggle_preview_file" => Action::PatchTogglePreviewFile(arg(verb, rest, idx)?.to_string()),
            "patch_submit_apply" => Action::PatchSubmitApply,
            "expect_patch_preview" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectPatchPreview(n),
                    _ => return Err(format!("line {}: expect_patch_preview needs a count, got '{}'", idx + 1, n)),
                }
            }
            // Round-2 VCS verbs (tags / worktrees / remotes / clone).
            "tag_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "new" => Action::TagOpen(true),
                    "list" => Action::TagOpen(false),
                    _ => return Err(format!("line {}: tag_open needs new|list, got '{}'", idx + 1, which)),
                }
            }
            "tag_set_name" => Action::TagSetName(arg(verb, rest, idx)?.to_string()),
            "tag_set_branch" => Action::TagSetBranch(arg(verb, rest, idx)?.to_string()),
            "tag_set_message" => Action::TagSetMessage(arg(verb, rest, idx)?.to_string()),
            "tag_toggle_force" => Action::TagToggleForce,
            "tag_submit_create" => Action::TagSubmitCreate,
            "tag_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::TagSelectRow(n),
                    _ => return Err(format!("line {}: tag_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "tag_delete" => Action::TagDelete,
            "tag_undo" => Action::TagUndo,
            "tag_delete_on_remotes" => Action::TagDeleteOnRemotes,
            "expect_tag_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectTagRows(n),
                    _ => return Err(format!("line {}: expect_tag_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_tag_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=2).contains(&n) => Action::ExpectTagView(n),
                    _ => return Err(format!("line {}: expect_tag_view needs 1|2, got '{}'", idx + 1, n)),
                }
            }
            "expect_tag_question" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 2 => Action::ExpectTagQuestion(n),
                    _ => return Err(format!("line {}: expect_tag_question needs 0|1|2, got '{}'", idx + 1, n)),
                }
            }
            "worktree_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "new" => Action::WorktreeOpen(true),
                    "list" => Action::WorktreeOpen(false),
                    _ => return Err(format!("line {}: worktree_open needs new|list, got '{}'", idx + 1, which)),
                }
            }
            "worktree_set_name" => Action::WorktreeSetName(arg(verb, rest, idx)?.to_string()),
            "worktree_set_location" => Action::WorktreeSetLocation(arg(verb, rest, idx)?.to_string()),
            "worktree_set_branch" => Action::WorktreeSetBranch(arg(verb, rest, idx)?.to_string()),
            "worktree_set_source" => Action::WorktreeSetSource(arg(verb, rest, idx)?.to_string()),
            "worktree_submit_create" => Action::WorktreeSubmitCreate,
            "worktree_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::WorktreeSelectRow(n),
                    _ => return Err(format!("line {}: worktree_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "worktree_ask_remove" => Action::WorktreeAskRemove,
            "worktree_accept_question" => Action::WorktreeAcceptQuestion,
            "worktree_cancel_question" => Action::WorktreeCancelQuestion,
            "worktree_move" => Action::WorktreeMove,
            "expect_worktree_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectWorktreeRows(n),
                    _ => return Err(format!("line {}: expect_worktree_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_worktree_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=2).contains(&n) => Action::ExpectWorktreeView(n),
                    _ => return Err(format!("line {}: expect_worktree_view needs 1|2, got '{}'", idx + 1, n)),
                }
            }
            "expect_worktree_question" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if n <= 2 => Action::ExpectWorktreeQuestion(n),
                    _ => return Err(format!("line {}: expect_worktree_question needs 0|1|2, got '{}'", idx + 1, n)),
                }
            }
            "remotes_open" => {
                let which = arg(verb, rest, idx)?;
                match which.as_str() {
                    "manage" => Action::RemotesOpen(false),
                    "define" => Action::RemotesOpen(true),
                    _ => return Err(format!("line {}: remotes_open needs manage|define, got '{}'", idx + 1, which)),
                }
            }
            "remotes_open_form" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::RemotesOpenForm(Some(n)),
                    Err(_) if n == "add" => Action::RemotesOpenForm(None),
                    Err(_) => {
                        return Err(format!(
                            "line {}: remotes_open_form needs a row index or add, got '{}'",
                            idx + 1,
                            n
                        ));
                    }
                }
            }
            "remotes_set_name" => Action::RemotesSetName(arg(verb, rest, idx)?.to_string()),
            "remotes_set_url" => Action::RemotesSetUrl(arg(verb, rest, idx)?.to_string()),
            "remotes_submit_form" => Action::RemotesSubmitForm,
            "remotes_select_row" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::RemotesSelectRow(n),
                    _ => return Err(format!("line {}: remotes_select_row needs a row index, got '{}'", idx + 1, n)),
                }
            }
            "remotes_ask_remove" => Action::RemotesAskRemove,
            "remotes_accept_remove" => Action::RemotesAcceptRemove,
            "expect_remotes_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectRemotesRows(n),
                    _ => return Err(format!("line {}: expect_remotes_rows needs a count, got '{}'", idx + 1, n)),
                }
            }
            "expect_remotes_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=3).contains(&n) => Action::ExpectRemotesView(n),
                    _ => return Err(format!("line {}: expect_remotes_view needs 1|2|3, got '{}'", idx + 1, n)),
                }
            }
            "clone_open" => Action::CloneOpen,
            "clone_set_url" => Action::CloneSetUrl(arg(verb, rest, idx)?.to_string()),
            "clone_set_parent" => Action::CloneSetParent(arg(verb, rest, idx)?.to_string()),
            "clone_set_dir" => Action::CloneSetDir(arg(verb, rest, idx)?.to_string()),
            "clone_submit" => Action::CloneSubmit,
            "clone_cancel" => Action::CloneCancel,
            "expect_clone_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u8>() {
                    Ok(n) if (1..=2).contains(&n) => Action::ExpectCloneView(n),
                    _ => return Err(format!("line {}: expect_clone_view needs 1|2, got '{}'", idx + 1, n)),
                }
            }
            "expect_clone_output" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectCloneOutput(n),
                    _ => return Err(format!("line {}: expect_clone_output needs a count, got '{}'", idx + 1, n)),
                }
            }
            "svn_open" => {
                let view = arg(verb, rest, idx)?;
                const SVN_VIEWS: [&str; 13] = [
                    "updateOptions",
                    "cleanup",
                    "lock",
                    "unlock",
                    "relocate",
                    "properties",
                    "merge",
                    "browser",
                    "export",
                    "switch",
                    "compare",
                    "branches",
                    "mergeFrom",
                ];
                if !SVN_VIEWS.contains(&view.as_str()) {
                    return Err(format!(
                        "line {}: svn_open needs updateOptions|cleanup|lock|unlock|relocate|properties|merge|browser|export|switch|compare|branches|mergeFrom, got '{}'",
                        idx + 1,
                        view
                    ));
                }
                Action::SvnOpen(view)
            }
            "svn_cancel" => {
                no_arg(verb, rest, idx)?;
                Action::SvnCancel
            }
            "expect_svn_view" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) if n < 17 => Action::ExpectSvnView(n),
                    _ => {
                        return Err(format!(
                            "line {}: expect_svn_view needs a view 0-16 (0 updateOptions, 1 cleanup, 2 lock, 3 unlock, 4 relocate, 5 properties, 6 merge, 7 browser, 8 export, 9 switch, 10 compare, 11 branches, 12 mergeFrom branch, 13 mergeFrom variant, 14 mergeFrom revisions, 15 mergeFrom local changes, 16 mergeFrom intersection), got '{}'",
                            idx + 1,
                            n
                        ));
                    }
                }
            }
            "release_modifier" => {
                let name = arg(verb, rest, idx)?;
                if !known_modifier(&name) {
                    return Err(format!("line {}: release_modifier needs shift|ctrl|alt|cmd, got '{}'", idx + 1, name));
                }
                Action::ReleaseModifier(name)
            }
            "preset_switch" => {
                let name = arg(verb, rest, idx)?;
                if !ide_gpui::platform::keymaps::preset_names().contains(&name.as_str()) {
                    return Err(format!(
                        "line {}: preset_switch needs one of the bundled presets ({}), got '{}'",
                        idx + 1,
                        ide_gpui::platform::keymaps::preset_names().join("|"),
                        name
                    ));
                }
                Action::PresetSwitch(name)
            }
            "dispatch_suspend" => {
                no_arg(verb, rest, idx)?;
                Action::DispatchSuspend
            }
            "dispatch_resume" => {
                no_arg(verb, rest, idx)?;
                Action::DispatchResume
            }
            "expect_dispatch_inert" => {
                // The probe key takes the same `key` grammar: what parses
                // here is dispatchable there.
                let key = arg(verb, rest, idx)?;
                if !known_key(&key) {
                    return Err(format!("line {}: expect_dispatch_inert: unknown key '{}'", idx + 1, key));
                }
                Action::ExpectDispatchInert(key)
            }
            "expect_context" => {
                // `<key> <value>`: one-word key name, one value token. A
                // missing value token is `absent` (asserting the key is
                // NOT published — a cleared publisher is as observable as a
                // set one).
                let rest = arg(verb, rest, idx)?;
                let (key, value) = match rest.split_once(' ') {
                    Some((key, value)) => (key.to_string(), parse_context_value(value)),
                    None => (rest, ContextExpectation::Absent),
                };
                Action::ExpectContext(key, value)
            }
            "dump_png" => Action::DumpPng(arg(verb, rest, idx)?),
            "expect_key_unhandled" => {
                let key = arg(verb, rest, idx)?;
                if !known_key(&key) {
                    return Err(format!("line {}: unknown key '{}'", idx + 1, key));
                }
                Action::ExpectKeyUnhandled(key)
            }
            "action" => Action::RunAction(arg(verb, rest, idx)?),
            "debug_start" => {
                no_arg(verb, rest, idx)?;
                Action::DebugStart
            }
            "debug_stop" => {
                no_arg(verb, rest, idx)?;
                Action::DebugStop
            }
            "expect_debug_session" => {
                let code = arg(verb, rest, idx)?;
                match code.as_str() {
                    "0" => Action::ExpectDebugSession(0),
                    "1" => Action::ExpectDebugSession(1),
                    "2" => Action::ExpectDebugSession(2),
                    _ => {
                        return Err(format!(
                            "line {}: expect_debug_session needs 0 (none), 1 (live) or 2 (paused), got '{}'",
                            idx + 1,
                            code
                        ));
                    }
                }
            }
            "expect_debug_console_lines" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectDebugConsoleLines(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_debug_console_lines needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "debug_evaluate" => Action::DebugEvaluate(arg(verb, rest, idx)?),
            "agents_open_window" => {
                no_arg(verb, rest, idx)?;
                Action::AgentsOpenWindow
            }
            "github_open_window" => {
                no_arg(verb, rest, idx)?;
                Action::GithubOpenWindow
            }
            "expect_gh_gate" => {
                let term = arg(verb, rest, idx)?;
                match term.as_str() {
                    "checking" | "missing-binary" | "unauthenticated" | "not-github" | "error" | "ready" => {
                        Action::ExpectGhGate(term)
                    }
                    _ => {
                        return Err(format!("line {}: expect_gh_gate needs a known term, got '{}'", idx + 1, term));
                    }
                }
            }
            "expect_gh_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectGhRows(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_gh_rows needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "database_open_window" => {
                no_arg(verb, rest, idx)?;
                Action::DatabaseOpenWindow
            }
            "expect_db_tree" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectDbTree(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_db_tree needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expand_db_tree" => Action::ExpandDbTree(arg(verb, rest, idx)?),
            "open_agent_task" => Action::OpenAgentTask(arg(verb, rest, idx)?),
            "open_timeline" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u32>() {
                    Ok(n) => Action::OpenTimeline(n),
                    Err(_) => {
                        return Err(format!("line {}: open_timeline needs a PR number, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_conversation_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectConversationRows(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_conversation_rows needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_timeline_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectTimelineRows(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_timeline_rows needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "open_pr_diff" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<u32>() {
                    Ok(n) => Action::OpenPrDiff(n),
                    Err(_) => {
                        return Err(format!("line {}: open_pr_diff needs a PR number, got '{}'", idx + 1, n));
                    }
                }
            }
            "review_toolbar" => {
                no_arg(verb, rest, idx)?;
                Action::ExpectReviewToolbar(true)
            }
            "no_review_toolbar" => {
                no_arg(verb, rest, idx)?;
                Action::ExpectReviewToolbar(false)
            }
            // terminal_feed_raw takes the rest of the line verbatim (escape
            // sequences included, the editor_type seam rule).
            "terminal_feed_raw" => Action::TerminalFeedRaw(rest.to_string()),
            "expect_terminal_cell_link" => {
                let args: Vec<&str> = rest.splitn(3, ' ').filter(|s| !s.is_empty()).collect();
                if args.len() != 3 {
                    return Err(format!("line {}: expect_terminal_cell_link needs <row> <col> <uri-substr>", idx + 1));
                }
                let (row, col) = (args[0], args[1]);
                match (row.parse::<u32>(), col.parse::<u32>()) {
                    (Ok(row), Ok(col)) => Action::ExpectTerminalCellLink(row, col, args[2].to_string()),
                    _ => {
                        return Err(format!(
                            "line {}: expect_terminal_cell_link needs numeric <row> <col>, got '{row} {col}'",
                            idx + 1
                        ));
                    }
                }
            }
            "terminal_click_link" => {
                let args: Vec<&str> = rest.splitn(3, ' ').filter(|s| !s.is_empty()).collect();
                if args.len() != 3 {
                    return Err(format!("line {}: terminal_click_link needs <row> <col> <uri-substr>", idx + 1));
                }
                let (row, col) = (args[0], args[1]);
                match (row.parse::<u32>(), col.parse::<u32>()) {
                    (Ok(row), Ok(col)) => Action::TerminalClickLink(row, col, args[2].to_string()),
                    _ => {
                        return Err(format!(
                            "line {}: terminal_click_link needs numeric <row> <col>, got '{row} {col}'",
                            idx + 1
                        ));
                    }
                }
            }
            "edit_dialog_open" => {
                no_arg(verb, rest, idx)?;
                Action::EditDialogOpen
            }
            "edit_dialog_cancel" => {
                no_arg(verb, rest, idx)?;
                Action::EditDialogCancel
            }
            "edit_dialog_select" => Action::EditDialogSelect(arg(verb, rest, idx)?),
            "edit_dialog_add" => Action::EditDialogAdd(arg(verb, rest, idx)?),
            "edit_dialog_set" => {
                let rest = arg(verb, rest, idx)?;
                match rest.split_once(' ') {
                    Some((key, value)) => Action::EditDialogSet(key.to_string(), value.to_string()),
                    None => return Err(format!("line {}: edit_dialog_set needs <field> <value>", idx + 1)),
                }
            }
            "edit_dialog_save" => {
                no_arg(verb, rest, idx)?;
                Action::EditDialogSave
            }
            "expect_edit_dialog_rows" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectEditDialogRows(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_edit_dialog_rows needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_edit_dialog_errors" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectEditDialogErrors(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_edit_dialog_errors needs a count, got '{}'", idx + 1, n));
                    }
                }
            }

            "edit_dialog_templates" => Action::EditDialogTemplates,
            "edit_dialog_import" => Action::EditDialogImport(arg(verb, rest, idx)?),
            "edit_dialog_run" => Action::EditDialogLaunch { debug: false },
            "edit_dialog_debug" => Action::EditDialogLaunch { debug: true },
            "edit_dialog_env_open" => Action::EditDialogEnvOpen,
            "edit_dialog_env_set" => {
                let rest = rest.trim();
                let bad = || format!("line {}: edit_dialog_env_set needs <index> <key> <value>", idx + 1);
                let mut parts = rest.split_whitespace();
                let index = parts.next().and_then(|n| n.parse::<usize>().ok()).ok_or_else(bad)?;
                let key = parts.next().ok_or_else(bad)?.to_string();
                let value = parts.next().ok_or_else(bad)?.to_string();
                Action::EditDialogEnvSet(index, key, value)
            }
            "edit_dialog_env_ok" => Action::EditDialogEnvOk,
            "edit_dialog_before_add" => Action::EditDialogBeforeAdd(arg(verb, rest, idx)?),
            "edit_dialog_before_remove" => Action::EditDialogBeforeRemove(
                rest.trim()
                    .parse()
                    .map_err(|_| format!("line {}: edit_dialog_before_remove needs an index", idx + 1))?,
            ),
            "expect_edit_dialog_before" => Action::ExpectEditDialogBefore(
                rest.trim()
                    .parse()
                    .map_err(|_| format!("line {}: expect_edit_dialog_before needs a count", idx + 1))?,
            ),
            "expect_edit_dialog_env_rows" => Action::ExpectEditDialogEnvRows(
                rest.trim()
                    .parse()
                    .map_err(|_| format!("line {}: expect_edit_dialog_env_rows needs a count", idx + 1))?,
            ),
            "expect_edit_dialog_templates" => Action::ExpectEditDialogTemplates(
                rest.trim()
                    .parse()
                    .map_err(|_| format!("line {}: expect_edit_dialog_templates needs a count", idx + 1))?,
            ),
            "expect_agent_tasks" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectAgentTasks(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_agent_tasks needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            "expect_debug_variables" => {
                let n = arg(verb, rest, idx)?;
                match n.parse::<usize>() {
                    Ok(n) => Action::ExpectDebugVariables(n),
                    Err(_) => {
                        return Err(format!("line {}: expect_debug_variables needs a count, got '{}'", idx + 1, n));
                    }
                }
            }
            _ => return Err(format!("line {}: unknown action '{}'", idx + 1, verb)),
        };
        out.push(action);
    }
    Ok(out)
}

fn arg(verb: &str, rest: &str, idx: usize) -> Result<String, String> {
    if rest.is_empty() { Err(format!("line {}: {} needs an argument", idx + 1, verb)) } else { Ok(rest.to_string()) }
}

fn no_arg(verb: &str, rest: &str, idx: usize) -> Result<(), String> {
    if rest.is_empty() { Ok(()) } else { Err(format!("line {}: {} takes no argument", idx + 1, verb)) }
}

/// Whether the `key` action understands `name`. Bare names the runner maps
/// to gpui keystrokes, anything else must be a single printable char.
/// Modifier forms take gpui's syntax; scripts write the readable `cmd+f`
/// (gpui parses `cmd-f`), so both separators are normalized here and in
/// the runner. The modifier words come straight from gpui's keystroke
/// parser (platform/keystroke.rs `parse_internal`), so nothing gpui rejects
/// slips through and `meta` is caught here instead of dispatching a literal
/// "meta" key. Validated at parse time so typos surface with a line number
/// instead of a silent no-op at run time.
pub fn known_key(name: &str) -> bool {
    let name = name.replace('+', "-");
    // The bare dash is gpui's literal `-` key, but splitting on `-` gives
    // two empties; short-circuit it.
    if name == "-" {
        return true;
    }
    let mut components = name.split('-').peekable();
    let mut key: Option<&str> = None;
    while let Some(component) = components.next() {
        let is_modifier = matches!(component, "ctrl" | "alt" | "shift" | "fn" | "secondary" | "cmd" | "super" | "win",);
        if is_modifier {
            continue;
        }
        // A trailing separator is gpui's literal dash key (`key -`,
        // `key ctrl-`); the `+`-written form (`key cmd+-`) normalizes to a
        // name with TWO empty parts (`cmd--`), and gpui's parser takes the
        // literal `-` at the first one (keystroke.rs: empty component +
        // dash-ending source). Mirror that: any empty component in a
        // dash-ending name is the literal dash. Interior empties in a
        // non-dash-ending name remain parse errors.
        if component.is_empty() {
            if name.ends_with('-') {
                key = Some("-");
                break;
            }
            return false;
        }
        // Anything after the base key that is not another `-`-joined part
        // would be a parse error downstream; split('-') already guarantees
        // single parts, so only the length check is left.
        key = Some(component);
        if components.peek().is_some() {
            return false;
        }
        break;
    }
    match key {
        Some(k) => {
            if k.chars().count() != 1 {
                matches!(
                    k,
                    "up" | "down"
                        | "left"
                        | "right"
                        | "enter"
                        | "esc"
                        | "backspace"
                        | "tab"
                        | "home"
                        | "end"
                        | "pageup"
                        | "pagedown"
                        | "space"
                ) || mac_function_key(k)
            } else {
                !k.chars().next().is_some_and(|c| c.is_whitespace() || c.is_control())
            }
        }
        // Modifiers alone (`key cmd`) are legal in gpui (the modifier becomes
        // the key), keep them out: the runner wants actual keys.
        None => false,
    }
}
/// Whether `expect_overlay` knows `name`. The shell-owned overlays are
/// `Option<Entity<..>>` presence reads (main.rs's overlay fields); the two
/// kit popovers go through the editor's public accessors
/// (hover_popover / completion_menu_state, gpui-base lsp/overlay.rs).
/// Unknown names are parse-time errors, the `known_key` discipline.
pub fn known_overlay(name: &str) -> bool {
    matches!(
        name,
        "gotoLine"
            | "definitionChooser"
            | "highlightingLevelMenu"
            | "settings"
            | "searchEverywhere"
            | "runAnything"
            | "projectTrustDialog"
            | "scratchChooser"
            | "diff"
            | "quickDocumentation"
            | "completion"
            | "codeActions"
            | "breakpointDialog"
            | "attachPopup"
            | "breakpointsDialog"
            | "branchesPopup"
            | "revisionChooser"
            | "localHistoryPrompt"
            | "aboutDialog"
            | "multiPushDialog"
            | "pathFilterDialog"
            | "dateRangeDialog"
    )
}

/// Whether a modifier verb accepts `name`. Exactly the four words a
/// `ModifiersChangedEvent` can carry a transition for on mac; `known_key`
/// still refuses bare modifiers as keystrokes, these verbs are the only
/// route.
pub fn known_modifier(name: &str) -> bool {
    matches!(name, "shift" | "ctrl" | "alt" | "cmd")
}

/// The settings pages `settings_page` accepts, verbatim from the overlay's
/// page list (settings/model.rs `page_list` titles). Parse-time validation
/// keeps the runner arm's failure modes to overlay-not-open, the same
/// discipline `known_overlay` gives `expect_overlay`.
pub fn settings_page_titles() -> Vec<&'static str> {
    crate::settings::model::page_list().into_iter().map(|(_, title)| title).collect()
}

/// Whether `settings_page` accepts `title` (a `page_list` title).
pub fn known_settings_page(title: &str) -> bool {
    settings_page_titles().contains(&title)
}

/// Per-script held-modifier state for the modifier verbs. The runner owns
/// it (never the Shell, the no-leak invariant): it exists only to build the
/// press/release transitions and to catch a stuck modifier before the
/// process exits, where a leaked Shift would silently disable later
/// scripts. Subsequent `key` actions do NOT read it — gpui keystrokes carry
/// their own modifiers, and injecting held state into `key x` would make
/// typing-after-press fire cmd-key bindings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldModifiers {
    held: Vec<&'static str>,
}

impl HeldModifiers {
    /// Record a press and return the modifier word, or fail when it is
    /// already down: a second press without a release is a script bug, not
    /// a re-press (the platform would not deliver one either).
    pub fn press(&mut self, name: &str) -> Result<&'static str, String> {
        let word = self.word(name)?;
        if self.held.contains(&word) {
            return Err(format!("press_modifier {name}: already held"));
        }
        self.held.push(word);
        Ok(word)
    }

    /// Record a release, or fail when the modifier was not down: releasing
    /// an unheld modifier is the paired half of the same script bug.
    pub fn release(&mut self, name: &str) -> Result<&'static str, String> {
        let word = self.word(name)?;
        match self.held.iter().position(|m| *m == word) {
            Some(i) => {
                self.held.remove(i);
                Ok(word)
            }
            None => Err(format!("release_modifier {name}: not held")),
        }
    }

    /// Apply one modifier verb (press or release) and return the word, the
    /// runner arm's single entry point.
    pub fn update(&mut self, name: &str, press: bool) -> Result<&'static str, String> {
        if press { self.press(name) } else { self.release(name) }
    }

    /// The script end check: every press must have been released. The
    /// runner calls this after the last action; a non-empty set fails the
    /// run instead of leaking into the next script.
    pub fn finish(&self) -> Result<(), String> {
        if self.held.is_empty() { Ok(()) } else { Err(format!("script ended holding {}", self.held.join(", "))) }
    }

    fn word(&self, name: &str) -> Result<&'static str, String> {
        // The parser already validated the word; re-checking keeps this
        // usable from the runner without trusting the caller.
        match name {
            "shift" | "ctrl" | "alt" | "cmd" => Ok(match name {
                "shift" => "shift",
                "ctrl" => "ctrl",
                "alt" => "alt",
                _ => "cmd",
            }),
            _ => Err(format!("unknown modifier '{name}'")),
        }
    }
}

/// Per-script dispatch-suspension pairing. The runner owns the count (never
/// the Shell, the no-leak invariant): the actual `SuspendGuard` lives in
/// the COMMIT-B arm, this tracker only proves the script balanced its
/// suspends so a leaked one cannot silently disable later scripts' key
/// bindings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SuspendDepth {
    depth: u32,
}

impl SuspendDepth {
    /// Record a suspend. Nested suspends are legal (the dispatcher's counter
    /// is counting + nested, dispatch.rs), so no pairing error here.
    pub fn suspend(&mut self) {
        self.depth += 1;
    }

    /// Record a resume, or fail when nothing is suspended: resuming an
    /// unheld suspension is the script bug the pairing rule exists to catch.
    pub fn resume(&mut self) -> Result<(), String> {
        if self.depth == 0 {
            Err("dispatch_resume without a matching dispatch_suspend".into())
        } else {
            self.depth -= 1;
            Ok(())
        }
    }

    /// The script end check: the count must be back at zero. The runner
    /// calls this after the last action; a leaked guard would silently
    /// pass-through every later script's keys, so it fails the run.
    pub fn finish(&self) -> Result<(), String> {
        if self.depth == 0 {
            Ok(())
        } else {
            Err(format!("script ended with {count} dispatch suspension(s) held", count = self.depth))
        }
    }
}

/// The value half of `expect_context`: what the script expects the
/// published key to hold. `Absent` asserts the key is NOT published (a
/// cleared publisher is as observable as a set one, LiveContext::clear).
/// `true` does not match the string "true", same as ContextValue's own
/// PartialEq (context.rs:19). PartialEq only: the Num(f64) variant bars Eq
/// (nothing stores ContextExpectation in an Eq-bound container).
#[derive(Clone, Debug, PartialEq)]
pub enum ContextExpectation {
    Absent,
    Bool(bool),
    Num(f64),
    Str(String),
    Null,
}

/// Parse one `expect_context` value token. `true`/`false` → Bool, `null`
/// → Null, a numeric literal → Num, anything else → Str verbatim (keys may
/// publish arbitrary string values; the script writes them as-is).
fn parse_context_value(token: &str) -> ContextExpectation {
    match token {
        "true" => ContextExpectation::Bool(true),
        "false" => ContextExpectation::Bool(false),
        "null" => ContextExpectation::Null,
        _ => match token.parse::<f64>() {
            Ok(n) => ContextExpectation::Num(n),
            Err(_) => ContextExpectation::Str(token.to_string()),
        },
    }
}

/// Whether a published `ContextValue` satisfies the script's expectation.
/// Missing keys only match `Absent`. The comparison is exact per kind —
/// `true` does not match the string "true", same as ContextValue's own
/// PartialEq (context.rs:19).
pub fn context_matches(
    expectation: &ContextExpectation,
    published: Option<&ide_gpui::platform::context::ContextValue>,
) -> bool {
    match (expectation, published) {
        (ContextExpectation::Absent, None) => true,
        (ContextExpectation::Absent, Some(_)) => false,
        (_, None) => false,
        (ContextExpectation::Bool(b), Some(ide_gpui::platform::context::ContextValue::Bool(p))) => b == p,
        (ContextExpectation::Num(n), Some(ide_gpui::platform::context::ContextValue::Num(p))) => n == p,
        (ContextExpectation::Str(s), Some(ide_gpui::platform::context::ContextValue::Str(p))) => s == p,
        (ContextExpectation::Null, Some(ide_gpui::platform::context::ContextValue::Null)) => true,
        // Kind mismatch: an expectation never matches across ContextValue
        // kinds (the script names the exact published shape).
        _ => false,
    }
}

/// The mac function keys a script may press. gpui's parser takes the
/// whole f1..f35 set (keystroke.rs is_printable_key) but the reference
/// keymap binds through f12 only (intellij-macos.ts, e.g. alt-f12
/// terminal), so the validator stops at the physical mac keyboard.
fn mac_function_key(k: &str) -> bool {
    k.strip_prefix('f').and_then(|rest| rest.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n))
}

/// Resolves a script path against the project root. Absolute paths pass
/// through untouched.
pub fn resolve_path(root: &std::path::Path, script_path: &str) -> PathBuf {
    let p = PathBuf::from(script_path);
    if p.is_absolute() { p } else { root.join(p) }
}

/// The log_run verb's action-name parser (slice 3): the LogRowAction
/// variant names, the vcs.log.* id suffixes.
pub fn log_action(name: &str) -> Option<crate::history::actions::LogRowAction> {
    use crate::history::actions::LogRowAction::*;
    Some(match name {
        "cherryPick" => CherryPick,
        "revert" => Revert,
        "resetToHere" => ResetToHere,
        "undoCommit" => UndoCommit,
        "editMessage" => EditMessage,
        "dropCommit" => DropCommit,
        "squashCommits" => SquashCommits,
        "fixup" => Fixup,
        "squashInto" => SquashInto,
        "pushUpToHere" => PushUpToHere,
        "rebaseOntoCommit" => RebaseOntoCommit,
        "goToChild" => GoToChild,
        "goToParent" => GoToParent,
        "copyRevision" => CopyRevision,
        "copyCommitSubject" => CopyCommitSubject,
        _ => return None,
    })
}

/// The dump dir for `dump_png` actions: `<root>/.uitest-dumps`, inside the
/// project so a failed run's captures sit next to the state that made them.
pub fn dump_dir(root: &std::path::Path) -> PathBuf {
    root.join(".uitest-dumps")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_actions_in_order() {
        let script = "# comment\n\
                     open_file src/main.rs\n\
                     click_tree src\n\
                     editor_type hello world\n\
                     key down\n\
                     se_open\n\
                     expect_status_bar rust-app 1:1\n\
                     dump_png shot\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::OpenFile("src/main.rs".into()),
                Action::ClickTree("src".into()),
                Action::EditorType("hello world".into()),
                Action::Key("down".into()),
                Action::SeOpen,
                Action::ExpectStatusBar("rust-app 1:1".into()),
                Action::DumpPng("shot".into()),
            ]
        );
    }

    #[test]
    fn blank_and_comment_lines_are_skipped() {
        let actions = parse("\n# a\n   \n# b\nse_open\n").unwrap();
        assert_eq!(actions, vec![Action::SeOpen]);
    }

    #[test]
    fn parses_the_stash_verbs() {
        // A6-1: the Stashes overlay's driving verbs — the open, both
        // dialogs' fields and toggles, the two danger asks, and the three
        // asserts.
        let script = "stash_open create\n\
                     stash_set_message my work\n\
                     stash_toggle_keep\n\
                     stash_toggle_untracked\n\
                     stash_submit_create\n\
                     stash_open_unstash\n\
                     stash_select_entry 0\n\
                     stash_toggle_pop\n\
                     stash_toggle_reinstate\n\
                     stash_set_branch fix\n\
                     stash_submit_unstash\n\
                     stash_select_row 1\n\
                     stash_drop\n\
                     stash_select_confirm 0\n\
                     stash_clear\n\
                     stash_select_confirm 1\n\
                     expect_stash_rows 2\n\
                     expect_stash_view 3\n\
                     expect_stash_question 1\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::StashOpen(true),
                Action::StashSetMessage("my work".into()),
                Action::StashToggleKeep,
                Action::StashToggleUntracked,
                Action::StashSubmitCreate,
                Action::StashOpenUnstash,
                Action::StashSelectEntry(0),
                Action::StashTogglePop,
                Action::StashToggleReinstate,
                Action::StashSetBranch("fix".into()),
                Action::StashSubmitUnstash,
                Action::StashSelectRow(1),
                Action::StashDrop,
                Action::StashSelectConfirm(0),
                Action::StashClear,
                Action::StashSelectConfirm(1),
                Action::ExpectStashRows(2),
                Action::ExpectStashView(3),
                Action::ExpectStashQuestion(1),
            ]
        );
    }

    #[test]
    fn rejects_bad_stash_verb_args() {
        // stash_open's arg, the numeric asserts, and the confirm's 0|1.
        assert!(parse("stash_open forms").is_err());
        assert!(parse("expect_stash_rows x").is_err());
        assert!(parse("expect_stash_view 4").is_err());
        assert!(parse("expect_stash_question 9").is_err());
        assert!(parse("stash_select_confirm 2").is_err());
    }

    #[test]
    fn parses_the_svn_verbs() {
        let script = "svn_open merge\n\
                     svn_cancel\n\
                     svn_open branches\n\
                     expect_svn_view 11\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::SvnOpen("merge".into()),
                Action::SvnCancel,
                Action::SvnOpen("branches".into()),
                Action::ExpectSvnView(11),
            ]
        );
    }

    #[test]
    fn rejects_bad_svn_verb_args() {
        assert!(parse("svn_open").is_err());
        assert!(parse("svn_open trunk").is_err());
        assert!(parse("svn_cancel 1").is_err());
        assert!(parse("expect_svn_view 17").is_err());
        assert!(parse("expect_svn_view x").is_err());
    }

    #[test]
    fn parses_action_verb_with_argument() {
        let actions = parse("action vcs.acceptYours\n").unwrap();
        assert_eq!(actions, vec![Action::RunAction("vcs.acceptYours".into())]);
    }

    #[test]
    fn action_verb_without_argument_is_an_error() {
        assert!(parse("action\n").is_err());
    }

    #[test]
    fn theme_parses_the_four_modes_and_rejects_others() {
        for mode in ["light", "dark", "dark-hc", "system"] {
            assert_eq!(parse(&format!("theme {mode}\n")).unwrap(), vec![Action::Theme(mode.into())]);
        }
        assert_eq!(parse("theme neon\n").unwrap_err(), "line 1: theme needs light|dark|dark-hc|system, got 'neon'");
    }

    #[test]
    fn unknown_action_is_a_line_numbered_error() {
        let err = parse("se_open\nnuke_everything now").unwrap_err();
        assert_eq!(err, "line 2: unknown action 'nuke_everything'");
    }

    #[test]
    fn missing_argument_is_an_error() {
        let err = parse("open_file").unwrap_err();
        assert_eq!(err, "line 1: open_file needs an argument");
    }

    #[test]
    fn parses_wait_milliseconds() {
        // A10-f1: the explicit pause that makes time-based UI guards
        // (the picker's 250ms just-closed window) independently probeable.
        let actions = parse("wait 300\nkey enter\nwait 0").unwrap();
        assert_eq!(actions, vec![Action::WaitMs(300), Action::Key("enter".into()), Action::WaitMs(0)]);
    }

    #[test]
    fn wait_rejects_non_numeric_argument() {
        let err = parse("wait soon").unwrap_err();
        assert_eq!(err, "line 1: wait needs milliseconds, got 'soon'");
    }

    #[test]
    fn wait_needs_an_argument() {
        let err = parse("wait").unwrap_err();
        assert_eq!(err, "line 1: wait needs an argument");
    }

    #[test]
    fn se_open_rejects_arguments() {
        let err = parse("se_open extra").unwrap_err();
        assert_eq!(err, "line 1: se_open takes no argument");
    }

    #[test]
    fn editor_type_keeps_inner_spacing() {
        let actions = parse("editor_type  two  spaces here ").unwrap();
        assert_eq!(actions, vec![Action::EditorType("two  spaces here".into())]);
    }

    #[test]
    fn known_key_names() {
        assert!(known_key("down"));
        assert!(known_key("enter"));
        assert!(known_key("a"));
        assert!(known_key("="));
        assert!(known_key("alt+f12"));
        assert!(known_key("space"));
        assert!(known_key("ctrl+space"));
        assert!(!known_key("ctrl x"));
        assert!(!known_key(""));
        assert!(!known_key("f13"));
        assert!(!known_key("f0"));
    }

    #[test]
    fn known_key_accepts_gpui_modifiers() {
        assert!(known_key("cmd+f"));
        assert!(known_key("ctrl+shift+p"));
        assert!(known_key("secondary+d"));
        assert!(known_key("super+d"));
        assert!(known_key("win+d"));
        assert!(known_key("shift-a"));
        assert!(known_key("cmd+backspace"));
        assert!(known_key("fn+up"));
    }

    #[test]
    fn known_key_rejects_bad_modifier_forms() {
        // gpui has no `meta` modifier word; it would be the key itself.
        assert!(!known_key("meta+d"));
        // Modifiers alone are a bare modifier press, not a key.
        assert!(!known_key("cmd"));
        // Trailing dash is gpui's literal `-` key, not a missing key.
        assert!(known_key("ctrl-"));
        assert!(known_key("-"));
        // The `+`-written literal dash (`cmd+-`, the folding script's
        // `cmd+shift+-`) normalizes to the same dash-ending forms.
        assert!(known_key("cmd+-"));
        assert!(known_key("cmd+shift+-"));
        // Two key parts is a gpui parse error downstream.
        assert!(!known_key("cmd+a+b"));
    }

    #[test]
    fn parses_slice3_edit_dialog_verbs() {
        let script = "edit_dialog_templates
edit_dialog_import vscode
edit_dialog_run
edit_dialog_debug
edit_dialog_env_open
edit_dialog_env_set 0 A 1
edit_dialog_env_ok
edit_dialog_before_add build
edit_dialog_before_remove 0
expect_edit_dialog_before 0
expect_edit_dialog_env_rows 1
expect_edit_dialog_templates 2
";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::EditDialogTemplates,
                Action::EditDialogImport("vscode".into()),
                Action::EditDialogLaunch { debug: false },
                Action::EditDialogLaunch { debug: true },
                Action::EditDialogEnvOpen,
                Action::EditDialogEnvSet(0, "A".into(), "1".into()),
                Action::EditDialogEnvOk,
                Action::EditDialogBeforeAdd("build".into()),
                Action::EditDialogBeforeRemove(0),
                Action::ExpectEditDialogBefore(0),
                Action::ExpectEditDialogEnvRows(1),
                Action::ExpectEditDialogTemplates(2),
            ]
        );
    }

    #[test]
    fn parses_modified_keys_and_click_vcs() {
        let script = "key cmd+f\n\n                     click_vcs mod.rs\n                     key ctrl+shift+p\n                     key cmd+d\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::Key("cmd+f".into()),
                Action::ClickVcs("mod.rs".into()),
                Action::Key("ctrl+shift+p".into()),
                Action::Key("cmd+d".into()),
            ]
        );
    }

    #[test]
    fn meta_modifier_is_a_line_numbered_error() {
        let err = parse("key meta+d").unwrap_err();
        assert_eq!(err, "line 1: unknown key 'meta+d'");
    }

    #[test]
    fn click_vcs_needs_an_argument() {
        let err = parse("click_vcs").unwrap_err();
        assert_eq!(err, "line 1: click_vcs needs an argument");
    }

    #[test]
    fn unknown_key_name_is_a_line_numbered_error() {
        let err = parse("key ctrl x").unwrap_err();
        assert_eq!(err, "line 1: unknown key 'ctrl x'");
    }

    #[test]
    fn resolve_path_absolute_vs_relative() {
        let root = std::path::Path::new("/proj");
        assert_eq!(resolve_path(root, "src/main.rs"), PathBuf::from("/proj/src/main.rs"));
        assert_eq!(resolve_path(root, "/abs/x.rs"), PathBuf::from("/abs/x.rs"));
    }

    #[test]
    fn dump_dir_is_inside_the_project() {
        assert_eq!(dump_dir(std::path::Path::new("/proj")), PathBuf::from("/proj/.uitest-dumps"));
    }

    #[test]
    fn expect_gutter_marks_parses_a_count() {
        assert_eq!(parse("expect_gutter_marks 3\n").unwrap(), vec![Action::ExpectGutterMarks(3)]);
        assert!(parse("expect_gutter_marks x\n").is_err());
        assert!(parse("expect_gutter_marks\n").is_err());
    }

    #[test]
    fn vcs_slice1_verbs_parse() {
        assert_eq!(parse("expect_change_marks 2\n").unwrap(), vec![Action::ExpectChangeMarks(2)]);
        assert!(parse("expect_change_marks x\n").is_err());
        assert!(parse("expect_change_marks\n").is_err());
        assert_eq!(parse("expect_blame_popup 1\n").unwrap(), vec![Action::ExpectBlamePopup(1)]);
        assert!(parse("expect_blame_popup 2\n").is_err());
        assert_eq!(parse("expect_line_diff_popup 0\n").unwrap(), vec![Action::ExpectLineDiffPopup(0)]);
        assert!(parse("expect_line_diff_popup\n").is_err());
    }

    #[test]
    fn expect_breakpoint_marks_parses_a_count() {
        assert_eq!(parse("expect_breakpoint_marks 1\n").unwrap(), vec![Action::ExpectBreakpointMarks(1)]);
        assert!(parse("expect_breakpoint_marks x\n").is_err());
        assert!(parse("expect_breakpoint_marks\n").is_err());
    }

    #[test]
    fn debug_verbs_parse() {
        assert_eq!(parse("debug_start\n").unwrap(), vec![Action::DebugStart]);
        assert_eq!(parse("debug_stop\n").unwrap(), vec![Action::DebugStop]);
        assert!(parse("debug_start now\n").is_err());
        assert!(parse("debug_stop 1\n").is_err());
    }

    #[test]
    fn agents_verbs_parse() {
        assert_eq!(parse("agents_open_window\n").unwrap(), vec![Action::AgentsOpenWindow]);
        assert!(parse("agents_open_window 2\n").is_err());
        assert_eq!(parse("expect_agent_tasks 3\n").unwrap(), vec![Action::ExpectAgentTasks(3)]);
        assert!(parse("expect_agent_tasks x\n").is_err());
        assert!(parse("expect_agent_tasks\n").is_err());
    }

    #[test]
    fn github_verbs_parse() {
        assert_eq!(parse("github_open_window\n").unwrap(), vec![Action::GithubOpenWindow]);
        assert!(parse("github_open_window 2\n").is_err());
        assert_eq!(parse("expect_gh_gate ready\n").unwrap(), vec![Action::ExpectGhGate("ready".into())]);
        assert!(parse("expect_gh_gate bogus\n").is_err());
        assert!(parse("expect_gh_gate\n").is_err());
        assert_eq!(parse("expect_gh_rows 4\n").unwrap(), vec![Action::ExpectGhRows(4)]);
        assert!(parse("expect_gh_rows x\n").is_err());
        assert!(parse("expect_gh_rows\n").is_err());
    }

    #[test]
    fn database_verbs_parse() {
        assert_eq!(parse("database_open_window\n").unwrap(), vec![Action::DatabaseOpenWindow]);
        assert!(parse("database_open_window 2\n").is_err());
        assert_eq!(parse("expect_db_tree 3\n").unwrap(), vec![Action::ExpectDbTree(3)]);
        assert!(parse("expect_db_tree x\n").is_err());
        assert!(parse("expect_db_tree\n").is_err());
        assert_eq!(
            parse("expand_db_tree Inventory SQLite\n").unwrap(),
            vec![Action::ExpandDbTree("Inventory SQLite".into())]
        );
        assert!(parse("expand_db_tree\n").is_err());
    }

    #[test]
    fn expect_debug_session_parses_a_code() {
        assert_eq!(parse("expect_debug_session 1\n").unwrap(), vec![Action::ExpectDebugSession(1)]);
        assert_eq!(parse("expect_debug_session 2\n").unwrap(), vec![Action::ExpectDebugSession(2)]);
        assert!(parse("expect_debug_session 3\n").is_err());
        assert!(parse("expect_debug_session x\n").is_err());
        assert!(parse("expect_debug_session\n").is_err());
    }

    #[test]
    fn expect_debug_console_lines_parses_a_count() {
        assert_eq!(parse("expect_debug_console_lines 4\n").unwrap(), vec![Action::ExpectDebugConsoleLines(4)]);
        assert!(parse("expect_debug_console_lines x\n").is_err());
        assert!(parse("expect_debug_console_lines\n").is_err());
    }

    #[test]
    fn debug_evaluate_parses_an_expression() {
        assert_eq!(parse("debug_evaluate inventory\n").unwrap(), vec![Action::DebugEvaluate("inventory".into())]);
        assert_eq!(
            parse("debug_evaluate inventory.len()\n").unwrap(),
            vec![Action::DebugEvaluate("inventory.len()".into())]
        );
        assert!(parse("debug_evaluate\n").is_err());
    }

    #[test]
    fn expect_debug_variables_parses_a_count() {
        assert_eq!(parse("expect_debug_variables 2\n").unwrap(), vec![Action::ExpectDebugVariables(2)]);
        assert!(parse("expect_debug_variables x\n").is_err());
        assert!(parse("expect_debug_variables\n").is_err());
    }

    #[test]
    fn expect_semantic_tokens_parses_a_minimum() {
        assert_eq!(parse("expect_semantic_tokens 10\n").unwrap(), vec![Action::ExpectSemanticTokens(10)]);
        assert!(parse("expect_semantic_tokens x\n").is_err());
        assert!(parse("expect_semantic_tokens\n").is_err());
    }

    #[test]
    fn expect_merge_pending_parses_a_count() {
        assert_eq!(parse("expect_merge_pending 2\n").unwrap(), vec![Action::ExpectMergePending(2)]);
        assert!(parse("expect_merge_pending x\n").is_err());
        assert!(parse("expect_merge_pending\n").is_err());
    }

    #[test]
    fn expect_signature_help_is_a_zero_or_one_gate() {
        assert_eq!(parse("expect_signature_help 1\n").unwrap(), vec![Action::ExpectSignatureHelp(1)]);
        assert_eq!(parse("expect_signature_help 0\n").unwrap(), vec![Action::ExpectSignatureHelp(0)]);
        assert!(parse("expect_signature_help 2\n").is_err());
        assert!(parse("expect_signature_help x\n").is_err());
        assert!(parse("expect_signature_help\n").is_err());
    }

    #[test]
    fn expect_overlay_parses_known_names() {
        for name in [
            "gotoLine",
            "definitionChooser",
            "highlightingLevelMenu",
            "settings",
            "searchEverywhere",
            "runAnything",
            "projectTrustDialog",
            "scratchChooser",
            "diff",
            "revisionChooser",
            "localHistoryPrompt",
            "quickDocumentation",
            "completion",
            "codeActions",
            "breakpointDialog",
            "attachPopup",
        ] {
            assert_eq!(parse(&format!("expect_overlay {name}\n")).unwrap(), vec![Action::ExpectOverlay(name.into())]);
            assert_eq!(
                parse(&format!("expect_overlay_not {name}\n")).unwrap(),
                vec![Action::ExpectOverlayNot(name.into())]
            );
        }
    }

    #[test]
    fn expect_overlay_rejects_unknown_names() {
        assert_eq!(
            parse("expect_overlay hoverCard\n").unwrap_err(),
            "line 1: expect_overlay needs gotoLine|definitionChooser|highlightingLevelMenu|settings|searchEverywhere|runAnything|projectTrustDialog|scratchChooser|diff|quickDocumentation|completion|codeActions|breakpointDialog|attachPopup|branchesPopup|revisionChooser|localHistoryPrompt|aboutDialog|multiPushDialog|pathFilterDialog|dateRangeDialog, got 'hoverCard'"
        );
        assert_eq!(
            parse("expect_overlay_not menu\n").unwrap_err(),
            "line 1: expect_overlay_not needs gotoLine|definitionChooser|highlightingLevelMenu|settings|searchEverywhere|runAnything|projectTrustDialog|scratchChooser|diff|quickDocumentation|completion|codeActions|breakpointDialog|attachPopup|branchesPopup|revisionChooser|localHistoryPrompt|aboutDialog|multiPushDialog|pathFilterDialog|dateRangeDialog, got 'menu'"
        );
    }

    #[test]
    fn modifier_verbs_parse_the_four_words() {
        for name in ["shift", "ctrl", "alt", "cmd"] {
            assert_eq!(parse(&format!("press_modifier {name}\n")).unwrap(), vec![Action::PressModifier(name.into())]);
            assert_eq!(
                parse(&format!("release_modifier {name}\n")).unwrap(),
                vec![Action::ReleaseModifier(name.into())]
            );
        }
    }

    #[test]
    fn modifier_verbs_reject_unknown_words() {
        assert_eq!(
            parse("press_modifier meta\n").unwrap_err(),
            "line 1: press_modifier needs shift|ctrl|alt|cmd, got 'meta'"
        );
        assert_eq!(
            parse("release_modifier super\n").unwrap_err(),
            "line 1: release_modifier needs shift|ctrl|alt|cmd, got 'super'"
        );
    }

    #[test]
    fn held_modifiers_pair_press_and_release() {
        let mut held = HeldModifiers::default();
        held.press("shift").unwrap();
        // A re-press without a release is a script bug, not a re-press.
        assert_eq!(held.press("shift").unwrap_err(), "press_modifier shift: already held");
        assert_eq!(held.release("shift").unwrap(), "shift");
        assert_eq!(held.release("shift").unwrap_err(), "release_modifier shift: not held");
        held.finish().unwrap();
    }

    #[test]
    fn held_modifiers_finish_fails_on_leak() {
        let mut held = HeldModifiers::default();
        held.press("shift").unwrap();
        held.press("cmd").unwrap();
        held.release("shift").unwrap();
        assert_eq!(held.finish().unwrap_err(), "script ended holding cmd");
    }

    #[test]
    fn held_modifiers_reject_unknown_words() {
        let mut held = HeldModifiers::default();
        assert_eq!(held.press("meta").unwrap_err(), "unknown modifier 'meta'");
    }

    #[test]
    fn modifier_verbs_do_not_touch_known_key() {
        // Bare modifiers stay refused as keystrokes; the verbs are a separate
        // route, so the existing 12 scripts parse unchanged either way.
        assert!(!known_key("shift"));
        assert!(!known_key("cmd"));
    }

    #[test]
    fn settings_page_parses_every_page_title() {
        // Validated against the same `page_list` the overlay renders its
        // page items from, so a parse-passing title always finds its id at
        // run time (multi-word titles included: arg takes the whole rest).
        for title in settings_page_titles() {
            assert_eq!(
                parse(&format!("settings_page {title}\n")).unwrap(),
                vec![Action::SettingsPage((*title).into())]
            );
        }
    }

    #[test]
    fn settings_page_rejects_unknown_title() {
        // The expected list is the live `page_list`, so new pages cannot
        // make this test a lie by hardcoding titles.
        let bogus = format!("No Such Page {}", "\u{200b}");
        let expected =
            format!("line 1: settings_page needs a page title ({}), got '{}'", settings_page_titles().join("|"), bogus);
        assert_eq!(parse(&format!("settings_page {bogus}\n")).unwrap_err(), expected);
    }

    #[test]
    fn keymap_verbs_parse() {
        assert_eq!(parse("keymap_search copy\n").unwrap(), vec![Action::KeymapSearch("copy".into())]);
        assert_eq!(
            parse("keymap_select_action file.save\n").unwrap(),
            vec![Action::KeymapSelectAction("file.save".into())]
        );
        assert_eq!(
            parse("keymap_add_binding file.save Ctrl+S\n").unwrap(),
            vec![Action::KeymapAddBinding("file.save".into(), "Ctrl+S".into())]
        );
        assert_eq!(
            parse("keymap_remove_binding file.save Meta+S\n").unwrap(),
            vec![Action::KeymapRemoveBinding("file.save".into(), "Meta+S".into())]
        );
        assert_eq!(
            parse("keymap_reset_action file.save\n").unwrap(),
            vec![Action::KeymapResetAction("file.save".into())]
        );
        assert_eq!(parse("keymap_restore_defaults\n").unwrap(), vec![Action::KeymapRestoreDefaults]);
        assert_eq!(parse("keymap_duplicate\n").unwrap(), vec![Action::KeymapDuplicate]);
    }

    #[test]
    fn scroll_parses_rows() {
        assert_eq!(parse("scroll 12\n").unwrap(), vec![Action::Scroll(12)]);
        assert_eq!(parse("scroll 0\n").unwrap(), vec![Action::Scroll(0)]);
    }

    #[test]
    fn scroll_rejects_non_numbers() {
        assert_eq!(parse("scroll down\n").unwrap_err(), "line 1: scroll needs a 0-based row number, got 'down'");
        assert_eq!(parse("scroll -1\n").unwrap_err(), "line 1: scroll needs a 0-based row number, got '-1'");
    }

    #[test]
    fn preset_switch_parses_every_bundled_preset() {
        // Validated against the same source the COMMIT-B arm will build its
        // BindingTable from, so a parse-passing name always swaps.
        for name in ide_gpui::platform::keymaps::preset_names() {
            assert_eq!(parse(&format!("preset_switch {name}\n")).unwrap(), vec![Action::PresetSwitch((*name).into())]);
        }
    }

    #[test]
    fn preset_switch_rejects_unknown_names() {
        let err = parse("preset_switch emacs\n").unwrap_err();
        assert!(err.starts_with("line 1: preset_switch needs one of the bundled presets ("));
        assert!(err.ends_with(", got 'emacs'"));
        assert!(err.contains("intellij-macos"));
        assert!(err.contains("netbeans-windows"));
    }

    #[test]
    fn suspend_resume_parse_no_arg_forms() {
        let actions = parse("dispatch_suspend\ndispatch_resume\n").unwrap();
        assert_eq!(actions, vec![Action::DispatchSuspend, Action::DispatchResume]);
    }

    #[test]
    fn suspend_resume_reject_arguments() {
        assert_eq!(parse("dispatch_suspend now\n").unwrap_err(), "line 1: dispatch_suspend takes no argument");
        assert_eq!(parse("dispatch_resume 1\n").unwrap_err(), "line 1: dispatch_resume takes no argument");
    }

    #[test]
    fn suspend_depth_pairs_and_enforces_balance() {
        let mut depth = SuspendDepth::default();
        depth.suspend();
        depth.suspend(); // nested suspends are legal (counting + nested)
        depth.resume().unwrap();
        depth.resume().unwrap();
        depth.finish().unwrap();
    }

    #[test]
    fn suspend_depth_resume_without_suspend_fails() {
        let mut depth = SuspendDepth::default();
        assert_eq!(depth.resume().unwrap_err(), "dispatch_resume without a matching dispatch_suspend");
    }

    #[test]
    fn suspend_depth_finish_fails_on_leak() {
        let mut depth = SuspendDepth::default();
        depth.suspend();
        assert_eq!(depth.finish().unwrap_err(), "script ended with 1 dispatch suspension(s) held");
    }

    #[test]
    fn existing_grammar_parses_unchanged_alongside_new_verbs() {
        // The pre-verb vocabulary in one script: nothing the additions did
        // moved a parse result.
        let script = "open_file a.rs\nkey cmd+f\nwait 100\nexpect_status_bar Ln\nse_open\n";
        let actions = parse(script).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::OpenFile("a.rs".into()),
                Action::Key("cmd+f".into()),
                Action::WaitMs(100),
                Action::ExpectStatusBar("Ln".into()),
                Action::SeOpen,
            ]
        );
    }

    #[test]
    fn expect_dispatch_inert_parses_the_key_grammar() {
        // The probe key is a `key`-shaped argument: anything key accepts,
        // the inertness probe accepts.
        assert_eq!(parse("expect_dispatch_inert cmd+1\n").unwrap(), vec![Action::ExpectDispatchInert("cmd+1".into())]);
        assert_eq!(parse("expect_dispatch_inert f1\n").unwrap(), vec![Action::ExpectDispatchInert("f1".into())]);
        assert_eq!(
            parse("expect_dispatch_inert ctrl+space\n").unwrap(),
            vec![Action::ExpectDispatchInert("ctrl+space".into())]
        );
    }

    #[test]
    fn expect_dispatch_inert_rejects_unknown_keys_and_missing_args() {
        assert_eq!(
            parse("expect_dispatch_inert meta+d\n").unwrap_err(),
            "line 1: expect_dispatch_inert: unknown key 'meta+d'"
        );
        assert_eq!(parse("expect_dispatch_inert\n").unwrap_err(), "line 1: expect_dispatch_inert needs an argument");
    }

    #[test]
    fn expect_context_parses_all_value_kinds() {
        assert_eq!(
            parse("expect_context plainInputFocus true\n").unwrap(),
            vec![Action::ExpectContext("plainInputFocus".into(), ContextExpectation::Bool(true))]
        );
        assert_eq!(
            parse("expect_context popupOpen false\n").unwrap(),
            vec![Action::ExpectContext("popupOpen".into(), ContextExpectation::Bool(false))]
        );
        assert_eq!(
            parse("expect_context someCount 2\n").unwrap(),
            vec![Action::ExpectContext("someCount".into(), ContextExpectation::Num(2.0))]
        );
        assert_eq!(
            parse("expect_context mode editing\n").unwrap(),
            vec![Action::ExpectContext("mode".into(), ContextExpectation::Str("editing".into()))]
        );
        assert_eq!(
            parse("expect_context staleKey null\n").unwrap(),
            vec![Action::ExpectContext("staleKey".into(), ContextExpectation::Null)]
        );
    }

    #[test]
    fn expect_context_bare_key_asserts_absent() {
        // No value token: the assert is that the key is NOT published
        // (a cleared publisher is as observable as a set one).
        assert_eq!(
            parse("expect_context plainInputFocus\n").unwrap(),
            vec![Action::ExpectContext("plainInputFocus".into(), ContextExpectation::Absent)]
        );
    }

    #[test]
    fn context_matches_exact_per_kind() {
        use ide_gpui::platform::context::ContextValue;
        assert!(context_matches(&ContextExpectation::Bool(true), Some(&ContextValue::Bool(true))));
        assert!(!context_matches(&ContextExpectation::Bool(true), Some(&ContextValue::Bool(false))));
        // Kind mismatch: bool true never matches the string "true".
        assert!(!context_matches(&ContextExpectation::Bool(true), Some(&ContextValue::Str("true".into()))));
        assert!(context_matches(&ContextExpectation::Num(2.0), Some(&ContextValue::Num(2.0))));
        assert!(context_matches(
            &ContextExpectation::Str("editing".into()),
            Some(&ContextValue::Str("editing".into()))
        ));
        assert!(context_matches(&ContextExpectation::Null, Some(&ContextValue::Null)));
        assert!(context_matches(&ContextExpectation::Absent, None));
        assert!(!context_matches(&ContextExpectation::Absent, Some(&ContextValue::Bool(false))));
        assert!(!context_matches(&ContextExpectation::Bool(false), None));
    }
}
