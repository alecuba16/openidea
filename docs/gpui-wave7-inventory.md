# Wave-7 inventory board

Base: tip `36ffdcf7b` (wave-6 closed: fmt 0, clippy 0, battery
10082/10085, 3 failures = known environmental set).

Wave-7 folds three censuses:

- C1 deferred re-triage (census-w7-c1-deferred.md): 33 rows re-grepped
  at tip; 15 buildable now; 3 newly unblocked (SE Endpoints tab via W6-2
  model, provider icons via kit PopupMenuItem::icon, TODO Changelist via
  vcs/changelists.rs); key find: dotted run.* when-clause keys registered
  but never published by publish_context_keys.
- C2 fresh surfaces (census-w7-c2-surfaces.md): settings 18 pages vs 60+
  TS (L), welcome groups/row menu/plugins page (M), DB console defers
  (M), VCS log graph/log tabs/comparison tree (L), agents inline diff
  cards/attachments/thought rows (M).
- C3 editor chrome (census-w7-c3-editorchrome.md): gutter glyph tooltips
  zero at source, breadcrumbs per-segment dropdown, statusbar pickers
  display-only, editor context menu Go To rows, sticky quick-doc popup.

| Lane | Worker | Branch | Scope                                                                                                                                                                                                                         | Status           |
| ---- | ------ | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- |
| W7-1 | stag   | uiw71  | Run/gutter polish: gutter tooltips + per-row Run/Debug menu, PM detection (lockfile/packageManager), config matching (scriptConfigIds), dotted run.* context key publication, chooser pin persistence, vim target labels      | landed 8fbc3405c |
| W7-2 | elk    | uiw72  | SE + structure polish: SE Endpoints tab (endpoints model landed), File Structure popup checkboxes + narrow-down toggle                                                                                                        | landed db9ec9852 |
| W7-3 | bear   | uiw73  | TODO/vcs bridge: Changelist chooser UI over vcs/changelists.rs (ChangelistState), Changes scope per-changelist filter                                                                                                         | landed 642d5aa5a |
| W7-4 | bison  | uiw74  | Build-tools extension: Gradle arm (BuildToolKind::Gradle), build_tools tree context menu (Run/Debug config, Edit Configuration…) over selected_node/selected_pom                                                              | landed a61d29e49 |
| W7-5 | falcon | uiw75  | Agents stream polish: provider icons in menus (kit .icon()), Tool EditCard inline diff lines, ThoughtEntry row render, TurnRail, session FindBar                                                                              | landed 1cf4d49d1 |
| W7-6 | otter  | uiw76  | Overlays/DB polish: multi-line prompt primitive (stack-trace dialog), DB Schemas/Options dialog tabs, empty-editor Navigation Bar + drop hint rows, workspace connect arm verify, statusbar encoding/EOL/indent click pickers | landed 317d4ff2d |

Stays-open (named machinery, not dispatched): split-editor surface /
GroupLayout (right-split, Move to Editor, Split Right/Down), Services
tool window, review flow, action arg plumbing, ICU formatter,
drag-reorder, file-color model, Settings L-family (60+ pages),
VCS log graph + log tabs + comparison tree, agents image attachments,
TS-only surfaces (~110 catalog keys).

## Lane landings

| Lane | Lane commit | Merge     | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ---- | ----------- | --------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| W7-3 | 04dc74389   | 642d5aa5a | ChangelistBar (2+ lists gate, active-list default per TodoView.tsx:115/297-322), per-list file counts, per-changelist Changes filter via list_of, set_changed_paths now (path, rel) rows, new test changed_paths_set_cuts_per_changelist; 2 em dashes fixed at source before commit; lane gates fmt 0 / clippy 0 / nextest 1644; no new locale keys or action ids                                                                                                                                                                                                                                                          |
| W7-4 | fafe10113   | a61d29e49 | Gradle arm complete: GradleNode tree (project/tasks/group/task + run-configs per model.ts:167-356), gradle.* action family (10 ids), right-stripe Gradle slot, tree context menu (Run/Debug '{name}', Edit Configuration…, pom/build-file rows, Copy Coordinates) per BuildToolView.tsx:398-474, 4 new tests; locale +4 ZH/+14 EN net, 11 ZH tail dups removed at 93176faac (values identical, c89005180 precedent); lane gates fmt 0 / clippy 0 / nextest 1647                                                                                                                                                            |
| W7-2 | 061e5e201   | db9ec9852 | SeCategory::Endpoints (7th tab, matchRoutes scoring 1000/900/700/600/500/300 per routes.ts:34-90, ENDPOINT_LIMIT 20 + has-more note, accept opens declaration), File Structure picker toolbar checkboxes (Show fields/non-public/inherited, Narrow down) + narrow_outline walk (outline.ts:159), Esc-clears-filter-first, StructureOptions.narrow_down default on; en.json "Structure actions" parity key (zh had it, en missing); lane gates fmt 0 / clippy 0 / nextest 1647                                                                                                                                              |
| W7-1 | d540a437a   | 8fbc3405c | npm gutter hover tooltip (window.set_tooltip over kit hit_test) + right-click per-row Run/Debug menu (npmGutter.ts), PM detection (configured > packageManager field > lockfile, PACKAGE_MANAGERS), script_config_for/ids match (npm:{name}/{pkg}:{name}/{dir}:{name}), run.canRerunFailed/updatableRunning/flutterHotReloadable/jvmRunning published at main.rs:1975-1981, chooser pin persistence (RunSettings.pinned_configs + PinToggled drain), target_labels resolve target:<id> (PythonStatus.tsx targetLabel); lane gates fmt 0 / clippy 0 / nextest 1649                                                          |
| W7-5 | 11f24a6c6   | 1cf4d49d1 | agents/icons.rs provider_icon (~46 brand SVGs, hermes-* rule, sparkle fallback) wired into home picker + titlebar menu, Tool EditCard diff chips +N/-N + inline unified diff (diff_inserted/diff_deleted), Thought row (thought_preview per toolEntries.tsx:29), FindBar ({i}/{n} stepper, Escape/Enter, FindInConversation drain), TurnRail (3+ turns, accent tick, jumpToTurn); +5 EN keys (zh pre-existed, TS-matched); 1 em dash fixed at source; lane gates fmt 0 / clippy 0 / nextest 1649                                                                                                                           |
| W7-6 | 5230c90af   | 317d4ff2d | Multi-line prompt variant (overlays/prompt.rs, stack-trace dialog uses it), DB Schemas + Options tabs over source_dialog.rs (SSH/SSL + Advanced stay deferred, L machinery), empty-editor Navigation Bar row wired (nav_bar overlay exists) + drop hint row, workspace connect arm code-walk verified (no live server in lane), statusbar encoding/EOL/indent click pickers; +27 EN keys (zh pre-existed, spot-verified); lane gates fmt 0 / clippy 0 / nextest 1647; textCatalog baseline 4 failures pre-existing at tip (placeholder-mismatch keys + 125 stale entries from earlier waves, verified by run before merge) |

## Locale ledger

Base at dispatch: EN 7892, ZH 13390, 0 dups (verified at 36ffdcf7b).
Unions on merge; dedupe check after every landing (last-wins values).
After W7-5 merge (tip 1cf4d49d1): EN 7909, ZH 13392, 0 dups in both
files (raw-text scan); W7-4 union left 11 ZH + 1 EN tail dups that the
base already carried, removed at 93176faac with values identical.

## Merged-tip gates

(pending; chain discipline: cancel and relaunch whenever a merge lands
mid-battery)
