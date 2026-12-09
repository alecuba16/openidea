# Wave-8 inventory board

Base: tip `317d4ff2d` (wave-7 closed: fmt 0, clippy 0, battery
10110/10107, 3 failures = known environmental set).

Wave-8 folds three censuses:

- C1 deferred re-triage (census-w8-c1-deferred.md): 30 rows at tip,
  11 buildable now, 2 newly unblocked (goals prompt via W7-6
  multi-line prompt; balloon "Resolve…" moot), VCS log graph is
  render-only (ide-vcs computes graph_parents/graph_dashed at
  lib.rs:248-281; shell stubs them None).
- C2 settings families (census-w8-c2-settings.md): TS ~98 builtin
  pages vs shell 18, ~80 missing; ~75 are rows over existing ide-core
  structs; only Code Style / Color Scheme / Deployment need new
  models; search matches titles not option labels. Reconciled: the
  File Colors model EXISTS (FileColorSettings, settings.rs:1146) so
  that page is buildable (C1's blocked verdict stale on this row).
- C3 editor chrome (census-w8-c3-chrome.md): Part A CLEAN (all 13
  wave-7 items wired at tip, no inert rows; indent picker writes
  Global scope only, noted); Part B: PARTIAL 6, GAP 3 (completion
  preview panel needs kit extension; auto-apply merge pref; run-gutter
  family).

| Lane | Worker | Branch | Scope                                                                                                                                                                                                                                                                                    | Status |
| ---- | ------ | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| W8-1 | puma   | uiw81  | Build-tools goals prompt: multi-line prompt dialog over W7-6 primitive + maven.executeGoal/gradle.executeTask routed into maven_goal_config run instead of build_tool_notice; tree menu rows same route                                                                                  | landed |
| W8-2 | lynx   | uiw82  | VCS log lane: graph column render over graph_parents/graph_dashed (backend done, shell stubs None), users pane, log tab family (kinds per logStore.ts:115-117), compare tool-window tab over compare machinery                                                                           | landed |
| W8-3 | ibex   | uiw83  | Editor chrome polish: context menu Rename…/Refactor/Generate/Local History/Run-Debug row wiring over refactor_dialogs.rs, Go To delta rows (Type Declaration/Related Symbol), Copy/Paste Special variants, breadcrumbs per-segment dropdown + breadcrumbsShown toggle                    | landed |
| W8-4 | quail  | uiw84  | Settings slice 1: VCS/Git pages + File Colors page (FileColorSettings exists) + Scopes page over NamedScope + per-option search index (search matches option labels); File Color submenu wired to the real model                                                                         | landed |
| W8-5 | raven  | uiw85  | Workbench/gutter polish: breakpoint + bookmark gutter tooltips (npm pattern landed), welcome gaps (row menu, plugins page contribution, more-menu rows, Remote button), project avatar file.openProject/closeProject registrations, balloon "Resolve…" row retire (moot, grep-confirmed) | landed |
| W8-6 | seal   | uiw86  | Agents polish: attach chips UI over FileRef model, context-meter popover, MCP/skills/memory pickers (override fields exist in home.rs:204-206), composer image attachments if the kit primitive allows, else honest defer                                                                | landed |

Stays-open (named machinery, deferred to wave-9 candidates): split-editor
surface / GroupLayout (itemized 6 pieces, gates Terminal Move to Editor +
SE open-in-split), run-gutter family (fn main/tests, launchSettings,
markdown commands), completion preview panel (kit extension), review
flow, Services tool window, ICU formatter, action arg plumbing,
drag-reorder tabs, runContext resolver port, merge/diff UI family
(3-way, DirectoryCompare, ImageDiff), DB result extras, Code Style /
Color Scheme / Deployment settings models, gear submenus, TS-only
surfaces. Lane deviations feeding wave-9: compare tool-window is a
single replaceable Compare tab (TS allows multiple comparisons,
compareTool.ts multi-tab family); commit-graph node dots are stroked
circles (no hollow-vs-filled HEAD differentiation, PathBuilder has no
fill on that surface); W8-6 composer image attachments deferred (kit
primitive gap, per lane summary).

## Lane landings

All six lanes landed from base 317d4ff2d; merges stacked in lane order
below, each verified at source (diff review + em-dash grep un-piped),
compile check `cargo check -p ide-gpui-shell` after every merge:

- W8-1 puma `ccbf5b817` -> merge `da1c687a0`: Execute Maven Goal /
  Gradle Task popup (build_tools/execute.rs, 12 tests), notice routing
  replaced with real `execute_config` runs.
- W8-3 ibex `f3b48c23d` -> merge `bcf025a5d`: context menu rows
  (Rename..., Refactor, Generate, Local History, Go To delta),
  Copy/Paste Special, breadcrumbs per-crumb dropdown +
  `breadcrumbsShown` toggle.
- W8-4 quail `27922b343` -> merge `5c0709f9a`: VCS/Git settings pages,
  File Colors page + submenu wiring, Scopes page (scopes_page.rs),
  per-option search index.
- W8-5 raven `a2a907f74` -> merge `f74bc26d0`: breakpoint/bookmark
  gutter tooltips, welcome gaps (plugins page, row menu, more-menu,
  Remote), open/closeProject actions, Resolve row retire.
- W8-6 seal `aeff940e2` -> merge `0ac2035fe`: attach chips,
  context-meter popover, MCP/skills/memory pickers (pickers.rs).
- Stack dedupe `29a2e70d5`: 3-way stack introduced 16 EN + 2 ZH dup
  keys; ZH "Scopes actions" kept TS-correct value, rest identical.
- W8-2 lynx `23c001f7d` -> merge `453dcb121`: log graph column
  (history/graph.rs, graph_paint.rs over graph_parents/graph_dashed),
  users pane, log tab kinds, compare tree (vcs/compare.rs); en tail
  conflict resolved by union (+5 keys).

## Locale ledger

Base at dispatch: EN 7937, ZH 13392, 0 dups (verified at 317d4ff2d).
Unions on merge; dedupe check after every landing (last-wins values).
At close (453dcb121): EN 7986, ZH 13399, 0 dups (raw-text scan + json
set-diff). Completing one side of a pre-existing single-file key is the
benign pattern (verified against TS catalog each time): W8-2 added 5
en keys whose zh values pre-existed; W8-6 completed 27 en entries.

## Merged-tip gates

On close tip 453dcb121: fmt 0, clippy 0 (ide-gpui-shell),
cargo check 0. Closing battery `--workspace --no-fail-fast`:
10145 run, 10142 passed, 3 failed, 284 skipped; the 3 are the known
environmental set (agent_automations pair, ide-sdk virtualenv),
identical to the wave-7 baseline (10110/10107/3), no new failures
(+35 tests from wave-8 lanes). The 5-lane battery on 29a2e70d5 was
canceled per chain discipline when W8-2 landed mid-run.
