# Wave-4 inventory lanes: landed

Dispatched 2026-12-08 21:08 from tip `c84315b75`, branched from the C1-C6
inventory censuses (context menus, frame+tool buttons, editor+dialog buttons,
tabs+views, non-button labels, catalog diff). All ten lanes landed and merged
into `gpui`; all worktrees, branches and mbx claims removed.

## Lanes

| Lane                         | Census source | Commit      | Merge       | Notes                                                                                                                               |
| ---------------------------- | ------------- | ----------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| W4-1 VCS (fish)              | C1/C2         | `d6dc8dd49` | `787e86caa` | git log toolbar, Git tool window tabs (Local Changes/Log/Console/Worktrees), commit context menus                                   |
| W4-2 frame (fox)             | C2/C5         | `942fd19d7` | `967665344` | notification actions + suppress, statusbar overflow + tasks, indent widget menu, titlebar run buttons/more/gear                     |
| W4-3 dialogs (giraffe)       | C3            | `60d93478c` | `67de18ef1` | Askpass (ide-ssh server), CliSignIn PTY dialog, paste history footer, What's New, Workspace, Connect                                |
| W4-4 editor chrome (hamster) | C3            | `3b30ffe1b` | `471d18b95` | find strip Filter/More menus, Preserve Case, find/replace history, SE header toggles + Filter + Open in Find, split inert notice    |
| W4-5 debug+run (ladybug)     | C2            | `781df8a6f` | `86e253cdd` | debug More menu, Force Step Into, Evaluate History popup, run pane multi-session tab strip                                          |
| W4-6 project tree (lobster)  | C1/C2         | `c665fd5ed` | `8bdbec441` | tree header buttons, view options popup (Behavior/Appearance/SortBy), context-menu remainder, 17 dynamic project.option/sortBy ids  |
| W4-7 db+terminal (mosquito)  | C2            | `7bf1700f2` | `d6d42d1e9` | DB toolbar (New popup/properties/refresh/disconnect/jump-to-console), terminal multi-session tabs `Vec<TerminalTab>` + shared strip |
| W4-8 labels (owl)            | C5/C6         | `5b14715e3` | `3eea77ab6` | 10 label GAP keys + renders (Usages, Resolve..., Image, new remote branch), svn conflicts warning                                   |
| W4-9 scope tabs (ox)         | C4            | `3ad9f24a7` | `6bf99c71d` | Problems/TODO File-Project-Changes scope tabs, Find + Usages multi-search tabs (pin/reuse/MAX_TABS accounting)                      |
| W4-10 catalog keys (pig)     | C6            | `ea17b6bbc` | `a3331e7fe` | 16 catalog keys: Select Tab 1-9/Last (`GoToTab`), agent stream summary, Clone failed, Move to a New File                            |

Coordinator fix on the merged tree: `2cf13e570` dropped a dead `typography`
binding in `history/mod.rs` that fish's lane introduced (found by merged clippy).

## Merged gates

- Tip `967665344` (W4-1+8+2): fmt EXIT=0; clippy caught the dead binding
  (fixed in `2cf13e570`); battery superseded by later merges.
- Tip `d6d42d1e9` (W4-10+3+7): `mergedW4-3+7+10-{fmt,clippy}.log` EXIT=0;
  `mergedW4-3+7+10-nextest.log` 10024/10027, 3 failures = known environmental
  set (agent_automations pair, ide-sdk virtualenv; both pass isolated).
- Tip `471d18b95` (W4-4): `mergedW4-4-{fmt,clippy,nextest}.log` fmt EXIT=0,
  clippy EXIT=0, battery 10025/10030, 5 failures all environmental
  (agent_automations pair, ide-sdk virtualenv known; ide-svn timeout test and
  ide-host phpstan test load flakes, both EXIT=0 isolated in
  `mergedW4-4-recheck-{svn,phpstan}.log`).

## Locale ledger

EN keys by tip: 7269 (base) → 7275 (W4-5) → 7279 (W4-9) → 7339 (W4-1+8+2)
→ 7355 (W4-10) → 7379 (W4-3) → 7419 (W4-4, after union dedupe of 2 keys
re-added by both sides: `Select Opened File`, `More`). ZH: 13195 → 13209
(union dedupe of 14 duplicate entries: head side had the fuller set).
Unions on this wave: W4-10 (HEAD+other, no diff3), W4-3 (diff3 base
stripped), W4-4 (diff3 base stripped + first-time dedupe pass).

## Deferred to later waves

- Menubar MenuConfig.labels i18n (owl finding, raw literals behind the catalog).
- ConfigChooser row menu, tasks popup per-task cancel rows.
- Terminal rename/split/drag-reorder (needs GroupLayout surface).
- Editor splits real implementation (W4-4 landed inert + notice).
- Per-tab console buffers, extension view tabs, stack-trace tabs (W4-5).
- TODO Changes VCS feed, review tabs, per-tab context menus (W4-9).
- Stale catalog entries + `{ref}`/`{rev}` placeholder pair (pre-existing
  textCatalog failures at base; micro-lane, not regression).

## Web UI census

The reference web UI (http://127.0.0.1:8787, same React workbench) was
censused via CDP the same evening; see
`~/.jcode/scratch/gpui-evidence/webui/webui-census.md`. Findings fold into
wave-5: Notifications timeline + model picker, Commit tool window (Amend,
Stash, Commit and Push), Tab Actions full menu, New Agent Task dialog,
interpreter picker list, numbered stripe badges.
