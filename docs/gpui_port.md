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

| Slice                                                                                       | Status      | Landed as                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| debugger S1-S4 (actions/keymap, gutter+conditions, watches, frames/run-to-cursor)           | Done        | 504fb6174, 340f11f69, 9d94a6e62, 4cdbb1b73                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| debugger S5-S6 (attach popup, exception/function/data breakpoints)                          | Done        | b15c95811 (attach popup + config chooser), 9d94a6e62 (exception filters + watchpoints)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| debugger C6-C7 (View Breakpoints dialog)                                                    | Done        | 0a2985f86                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S1-S2 (lifecycle actions + composer send/prompt)                                     | Done        | b893b99d7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S3 (interruption control)                                                            | Done        | 728a7f05b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S4 (changes review depth: rollback + branch checkout)                                | Done        | 728a7f05b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S5 (MCP registry+skills+plugins marketplace+custom agents)                           | Done        | 8417b4fdc                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S6 (automations editor+schedules)                                                    | Done        | ef79fd61a                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| agents S7 (assets, external/import, HomeEditor, unread)                                     | Done        | 10affe420 (external_sessions/import/base_text in assets.rs; unread badge main.rs:1027; home.rs HomeEditor port)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| agents S8 (aux task windows + login/CLI PTY)                                                | Blocked     | risk 16 (aux-window ruling), survey agents.md S8                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| database S1-S4 (catalog/DDL, results tabs+explain, transactions, data editing)              | Done        | d901e392d, 9c395e297, 856a07b49                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| database S5 (source dialogs: JDBC profiles, ducklake, tunnel approve)                       | Partial     | drivers landed (65e0a0a3f); external-tunnel/desktop-only portion blocked on risk 15                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| database S6 (export/dump tooling)                                                           | Blocked     | risk 15 (10 desktop-only ops in src-tauri db.rs)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| database S7 (editor execution marks + console run state)                                    | Done        | b431fd213                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| database S8 (sql lexer/reformat/unsafe + ER diagram)                                        | Done        | a1229295e                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| database S9 (console pane wiring + explain flow)                                            | Done        | b23412435 + d3d362e8f (plan title i18n fix)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| database settings page                                                                      | Done        | c783f709b                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| github S1-S5 (gate, list depth, timeline, PR create, changes tree)                          | Done        | 243111eef, 7d3d627fd, 146039b9e, f53dcde51                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| github S6 (review-mode editor wiring)                                                       | Done        | 6f9e6bc8c (ReviewHook wired into the diff view: open_pr_file_diff + rail + actions; editor-inlay half is a separate slice)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| A1 notifications + tree file ops + find.inPath                                              | Done        | 0a414e118 (NotificationStore + tool window + stripe badge; tree context menu New/Rename/Delete/Copy path over fs_create_file/fs_create_dir/fs_rename/fs_delete; find.inPath directory scope; 20 locale keys en+zh)                                                                                                                                                                                                                                                                                                                                                                                                      |
| A2 nav suite (back/forward, gotoClass/gotoSymbol, switcher, recentLocations, fileStructure) | Done        | 0a414e118 (NavHistory caret ring cap 100; NavPickerOverlay reusing SE popup machinery; nav_history.record on SE accept, picker accept, definition goto; presets already carried the bindings)                                                                                                                                                                                                                                                                                                                                                                                                                           |
| A2 usages + hierarchy (find.usages/showUsages ⌥F7/⌥⌘F7, type/call hierarchy ⌃H/⌃⌥H)         | Done        | 0f93e3c40 (usages/mod.rs: UsageRow grouping, summary plurals, ReferencesIncomplete note; hierarchy/mod.rs dialog with Supertypes/Subtypes; caret_context word extraction; 12 tests; locale template collision with existing "No usages of '{name}'" resolved by reuse)                                                                                                                                                                                                                                                                                                                                                  |
| A2 remainder: bookmarks + tab depth + IDE zoom                                              | Done        | 54b682236 (bookmarks model+picker+tool window+gutter provider per store.ts, 0-based lines; PinTab/ReopenClosedTab ring 50/closeOthers/closeAll per tabs.ts, pinned exempt from close-others; ZOOM_STEPS+nextZoom verbatim, with_zoom scales theme fonts, ZoomChanged rides the settings commit flow; +19 shell tests, 11 en keys, zh already carried them)                                                                                                                                                                                                                                                              |
| A3 keymap page (preset decision: 12)                                                        | Done        | 08b40d0a1 (visualstudio+resharper pairs into presets.json via the gen script, PRESET_ORDER 12, welcome titles, twelve_presets test) + c263bd8b4 (keymap_page.rs 2747 LOC: resolve/tree/conflicts/shortcut-query core, preset Select + gear menu Duplicate/Rename/Restore/Delete, search + by-shortcut toolbar, capture dialog w/ dispatcher suspend + 1200ms chord, live apply via BindingTable.with_overrides, keymapOverrides/customKeymaps persistence, 7 uitest verbs, format_binding + WhenExpr Display; +23 tests, 16 en keys zh all present; mouse shortcuts + XML import + JSON export deferred per brief gaps) |
| A3 remainder: File Types page + Local History + language pages                              | Done        | 60183fb28 (file_types_page.rs 701 LOC: fileTypes.ts diff port effective/add/remove/apply_pattern_edit/hashbangs + tidy, Recognized/Ignored tabs w/ filter + modified badge, settings_set Global commits + settings_updated refresh; localHistoryDays 1-365 / localHistoryMaxMb 16-16384 rows on Behavior; Python/Java/JavaScript Runtime/Go row-pages w/ enum validation + scope split, jdtls trio Global, runTarget+associatedApplications skipped on record; page list 8→13, uitest titles now derived; +29 tests, en +20 keys zh +7 additive)                                                                        |
| A4 terminal links: OSC 8 + URL click                                                        | Done        | 83f38c281 (OSC 8 parse w/ rejoin, Cell.link ids + Grid.links table, links.rs URL detection + trim_url, TerminalPaneEvent::OpenUrl, hover underline + pointer, opener in main.rs w/ https? gate + Cannot open link notice, 3 uitest verbs click-intercepted) + b52642004 (fixes from review: find_url_spans_in_row cell-column spans CJK-safe, single detection pass per row, file:// deferred to file-links lane; 1255 tests)                                                                                                                                                                                           |
| A4 run config editor slice 1: dialog + save + 6 types                                       | Done        | ea76ad8b1 (run/config_types.rs 717 LOC type table + command_line + parse/format args w/ 11 tests, run/edit_dialog.rs 458 LOC pure core tree/move/validate/user-projection w/ 10 tests, run/edit_dialog_ui.rs 895 LOC overlay sidebar+form+toolbar+footer, run.editConfigs action, user-only projection + removed_detected_ids through run_save_configs (store.ts:699 trap), reload_run_configs, 8 uitest verbs, e2e uitest on fixtures/rust-app caught a stale set_field bug fixed at source, en +26 keys zh +4 additive; 1276 tests)                                                                                   |
| A4 run config slice 2: builtin types + select popups                                        | Done        | 6cc85f2ca (config_types.rs 6->30 builtin kinds ported from *Types.ts w/ Checkbox + VisibilityFn (gradle/maven forked-JVM fields) + set_env (flask), ~26 new command_line arms, select dropdowns real popups w/ focus-visible + commit-on-pick, 2 bug classes fixed while testing (value-as-key args drops across 8 arms, defaults merge point), 12 new tests, e2e python select->module->save uitest, en +52 keys zh +2 additive; 1287 tests)                                                                                                                                                                           |
| A4 run config slice 3: templates + import + env + before-launch + footer                    | Done        | 9eb54925d (templates mode over run_templates/run_save_templates w/ EditMode + Modified tag + apply_template on Add (types.ts:773-851), import links vscode/jetbrains via ide_run::import_configs w/ skipped-summary notice, env editor overlay key/value rows, before-launch rows 7 kinds, Run/Debug footer w/ launch carrying the committed RunConfig (review caught stale-list race: Save async, Launch read pre-save pane list -> silent no-op; fixed to run_temporary/debug start on the in-hand config + committed-value unit test), 12 uitest verbs, en/zh +15 keys w/ 6 zh exact-dup removals; 1295 tests)       |
| github S7 (issues tool window + share/gist)                                                 | Not started | scope candidate, survey github.md S7                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Perf audit (busy loops, leaks, live CPU) + UI foundations audit (2026-12-07)                | Done        | verdicts: PASS on 800%-CPU (idle 0.1%, RSS flat ~200MB, 73 threads; perf/report.md); UI mostly well set (0 hardcoded colors, tx used, focus machinery tested; perf/ui-foundations.md). Fixes: 7565263f5 (agents drain drop-exit, Notify-wake terminal/run drains, NotificationStore cap 200) + c9cba8db3 (tab close real button, tx-wrap automations/settings, tree focus ring)                                                                                                                                                                                                                                         |
| welcome 5-6                                                                                 | Done        | 1cd70f8a3                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| debugger S7/S8 (JVM heap/memory, language-specific)                                         | Blocked     | survey scope question, doc :316-321                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

## Wave-6 parity checklists (survey `parity-checklists.md`)

| Surface          | Gaps listed by the survey                                                                                                                                                                             | Status      |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| run              | config editor (EditConfigsDialog/ConfigForm/ConfigChooser), runList/applySettings/attach/test reports, producers, services pane rows, Tomcat/JVM panels, test tree, console links/filters, remote run | In progress |
| vcs              | branch ops (create/checkout/rebase/stash/shelf/push/pull), log+graph, blame, shelf/patches, SVN browser, BranchWidget, commit amend/recent messages/author override, DiffEditor depth                 | Not started |
| settings         | keymap editor page, appearance/theme pages, per-language pages, fileTypes, list row kind (risk 13)                                                                                                    | Done (A3)   |
| terminal         | link detection (OSC 8 + URL click), font zoom, find-in-terminal, scrollback setting, splits verify, shell-integration marks                                                                           | In progress |
| problems/history | not surveyed (small surfaces)                                                                                                                                                                         | Unverified  |

## Resume state (updated every session end)

Last session ended clean: tree clean at `9eb54925d` (A4 run config
editor complete: slices 1-3 landed ea76ad8b1 + 6cc85f2ca + 9eb54925d
dialog/save/30 types/templates/import/env/before-launch/footer w/ launch
race fixed; terminal links b52642004 before that), swarm empty. Next:
A5 VCS (todo item 1, no brief yet) or A4 leftovers (run-list depth, todo
item 5). Deferred keymap items on record:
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

Full catalogue: `~/.jcode/scratch/gpui-evidence/functional-gaps/functional-gaps.md`
(user-action gap table, 459 TS action ids vs 59 shell ids, deps and traps).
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

1. **VCS branch ops** — A5, 6 slices per the fresh survey brief:
   `~/.jcode/scratch/gpui-evidence/vcs-survey/brief.md` (verified: zero
   backend gaps, all cuts are frontend-depth). Slice 1 (branch popup +
   checkout, S) IN PROGRESS; then create/rename (S-M) → delete+undo (S) →
   stash (M) → fetch/pull/push (M, first streaming seam outside run) →
   merge/rebase plain (M). Shares: A5-1/2/3 one BranchWidget popup, A5-5/6
   the vcs_operation streaming seam. CUT rows on record: SVN browser,
   merge editor family, interactive rebase plan UI, worktrees/tags/remotes.
   Deferred-flagged: log+graph (own lane), blame, shelf/patches, DiffEditor
   depth. Favorites persistence needs a decision. Shell already has:
   commit tool window, diff editor, linear history window, gutter markers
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
5. **Github S7 (issues/gist)** — after maintainer scope ruling; lowest value
   per survey.
6. **Agents S8 + database S5/S6 + debugger S7/S8** — parked on risks 15/16
   and the scope question; revisit after maintainer rulings.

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
