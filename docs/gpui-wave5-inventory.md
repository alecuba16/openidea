# Wave-5 inventory board

Base: tip `e898c63d2` (wave-4 closed: fmt 0, clippy 0, battery 10025/10030,
5 failures all environmental, isolated rechecks green).

Wave-5 folds the web UI census (`~/.jcode/scratch/gpui-evidence/webui/webui-census.md`)
plus wave-4 deferred items into 7 builder lanes with disjoint primary file sets.

| Lane | Worker | Branch | Scope                                                                                                                                                                                             | Status                                                                      |
| ---- | ------ | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| W5-1 | lion   | uiw51  | Editor Tab Actions menu (Add Bookmark, Pin, Close family, Split family, Open In, Compare, Copy, Rename, Send to Agent, Override File Type, File Color, Local History, Git, Configure Editor Tabs) | landed: lane 13508fb6b, full tab menu + TabMenu action family               |
| W5-2 | wolf   | uiw52  | Commit tool window (Amend, Stash, Commit and Push, Unversioned Files toggle, files count)                                                                                                         | landed: lane 20005b81d, items already implemented, file-count wording added |
| W5-3 | horse  | uiw53  | Notifications panel (timeline, model picker, Clear All, event log entries)                                                                                                                        | landed: lane e8c3abf6e, timeline + times + model chip                       |
| W5-4 | koala  | uiw54  | New Agent Task dialog + Choose Agent menu                                                                                                                                                         | landed: lane 955e87d78, New Task tab + Choose Agent menus                   |
| W5-5 | llama  | uiw55  | Status bar interpreter picker + Vim widget                                                                                                                                                        | landed: lane 97fb5636c, interpreter widget/popup real                       |
| W5-6 | mouse  | uiw56  | Terminal tab rename/split (W4-7 deferred)                                                                                                                                                         | landed: lane 59c87a1e2, rename real, splits real/inert split                |
| W5-7 | otter  | uiw57  | Menubar i18n + stale catalog sweep (C6 remainder)                                                                                                                                                 | landed: lane c1cc528ab, 257 keys routed, 125 catalog-only                   |

## Lane landings

- W5-2 lane `20005b81d`, merge clean. Census items were already implemented by
  earlier waves; the real GAP was the group-header count wording, now
  "1 file"/"{n} files" via `file_count_parts` (vcs/mod.rs).
- W5-7 lane `c1cc528ab` -> merge `ccb761a65` clean. Menubar labels route through
  the catalog (257 keys added), 125 stale keys catalog-only, ICU-select zh
  fallback documented.
- W5-4 lane `955e87d78` -> merge `8fb553561` clean. New Task tab
  (`agenthome://new`), titlebar/registry/pane entry points, Choose Agent menus
  on titlebar chevron and provider chip.
- W5-6 lane `59c87a1e2` -> merge `120f8a049` clean. Inline tab rename,
  terminal.new/splitRight/splitDown real, splitAndMove*/unsplit inert with named
  gap (GroupLayout).
- Accumulated tip `120f8a049`: fmt EXIT=0, clippy EXIT=0, battery 1770/1770
  EXIT=0 (`mergedW5-2+4+6+7-{fmt,clippy,nextest}.log`).
- W5-1 lane `13508fb6b`: merge surfaced 7 duplicate en keys + 201 zh dup lines
  (pre-existing unions); dedupe commit `c89005180` keeps the effective
  last-wins values (verified 0 value diffs vs HEAD semantics).
- W5-5 lane `97fb5636c` -> merge `d5c066f93` clean.
- W5-3 lane `e8c3abf6e` -> merge `353181d99` (en.json tail union: Dismiss,
  EN 7831). jiff dep added via ide-gpui-shell Cargo.toml + lock.
- Wave-5 final tip `353181d99`: fmt EXIT=0, clippy EXIT=0
  (`mergedW5-all-{fmt,clippy}.log`), workspace battery in flight
  (`mergedW5-all-nextest.log`).

## Locale ledger

Base at dispatch: EN 7419, ZH 13209 (verified via git show at e898c63d2;
the 7379/13204 numbers in earlier notes were stale). After W5-2+4+6+7:
EN 7809, ZH 13382. Locale unions on merge; manual python
`re.S` pattern, diff3 base sections stripped first when present; `jq empty` +
key counts after every union.

## Merged-tip gates

- Wave-5 final tip `353181d99`: fmt EXIT=0, clippy EXIT=0, workspace battery
  10036 run / 10033 passed / 3 failed = exactly the known environmental set
  (agent_automations pair, ide-sdk virtualenv; all pass isolated, established
  in wave-4 rechecks). Verdict: green. `mergedW5-all-{fmt,clippy,nextest}.log`.
