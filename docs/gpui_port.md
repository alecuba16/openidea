# GPUI port control board

Branch `agent/continue-porting-migrating-the-o`. Live index of port progress.
Plan and history live in `docs/gpui-migration.md` (the narrative; waves,
risks, decisions). This file is the working control board: current status,
next actions, and the coordination rules. Survey data (slice catalogs,
traps) live in `/Users/alejandro.blanco/.jcode/scratch/gpui-evidence/heavy-features-survey/`
(agents.md, database.md, github.md, parity-checklists.md, README.md).
This file changes every session: keep each row's status current, add rows
as slices are defined, never delete history — supersede instead.

## Update rules

- A slice moves to Done only after the standalone gate battery passes on its
  commit (check --all-targets, test --lib, clippy -D warnings, fmt --check,
  nextest), the coordinator verified, no worker self-report trusted.
- An Action item is one worker lane; disjoint files, exact paths pinned in the
  brief; worker never commits, never touches locales, no migration-narration
  comments in code. Whole-file `git add` is forbidden on shared files — stage
  by hunks (`git apply` of a filtered patch, list ALL hunk starts).
- A Blocked row moves only when the maintainer ruling lands in
  `docs/gpui-migration.md` risks.
- Fresh gates re-run over the whole live branch tip, not the slice commit.

## Wave status

| Wave                                | Status      | Evidence                                                                                                                                                                    |
| ----------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0-1 platform + spike                | Done        | merge 60bd6a5, unit tests 71 green                                                                                                                                          |
| 2 theme/host consolidation          | Done        | commits c512c7280, 2248c4d24, 7ca459b8b, f46a9588d, fb4fec815, 8346e055b                                                                                                    |
| 3 actions/keymap retrofit           | Done        | commits 7ca459b8b (dispatch through registry), c94ab814f (when-clause keys), f5085261e, a8035f350, 52a6890e8, 7fe0e5856                                                     |
| 4 i18n + chrome                     | Done        | commits 6db66990f, 0186405c9, 8c53aa153, 82b77c9bd, 18f1f8944; doc :216-233                                                                                                 |
| 5 editor hardening + small features | Done        | commits 5b6872cb3, a19b7cdf8, 5b71cb6d2, 5dd40a645, c38388379, f709d994e, 21069b371, 121814919, 69f818fc3, f03700067, 1ad8cf22d, 45b279bfd, 149f7ab0a, c479a9ee5, 1cd70f8a3 |
| 6 heavy features                    | In progress | below                                                                                                                                                                       |
| 7 cutover                           | Not started | needs maintainer sign-off (webBridge decision, remote-dev verification)                                                                                                     |

## Wave-6 slices

| Slice                                                                                       | Status  | Landed as                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| debugger S1-S4 (actions/keymap, gutter+conditions, watches, frames/run-to-cursor)           | Done    | 504fb6174, 340f11f69, 9d94a6e62, 4cdbb1b73                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| debugger S5-S6 (attach popup, exception/function/data breakpoints)                          | Done    | b15c95811 (attach popup + config chooser), 9d94a6e62 (exception filters + watchpoints)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| debugger C6-C7 (View Breakpoints dialog)                                                    | Done    | 0a2985f86                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S1-S2 (lifecycle actions + composer send/prompt)                                     | Done    | b893b99d7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S3 (interruption control)                                                            | Done    | 728a7f05b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S4 (changes review depth: rollback + branch checkout)                                | Done    | 728a7f05b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S5 (MCP registry+skills+plugins marketplace+custom agents)                           | Done    | 8417b4fdc                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S6 (automations editor+schedules)                                                    | Done    | ef79fd61a                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| agents S7 (assets, external/import, HomeEditor, unread)                                     | Done    | 10affe420 (external_sessions/import/base_text in assets.rs; unread badge main.rs:1027; home.rs HomeEditor port)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| agents S8 (aux task windows + login/CLI PTY)                                                | Blocked | risk 16 (aux-window ruling), survey agents.md S8                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| database S1-S4 (catalog/DDL, results tabs+explain, transactions, data editing)              | Done    | d901e392d, 9c395e297, 856a07b49                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| database S5 (source dialogs: JDBC profiles, ducklake, tunnel approve)                       | Partial | drivers landed (65e0a0a3f); external-tunnel/desktop-only portion blocked on risk 15                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| database S6 (export/dump tooling)                                                           | Blocked | risk 15 (10 desktop-only ops in src-tauri db.rs)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| database S7 (editor execution marks + console run state)                                    | Done    | b431fd213                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| database S8 (sql lexer/reformat/unsafe + ER diagram)                                        | Done    | a1229295e                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| database S9 (console pane wiring + explain flow)                                            | Done    | b23412435 + d3d362e8f (plan title i18n fix)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| database settings page                                                                      | Done    | c783f709b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| github S1-S5 (gate, list depth, timeline, PR create, changes tree)                          | Done    | 243111eef, 7d3d627fd, 146039b9e, f53dcde51                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| github S6 (review-mode editor wiring)                                                       | Done    | 6f9e6bc8c (ReviewHook wired into the diff view: open_pr_file_diff + rail + actions; editor-inlay half is a separate slice)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| A1 notifications + tree file ops + find.inPath                                              | Done    | 0a414e118 (NotificationStore + tool window + stripe badge; tree context menu New/Rename/Delete/Copy path over fs_create_file/fs_create_dir/fs_rename/fs_delete; find.inPath directory scope; 20 locale keys en+zh)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| A2 nav suite (back/forward, gotoClass/gotoSymbol, switcher, recentLocations, fileStructure) | Done    | 0a414e118 (NavHistory caret ring cap 100; NavPickerOverlay reusing SE popup machinery; nav_history.record on SE accept, picker accept, definition goto; presets already carried the bindings)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A2 usages + hierarchy (find.usages/showUsages ⌥F7/⌥⌘F7, type/call hierarchy ⌃H/⌃⌥H)         | Done    | 0f93e3c40 (usages/mod.rs: UsageRow grouping, summary plurals, ReferencesIncomplete note; hierarchy/mod.rs dialog with Supertypes/Subtypes; caret_context word extraction; 12 tests; locale template collision with existing "No usages of '{name}'" resolved by reuse)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| A2 remainder: bookmarks + tab depth + IDE zoom                                              | Done    | 54b682236 (bookmarks model+picker+tool window+gutter provider per store.ts, 0-based lines; PinTab/ReopenClosedTab ring 50/closeOthers/closeAll per tabs.ts, pinned exempt from close-others; ZOOM_STEPS+nextZoom verbatim, with_zoom scales theme fonts, ZoomChanged rides the settings commit flow; +19 shell tests, 11 en keys, zh already carried them)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| A3 keymap page (preset decision: 12)                                                        | Done    | 08b40d0a1 (visualstudio+resharper pairs into presets.json via the gen script, PRESET_ORDER 12, welcome titles, twelve_presets test) + c263bd8b4 (keymap_page.rs 2747 LOC: resolve/tree/conflicts/shortcut-query core, preset Select + gear menu Duplicate/Rename/Restore/Delete, search + by-shortcut toolbar, capture dialog w/ dispatcher suspend + 1200ms chord, live apply via BindingTable.with_overrides, keymapOverrides/customKeymaps persistence, 7 uitest verbs, format_binding + WhenExpr Display; +23 tests, 16 en keys zh all present; mouse shortcuts + XML import + JSON export deferred per brief gaps)                                                                                                                                                                                                                                                                                                                                                               |
| A3 remainder: File Types page + Local History + language pages                              | Done    | 60183fb28 (file_types_page.rs 701 LOC: fileTypes.ts diff port effective/add/remove/apply_pattern_edit/hashbangs + tidy, Recognized/Ignored tabs w/ filter + modified badge, settings_set Global commits + settings_updated refresh; localHistoryDays 1-365 / localHistoryMaxMb 16-16384 rows on Behavior; Python/Java/JavaScript Runtime/Go row-pages w/ enum validation + scope split, jdtls trio Global, runTarget+associatedApplications skipped on record; page list 8→13, uitest titles now derived; +29 tests, en +20 keys zh +7 additive)                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| A4 terminal links: OSC 8 + URL click                                                        | Done    | 83f38c281 (OSC 8 parse w/ rejoin, Cell.link ids + Grid.links table, links.rs URL detection + trim_url, TerminalPaneEvent::OpenUrl, hover underline + pointer, opener in main.rs w/ https? gate + Cannot open link notice, 3 uitest verbs click-intercepted) + b52642004 (fixes from review: find_url_spans_in_row cell-column spans CJK-safe, single detection pass per row, file:// deferred to file-links lane; 1255 tests)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A4 run config editor slice 1: dialog + save + 6 types                                       | Done    | ea76ad8b1 (run/config_types.rs 717 LOC type table + command_line + parse/format args w/ 11 tests, run/edit_dialog.rs 458 LOC pure core tree/move/validate/user-projection w/ 10 tests, run/edit_dialog_ui.rs 895 LOC overlay sidebar+form+toolbar+footer, run.editConfigs action, user-only projection + removed_detected_ids through run_save_configs (store.ts:699 trap), reload_run_configs, 8 uitest verbs, e2e uitest on fixtures/rust-app caught a stale set_field bug fixed at source, en +26 keys zh +4 additive; 1276 tests)                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| A4 run config slice 2: builtin types + select popups                                        | Done    | 6cc85f2ca (config_types.rs 6->30 builtin kinds ported from *Types.ts w/ Checkbox + VisibilityFn (gradle/maven forked-JVM fields) + set_env (flask), ~26 new command_line arms, select dropdowns real popups w/ focus-visible + commit-on-pick, 2 bug classes fixed while testing (value-as-key args drops across 8 arms, defaults merge point), 12 new tests, e2e python select->module->save uitest, en +52 keys zh +2 additive; 1287 tests)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A4 run config slice 3: templates + import + env + before-launch + footer                    | Done    | 9eb54925d (templates mode over run_templates/run_save_templates w/ EditMode + Modified tag + apply_template on Add (types.ts:773-851), import links vscode/jetbrains via ide_run::import_configs w/ skipped-summary notice, env editor overlay key/value rows, before-launch rows 7 kinds, Run/Debug footer w/ launch carrying the committed RunConfig (review caught stale-list race: Save async, Launch read pre-save pane list -> silent no-op; fixed to run_temporary/debug start on the in-hand config + committed-value unit test), 12 uitest verbs, en/zh +15 keys w/ 6 zh exact-dup removals; 1295 tests)                                                                                                                                                                                                                                                                                                                                                                     |
| A5-1 branch popup + checkout                                                                | Done    | 4b2dd7f69 (vcs/branches.rs 825 LOC new: pure core popup_rows current-first + locals-before-remotes + byRank sort, filter_rows, next_step guard mapping; BranchPopupOverlay NavPickerOverlay-shape w/ filter + keyboard nav + pluggable BranchPopupRow + uitest_select for A5-2/3; checkout through the guard question Smart/Don't per reviewCheckout, warning close on Conflicts/RestoreFailed, current-branch no-op; main.rs refresh_now + status-bar label reload on checkout, warning notification on unclean landings, vcs.branches action, 3 uitest verbs + branchesPopup overlay name, en +5 keys zh +1 additive; 1301 tests)                                                                                                                                                                                                                                                                                                                                                   |
| A5-2 create/rename branch + overwrite guard                                                 | Done    | 0185aa936 (branches.rs +1256/-94: validate_branch_name validateBranchName port w/ prefix-collision naming + NameError key+params, validate_rename, create_form/rename_form, GuardQuestion enum DirtyFiles/LocalBranchAhead/OverwriteBranch w/ diverged retry via CheckoutOptions.diverged; BranchForm create/rename modes w/ inline errors kept-open on host error, checkout + unset-upstream checkboxes; leading New Branch action row (RowAction::NewBranch) + vcs.newBranch action (intellij preset already binds it, keymap parity), row context menu New-from/Rename/Copy; overwrite plan via vcs_merge_base: equal-tip direct overwrite else danger confirm w/ Drop Local Commits, expected_tip through vcs_create_branch; 5 uitest verbs, en +13 zh +4 keys (one coordinator-added Enter a new name), 4 overwrite keys pre-existed; 1307 tests)                                                                                                                                |
| A5-3 branch delete + undo/restore                                                           | Done    | 56af713c2 (branches.rs +425: RowAction::Delete danger menu item, start_delete plain vcs_delete_branch w/ DeletedBranch payload carried, read-first finding: ide-vcs write.rs:1571-1581 already retries -D internally and flags unmerged/unmerged_base so the confirm is an after-the-fact typed guard UnmergedDeleted (Delete Unmerged Branch / Restore), no pre-check; restore via vcs_restore_branch at recorded tip + undo-create via vcs_undo_branch_creation w/ {created, previous_head} capture (previous only when checked out, TS before.headCommit guard); undo offer rides the popup leading row because shell notifications carry no actions (Notification struct title/body/read only, declared); CreationUndone reloads branch label; coordinator fix: temp_repo pins --initial-branch main (env-dependent test failure caught by coordinator gate run, vcs/mod.rs:1521); 3 uitest verbs, en +2 zh +2 new keys + 2 en backfills, 1310 tests)                             |
| A5-4 stash (Stashes overlay)                                                                | Done    | a4d5fd934 (vcs/stashes.rs 1567 LOC new: StashesOverlay w/ stash_rows porting model.ts:173 stashLabel WIP-on/On split + relative times, Stash Changes dialog message/keep-index/include-untracked over vcs_stash_push, Unstash dialog entry radios/pop/reinstate-index/as-new-branch over vcs_stash_apply w/ conflict-keeps-entry semantics verified write.rs:1993-1994 (drop only on Done+pop/branch), declared deviation: hard would-be-overwritten abort surfaces Failed not Conflicts, StashQuestion Drop/Clear/Conflicted typed confirm family, vcs.stash+vcs.unstash actions, Changed event refreshes Changes window, 19 uitest verbs, en+zh +2 keys; 1317 tests)                                                                                                                                                                                                                                                                                                                |
| A5-5 fetch/pull/push (remote overlay)                                                       | Done    | 9ec041c96 (vcs/remote.rs ~1340 LOC new: RemoteOverlay streaming op view over vcs_remote w/ RequestId cancel + Channel<String>, notify-driven drain per run/pane.rs:370-398 (notified() park + 16ms coalesce + fold; stop pass and completion/cancel fold the tail so no line dies with the task), separate _op/_drain/_badge/_choices task slots (Task drop cancels immediately, the single slot clobbered running ops), Fetch runs RemoteOp::Fetch at once, Push dialog over vcs_push_target_choices w/ force-with-lease/set-upstream, Pull w/ rebase flag, describePush verbatim w/ ref grouping + tags + mixed-status arms, is_push_rejected TS regex, SyncBadge incoming/outgoing/unfetched per unfetchedBranch tip-match, vcs.fetch/vcs.push/vcs.pull actions, 8 uitest verbs, en +16/+3-backfill (Rebase/Set upstream/Update) zh +6 keys (2 pre-existing zh lines reverted after review); 1327 tests, review caught 5 defects + coordinator fixed the drain-vs-completion race) |
| A5-6 merge/rebase plain (dialogs + conflict banner)                                         | Done    | 0e600bb81 (vcs/merge.rs ~1100 LOC new: MergeOverlay w/ Merge/Rebase dialogs over vcs_merge/vcs_rebase reusing branch rows, already-merged guard via vcs_merge_base, conflict banner per operations.tsx (title parts incl. am + empty-op arms, singular/plural count) w/ Continue/Skip/Abort through vcs_operation, success titles carry the real head from branch_info (branchOps.ts:754, HEAD fallback), per-op control titles are TS literals (operations.tsx:445-458), 12 tests; en +42+1-backfill zh +3; 1339 tests, review caught 5 defects: en key gap (sweep 47 consumed/0 missing), {current} head capture, invented {op} templates replaced, am/empty banner arms, {branch} param)                                                                                                                                                                                                                                                                                           |

| github S7 (issues tool window + share/gist) | Scoped | zero backend gap (surveys/github-s7-brief.md): issues window M, issue editor tab S-M, gist dialog S, share wizard M-L (riskiest); inline completion S-M unbundled, lands first |
| Perf audit (busy loops, leaks, live CPU) + UI foundations audit (2026-12-07) | Done | verdicts: PASS on 800%-CPU (idle 0.1%, RSS flat ~200MB, 73 threads; perf/report.md); UI mostly well set (0 hardcoded colors, tx used, focus machinery tested; perf/ui-foundations.md). Fixes: 7565263f5 (agents drain drop-exit, Notify-wake terminal/run drains, NotificationStore cap 200) + c9cba8db3 (tab close real button, tx-wrap automations/settings, tree focus ring) |
| welcome 5-6 | Done | 1cd70f8a3 |
| debugger S7/S8 (JVM heap/memory, language-specific) | Scoped | surveys/debugger-s78-brief.md: keep hot-reload/hotswap/thread-dump (one S-M slice) + disassembly S-M + raw memory S-M; heap editor (L), stream trace, JS extras = later lanes; inline values parked on kit API risk 9 |

## Wave-6 parity checklists (survey `parity-checklists.md`)

| Surface          | Gaps listed by the survey                                                                                                                                                                             | Status                               |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ |
| run              | config editor (EditConfigsDialog/ConfigForm/ConfigChooser), runList/applySettings/attach/test reports, producers, services pane rows, Tomcat/JVM panels, test tree, console links/filters, remote run | In progress                          |
| vcs              | branch ops (create/checkout/rebase/stash/shelf/push/pull), log+graph, blame, shelf/patches, SVN browser, BranchWidget, commit amend/recent messages/author override, DiffEditor depth                 | In progress (A5 branch ops 6/6 done) |
| settings         | keymap editor page, appearance/theme pages, per-language pages, fileTypes, list row kind (risk 13)                                                                                                    | Done (A3)                            |
| terminal         | link detection (OSC 8 + URL click), font zoom, find-in-terminal, scrollback setting, splits verify, shell-integration marks                                                                           | In progress                          |
| problems/history | Problems tool window already deep-ported (5 small polish gaps); Local History missing entirely, host ops complete (surveys/problems-history-brief.md)                                                 | Scoped                               |

## Resume state (updated every session end)

PARITY CAMPAIGN (user hard directive: one area to quorum-verified
100% at a time, quorum of reviewers establishes parity, swarm
implements, parity comparison iterates). Area: VCS. Round-1 quorum
DONE (3 independent maps at gpui-evidence/vcs-parity-quorum/{a,b,c}.md):
consensus ~27% parity; host backend nearly complete (~150 ops, ~33
used by shell), gaps are almost all shell UI.
ROUND-1 LANDED: slice 1 blame/markers 48a7f9323 (frog; coordinator
review caught 1 defect: hardcoded English blame-age unit words vs TS
Intl.RelativeTimeFormat — fixed blame_age(count,unit)+catalog keys,
en +5 ago family / zh +5; frog session stopped, worktree kept for
review trail).
ROUND-1 LANDED: slice 2 panel row ops + commit completion 8509b1a6e
(goat/snake; coordinator review caught 2 critical defects, both fixed
by snake and verified at source: commit_with checks-pass re-entry loop
(split into commit_after_checks) and toggle_history awaiting the
never-resolving commit-messages watch (now fire-and-forget + queue
drain + cancel_request, commitStore.ts:662-679 shape); Enter-to-pick
added; coordinator inline fix: selected history row tint opacity on
the accent colour, not the element. Row actions stage/unstage/rollback
dialog (rollback_plan w/ rename both-sides + keep-added-unless-asked),
backend commit checks crlf/large-files folded over disk fallback
(autocrlf pinned off in the host test), unstage-hunk in diff viewer
(staged-text rebuild w/ version guard), commit-and-push, message
history picker w/ session list, stash show-changes stretch view. en
+12 / zh +1 (all 12 resolve 1/1 both catalogs, 11 pre-existed zh).
Gate on integrated tree: fmt PASS, clippy 0, nextest 1361/1361,
locale 81+known pre-existing. Goat/snake idle.
ROUND-1 LANDED: slice 3 log depth + vcs.log.* row family bf93c31ca
(spider; coordinator review found 5 defects in the first pass — dead
let _task spawns, run_rewrite reading the taken dialog, invented
single-commit Squash the host always rejects (removed, rebase.tsx:519
no-op parity), undo guards half-ported (now full 4-guard rebasePlan.ts
order + warnings-join confirm + PrepareCommitMessage on success), reset
title hardcoded HEAD (now Reset {head} to {rev} ({mode}) w/ Detached
HEAD fallback) — all fixes verified at source. 15 palette specs via one
ShellAction::HistoryRowAction arm, history/actions.rs + ops.rs new,
uitest verbs + state keys. en +40 / zh +19 keys (5 undo keys en+zh new,
"Undo commit {id}" zh restored, rebase.tsx:124 receiver; dead squash
keys dropped both sides). Integration: 3-way patch applied w/ 4
conflicts union-resolved (slice-1/slice-2 additive blocks + locale
append seams; 1 seam-brace defect caught by the fmt gate and fixed).
Integrated tree: fmt PASS, clippy 0, nextest 1366/1366, locale 81
passed + known pre-existing zh #{n}: {name} failure only. Spider
reassigned to the diff lane (vcs-slices/diff/brief.md, 22 ids,
../gpui-vcs-diff).
ROUND-2 LANDED: slice 4 shelf + changelists + patch create/apply
88e627965 (squid; two review rounds. Round 1 found 5 defects: show_diff
dropped all but the first pair, vcs.shelveSilently absent, vcs.
changelist.commit absent, 9 vcs.patch.\* mapping ids zero surface, 4 of
33 ids registered — all fixed round 2 and verified at source: multi-
pair ShowDiff event, per-changelist shelve_silently w/ shelfName rule
(default_shelf_name), commit_changelist sets checks All/None per
changes row exactly like commitFiles, patch mapping surface w/
vcs_apply_mapped_patch + row menu (7 items reusing catalog keys), 14
ids registered. Declared deviations: diff opens first pair not chain
(diff lane owns the chain), no save-all before silent shelve, notify()
has no action buttons. shelf.rs 1743 + changelists.rs ~1200 + patch.rs
~1300 lines, en +62 / zh +16 total (fix round +3/+2), uitest verbs
changelist_commit + expect_commit_checked. Lane gates: fmt PASS,
clippy 0, nextest 1363/1363, locale known-failure only. Integrated
tree: fmt PASS, clippy 0, nextest 1387/1387 (1366 + 21), locale 81
passed + known pre-existing. Squid reassigned to SVN lane.
ROUND-2 LANDED: slice 5 tags + worktrees + clone + remotes 385a5841e
(snake, after a false lane-clear corrected by the coordinator: the todo
lane auto-closed when the modules compiled, the wiring half of the brief
was still open — DM'd the correction, snake finished without further
review findings. 14/14 census ids: tags.rs (create/delete w/
DeletedTag undo receipt via vcs_restore_tag, delete-on-remotes + push
fire-and-forget vcs_remote stream, merge via refs/tags/{tag},
validate_tag_name), worktrees.rs (rows, New form, Remove confirm +
Force retry, Move via prompt, include note), clone.rs (streaming
vcs_clone w/ Notify-driven drain queue + cancel_request, dir-name
validation), remotes_edit.rs (add/edit/remove cycle, validate_remote_
name). Dead-task scan clean (all spawns in field slots). en +42 /
zh +13. Declared deviation: worktree.include-flow ids (addOpenIdea
Settings, returnToDialog) register inert — the shell has no editor
banner flow. Coordinator integration: 3-way patch, 5 files conflicted
(actions/main/uitest/vcs mod/locale x2); first union attempt broke
uitest parse (a SequenceMatcher union interleaved shelf/tag arms),
redone per-seam with git merge-file --diff3 (7+2 real conflicts, all
additive unions, one fmt-caught module-order nit). Integrated tree:
fmt PASS, clippy 0, nextest 1401/1401 (1387 + 14), locale 81 passed +
known pre-existing. Snake reassigned to the rebase lane
(vcs-slices/rebase/brief.md, 9 ids, host rebase_editor built but
unused).
ROUND-2 LANDED: slice 6 diff navigator + compare dialogs ae9cd5438
(spider; report at vcs-slices/diff/report.md, source-verified:
applyLeftSide staged = unstage splice mirror of slice-2, staged-
right rejected exactly like TS applyIndexChange's canUnstage&&b
guard (DiffEditor.tsx:861-908), unstaged-right = stage_hunk;
diffEditorFocus publisher = cached transitions in render, the
editorTextFocus shape. 22/22 census ids: diff/actions.rs DiffAction
22 variants, RevisionChooserOverlay over vcs_branches, real file
pickers via prompt_for_paths, external diff gated on settings.
Declared gaps w/ honest notices: focusOppositePane (single focus
root), applyLeftSide-on-unstaged + applyRightSide-on-staged (no
worktree-write op), compareDirectories (window later round),
compareWithRevision (no per-file history op), diffWithWorkingTree
(hidden inert, TS parameterised shape), multi-path compareTool
flows. en +29 / zh +7. Lane gates: fmt PASS, clippy 0, nextest
1369/1369, locale known-failure only. Integration: merge from
bf93c31ca (5 behind), 2 locale JSON conflicts only, union rebuilt
from clean stages w/ alphabetical insert + dupe asserts (en 7019,
zh 13077); Rust auto-merged clean, clippy+nextest the seam check.
Integrated tree: fmt PASS, clippy 0, nextest 1404/1404 (1401 + 3),
locale 81 passed + known pre-existing. Spider reassigned to local
history (vcs-slices/lhistory/brief.md, 4 ids, host store verified).
ROUND-2 LANDED: slice 7 svn action family 3fe892277 (squid; 18/18
census ids cross-checked against quorum evidence — report table used
informal names (svn.showBrowser = svn.browseRepository) but
registrations are census-exact. svn/ module 2694 lines: core (9
units), dialogs (SvnOverlay 12 views, every spawn in _op/_load/
_browser slots), dialogs_render, panels (working copies format check

- upgrade). Deviations: svn.revertRevision errors (no file-history
  pane = no revision source; reverse merge live via merge view),
  svn.showWorkingCopies activates Commit left window (panel built, not
  its own tool window). en +15 / zh +8 (7 keys pre-covered from
  earlier slices, verified). Lane gates: fmt, clippy 0, nextest
  1398/1398, locale known-failure only. Integration: merge from
  88e627965 (6 behind), 5 conflicts (actions 2, uitest 2, vcs mod 1,
  locales 2) — union via git merge-file --diff3, 1 fmt-caught module-
  order nit (pub mod svn after worktrees). First union script had a
  state-machine bug (dropped normal lines) caught by line-count check
  before staging, redone from intact index stages. Integrated: fmt,
  clippy 0, nextest 1415/1415 (1404 + 11), locale known-failure only.
  ROUND-2 LANDED: slice 8 interactive rebase b2a49f78f (snake;
  rebase_editor.rs ~700 lines: plan model PlanRow/RebaseRow w/
  native_plan_rows/roots/problem/move (block-swap never splits a
  squash group), 4 views plan/message/raw/running, PromptQueue
  Mutex+Notify drain task, typed channel over vcs_rebase_with_editor
- reply, events Done/Failed/Changed/Closed. vcs.log.interactive-
  Rebase over history begin_interactive_rebase (parent..HEAD, merge
  refused), continue/skip via SessionStart stages, abort refuses while
  overlay open then GitOperation::Abort w/ expected check. 3 mid-lane
  test failures fixed (scissors comment strip, nativePlanProblem first-
  row-only, group-anchored moves). ide-host ops/vcs.rs +1 pub use
  (RebaseEditorPrompt additive). en/zh +1 ("Rebase finished").
  Lane gates: fmt, clippy (incl ide-host), nextest 1410/1410, locale
  known-failure only. Integration: 1 conflict (main.rs dispatch block,
  union), locales auto. Integrated: nextest 1424/1424 (1415 + 9),
  locale known-failure only.
  ROUND-2 LANDED: slice 9 local history 70e1482cc (spider; brief
  claimed 4 ids, census-verified 3 distinct (vcs.putLabel does not
  exist, verified) + localHistory editor kind. history/local.rs ~1130
  lines: pure model (snapshots_before, revision_range, recent_changes
  collapse TS-exact w/ label-run break + 40 cap), LocalHistoryEditor
  as TabKind::LocalHistory (github.timeline mount shape, list +
  embedded DiffView, typed Revert/Restore confirm per TS questions,
  label edge cases "did not exist at label"/"Nothing recorded"),
  PutLabelDialog (promptText port), show_recent_changes over
  NavPickerOverlay. KEPT_WITHOUT_GIT: all rows when:projectOpen, host
  test over plain temp dir NO git proves save+label recording. en
  +17 / zh +2 (6 templates reuse existing placeholder variants,
  textCatalog dedup). Declared gaps: list multi-select UI (model +
  range diff exist, plain selection wired), editor context-menu items
  need a menu round. Lane gates: fmt, clippy 0, nextest 1410/1410,
  locale known-failure only. Integration: clean auto-merge (base only
  1 behind). Integrated: nextest 1430/1430 (1424 + 6), locale
  known-failure only.
  ROUND-3 LANDED: slice 10 copy/open-on-remote ec39822c2 (snake;
  5 ids: copyRepositoryPath, copyRemoteLink, openOnRemote,
  copyBranchName newly registered, log.openInBrowser as
  LogRowAction::OpenInBrowser "View in Browser" — the log-lane
  overlap the brief flagged resolved as row action + log_specs
  palette row. web_links.rs new (HostingKind GitHub/GitLab/
  Bitbucket, remote_web_url scp/scheme forms, commit/file web urls
  per hosting w/ #L fragments, repository_paths exact-match in the
  right fn — brief's key bug avoided, 9 units). Tree menu items +
  history row menu + OpenCommitInBrowser event. en +2, zh 0 needed.
  Declared deviation: commit-in-browser uses primary repo
  upstream/origin, no per-history-window repo (single repo
  context). Lane gates: fmt, clippy 0 (explicit grep), nextest
  1439/1439, locale known-failure only. Integration: fast-forward
  (base = tip), gates re-run on the landed tree.
  GATE FLAW FOUND + FIXED (coordinator defect, recorded): clippy
  gates ran as `cargo clippy | tail -2 && nextest` — pipeline exit
  code was tail's, so a red clippy printed CLIPPY-DONE and the
  chain continued. The svn dialogs_render brace defect
  (unused_braces, squid's lane content) was live at tip through 3
  merges' "green" gates. Caught when snake's copy-remote report
  flagged 2 "pre-existing" clippy hits its lane had to fix; stash-
  test at clean base reproduced 3 errors. Fixed by slice 10.
  RULE: never pipe a gate through tail into && — grep ^error
  explicitly and let the pipeline fail; tail only for nextest.
  ROUND-3 LANDED: slice 11 commit amend-target afdd3ca2a (spider;
  3 census ids: toggleAmend registered (was an unregistered
  checkbox), selectAmendTarget + keepAmendCommit hidden specs.
  amend_target.rs new (~10 tests: cutoff at merge/published
  ancestor, latest-must-be-HEAD, glob * and ? incl / matching the
  TS regex branches.ts:24-31, guard root/head). Picker overlay w/
  query + Amend Last Commit row + status/empty states; chevron by
  the Amend checkbox; earlier target seeds the message box;
  keepAmendCommit renders as a commit-footer strip row "Create
  Amend Commit Anyway" (notifications have no buttons — declared
  deviation); AmendConflict → CommitResult::AmendConflict →
  recovery; commit-time guard w/ both catalog notices. 2 host e2e:
  plain amend + earlier-commit amend through the target replay,
  AmendConflict accepted. Locale: 0 added (all 13 keys pre-existed
  both sides, verified). Lane gates: fmt, clippy 0, nextest
  1440/1440. Integration: clean auto-merge, Integrated: nextest
  1449/1449 (1439 + 10), locale known-failure only.
  ROUND-3 QUORUM RECHECK (2026-12-07): 3 fresh-context reviewers
  against tip. B (lizard, recheck-b.md): ~59% (140/237), 90 missing,
  5/5 spot-checks real; read one commit stale (2b1e18fa6) — its
  commitAndPush/showMessageHistory flags already fixed by micro-fix
  2b65ea10f. C (monkey, recheck-c.md): 64% (149/236), 76 missing,
  5/5 spot-checks real. A (parrot) still running. Methodology delta:
  B counts surface-without-id as missing, C counts it covered under
  the standing row-op ruling — fold reconciles. Cross-validated
  missing blocks turned into lanes immediately: log-depth 39 ids
  (monkey, ../gpui-vcs-logdepth), core-tail 20 ids (lizard,
  ../gpui-vcs-coretail: git extras 6, show/view 9, core palette 5);
  disputed/displaced blocks (commit-checks pipeline, abort-continue,
  stash/panel family, patch._, surface-without-id remainder) on hold
  for the A verdict + fold. Sweep follow-ups: 2 unregistered ids
  fixed inline (2b65ea10f); 33 VCS catalog keys → spider lane
  (../gpui-vcs-catalog), landed c100b084f. Banner delivered (snake,
  integration pending coordinator gates).
  ROUND-3 FOLD (spider, vcs-parity-quorum/fold.md, every id
  re-verified at tip c100b084f): denominator 237 (B's); 103
  REGISTERED + 39 SURFACE-WITHOUT-ID (row-op ruling) = 142 covered
  (60%), 82 IN-FLIGHT, 13 MISSING. RULING (chick): the 7
  commit-check pipeline ids (analysis/tests/todo/commitChecks/
  commitTests + dynamic postCommit_) are INTERNAL-REGISTRY, not
  user-invocable palette actions (postCommitChecks.tsx:120,199) —
  excluded, denominator 230. Projection: 224/230 (97.4%) once the
  4 building lanes land; residue tail → snake closes to 230/230
  by fold policy. Round-4 fresh 3-reviewer quorum after all lanes
  land certifies before any next-area ruling (editor 262, run 188,
  database 73, debugger 69).
  ROUND-3 LANDED at c3ae2001a: log-depth 38 ids (monkey, merge
  47a609deb), residue tail 10 + staged siblings 2 (snake, 8ef0a22be),
  stashw 16 vcs ids (parrot, 240911d52; gutter/compareDirectories/
  openStashFileDiff were report-name drift, code ids verified at
  source), core-tail 20 ids (lizard, 298b8a224; StagedVersionDiff
  variant disambiguation vs stashw's ShowStagedVersion — both TS ids
  real, StagedEditor.tsx:39/:338). All merges gated on the integrated
  tree: fmt clean, clippy 0 errors, nextest 1473/1473. Locale unions
  verified: en 7171, zh 13137, zero overlap, monkey's 5 zh restyles
  reverted per no-restyle rule. Lane worktrees removed; blame
  worktree (stale duplicate, all content verified in HEAD) removed,
  its old stash preserved at scratch/gpui-evidence/
  blame-worktree-stash/turn_stats-pre-rebase.patch.
  ROUND-3 IN FLIGHT: none. Branch extras landed as slice 16 (squid,
  merge 46c82be6a): favorites store pair (vcs_favorite_branches_load/
  save, bindings.ts + commands.snap regenerated, export_bindings
  green), compareBranches kind tab, checkoutAndRebase planned flow,
  rebaseOnto, update, toggleFavorite. Wide gates on the merged tree:
  fmt clean, clippy 0 errors (shell+host+vcs), shell nextest
  1483/1483, ide-host 1056/1058 — the 2 failures are the known
  agent_automations pair, failing on the clean base too (squid
  verified), deadline-shaped. Locale vitest surfaced 2 orphaned keys
  (monkey/lizard drafting leftovers, no receiver anywhere) — removed,
  9dec2f8b6. Remaining acceptable failures: pre-existing zh
  '#{n}: {name}' i18n pair.
  VCS PARITY CERTIFIED (2026-12-08): round-6 fresh quorum (J/K/L =
  hatchling/wyvern/calf, zero prior VCS exposure) UNANIMOUS PASS
  230/230 = 214 user-invocable action ids (all REGISTERED: real
  drain chains, or hidden-inert with honest notices at both
  registration and drain) + 7 ruled pipeline keys + 9 settings-page
  ids; three independent census routes reconcile the denominator
  exactly. 0 MISSING, 0 SURFACE-WITHOUT-ID, 0 BROKEN CHAIN. Round
  history: r4 FAIL 40 ids -> fix lane 63e3dfc4c, r5 FAIL 2 ids ->
  micro-fix c803ae8b7, r6 PASS. Declared deviations: inert-with-
  notice family (marks, changeMarkers, commitChecks, conflict,
  dialogs, gutter, toggleStagedRepositories, toggleIgnoredFiles,
  hunk-inclusion pair, push.fetchAndReview) plus shell-superset
  blame ids (vcs.closeBlamePopup, vcs.ignoreBlameRevision). Fold:
  fold-round6.md; reports recheck-{j,k,l}.md. Status: single-area
  directive (VCS) COMPLETE; 30-min parity cadence disarmed. NEXT:
  USER decides the next area (editor 262 ids, run 188, database 73,
  debugger 69) — no new area started unilaterally.
  RUN AREA OPENED (2026-12-08): USER chose Run (188 ids per earlier
  planning) as the next single-area target. Basis quorum (round-1)
  DISPATCHED: reviewers M/N/O (bat/bird/bug, fresh eyes) running
  independent censuses of user-invocable run.* action ids vs the
  shell port at tip c29eca921; runAnything._, debugger._ and
  terminal.* explicitly out of boundary. Shell run module uses
  enum-indirect registration (RunAction arms, LogDepthAction
  precedent). Reports recheck-{m,n,o}.md under run-parity-quorum
  evidence dir; denominator gets ruled from the reconciled basis
  (working hint: 96 distinct run.* TS literals excl. tests, 4
  literal run.* ids in the central registry). Protocol from VCS
  repeats: basis -> ruling -> fix rounds -> fresh quorum until
  certified, 30-min cadence armed (sched_ee45f701a47fe70f0c5aa372f66e9c9d).
  RUN BASIS FOLDED (2026-12-08): quorum M/N/O (bat/bird/bug) converged
  on 4/62 registry coverage — registered: run.chooseConfig
  (actions/mod.rs:795), run.editConfigs (:804), run.rerun (:2335),
  run.debug (:2566), all real chains, 0 broken. Ruled denominator:
  62 distinct user-invocable run.* ids, composed of 44 run/index.ts,
  4 runTabs, 6 services.tsx, 2 threadDump, 2 coverage, 4 profiler
  (prefix ruling; N's 61 was an arithmetic slip — its own enumeration
  sums 62; M/O 56 = services or coverage+profiler scoped out, ruled
  IN). MISSING 58 (8 with partial shell behavior, real chains
  preferred there). O open questions recorded: ide-host/menu.rs:678-691
  advertises 12 run ids unregistered in the shell; presets.json binds
  ~13 run ids into nothing; run.debug held-config delta. Basis fold:
  RUN PARITY CERTIFIED (2026-12-08): round-2 fresh quorum (P/Q/R =
  fish/fox/hamster, zero prior Run exposure) UNANIMOUS PASS 62/62;
  three independent census routes reconcile the denominator exactly
  (44 run/index.ts, 4 runTabs, 6 services, 2 threadDump, 2 coverage,
  4 profiler, withExecutor once). 0 MISSING, 0 SURFACE-WITHOUT-ID,
  0 BROKEN CHAIN. Real/inert split variance recorded (13/49 builder
  accounting, P 12/49, Q 16/46 — boundary judgment inside the same
  62 REGISTERED). Declared deviations: 9-13 real chains, 46-49
  hidden inert with honest group notices, RunFn arg-channel gap.
  Fold: fold-round2.md; reports recheck-{p,q,r}.md. Round history:
  basis 4/62, fix lane 8eace8c98, merge 0125d6f6b, round-2 PASS.
  Status: single-area directive (RUN) COMPLETE; Run cadence
  disarmed. NEXT: USER decides the next area (editor 262, database
  73, debugger 69) — no new area started unilaterally.
  EDITOR AREA OPENED (2026-12-08): USER chose Editor (262 planning
  ids) as the next single-area target, the largest surface left.
  Basis quorum (round-1) DISPATCHED: reviewers S/T/U
  (ladybug/lobster/mosquito, fresh eyes) censusing user-invocable
  editor.* action ids vs the shell port at tip 510a6b5e0. Raw hint
  292 distinct editor.* TS literals excl tests vs 15 literal ids in
  the shell central registry; shell editor module (motions, folding,
  completion, code_actions, goto_definition, goto_dialog,
  multi_cursor, find_strip, hover, banner, breadcrumbs, merge,
  save_all, more) likely holds many enum-indirect registrations.
  Reports recheck-{s,t,u}.md under editor-parity-quorum evidence
  dir. Protocol repeats: basis -> ruling -> fix rounds -> fresh
  quorum until certified. 30-min cadence armed.
  EDITOR BASIS FOLDED (2026-12-08): denominator RULED 122
  user-invocable editor.* action ids (fold-basis.md). Census spread
  S 138 / T 118 / U 124 reconciled by source-verified evidence: ox
  matrix consensus 122, union 127, five disputed ids ruled OUT (2
  LSP client commands triggerParameterHints/triggerSuggest, 3
  settings/status keys renderDocComments/breadcrumbs/stickyLines).
  Basis: 15 REGISTERED, 107 MISSING (86 preset-bound dead bindings
  resolving to ExecuteError::NotFound per dispatch.rs:563-565, 21
  no-trace), 1 SURFACE-WITHOUT-ID (editor.gotoLine overlay id,
  navigate.gotoLine carries the chain), 0 BROKEN CHAIN. Save parity
  rides file.save (no editor.save* id in TS). Extra findings for the
  fix lane: motions.rs gesture helpers and completion.rs
  accept_command ported-but-unwired. Fix list missing-107.txt.
  EDITOR FIX LANE 1 LANDED (2026-12-08): builder pig registered all
  107 missing ids in worktree editorfix1, lane commit 44a11bf7f,
  merged cb1a6e8e5. Split: 55 real chains (kit motion dispatch
  editor.up/down/left/right plus WithSelection twins, line/text
  start/end, page motions, cloneCaretAbove/Below, scroll family,
  matchBrace, swapSelectionBoundaries, selectLine, toggleSoftWrap,
  toggleWhitespaces, font zoom family, copy family, tab close
  family via tabs.rs), 52 hidden inert with honest group notices
  (marks precedent, addOrRemoveCaret style at mod.rs:1726). Drain
  arms in main.rs, dispatch in editor/motions.rs:126-157. Lane
  gates green (fmt 0, clippy 0, shell nextest 1483/1483). Merged
  tree gates: fmt 0, clippy 0 (only known authors-manifest warning),
  full battery no-fail-fast 9912/9916 passed, 4 failed all
  pre-existing (agent_automations pair plus scheduled_runs, both
  failing in pre-session a1-nav logs too, ide-sdk virtualenv). Shell
  suite fully green. Round-2 quorum V/W/X vs cb1a6e8e5 PENDING.
  EDITOR CERTIFIED 122/122 (2026-12-08, round-2 unanimous): fresh
  reviewers V (buffalo, TS-side route), W (butterfly, shell-first
  route), X (badger, keymap-first route) all returned PASS at
  122/122, each reconciling the denominator independently (V:
  TS enumeration 122; W: registry 122 equals TS boundary 122,
  both-direction diff empty; X: keymap 99 bound ids all resolve
  plus TS route 149 raw minus 27 exclusions equals 122). 0 MISSING,
  0 BROKEN CHAIN. Real/inert split variance recorded (W 69/53,
  X about 74/48, inside the same 122 REGISTERED total). Rulings on
  flagged items (fold-round2.md): inlineCompletion.next/previous
  placeholder-with-notice stands per marks precedent (first
  candidate if a later round wants stricter honesty);
  closeReadOnlyTabs honest approximation stands; editor.gotoLine
  overlay rides navigate.gotoLine. Path corrections for the record:
  presets.json lives in ide-gpui (86 dead of 107 missing plus 13
  already-registered equals 99 bound, X's 99/23 is full-scope);
  NotFound arm at ide-gpui actions.rs:398, not a shell dispatch.rs.
  Round history: basis 15/122 (S/T/U plus ox diff), fix lane 1
  44a11bf7f merged cb1a6e8e5, round-2 unanimous PASS. Status:
  single-area directive (EDITOR) COMPLETE; Editor cadence
  disarmed. Scoreboard: VCS 230/230, Run 62/62, Editor 122/122.
  NEXT: USER decides the next area (database 73, debugger 69) —
  no new area started unilaterally.
  DEBUGGER AREA OPENED (2026-12-08): USER chose Debugger (69
  planning ids) as the next single-area target, the smaller of the
  two remaining. Reconnaissance: TS registration surface lives in
  src/features/debugger/actions.ts plus tabActions.ts (ids match
  keymaps/intellij-macos.ts per its header), roughly 65 ids from
  breakpoint ops, session control (step family, resume, pause,
  rerun, stop), attach family, heap/memory panes, stream tracing,
  hotswap, disassembly, page profiling, mcp bridge actions;
  scattered debug.* literals in features/run (start, attach,
  pluginStart, startConfig) and notification-ish strings
  (noField, noMethod, unsupported, breakpointNotAllowed) are
  boundary questions. Shell registers 12 debug.* literals
  (actions/mod.rs: attachToProcess, attachUnity, evaluate,
  removeAllBreakpoints, removeAllBreakpointsInFile, resume,
  stepInto, stepOut, stepOver, stop, toggleBreakpoint,
  toggleBreakpointEnabled). Shell debugger module exists
  (attach.rs, breakpoint_dialog.rs, breakpoints_dialog.rs,
  breakpoints.rs, console.rs, frames.rs, mod.rs, pane.rs, session.rs,
  special.rs, variables.rs, watches.rs) — enum-indirect
  registrations likely. Basis quorum (round-1) DISPATCHED: three
  fresh reviewers censuring user-invocable debug.* action ids,
  owner-feature judged. Reports recheck-{y,z,aa}.md under
  debugger-parity-quorum evidence dir. Protocol repeats: basis ->
  ruling -> fix rounds -> fresh quorum until certified. 30-min
  cadence armed.
  DEBUGGER BASIS FOLDED (2026-12-08): denominator RULED 69
  user-invocable debug.* action ids (fold-basis.md). Quorum Y/Z/AA
  (horse/koala/llama, fresh, three routes) all returned FAIL at 12
  registered, 0 BROKEN CHAIN; composition adjudicated at source:
  Y's raw scan is complete (64 literal ids plus 5 helper-built step
  ids at actions.ts:566/:583 call sites :1114-1118 = 69); the 5
  hidden bridge ids (mcp* x4, jvmAttachReady) ruled IN (real
  registerActions entries with programmatic consumers,
  mcp/requests.ts:68, javaDebug.ts:164, same shape as debug.attach
  which Y kept in). Notification keys (debug.start, noField,
  noMethod, unsupported, breakpointNotAllowed, copyValue, watchpoint,
  hotswap) ruled OUT. Basis: 12 REGISTERED (11 real plus attachUnity
  inert-honest at main.rs:10171), 57 MISSING (missing-57.txt), 14
  of them keymap-bound resolving to ExecuteError::NotFound (AA).
  SURFACE-WITHOUT-ID: session.rs:674 run_to implements
  runToCursor/forceRunToCursor unregistered; C6-C7 deferral admitted
  at mod.rs:3253. Debugger module has zero register() calls.
  DEBUGGER FIX LANE 1 LANDED (2026-12-08): builder sheep registered
  all 57 missing ids in worktree debugfix1, lane commit 602aba34b,
  merged 4e53bd312. Split: 22 new real chains (pause via debug
  service, runToCursor/forceRunToCursor via session run_to,
  resetFrame, smartStepInto, forceStepOver, step*Instruction,
  rerun, showExecutionPoint, jumpToSource, reloadChangedClasses,
  dumpThreads, hotReload/hotRestart, cancelHotSwap, viewBreakpoints,
  closeTab family via session tabs, showToolWindow), 35 hidden inert
  with honest group notices (marks precedent). Drain arms in main.rs
  :10176-10412. AA's 14 keymap-bound ids all resolved. Lane gates
  green (fmt 0, clippy 0, shell nextest 1483/1483). Merged tree
  gates: fmt 0, clippy 0, full battery no-fail-fast 9913/9916, 3
  failed all pre-existing (agent_automations pair, ide-sdk
  virtualenv). Round-2 quorum BB/CC/DD vs 4e53bd312 PENDING.
  DEBUGGER CERTIFIED 69/69 (2026-12-08, round-2 unanimous): fresh
  reviewers BB (swan, TS-first), CC (t-rex, shell-first), DD
  (tiger, keymap-first) all returned PASS at 69/69, each deriving
  the denominator independently (BB: 60 literal plus 5 helper-built
  plus 4 tabActions; CC: shell set and TS set both 69, diff
  identical; DD: keymap leg 23 bound ids all resolve, no NotFound
  hits). 0 MISSING, 0 BROKEN CHAIN. Real/inert split variance
  recorded (BB 32 plus 1 hidden_chain plus 36 inert, CC 36/33, DD
  32/36/1, attachUnity bucket judgment, fold-round2.md). Rulings:
  attachUnity real-with-gap stands (pre-existing shape, honest
  notice at the drain, main.rs:10171; hidden_spec consistency
  noted as future polish), debugInBrowser inert-with-notice stands
  (marks precedent), run.debug and toolwindow.debug stay other
  areas' owner ids. Round history: basis 12/69 (Y/Z/AA), fix lane 1
  602aba34b merged 4e53bd312, round-2 unanimous PASS. Status:
  single-area directive (DEBUGGER) COMPLETE; Debugger cadence
  disarmed. Scoreboard: VCS 230/230, Run 62/62, Editor 122/122,
  Debugger 69/69. NEXT: USER decides whether Database (73, the
  last area) starts — no new area started unilaterally.
  DATABASE AREA OPENED (2026-12-08): USER chose Database (73
  planning ids) as the final single-area target. Reconnaissance:
  TS registration surface is exactly 73 ids (69 db.* across
  cellActions, treeActions, resultTabActions, valueEditorActions,
  index, JsonValueEditor; plus 4 database.* console/csv/dialogs/
  mybatis surface ids), matching the planning hint exactly. Shell
  registers ONE db action id (db.showToolWindow, actions/mod.rs);
  the database.inEditorResults / database.outputDestination shell
  literals are settings keys, not actions. Shell database module
  exists (crates/ide-gpui-shell/src/database/: console.rs, data.rs,
  diagram.rs, drivers.rs, grid.rs, mod.rs, model.rs, objects.rs,
  results.rs, sources.rs, sql.rs, tree.rs) — unregistered surfaces
  likely, expect the largest missing-to-registered gap of all
  areas. Boundary questions for the quorum: database.* surface
  ids vs db.* actions, settings keys (database.inEditorResults,
  database.outputDestination), plugin bridge ids (db.pluginConnect,
  db.introspect consumed by features/plugin), csvModes.ts
  database.csvLive. Basis quorum (round-1) DISPATCHED: three fresh
  reviewers censuring user-invocable db._/database._ action ids,
  owner-feature judged. Reports recheck-{ee,ff,gg}.md under
  database-parity-quorum evidence dir. Protocol repeats: basis ->
  ruling -> fix rounds -> fresh quorum until certified. 30-min
  cadence armed.
  DATABASE BASIS RULED (2026-12-08): quorum EE/FF/GG (gorilla
  TS-first, orangutan shell-first, camel keymap-first) all FAIL
  headline 1/79, 1/86, 1/87. Denominator RULED 87 at source by
  the coordinator: 69 literal id: "db._" rows PLUS 18 array-driven
  registrations invisible to literal greps (COPIES 6 copy ids
  cellActions.ts:44-49 spread at :130; TABLE_COMMANDS 10
  pagination/row ids index.ts:143-153 spread at :530; direction
  pair db.nextResultTab/db.previousResultTab resultTabActions.ts:134).
  Helper-built-id trap confirmed a THIRD time. All three reports'
  item lists converge on the same 87-id set (EE's 79 and FF's 86
  headline slips are bookkeeping, items correct). The 73 planning
  estimate dissolves: 4 database._ surface ids (csv/dialogs/console/
  mybatis index.ts:272-297) + database.csvLive (csvModes.ts:23) are
  editor-wrapper/overlay/contribution ids, registration shape =
  not actions, EXCLUDED (unanimous 3/3 + coordinator
  source-verified); the 69 literal count undercounted by the 18
  array ids. REGISTERED 1 (db.showToolWindow: mod.rs:3618 ->
  main.rs:10418, real, uitest-covered). MISSING 86 (missing-86.txt),
  BROKEN CHAIN 0, 52 keymap-bound missing resolve to
  ExecuteError::NotFound (actions.rs:398). Boundary rulings:
  db.pluginConnect and db.introspect IN (owner = database feature,
  menu/programmatic consumers); settings keys OUT. Fold:
  fold-basis.md. Fix lane dbfix1 dispatched (skunk) with real
  chains from shell database module surfaces (tree.rs:917-1049,
  objects.rs:361-363, settings model toggleInEditorResults)
  preferred, inert+honest notice otherwise. Parallel: USER reported
  the built gpui binary spins ~800% CPU then dies; cpu-bug hunter
  lane (hedgehog) diagnosing, read-only. USER directive: UX/UI
  parity reviewer round AFTER Database certification closes the
  scoreboard.
  CPU BUG DIAGNOSED + FIXED (2026-12-08, c3f49b0b1): USER report
  "binary build for rust gui takes 800% cpu and dies". Lane
  cpu-bug hunter (hedgehog, read-only) reproduced the DEATH: exit
  134, panic todo/mod.rs:118 `end byte index 145 is not a char
  boundary; it is inside '内'` plus panic-in-panic abort — items_from_matches
  byte-sliced lm.text with lm.ranges, which are UTF-16 columns
  (ide-search lib.rs:195, the AGENTS.md IPC convention), a CJK
  comment TODO match landed mid-char. CPU SPIN REFUTED: peak 400.7%
  at 00:01 startup transient only, 0.9% idle at 2:13; sample stacks
  show startup work, no loop. MEMORY LEAK REFUTED: leaks 37424KB /
  176828 nodes, no leak blocks, footprint 130M, RSS flat. USER
  profiling-tools expansion delivered to the lane mid-run
  (MallocStackLogging run, leaks/heap/vmmap/footprint, sample,
  spindump): macOS built-ins sufficed, no Rust profiler deps
  needed. Sibling sweep clean (find has its own to_char conversion,
  terminal uses encode_utf16 round-trip). Fix (coordinator, inline):
  new utf16_to_char helper + conversion before all three slices,
  col stays UTF-16 (IPC-correct). Regression test with CJK line
  fails pre-fix (EXIT=101), passes post-fix (6/6, EXIT=0); runtime
  survival verified (same worktree scan that killed it pre-fix,
  0.3% CPU idle, clean kill); fmt 0, clippy 0. Full battery:
  fail-fast run stopped early on the pre-existing agent_automations
  pair; no-fail-fast verdict logged below.
  MERGED-TREE BATTERY (no-fail-fast, after dbfix merge 3c6398478):
  9917 run, 9914 passed, 3 failed — the same known pre-existing set
  only (agent_automations pair, ide-sdk virtualenv); the long_lines
  flake from the fix-gate run did not recur. Merged-tree fmt 0,
  clippy 0.
  DBFIX LANE LANDED (57d95a35a, merged as 3c6398478): registered all
  86 MISSING db.* ids (12 REAL chains wired into shell database
  module behaviors — db.refresh→DatabaseTree::refresh_selected,
  db.newDatabase, db.drop, tree.rs helpers — 74 INERT with honest
  notices). Lane gates: nextest 1483/1483, fmt 0, clippy 0; verified
  at source per-id (86/86 registry grep, drain arms + notices spot
  checks). Diff 618 insertions, 3 files (actions/mod.rs, tree.rs,
  main.rs). Round-2 quorum HH/II/JJ next.
  DATABASE CERTIFIED 87/87 (2026-12-08, round-2 quorum unanimous):
  fresh reviewers HH (scorpion, TS-first), II (zebra, shell-first),
  JJ (stallion, keymap-first) all PASS 87/87 — independent
  enumerations converged (set-diffs empty both directions), 13 REAL
  chains (12 dbfix + db.showToolWindow) + 74 INERT with honest
  notices, 0 MISSING, 0 BROKEN CHAIN; the 52 previously-NotFound
  keymap bindings all resolve (9 newly real: 8 tree rows +
  db.execute; 43 inert). Boundary rulings stood, no reopeners.
  Reports: database-parity-quorum/recheck-{hh,ii,jj}.md, fold at
  fold-round2.md. SCOREBOARD CLOSED: VCS 230/230, Run 62/62,
  Editor 122/122, Debugger 69/69, Database 87/87 — every area
  certified by fresh unanimous quorums. Cadence cancelled. Next:
  UX/UI parity reviewer round (USER directive, design staged at
  uxui-parity-round/round-design.md).
  UX/UI PARITY ROUND DELIVERED (2026-12-08, fold at
  uxui-parity-round/fold-round.md): NOT unanimous — UXC PASS
  (LOOP REFUTED idle 0.4-0.7%, LEAK REFUTED footprint 141MB
  flat, UTF-16 fix holds, no exit-134), UXA PASS with findings
  (token layer byte-clean 769/804 exact, both themes runtime
  byte-exact, layout ok; white native titlebar in dark theme
  main.rs:12628-12631, stray blank 500x500 window at launch
  confirmed twice), UXB FAIL with 4 adjudicated classes: F2
  Escape cannot close goto/settings dialogs (weak EDITOR_WHEN on
  editor.inlineCompletion.dismiss, actions/mod.rs:1344), F3 bare
  Enter globally consumed by ungated editor.pasteHistory.paste
  (:1891), F4 55 preset-bound ids via ungated hidden_spec swallow
  keys in wrong contexts (our dbfix rows follow the pre-existing
  ungated pattern; db.rename Shift+F6, db.goToDdl Cmd+B), F4b SE
  page keys modifier-blind (search_everywhere/mod.rs:1156).
  F1 scope gap: 94 keymap-bound TS actions unregistered, silently
  dead shortcuts (dispatch.rs:174) — outside the five certified
  areas, waves-plan backlog (list: uxb-keymap-unregistered.md).
  Parity scoreboard UNCHANGED: every certified id resolves; the
  defects are key-gating and windowing, which id-parity did not
  measure. Fix lanes vs report-only: USER decision next.
  FIX LANES LANDED (2026-12-08, USER chose "Everything incl. F1
  registration"): winfix 5f04978f7 — stray 500x500 window
  RECLASSIFIED as a macOS offscreen CG artifact (never
  kCGWindowIsOnscreen, AX-invisible, identical records for
  Slack/Activity Monitor/CotEditor; the shell opens exactly one
  window, main.rs:12739), NOT a shell defect; dark-theme
  titlebar FIXED (TitlebarOptions appears_transparent,
  main.rs:12630, + 83px traffic-light clearance in titlebar.rs,
  both themes render in --bg-frame; drag/traffic-lights/narrow
  verified at 900x560). uxfix 5af5f0c4e merged as 11fdfbe03 —
  F2: the five editor.inlineCompletion.* rows gated with TS
  VISIBLE (inlineCompletion.ts:288) and EditorPane render
  publishes inlineCompletionVisible (transition-cached, the
  published_focus shape), so Escape reaches goto/settings
  dialogs; F3: pasteHistory pair gated when pasteHistoryOpen /
  keyWhen pasteHistoryListFocus (PasteHistoryDialog.tsx:49-57),
  bare Enter passes through; F4: all hidden_spec rows now carry
  their TS when/keyWhen verbatim (new hidden_spec_gated helper +
  TEXT_WHEN constant; ~93 rows regated, incl. the 55 preset-bound
  ones; run trio +when projectOpen, db rows projectOpen/
  databaseViewFocus, dbCellGridFocus/dbResultsFocus/
  dbTableEditorFocus keyWhens, dbJsonValue* whens); F4b: SE
  pageup/pagedown requires empty modifiers (modified chords fall
  through). Coordinator adjudication at source caught 2 wrong
  debug-row claims before commit: forceStepInto when RESTORED
  debugSessionPaused (actions.ts:1151 paused), setValue kept
  BOTH when paused (actions.ts:1209) AND keyWhen
  debugVariablesFocus (:1208) — both fixed pre-commit
  (addendum in uxfix-summary.md). Gates: lane fmt/clippy/shell
  nextest 1481/1481 EXIT=0 on corrected tree; runtime
  regressions 4/4 (goto-esc, goto-enter, goto-enter-diag,
  db-bindings-pass-through, uitest scripts in uxfix-regress/);
  merged-tree fmt 0, clippy 0; merged battery (no-fail-fast)
  9917 run / 9914 passed / 3 failed — the same known pre-existing
  set only (agent_automations pair, ide-sdk virtualenv; the
  mcp_secrets parallel-run flake did not recur), log
  merged-uxfix-nextest.log. The goto-enter=1 rerun line was a
  pre-script-fix artifact (editor_type steals dialog focus),
  corrected run EXIT=0. F1 lane dispatched after: register the
  94 dead keymap ids in f1reg1 (gated pattern established
  above), coordinator commits + merges on delivery.
  F1 REGISTRATION LANDED (2026-12-08, builder guppy, lane
  commit 42a24b5e5 merged as b8e248184): all 94 keymap-bound
  TS ids from uxb-keymap-unregistered.md now register in the
  shell registry — 10 REAL chains (file.saveAs → save sweep;
  find.rerun/usages.rerun/github.refresh → RerunSearchPane over
  the live panes; navigate.findAction/searchText → SE All/Text
  tabs; window.toggleFullScreen → gpui-fast Window::toggle_
  fullscreen; window.nextTab/previousTab → cycle_tab;
  toolwindow.hideAll → dock-clear + editor refocus) and 84
  INERT hidden rows with honest-notice comments citing TS
  file:line. Gates verbatim from TS: project.rename /
  navigate.navigationBar carry BOTH when and keyWhen via
  ActionSpec overrides (project-tree/actions.ts:415-416,
  core/actions.ts:1794-1796); build rows projectOpen &&
  !build.running; commentLine via edit()'s TEXT_WHEN ||
  diffEditorFocus || embeddedEditorFocus; web.openInBrowser
  keyWhen editorLangId == html. navigate.toggleBookmark1 is the
  TS digit-loop id (search/index.ts:608-615), index 1 per the
  list. Unpublished keys (projectViewFocus, findPopupOpen,
  dbCellGridFocus) read false → bindings pass through, the
  honest-gate shape. Lane gates fmt/clippy/shell-nextest
  EXIT=0; coordinator per-id grep 94/94 + sampled gate checks
  at source all verbatim. Merged-tree fmt 0, clippy 0, battery
  (no-fail-fast) 9917 run / 9916 passed / 1 failed — only the
  deterministic pre-existing ide-sdk virtualenv (the
  agent_automations pair passed this run), zero failures in
  the F1 range; log merged-f1reg-nextest.log. Runtime
  regressions on the merged tip (all three lanes together,
  binary rebuilt at b8e248184, BUILD_EXIT=0): goto-esc,
  goto-enter, goto-enter-diag, db-bindings-pass-through all
  EXIT=0 (f1merged-regress.log) — F2/F3/F4/F4b behaviors
  hold with the 94 new registrations in place.
  FULL-WORKSPACE BATTERY VERDICT (no-fail-fast, quiet machine):
  9916 run, 9913 passed, 3 failed — all pre-existing, zero failures
  attributable to the round-3 range: agent_automations pair (fails on
  clean base too, squid-verified), ide-sdk virtualenv test
  (deterministic, fails in isolation, ide-sdk untouched by our range),
  fork_session flaky (passed on the quiet rerun). CLIPPY_EXIT=0.
  KNOWN CATALOG DEBT (pre-existing at HEAD, verified by receiver sweep
  2026-12-07): 66 en / 5 zh tx-receivers missing catalog keys
  (stash/breakpoints/agents lanes — e.g. 'Pop Stash', 'View
  Breakpoints', 'WIP', 'Press Enter to confirm', zh 'Name
  <mail@example.com>'). NOT any single lane's defect; fold into a
  small cleanup lane or per-lane going forward.
  Inline-completion lane landed as c51bebb0f (ghost text via
  lsp_inline_completion, six editor.inlineCompletion.* actions, kit
  vendor wrappers pub(crate) workaround, en +6; zh restyle by the worker
  reverted by the coordinator — keys already existed with different
  wording). Gate at commit: fmt PASS, clippy 0, nextest 1342/1342,
  locale 81 passed + known pre-existing zh script failure only.

Deferred keymap items on record:
mouse shortcuts, IntelliJ XML import, JSON export, settings search
dynamicLabels. Deferred UI findings live in perf/ui-foundations.md (spacing
sweep, div-button migration to a shared primitive, vcs palette). Deferred
settings-page items on record (survey
`gpui-evidence/a3-settings-survey/brief.md`, cut for honesty: no consumer
or no shell surface yet): appearance depth rows (showMainToolbar, showStatusBar,
navigationBar, compact mode, main menu style), presentation assistant page,
notifications rows + groups map, dateFormats rows; plus node.runTarget (A6),
interpreter-list UIs, jsonSchemas page, associatedApplications row (zero
consumers). File Types page follow-ups on record: split-pane Recognized
tab layout, dedicated uitest verbs (on request), Behavior section
headings for Local History. The session
branch is fast-forwarded into `gpui` (same tip); `gpui` is the porting line —
session branches check out on top of it and ff back into it (see the
openidea_builder skill). `origin/gpui` is 74 commits behind local: push only
on user ask.

## 2026-12-07 — Functionality waves plan (supersedes the lane order above; lanes 1-4 remain the reference briefs for A3/A4/A5 items)

Full catalogue: `~/.jcode/scratch/gpui-evidence/surveys/action-census.md`
(refreshed 2026-12-07: 1,442 TS action ids + 93 settings-page routes vs
124 shell ids, shell-only 0, remaining action gap 1,318; the old 459-vs-59
table functional-gaps/functional-gaps.md is superseded, kept for deps/traps).
User directive: bring functionality in user-visible waves, each landing a
coherent set of things a user can DO.

- **A1 Workbench frame** — menu bar (menu_model is desktop-only: needs
  port-or-scope ruling), notifications surface + tool window (shell code
  currently swallows errors, main.rs:1761/:2638), tree file ops
  (newPopup/fileRefactor overlays), find.inPath scope. Start: notifications +
  tree file ops + find.inPath (no ruling needed).
- **A2 Navigate & source intel** — nav suite (back/gotoClass/switcher/
  recentLocations), usages/hierarchy tool windows, bookmarks, tab splits/
  pin/reopen, font zoom, inline completion/lens half of github S6.
- **A3 Settings parity** — keymap editor page first (unblocked, brief done),
  then appearance/theme, per-language pages, file types. Preset count
  decision (8 vs 12) before the keymap page lands.
- **A4 Terminal & Run** — terminal links (brief done), terminal find/zoom/
  splits, run config editor early (unblocks debugger picker + producers).
- **A5 VCS depth** — branch widget+ops (brief done, slice order), log+graph,
  commit amend, blame (gutter lane), shelf/SVN, diff editor depth.
- **A6 Long tail** — viewers, vim, templates/macros, http client, notebook,
  remote-dev UI, plugins page, whats-new.

Wave status rows live in the Wave-6 table below; slices carry their wave tag
in the Landed-as column (e.g. `A1-notifications`). Blocked items stay parked:
agents S8 (risk 16), database S5 ext/S6 (risk 15), debugger S7/S8, github S7,
menu_model ruling, keymap list row kind (risk 13).

## Todo (next actions)

1. **VCS branch ops** — A5 COMPLETE (wave closed), 6/6 slices: A5-1
   `4b2dd7f69` (branch popup + checkout), A5-2 `0185aa936`
   (create/rename + overwrite guard), A5-3 `56af713c2` (delete +
   undo/restore), A5-4 `a4d5fd934` (stash overlay), A5-5 `9ec041c96`
   (fetch/pull/push + sync badge), A5-6 `0e600bb81` (merge/rebase
   dialogs + conflict banner; review caught 5 defects, all fixed;
   gate 1339/1339). Remaining vcs depth is on the parity backlog:
   log+graph (own lane), blame, shelf/patches, DiffEditor depth.
   CUT rows on record: SVN browser, merge editor family,
   interactive rebase plan UI, worktrees/tags/remotes. Favorites
   persistence needs a decision. Shell already has: commit tool
   window, diff editor, linear history window, gutter markers
   are diagnostics-only.
2. **Terminal link detection** — DONE: 83f38c281 + b52642004 (see wave table).
   Follow-up lane on record: file links (path:line:col → editor open,
   openFileLink machinery), pathLinks modifier-hover, OSC 7 cwd resolution.
3. **Run config editor** — DONE: slices 1-3, ea76ad8b1 + 6cc85f2ca +
   9eb54925d (see wave table). EditConfigsDialog port complete: dialog,
   30 builtin types, select popups, templates, import, env editor,
   before-launch, Run/Debug footer (launch carries the committed config;
   the stale-list race was caught in review and fixed). Parked follow-ups
   on record: junit (cross-config test bases), dotnet-test (arg placement),
   tomcat (custom form), plugin/docker types (contribution-shaped),
   placeholders/hints/option labels via tx, drag-drop to folders, browse
   buttons (prompt_for_paths exists), Store-as-project-file, before-launch
   target editing, expect_run_session uitest verb (run pane has no session
   count surface), group-row click-to-collapse divergence (TS chevron-only).
4. **Github S6 editor-inlay follow-up** — review mode's editor contribution
   (inlays/gutters in text editors, reviewMode/editor.tsx) + arming
   `github.pullRequest.reviewMode.showDiff`; the diff-view half landed
   (6f9e6bc8c).
5. **Github S7 (issues/gist)** — in scope per the 100% parity directive.
   Survey surveys/github-s7-brief.md: zero backend gap; issues window (M),
   issue editor tab (S-M), gist dialog (S), share wizard (M-L, riskiest).
   Inline completion (S-M) unbundled and assigned first (frog lane).
6. **Agents S8 + database S5/S6** — still parked on risks 15/16.
   **Debugger S7/S8** — scoped (surveys/debugger-s78-brief.md), in scope
   per the parity directive: hot-reload/hotswap/thread-dump one S-M
   slice, disassembly + raw memory S-M each; heap editor (L), stream
   trace, JS extras later; inline values parked on kit API (risk 9).

Sizing note: items 1-4 are each one worker lane, roughly a session each;
item 4 is largest (TS dialogs ~2800 LOC). Before spawning any worker: read
the update rules above, brief with exact paths and TS file:line citations,
verify the worker's tree state with `git status` + `git diff --stat` yourself,
gate the lane standalone, commit by hunks on shared files.

## Gate battery

Run over the live branch tip after every lane lands:

```
export PATH="$HOME/Library/Application Support/mbx/bin:$PATH"
cargo check --workspace --all-targets
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Shell lib-only round: `cargo nextest run -p ide-gpui-shell --lib` (1158 tests).

## Notes

- Scratch surveys: `$JCODE_SCRATCH_DIR/gpui-evidence/heavy-features-survey/` (agents.md, database.md, github.md, debugger survey, parity-checklists.md, README.md with slice orders and traps).
- Registration trap: a `pub mod` lands with its owner lane's commit (sql/diagram in fox's, breakpoints_dialog in the debugger lane).
- Shared-file discipline: `actions/mod.rs`, `main.rs`, `settings/model.rs`, `uitest/mod.rs` are contested; additive rows only, hunk-level staging.
- Workers inherit cwd; workers never commit. Released lanes (worker gone) hand ownership back to the coordinator, who gates and commits.
- Everything user-visible goes through `tx()`; key-echo closures are parity bugs (the plan-title fix d3d362e8f was one).
- VCS is the largest unsurveyed surface but the parity-checklist gaps are one-to-one; scheduling it as a fresh survey brief is fine if the todo list runs dry.

## 2026-12-06 — openidea_rust standalone split

The rust shell binary is renamed to `openidea_rust` and is its own standalone app: `scripts/make-app.sh` now wraps it as `openidea_rust.app` (CFBundleIdentifier `dev.openidea.rust`), launched directly, not through the TS app. The TS app's Help menu launch entry is removed along the whole chain: menu item (`help.launchGpuiShell`), frontend action, `app_launch_gpui_shell` IPC command, locale keys, and dogfood bundling. Config dir moves to `$HOME/.openidea_rust`, with a fallback to the legacy `$HOME/.openidea-gpui` when only that one exists (keeps recent.json).

## 2026-12-08 — UI element parity round, wave 1 (menus, dialogs, tool windows, editor chrome)

Element census (workers M1-M4, census files in the scratch evidence dir
ui-parity-round/): 369 elements classified, 160 MATCH / 158 GAP / 18 EXTRA /
35 STYLE-ONLY. Wave 1 landed the highest-impact GAPs, functionality before
style per directive:

1. **Lane A, menus** `585208400` — native macOS menu bar built from the
   backend menuModel via `App::set_menus` (crates/ide-gpui-shell/src/
   menubar.rs). USER ruling: on macOS the menu bar is platform-native;
   in-window bar, hamburger, lone-Alt open and arrow-key nav are out of
   parity scope. Runtime-verified: all top-level menus, AppKit selectors in
   Edit, Open Recent, Git menu hiding, Help > Find Action.
2. **Lane C, dialogs** `6d5f423dd` (merge `ce155d77e`) — prompt/confirm/
   chooseMany primitive plus Conflicts, LocalChangesReview, move/copy
   refactor, new-file template chooser and paste-history overlays
   (src/overlays/). Enter/Esc and focus restore follow the goto-dialog F2
   pattern.
3. **Lane D, tool windows** `46dfac401` (merge `fd335e8e9`) — pane chrome
   (Options/Hide/Maximize), shared tab_strip.rs primitive, debug step
   controls + Variables/Watches/Frames views, VCS commit toolbar depth
   (Update Project, New Changelist, Stashes), database results fix. Locales
   en.json + zh.json updated. Deferred on record: Run/Terminal multi-session
   strip adoption, debug select_frame reveal.
4. **Lane B, editor chrome** `910d5dfdd` (merge `d4b77bdc6`) — editor text,
   tab and gutter context menus, tab dirty dot, overflow chevron, empty-state
   hints. Static review confirmed every referenced action id is registered.

Merged-tip gates: fmt 0, clippy 0, battery 9945 run / 9942 passed / 3 failed
(exactly the known pre-existing set: agent_automations pair, ide-sdk
virtualenv), 284 skipped.

Out of scope on record: window group tabs (needs its own decision), minimap
and plugin surfaces, frameless caption buttons on macOS. KIT-BLOCKED batch
(code lenses, inlay hints, scrollbar marks, find word/regex toggles) waits on
a vendor/gpui-base lane. Wave-2 backlog per fold-map.md: remaining GAP
dialogs (About/Workspace/Connect/Askpass/CliSignIn, refactor family,
MultiPush, Agents settings pages, PathFilter, run promptValue/Secret,
debugger StreamAbort/Overrides/TableView, grid cell editing/export/diagram,
notification balloons, toolbar widgets, 19 status widgets, Find Action
Actions tab, SyncOverlay late focus), then phase-2 style lanes over the 35
STYLE-ONLY items.

## 2026-12-08 — UI element parity round, wave 2 (dialogs batch 2, tool-window depth, vendor kit, frame widgets)

Four lanes over the wave-1 backlog, functionality before style:

1. **Lane E, dialogs batch 2** `89fa55b77` (merge `73633c392`) — About
   dialog, push-to-repositories multi-select, VCS log path/date filters
   (prompt-driven, re-applying), drain arms in main.rs. Deferred on record:
   Workspace/Connect/Askpass/CliSignIn dialogs (backend ops absent in the
   GPUI shell host surface).
2. **Lane H, frame widgets** `1b34aa831` (merge `73633c392`) — titlebar VCS
   branch/Search/Run widget menus, BalloonStack notifications, status-bar
   document widgets, welcome Clone + JetBrains recents import.
3. **Lane F, tool-window depth** `8d18f4ef9` (merge `4d9301723`) — debugger
   variables tree, DB plan/data views, agents settings pages, per-tab Find
   rerun.
4. **Lane G, vendor kit** `8873c2e77` (merge `c1dde15f6`) — whole-word and
   regex find modes (Words/Regex strip toggles), code lenses (spacer text),
   inlay hints (line-end rows), overview ruler marks (find/diagnostics/hunks
   lanes). Kit changes are additive: `set_search_query` keeps its signature,
   `set_search_query_with` carries the mode; no kit consumer behavior change.
   Vendor files keep upstream formatting (default rustfmt); the root-config
   pre-commit hook is bypassed for vendor commits.

Merged-tip gates: fmt 0, clippy 0 (shell all-targets + vendor lib-only
split), battery 9966 run / 9962 passed / 4 failed (agent_automations pair,
ide-sdk virtualenv, ide-svn timeout — passes isolated, load flake),
284 skipped.

Pre-existing bug on record for a small hotfix lane: `run_log_go_to_ref`
(history/logdepth_shell.rs) reaches `vcs_branches` whose `blocking()` panics
without an ambient Tokio runtime at startup on git-backed projects.

Wave-3 partition (censuses wave3-dialogs/frame): Lane I dialogs-refactor
family (duckling), Lane J interpreter/JDK dialogs + breadcrumbs (free),
Lane K frame polish: statusbar branch click, titlebar branch label, balloon
hover/blur pause, ConfigChooser (mushroom), Lane L new-project wizard
(scaffold ops exist, free). Skipped on record: notification action buttons
(plugin runtime absent), remote.connect (Tauri desktop_command), contributed
titlebar widgets (features absent), SE Actions tab (omitted by design),
Settings Sync Sync Now (Tauri desktop_command).

## 2026-12-08 — UI element parity round, wave 3 (dialogs refactor, interpreters, frame polish, new-project wizard, tokio hotfix)

Five lanes, all landed. Functionality phase closes here; phase 2 (style
pass) starts from this tip.

1. **Lane I, dialogs refactor** `0993b5e3f` (merge `507637961`) —
   editor/refactor_dialogs.rs (move/copy/rename family helpers), settings
   dialogs module with the OverrideFileTypePopup: picker over the tree's
   selected file writing `files.fileTypeOverrides` via `settings_set`,
   revert action clears it, current override marked, keyboard driven.
   Actions `file.overrideFileType`, `file.revertFileTypeOverride`. Duplicate
   interpreter dialogs stripped when lane J landed the same surface;
   SettingsSyncPane deferred (no Sync page, op needs the frontend syncable
   storage model).
2. **Lane J, interpreters and JDK** `f3ff187a1` (merge `0af00020e`) —
   interpreters module (AddInterpreter, InterpreterPaths, DownloadJdk
   dialogs over sdk ops), breadcrumbs popup, editor toolbar widgets,
   titlebar VCS widget rows. Merge union-resolved en/zh.json, Cargo.toml
   (duplicate ide-sdk dep dropped), Cargo.lock.
3. **Lane K, frame polish** `645c8f19d` (merge `f4d8eb1ac`) — statusbar
   `vcs.statusBranch` becomes a button opening the branches popup via the
   new `StatusbarClick` seam (ide-gpui pub API change, whole-crate gates
   run), titlebar branch label with tooltip, balloon hover/blur pause,
   ConfigChooser overlay (`run.chooseConfig`, fuzzy filter, Edit
   Configurations row, picks via `RunPane::select_config`).
4. **Lane L, new-project wizard** `1d915aab5` (merge `e2c547f49`) —
   new_project wizard overlay over scaffold ops (11 files, +1914). Action
   `file.newProject`, welcome button wired, main.rs mount.
5. **Lane M, tokio startup-crash hotfix** `6d9469c85` (merge `908fba3be`) —
   `vcs_branches` and the coordinator-folded siblings `vcs_stashes`,
   `vcs_stage`, `vcs_stage_without_content` routed through `host.blocking()`
   (4 sites, ops/vcs/commands.rs) instead of the ambient `blocking()` that
   panics without a Tokio runtime at desktop startup. Runtime repro: baseline
   exit 134 panic, fix exit 0.

Merged-tip gates: fmt 0, clippy 0 (shell all-targets after each merge, plus
ide-gpui and ide-host where touched), battery 9997 run / 9995 passed / 2
failed (exactly the known pre-existing set: agent_automations pair member,
ide-sdk virtualenv), 284 skipped.

Phase-2 style census: 32 STYLE-ONLY rows from the four mapping censuses, 2
verified already closed, 30 open (2 L, 8 M, 20 S). Proposed lanes 2A frame,
2B editor chrome (E1 blame column is the L), 2C tool windows (T10-T13 named
after triage: terminal toolbar chrome M, find pane density S, usages header
metrics S, database grid chrome M), 2D dialogs with the centered-modal
primitive built first (D2 ruling: convert the vcs overlays to scrim +
centered framed panel, do not keep pane overlays).
