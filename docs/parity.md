# Parity of the nsh port against the React UI

What the nsh UI reproduces, what it does not, and what each remaining item actually costs. Counted
from the tree on `feat/nsh-shell`, not from memory; the commands that produce each number are beside
it so anyone can re-run them.

The port replaced the UI, not the backend: `openidea-server` and the `ide-*` crates are shared, so
anything a panel does through `api/ws` behaves the same in both UIs. Parity questions therefore
belong to three surfaces: **panels**, **the shell around them** (menu, actions, keymap, layout,
dialogs) and **the editor**.

## Summary

| Surface | Reference                                                                    | nsh today                                     | State                            |
| ------- | ---------------------------------------------------------------------------- | --------------------------------------------- | -------------------------------- |
| Panels  | 59 feature dirs, 45 registered tool windows                                  | 45 panel files, 45 registered                 | **port complete**                |
| Menu    | 383 items from `menu_model` (backend-generated)                              | the same 383 items, same structure            | **structure complete**           |
| Actions | 89 menu items backed by real reference actions; 586 action ids overall       | 3 registered                                  | **largest gap: items look dead** |
| Keymap  | 529 bound shortcuts across platform keymaps                                  | 1 (`mod+s`)                                   | **gap**                          |
| Layout  | Islands, docking, persistence, fullscreen, distraction-free                  | Islands, stripes, docking, persistence        | **mostly complete**              |
| Dialogs | Settings, New Project, Confirm, CliSignIn, and others                        | none beyond tool windows                      | **gap**                          |
| Editor  | CodeMirror 6 with 8 MB of extensions, LSP features, multi-cursor, fold, etc. | plain native `Editor` over `doc_*`, save only | **deliberate, see Editor**       |
| Compact | `narrowWindow` phone composition                                             | compact shell with 5 tabs                     | **complete for its scope**       |

Corrected measurement, and why it matters: my first pass compared `menu_model` against only two
reference id sources (`shellActions.ts` and `features/*/index.ts`) and concluded 89 menu items were
portable. That was wrong. `src/platform/ideaActions.ts` carries a third map of 313 IDEA action ids,
and with it **all 267 remaining inert items are real reference work, none is noise**. The gap is three
times the first estimate, so the numbers below are the corrected ones.

## How each number is produced

```bash
# panels
ls nsh/src/panels/*.tsx | wc -l                                   # 45
grep -c "^addPanel(" nsh/src/panels/index.ts                       # 45
grep -c '{ id: "' nsh/src/workbench/toolWindows.ts                 # 45 catalogue entries

# menu items the backend generates, and how many the reference backs with an action
grep -n 'act("' crates/ide-host/src/menu.rs | grep -oE '"[a-zA-Z0-9.]+"' | tr -d '"' | sort -u | wc -l   # 383
comm -12 /tmp/menu-ids.txt /tmp/ref-actions.txt | wc -l                                                # 89

# actions nsh can run
grep -oE 'id: "[a-zA-Z0-9._]+"' nsh/src/platform/actions.ts        # 3

# keymap
grep -rhoE '"[a-zA-Z0-9]+\.[a-zA-Z0-9]+":' src/platform/keymaps/*.ts | sort -u | wc -l   # 529
grep -c "keymap.bind" nsh/App.tsx                                                        # 1
```

## Panels: complete

All 45 catalogue entries have a panel and are registered. Each was ported against its
`src/features/<x>/` reference and opened in a served bundle against a real server: 45 windows,
`problems: none`, `missing resources: none`, `page errors: none`.

What "ported" means here, and where it stops short in individual panels, is recorded per panel in
`docs/panel-audit.md` and in each file's header comment. The recurring reductions, all deliberate:

- no canvas-drawn surfaces (flame graph, call tree, ER diagram) - nsh has no canvas in this shell;
- no rich text or markdown rendering;
- no auto-polling: a Refresh control instead of a timer, so a served client with no window focus
  cannot hammer the backend.

## Menu: structure complete, actions mostly inert

The menu bar is built from the backend's `menu_model`, which is the same spec the desktop renders, so
**the 13 menus, their submenus, separators, checkable items and plugin entries all appear, with the
same labels and shortcuts**. What differs is what happens on choose.

Of the 383 menu items, 144 now dispatch through a registered action instead of logging
`no action registered for <id>`. They live in five modules, one per family, each documenting the ids
it deliberately leaves out and why:

- `nsh/src/actions/navigate.ts` - 13 menu ids: Navigate and Search entries that activate a panel
  already showing the answer (file structure, call hierarchy, bookmarks and their jumps, recent
  files, usages, find in path), plus Go to File / Class / Symbol, which ask for a fragment and then
  list what the index ranked, Go to Class filtered to types the way the reference's ⌘O is.
- `nsh/src/actions/tasks.ts` - 38 menu ids: Build, Run, Analyze, Code, HTTP, DB, deployment and
  coverage, driven through the same machinery the panels use (a build starts the Build window's own
  pipeline, Run starts the detected configuration, format goes `lsp_format_text` → `editor.edit` →
  `doc_edit`). Deployment transfers pick a server, then gate on `deploy_coverage` the way the
  reference does. Has its own test asserting the registered set and that the refused ids stay absent.
- `nsh/src/actions/shell.ts` - 52 menu ids: File, View, App/Help, Remote, VCS, GitHub and SSH, plus
  the picker-backed VCS entries (cherry-pick, revert, create patch, apply patch from clipboard).
- `nsh/src/actions/editor.ts` - 16 menu ids: the Editor menu's tab, Copy Path/Reference, Context Info
  and Distraction Free entries, and all 11 `toolwindow.*` ids.
- `nsh/src/actions/code.ts` - 8 menu ids: Rename (the LSP edit, applied without the preview dialog) and
  the six continue/abort entries for a cherry-pick or revert in progress, gated on
  `vcs_branch_info().operation`. Rename was proven on the wire against rust-analyzer: one pick returned an
  edit over three files and `apply_workspace_edit` applied it.
- `nsh/src/actions/debug.ts` and `debugExtra.ts` - 16 menu ids: resume, the three steps, pause and the line
  breakpoint through the Debug window's own functions, then the entries whose DAP request the server exposes
  as a command of its own (run to cursor, forced step over, smart step into, reset frame, evaluate, attach to
  process, method breakpoints, HotSwap, the breakpoint list).
- `nsh/src/platform/actions.ts` - 1 menu id: the document save action, alongside its non-menu peers.

Counting is mechanical: `comm -12` of the `menu_model` id list against the `id:` literals the modules
register. Only the coordinator's wiring in `App.tsx` makes any of it live: a module registered from its
test alone dispatches nothing in the window. Three earlier statements in this file were wrong, and the live check that caught them was
driving the served bundle rather than reading the registry: `shell.ts`, `tasks.ts` and `editor.ts`
were registered only from their tests, so `App.tsx` never ran them and the window logged
`no action registered` for every id they own. `App.tsx` now calls all five registrars before
`bindDefaultKeymap()`, and the proof is a keystroke: `mod+shift+f12` (`toolwindow.hideAll`, owned by
`editor.ts`) hides the panels, and a second press restores the workspace to exactly its first text,
with no page errors.

**What is still inert, and why it is a UI gap rather than a missing command:** the ids that remain
unregistered need a surface this shell does not have - pickers (Go to File/Class/Symbol, Search
Everywhere, run configuration choosers), list dialogs beyond a one-of-many choice (data-source and
run-configuration properties), popups (quick documentation, parameter info, intentions, completion),
and the macro recorder. Each
module's header lists its own with the reason. They are the next port, not a claim of completion.

The menu is already wired for this: `nsh/src/workbench/MenuBar.tsx` builds each item with
`onSelect: () => runAction(node.id, node.arg ?? undefined)` from the backend's own spec, so
registering an action id makes its menu item live with no menu change at all. The work is entirely
"write the action", which is why it is split by family across parallel lanes.

The 89 fall into families that map well onto work already done in panels, since most are one backend
command plus a when-clause:

| Family            | Examples                                                                  |
| ----------------- | ------------------------------------------------------------------------- |
| Navigate / search | `navigate.file`, `navigate.symbol`, `navigate.class`, `search.everywhere` |
| Analyze           | `analyze.inspectCode`, `analyze.locateDuplicates`, `analyze.inspectFile`  |
| Build / run       | `build.buildProject`, `build.rebuildProject`, `build.compileFile`         |
| Code              | `code.cleanup`, `code.surroundWith`, `code.insertLiveTemplate`            |
| View / window     | `view.notifications`, `view.backgroundTasks`, `window.cycle`              |
| VCS               | `vcs.commit`, `vcs.push`, `vcs.updateProject`                             |
| Help / app        | `app.about`, `app.whatsNew`                                               |

## Keymap: ported, and self-pruning

`nsh/src/platform/keymap.ts` carries the desktop default (`src/platform/keymaps/intellij-macos.ts`)
as data: 166 action ids over 175 keystrokes. A binding is made only when `getAction(id)` answers, so a
shortcut for an action nobody registered is never bound, and a later lane adding that action makes its
shortcut live with no edit to the table. Checked against the reference file rather than trusted: every
one of the 166 ids exists in it, and 18 keystroke forms the reference uses have no nsh spelling (double
Shift/Ctrl chords, `Alt Alt+Up`, mouse buttons, swipe) and were dropped rather than approximated. Two
deliberate refusals: `vcs.operations` on Ctrl+V (it would break pasting) and full screen on
Ctrl+Cmd+F (nsh refuses that keystroke).

## Dialogs: the missing component, and what it unblocks

Most of the ids still unregistered are not missing commands. They need one component this shell has
not built: a **list picker**. The reference opens a dialog listing branches, commits, patches,
configurations, data sources, or servers and runs the chosen one. nsh can host that: `Dialog` from
`nsh/base` takes arbitrary children (checked in its demo, `website/demos/el-dialog.tsx`), `List` is
already used by every panel, `AlertDialog` covers plain confirmations and short text prompts, and the
workbench already knows how to draw overlay content. So the picker is now built: `nsh/src/ui/pickOne.tsx` exports
`pickOne({ title, items: [{ key, label, detail?, value }] })`, which resolves the chosen value or
`null`, and `PickDialog`, mounted once in `App.tsx`. Its release rule is tested
(`pickOne.test.tsx`): a picker replaced by a later one releases its caller instead of leaving it
waiting, which is the bug a dialog held in a signal invites.

Ordered by how many ids it unlocks, the refusals are:

| What it needs                                             | Ids blocked | Examples                                                                         |
| --------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------- |
| list picker (`pickOne`)                                   | ~34         | `vcs.merge`, `vcs.unstash`, `run.runContext`, `db.newDataSource`, `deployment.*` |
| inline editor surface (completion, intentions, quick doc) | ~45         | `code.completion`, `code.quickJavaDoc`, `code.parameterInfo`                     |
| multi-tab / split editor                                  | ~14         | `editor.splitRight`, `editor.nextTab`, `editor.pinTab`                           |
| macro recorder                                            | 5           | `macro.startRecording`, `macro.playBack`                                         |
| text prompt (already possible with `AlertDialog` input)   | ~8          | `file.newScratchFile`, `templates.saveFileAsTemplate`                            |

## Dialogs and settings: absent

The reference has a Settings window (roughly 40 pages), New Project, confirm dialogs, the CLI sign-in
dialog and the dev-container prompts. nsh has tool windows only. This is the second-largest gap after
actions, and it is bigger than it looks: the transport is ready (`settings_get`, `settings_get_global`,
`settings_set`, `settings_export`, `settings_import`, `settings_sync_*` are all host commands, so they
answer on the wire today), but each page is a form over a slice of `Settings`, and nsh has no dialog or
form primitives yet: no modal, no fields with validation, no tabs inside a dialog. So Settings is not one
port, it is a dialog surface plus pages ported one at a time, most-visited first.

## Editor: deliberately reduced

The reference editor is CodeMirror 6 with about 8 MB of extensions: LSP features, multi-cursor,
folding, bracket matching, inlay hints, diff views, language-specific decorations. nsh uses the native
`Editor` component over `doc_open`/`doc_edit`/`doc_save`: text, selection, scroll, save, reload,
dirty state. Typing and saving are verified on the native app.

Everything language-aware (completion, hover, diagnostics, go-to-definition, references, rename,
formatting) lives in the backend and is reachable from panels; what is missing is the UI that presents
it inline in the editor. That is a phase-4 surface in `docs/plan-nsh-port.md`, not an oversight.

## What is not a gap

- **Backend behaviour**: identical, one server, same protocol.
- **Theme and tokens**: nsh reads `openidea-theme.json`, generated from `src/styles/tokens.css`, so
  Islands Light and Dark match.
- **Layout persistence, docking, stripes, focus order**: implemented.
- **Compact layout**: 390×844 falls into the compact shell with no horizontal overflow.

## The plan

Iterate in this order, because each unlocks the next. One lane per row, run in parallel where the
rows are independent, with a verifier on the whole thing at the end.

1. **Actions** (86 remaining): one worker per family, each registering its actions from the
   reference's own implementation, each proven by choosing the menu item in a served bundle and
   seeing the effect or a real error, never a console `no action registered`.
2. **Keymap**: one worker, the default keymap restricted to actions that now exist.
3. **Dialogs**: Settings first (it is what users open most), then New Project, then confirm dialogs.
4. **Panel follow-ups**: the per-panel reductions listed in `docs/panel-audit.md`, where the backend
   allows them.
5. **Editor**: the inline language features, using the panels' existing backend calls.

Each lane ends with the same evidence bar as the port itself: the gates green, the change seen
working in a served bundle against a real server, and the result written into this document by
flipping the row's state.
