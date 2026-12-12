# Wave-9 inventory board

Base: tip `508c3343e` (wave-8 closed: fmt 0, clippy 0, battery
10145/10142/3 = known environmental set, no new failures).

Wave-9 folds three censuses:

- C1 stays-open re-triage (census-w9-c1-staysopen.md): 22 rows
  re-triaged. Key reclassifications: run-gutter family BUILDABLE-NOW
  (TS regex detection, no LPS lenses; gutter machinery landed W7/W8);
  DB result extras BUILDABLE per-extra (db_table_page/db_apply_edits/
  db_explain ops wired in ide-host db.rs:439/695/753, coordinator
  ruling: the wave-8 editors freeze was a wave-8-era constraint, rhino
  long landed, lifted); split-editor buildable over the kit dock
  (coordinator kit check: gpui-component 0.12 dock exposes
  split_frame/render_split_handle/resize handles, dock.rs:60-90; the
  dock model IS the split surface); drag-reorder tabs, runContext
  resolver, Services tool window BUILDABLE. Still blocked with named
  asks: ICU formatter (ide-gpui i18n), action arg plumbing
  (registration), 3-way merge/DirectoryCompare (ide-vcs ops),
  run.deleteConfig (ide-host op), file-drop/image-pick (ide-gpui
  window extension), review flow + TODO review tabs, TS-only
  surfaces. Stale "build.executeGoal" notice string main.rs:8611
  flagged for retirement.
- C2 settings sweep (census-w9-c2-settings.md): shell 25 pages (PageId
  model.rs:15-53) vs TS ~98 builtin + 2 dynamic families; ~73 missing,
  nearly all rows over existing ide-core structs. Headline corrections
  to wave-8: Code Style is BUILDABLE (CodeStyleSettings
  editor_settings.rs:575, LanguageCodeStyle :505, mounted
  settings.rs:1608) and Deployment is BUILDABLE (DeploymentSettings +
  server/group/mapping structs remote_settings.rs:92-186); editor
  sub-pages have dedicated structs (editor_settings.rs:12-482), so all
  TS editor sub-pages are BUILDABLE-NOW. Coordinator spot-verified 12
  struct anchors at source (EditorGeneralSettings :12, SmartKeys :293,
  InlineCompletion :466, BuildSettings wf:514, DebuggerSettings wf:578,
  ActionsOnSave wf:774, VcsMappings wf:112, ShelfSettings wf:435,
  IssueLink wf:442, MarkdownSettings :1846, RustSettings :2107,
  TypeScriptSettings :2359).
- C3 chrome verify (census-w9-c3-chrome.md): Part A CLEAN. All 15
  wave-8 row groups verified registered + drained + rendered + tested at
  tip, no inert rows. Findings: locale parity miss "Project to run in"
  (execute.rs:702, en=0/zh=1, port-invented aria string), stale
  "build.executeGoal not available" fallback string main.rs:8611 (live
  arm, message now stale), 4 pre-existing en-missing keys, 5
  history-dialog body keys missing from BOTH catalogs (coordinator
  verified all 10 via json at tip). Part B: completion docs side panel
  landed in the vendored kit (completion_menu.rs:442-488; section
  rows/dividers still missing, wording narrowed); auto-apply merge
  pref GAP unchanged; run-gutter GAP (rides W9-2). Fresh sweep: 26
  never-boarded surfaces. Headline cross-cutting finding: 148 of 358
  backend menu-spec ids have no shell registry row, so the native
  menubar serves clickable rows (help.showLog, app.checkForUpdates,
  macro._, code.motions family, view.toggleZenMode, window.new,
  layout._) that error-toast on click; fix rides W9-6.

## Wave-9 lanes

All six dispatched from base 381dd9abf; workers build in ../uiw91..96,
never commit (coordinator lands).

| Lane | Worker  | Branch | Scope                                                                                                                                                                                                                                                                                                                             | Status |
| ---- | ------- | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| W9-1 | okapi   | uiw91  | Split-editor / GroupLayout over the kit dock split machinery: layout tree model, per-group tab strip + focus routing, SE Accepted{in_split} consumer, Split Right/Down + Split and Move drains, Terminal Move to Editor re-parent, editorSplit publication flip, gear view-mode picker slice                                      | landed |
| W9-2 | puffin  | uiw92  | Run-gutter family (regex target detection per TS runGutter.ts, no LSP lenses, marks + Run/Debug popup, launchSettings, markdown fence runner) + runContext/debugContext/modifyContext resolver un-hide + drag-reorder tabs                                                                                                        | landed |
| W9-3 | quokka  | uiw93  | Settings editor depth: 14 pages over editor_settings.rs structs (editor.general, .appearance, .autoImport, .breadcrumbs, .codeCompletion, .codeFolding, .editorTabs, .gutterIcons, .richTextCopy, .smartKeys, .inlineCompletion, .stickyLines, codeEditing, inlayHints flat rows) with per-option search index + round-trip tests | landed |
| W9-4 | tapir   | uiw94  | Settings build/vcs slice: build.compiler/.cmake/.toolchains/.console/.debugger/.pythonDebugger/.run/.runTargets (8 pages) + vcs.shelf/issueNavigation/mappings + editor.fileEncodings (4 pages) + FileColors/ScopesPage search labels + stale model.rs:1194 comment removal                                                       | landed |
| W9-5 | vulture | uiw95  | Services tool window (tree over run configs, Run All/Restart/Stop, badge feed, run.services.* un-hide) + DB result extras slice 1 over live ops (in-place edit + table page via db_table_page/db_apply_edits, Query Plan tab via db_explain)                                                                                      | landed |
| W9-6 | wombat  | uiw96  | App chrome completion: filter/fix 148 dead menubar rows (implement help.showLog, Keymap Reference, app.checkForUpdates, Invalidate Caches, CLI install/uninstall; map or filter the rest) + locale debt (10 keys: 1 aria, 4 stale en, 5 history-dialog bodies both files) + stale main.rs:8611 message fix                        | landed |

Stays BLOCKED (named asks, unchanged): ICU formatter (ide-gpui i18n);
action arg plumbing (registration ask); 3-way merge/DirectoryCompare
(ide-vcs ops); run.deleteConfig (ide-host op); file-drop/image-pick
(ide-gpui window extension); review flow + TODO review tabs (new
surface family, wave-10 candidate); TS-only surfaces (~110 catalog
keys).

## Wave-10 pool (deferred from this wave's censuses)

Settings: C2 D "build jvm + tools" (7), E "languages breadth" (8),
F "formatters + python sub" (7), H "general/remote" (7, incl.
deployment page + updates page), I "code style" (rows + dynamic
per-language pages; scheme copy/rename ops); Color Scheme per-key
color tree UI + import/export (data model exists, design task);
editor.inspections profile ops; python.interpreter/interpreters;
languages.dotnet; agents.chat; icon-theme dynamic pages.

Chrome: C3 L2 python family (console + packages windows), L3
build/run outputs (Build window + build.running publication,
Coverage slice, Profiler slice), L4 analysis (Inspection Results +
Duplicates windows), L5 language-support breadth (graphql, logcat,
libraries tree roots, color preview, django/jinja/rails/etc slices);
completion section rows/dividers (kit gap); quickDoc history +
doc-links; ImageDiff; auto-apply merge pref; notebook family (L,
editor kind); HTTP client execution engine; macro recorder; live
templates engine; gear theme/keymap pickers + toolbar customization
model; LSP Messages window; Ports window; NuGet window; split-diff
synced scroller.

## Lane landings

(verified at source per landing loop; em-dash grep clean on every
lane diff)

- W9-2 puffin `a253838a3` (fast-forward merge): run_gutter.rs +
  run_entries.rs (9-language regex target detection, Run/Debug popup,
  launchSettings profiles, markdown fence runner), runContext trio
  un-hidden with real drains, drag-reorder tabs (run/terminal strips).
  Coordinator caught a duplicate "Choose configuration to debug" en key
  at source before commit (values identical); a concurrent worker
  re-edit resolved to the deduped net state. 1728 tests passed in
  lane.
- W9-3 quokka `6147199ac` -> merge `0521a1bdd` (auto-merged): 14
  editor-depth pages (+1739 model.rs), 96 new en keys (71 completing
  pre-existing zh, benign pattern verified), 26 new zh keys, 0
  removed, 0 missing either side. 1705 tests passed in lane.
- W9-1 okapi `a9e001689` -> merge `4c032eedc` (auto-merged): splits.rs
  GroupLayout tree + 12 drain arms, SE in_split routing, editorSplit
  publication flip, gear View Mode rows, zen/distraction-free layout
  swap, terminal moveToEditor (terminal/editor.rs + take_session,
  PTY survives), TabKind::Terminal. 1717 tests passed in lane.
- W9-4 tapir `a7676cbe0` -> merge `1ccddc8bf` (model.rs enum/title/
  page_list/test conflicts union-resolved; merged counts 53 pages,
  6 editor hits): 8 build pages + VcsShelf/VcsIssueNavigation/
  VcsMappings + FileEncodings (build_pages.rs, vcs_pages.rs),
  FileColors/Scopes search labels, stale model.rs:1194 comment
  removed. 1716 tests passed in lane.
- W9-6 wombat `dc023a526` -> merge `a3a83be3d` (locale tails
  union-resolved): install_app_chrome registers all 142 unregistered
  menu-spec ids (11 real actions: Quit, ShowLog, CheckForUpdates,
  KeymapReference overlay, InvalidateCaches, InstallCli/UninstallCli,
  ToggleTheme, OpenSshSettings + 90 honest hidden rows; new
  every_menu_spec_id_is_registered test), stale build.executeGoal
  message fixed, 10-key locale debt landed (coordinator follow-up:
  first report missed the debt keys, second pass added all 10,
  verified at source). 1883 tests passed in lane.
- W9-5 vulture `c2070f0b4` -> merge `653ad901d` (en tail
  union-resolved): run/services.rs Services tree + Run All/Restart/
  Stop + badge feed + BottomWindow::Services wiring, run.services.*
  un-hidden with drains; DB extras slice 1 (EditingCellState
  in-place cell editing, Copy Rows as CSV RFC 4180). 1887 tests
  passed in lane.
- Stack fixes by coordinator: duplicate active_editor_path helper
  renamed to active_tab_path (W9-1 vs W9-2 collision, commit
  `1c5659ccc`); bindings.ts regenerated for the wave-7
  pinned_configs struct (`264cd9ee6`) that had never been regen'd
  (battery export_bindings test had been silently rewriting the
  working tree).

## Locale ledger

Base at dispatch: EN 7986, ZH 13399, 0 dups (verified at 508c3343e).
Unions on merge; dedupe check after every landing (last-wins values).
At close (653ad901d): EN 8215, ZH 13457, 0 dups. Lane locale
additions verified parsed-only per landing (en additions checked for
lane-zh/TS-zh presence; nothing removed on any merge).

## Merged-tip gates

On close tip 653ad901d: cargo check 0, fmt 0, clippy 0 on both
ide-gpui-shell and ide-gpui. Closing battery `--workspace
--no-fail-fast`: 10209 run, 10206 passed, 3 failed, 284 skipped;
the 3 are the known environmental set (agent_automations pair,
ide-sdk virtualenv), identical to the wave-8 baseline, no new
failures, no flakes (+64 tests vs the wave-8 close). The
intermediate 2-lane battery on 0521a1bdd ran first (10172/10169/3
plus long_lines_stay_fast, which passed isolated 1/1, load flake).
