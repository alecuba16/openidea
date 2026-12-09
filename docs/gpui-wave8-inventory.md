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

| Lane | Worker | Branch | Scope                                                                                                                                                                                                                                                                                    | Status   |
| ---- | ------ | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| W8-1 | -      | uiw81  | Build-tools goals prompt: multi-line prompt dialog over W7-6 primitive + maven.executeGoal/gradle.executeTask routed into maven_goal_config run instead of build_tool_notice; tree menu rows same route                                                                                  | building |
| W8-2 | -      | uiw82  | VCS log lane: graph column render over graph_parents/graph_dashed (backend done, shell stubs None), users pane, log tab family (kinds per logStore.ts:115-117), compare tool-window tab over compare machinery                                                                           | building |
| W8-3 | -      | uiw83  | Editor chrome polish: context menu Rename…/Refactor/Generate/Local History/Run-Debug row wiring over refactor_dialogs.rs, Go To delta rows (Type Declaration/Related Symbol), Copy/Paste Special variants, breadcrumbs per-segment dropdown + breadcrumbsShown toggle                    | building |
| W8-4 | -      | uiw84  | Settings slice 1: VCS/Git pages + File Colors page (FileColorSettings exists) + Scopes page over NamedScope + per-option search index (search matches option labels); File Color submenu wired to the real model                                                                         | building |
| W8-5 | -      | uiw85  | Workbench/gutter polish: breakpoint + bookmark gutter tooltips (npm pattern landed), welcome gaps (row menu, plugins page contribution, more-menu rows, Remote button), project avatar file.openProject/closeProject registrations, balloon "Resolve…" row retire (moot, grep-confirmed) | building |
| W8-6 | -      | uiw86  | Agents polish: attach chips UI over FileRef model, context-meter popover, MCP/skills/memory pickers (override fields exist in home.rs:204-206), composer image attachments if the kit primitive allows, else honest defer                                                                | building |

Stays-open (named machinery, deferred to wave-9 candidates): split-editor
surface / GroupLayout (itemized 6 pieces, gates Terminal Move to Editor +
SE open-in-split), run-gutter family (fn main/tests, launchSettings,
markdown commands), completion preview panel (kit extension), review
flow, Services tool window, ICU formatter, action arg plumbing,
drag-reorder tabs, runContext resolver port, merge/diff UI family
(3-way, DirectoryCompare, ImageDiff), DB result extras, Code Style /
Color Scheme / Deployment settings models, gear submenus, TS-only
surfaces.

## Lane landings

(pending)

## Locale ledger

Base at dispatch: EN 7937, ZH 13392, 0 dups (verified at 317d4ff2d).
Unions on merge; dedupe check after every landing (last-wins values).

## Merged-tip gates

(pending; chain discipline: cancel and relaunch whenever a merge lands
mid-battery)
