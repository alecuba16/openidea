# Wave-5 inventory board

Base: tip `e898c63d2` (wave-4 closed: fmt 0, clippy 0, battery 10025/10030,
5 failures all environmental, isolated rechecks green).

Wave-5 folds the web UI census (`~/.jcode/scratch/gpui-evidence/webui/webui-census.md`)
plus wave-4 deferred items into 7 builder lanes with disjoint primary file sets.

| Lane | Worker | Branch | Scope                                                                                                                                                                                             | Status   |
| ---- | ------ | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| W5-1 | lion   | uiw51  | Editor Tab Actions menu (Add Bookmark, Pin, Close family, Split family, Open In, Compare, Copy, Rename, Send to Agent, Override File Type, File Color, Local History, Git, Configure Editor Tabs) | building |
| W5-2 | wolf   | uiw52  | Commit tool window (Amend, Stash, Commit and Push, Unversioned Files toggle, files count)                                                                                                         | building |
| W5-3 | horse  | uiw53  | Notifications panel (timeline, model picker, Clear All, event log entries)                                                                                                                        | building |
| W5-4 | koala  | uiw54  | New Agent Task dialog + Choose Agent menu                                                                                                                                                         | building |
| W5-5 | llama  | uiw55  | Status bar interpreter picker + Vim widget                                                                                                                                                        | building |
| W5-6 | mouse  | uiw56  | Terminal tab rename/split (W4-7 deferred)                                                                                                                                                         | building |
| W5-7 | otter  | uiw57  | Menubar i18n + stale catalog sweep (C6 remainder)                                                                                                                                                 | building |

## Lane landings

(pending)

## Locale ledger

Base at dispatch: EN 7379, ZH 13204. Locale unions on merge; manual python
`re.S` pattern, diff3 base sections stripped first when present; `jq empty` +
key counts after every union.

## Merged-tip gates

(pending; verdicts must apply to the actual tip: cancel and relaunch a chain
whenever a merge lands mid-battery)
