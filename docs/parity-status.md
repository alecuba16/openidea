# Parity: what is done, what is not

Numbers are counted on branch `feat/nsh-shell`, command beside each. This file exists because
`docs/parity.md` measured one axis (menu action ids) and let that read as "nearly finished".

**Verdict: the port is a working skeleton with the wiring done and most of the interface missing.**
Every tool window has a panel and the backend calls work; the surfaces that make an IDE an IDE
(editor intelligence, context menus, settings, header actions) are largely absent.

## Measured

| Axis                 | Reference                                                | nsh                                        | Verdict               |
| -------------------- | -------------------------------------------------------- | ------------------------------------------ | --------------------- |
| Tool windows         | 49 registered                                            | 50 declared, all with a panel              | **100% by name**      |
| Window depth         | 49 windows                                               | 3 full, 44 partial, 3 shell of nsh's 50    | **6% full**           |
| Menu action ids      | 360 distinct action ids                                  | 225 resolve to a registered action         | **62.5%**             |
| Reference action ids | 2923 at `1864529092` (2906 at `21f5ee4f9a`)              | 233                                        | **8.0%**              |
| Editor surfaces      | 61 (51 + 10 found in wave 8)                             | 12 full, 18 partial, 31 absent             | **20% full**          |
| Icons shipped        | 1297 SVGs, 734 `IconName`s                               | 129 SVGs, 71 icon names                    | **9.9% of the SVGs**  |
| Settings pages       | 27 at `e40669431`, 28 at `1864529092`                    | 1 dialog: search, sections, per-leaf reset | **one surface**       |
| Shortcuts            | 422 strokes, 393 ids with strokes (macOS IntelliJ)       | 151 of 166 bound ids answer                | **27% of all 556**    |
| Features             | 63 entries at `21f5ee4f9a`, 64 at `1864529092`           | 1 full, 38 partial, 24 absent              | **1.6% full**         |
| Overlay primitives   | 16 audited                                               | 7                                          | **44%**               |
| Context menus        | 153 files call `showContextMenu`                         | primitive, stripe, 8 panels                | **started**           |
| Themes               | 5 built-in (`light`, `dark`, `dark-hc`, two solarized)   | 3 generated, light/dark selectable         | **2 of 5 at runtime** |
| Source scale         | ~600k LOC (ui + workbench + editor + features, no tests) | ~32.1k LOC                                 | **5.3%**              |

Wave 7 numbers, re-counted on the tree after its four lanes landed: 372 `act("...")` items in
`crates/ide-host/src/menu.rs`, 176 namespaced action ids in `nsh/src/actions/*.ts`, and 162 menu
ids that resolve to one of them. The menu and action-id rows above carry the current re-measure
(360 distinct menu ids, 225 resolving, 233 action ids); the wave-7 figures stay quoted here as the
dated record. The reference action-id count moved from 2869 to 2821 to 2906 to 2923 as the
reference checkout moved (`e40669431`, `21f5ee4f9a`, `1864529092` now), not because the counting
rule changed; every number comes from the same `id: "..."` grep over `src/`. Row figures that name
`e40669431` are that commit's; the reference-side rows above were re-checked on `1864529092` and
the ones that moved are called out below. The dead-shortcut count is 15 of 166 bound ids (151
answer), and it lives in `nsh/src/platform/keymap.test.ts` so the set can only shrink.

Full reports: `docs/audits/editor-surfaces.md`, `panel-depth.md`, `chrome.md`, `features.md`.

Re-measured on this tree after wave 13, same commands: 233 namespaced ids in
`nsh/src/actions/*.ts` (272 across `nsh/src`, tests excluded; both rules count `id: "..."` with the
`id` key, over every non-test `.ts`/`.tsx`), 32,070 lines of `nsh/src` without its tests, **225 of
360** menu ids resolve to a registered action
(a runtime dump of `registeredActions()`, not the static id list), and **151 of 166** bound
shortcuts answer, 15 dead. The wave-8 section below keeps the numbers it measured on `08c229fb7`;
these are the current ones. The earlier 208 / 250 and 215 of 360 figures did not reproduce on the
tree they were written for either: re-counted at `aa30642afc` the same rules give 222, 264 and 220,
so those pairs were estimates. The registered-action total is 249 at runtime: 233 declared under
`nsh/src/actions/` and 16 more registered by a panel or a catalog (`find.replaceInPath` and the
refactor family among them); 18 of the 249 are not named by any menu item.

Re-checked on `1864529092` (the reference checkout as it then sat; it has since moved to
`a78731973a`), the nsh side on this head: every literal in the table above was re-run. At
`1864529092` the reference action ids are 2923, source scale 628,249 lines, `src/features/` 64
entries (60 dirs + 4 files, `phone.ts` added), keymap declared ids 556, `showContextMenu` files 156
and SVGs 1307; the rest did not move from `21f5ee4f9a`. At `a78731973a` the last two are 158 files
and 79 entries. The tool-window grep there gives 50 hits: 49 call sites (45 distinct ids plus the
Flutter loop and the `plugin.*` group) and one doc comment in
`src/workbench/contributions.ts`, so the count stands at 49. Status item registrations are 23.

Re-checked on `21f5ee4f9a` (the reference head before the latest upstream merge), the nsh side on
that head: every literal in the table above was re-run. What moved, and what did not reproduce:

- **Tool windows.** The reference has 49 `registerToolWindow(` sites outside tests and comments.
  47 name one window each and resolve, through their imports, to 45 distinct ids (`gradle` and
  `sbt` are registered twice); one loops over the four Flutter DevTools ids; one is the
  `plugin.*` group window. So 49 static ids plus the dynamic `plugin.*`. nsh declares 50: those 49
  plus `notebook`, which is an editor kind in the reference. The row's "49 registered" stands, and
  "all with a panel" was verified by importing `panels/index.ts`: `registeredPanels()` matches
  `toolWindows` with 0 missing.
- **Window depth.** Re-rated in `docs/audits/panel-depth.md` after wave 7: 3 full, 44 partial,
  3 shell of 50. The 20/29/1/1 line further down is the wave-8 laxer reading ("primary job
  doable"), not this one.
- **Menu ids and actions.** 225 of 360 at runtime, 233 declared in `nsh/src/actions/*.ts`, 272
  across `nsh/src`, 249 registered in total, 18 of them named by no menu item. The 360 counts the
  `act("...")` spec items; the six `hinted(...)` Edit menu ids wave 13 registered are outside it, so
  that pair did not move.
- **Editor surfaces.** The row now carries the wave-8 re-rate (61 surfaces, 12 full, 18 partial,
  31 absent). The wave-3 audit's own count of the first 51 is 4/5/42, and the wave-8 re-rate of
  those same 51 is 8/14/29. The 10/5/36 this doc used to quote matches neither count, so it is
  gone; the paragraph describing it was rewritten.
- **Icons.** The reference ships 1297 SVGs in `src/ui/{expui,openidea,brands}` at `e40669431`, and
  `IconName` there is `BaseName | symbol-${SymbolKind}`: 706 `ICONS` keys plus 28 `SymbolKind`
  members, so 734 names. The `chrome.md` audit gave 706 + 22 = 728; its 22 does not match the type
  (`SymbolKind` lists 28), so the table carries 734. At `21f5ee4f9a` the same commands give 1307
  SVGs and 711 + 28 = 739 names; the row keeps the recorded commit's pair. nsh ships 129 SVG
  files and 71 registry entries.
- **Shortcuts.** 151 of 166 bound ids answer, 15 dead, 175 strokes over 166 ids. The "23 dead"
  left in the wave-4 section was stale and is corrected. The 27% divides the 151 by the 556
  keymap ids the reference's macOS preset declares at `1864529092`, not by its 393 ids with
  strokes (422 strokes over them); against that narrower base the figure is 38%, and the row
  names the wider one.
- **Context menus.** `git grep -l showContextMenu` gives 153 files at `e40669431`, 156 at
  `1864529092` and 158 at the checkout's new head `a78731973a`; the row's 153 is the first one's.
- **Editor kinds and banners.** `registerEditorKind` has 43 call sites at `20484f0c9` and 44 at
  `21f5ee4f9a`, all distinct ids; the wave-8 row says 41 because two of them
  (`src/features/debugger/index.ts:119-120`) pass a shared object rather than an inline `kind:`, so
  they were missed. Banners: 17 editor sites plus 4 workbench sites at `20484f0c9`, of which the
  audit's 19 is the 17 plus the 2 workbench ones under `src/features/` (the other two live in
  `src/phone/boot.tsx` and `src/workbench/activate.ts`). nsh has neither registry, so both sides
  stay at 0.
- **Themes.** The reference's `src/platform/themes.ts` lists five built-ins (`light`, `dark`,
  `dark-hc`, `solarized-light`, `solarized-dark`). `nsh/openidea-theme.json` carries three of them
  (`light`, `dark`, `dark-hc`, the third added by `1a1ec7f7c5`) and no solarized; the scheme action
  (`nsh/src/actions/shell.ts:188-205`) offers light, dark and Follow System only, so `dark-hc` is
  generated but not selectable. Two of five reach the screen.
- **Features.** 62 entries at `e40669431`, 64 at `1864529092` (60 dirs + 4 files). The row carries
  the wave-8 rating of the 63 it measured at `21f5ee4f9a`, which is 1 full, 38 partial, 24 absent.
- **Source scale.** `src/{ui,workbench,editor,features}` without tests is 600,196 lines at
  `e40669431` and 625,589 at `21f5ee4f9a`; the row's ~594k was neither, and it now reads ~600k
  against nsh's 30,689 (5.1%, 4.9% on the newer reference).
- **Keymap declared ids.** 553 at `e40669431`, 555 at `21f5ee4f9a`, 556 at `1864529092`. The
  table row's 393 ids with strokes and 422 strokes are the newest commit's, counted per inline
  entry; the five entries that share the `jumpToSource` array add 2 strokes each, so the date's
  totals are 398 ids with strokes and 432 strokes. The earlier commit gives 391 / 420 inline, 396
  / 430 in all. The wave-8 row keeps its own commit's figures, and the table row divides the 151
  by the newest declared-id count.
- **Settings pages.** 27 top-level page modules plus 11 under `pages/editor/` at `e40669431` (38
  `.tsx` files under `pages/`); 28 plus the same 11, 39 files, at both `21f5ee4f9a` and
  `1864529092`. The row names both counts because it sits beside rows measured at the newest one.
- **Tool window panels.** `nsh/src/panels/index.ts` has 50 `addPanel(...)` statements: one per
  window, the four Flutter DevTools ones built by `devToolsPanel(id)`. Importing the module and
  reading `registeredPanels()` gives 50 panels for 50 declared windows, 0 missing.

## Two premises my own earlier numbers got wrong

- The reference registers **49** tool windows, not 26. `registerToolWindow` calls span several lines,
  so a single-line grep undercounts; the audit read the call blocks. At that measurement five had no
  nsh panel: `graphql` and four Flutter DevTools windows. The 45-panel figure looked complete only
  because nsh adds `notebook`, which is an editor kind in the reference, not a window. Wave 4 declared
  those five, so the port now covers all 50 by name.
- The port had **147 of 2869** reference action ids (~5%) at that measurement, not "267 inert menu
  items" implying the rest of the app was wired. Menu ids are one narrow slice of the action surface.
  Wave 7 stands at 176 of 2821, counted above.

## The five worst, as measured before wave 2

Kept as written so the starting point stays on record. Each item is answered further down: the editor
hooks in waves 2 and 3, context menus in wave 4 and wave 7, header actions in wave 4 and wave 7, the
settings dialog in wave 4, the status bar registry in wave 4.

1. **The editor cannot be used to write code.** No completion, no signature help, no diagnostics
   marks, no find in the buffer, no tabs. Root cause is narrow: `nsh/src/editor/EditorArea.tsx:143-156`
   passes six props and nothing else, while the native editor exposes `presentCompletions`,
   `presentDefinitionLink`, `decorations`, `diagnostics`, `search`, `foldRanges`, `onHover`,
   `onContextMenu` (`nsh/.nsh/types/nsh/base.d.ts:4243-4442`). Nobody bound them.
2. **No context menus anywhere.** The reference calls `showContextMenu` in 153 files (145 times in
   project-tree, 268 in vcs, 138 in run); nsh has none, and `nsh/base` ships `ContextMenu` unused.
   This is the single reason most windows are classified "partial" or "shell": the operations are
   all there in the backend, with no surface to reach them.
3. **No window header actions.** 32 reference windows declare `headerActions`; nsh has zero, so a
   window shows data but its own operations are unreachable.
4. **No settings UI.** 28 pages at `1864529092` against zero; `file.settings` is bound to ⌘, and
   registered nowhere.
5. **The status bar is two labels** (`Workbench.tsx:124-131`) against 71 reference status items.

Also, at that measurement: no menu bar at all on the web target (`MenuBar.tsx` uses `nsh/desktop`
only), and seven windows were shells that list data without their main action: `git`, `pullRequests`,
`githubIssues`, `nuget`, `unitTests`, `remoteHost`, `compare`. `agents` was the sharpest: 489 LOC
against 2,188 of reference view code, and `agent_respond` was not wired, so a session that asks
permission stalled.

## Wave 13

One delegated audit of the seven dead shortcuts the wave-12 round left unexamined, and one fix. The
seven candidates cannot be wired honestly yet: `code.smartTypeCompletion` needs the reference's
expected-type inference, which is not ported; `code.insertLiveTemplate` and
`code.surroundWithLiveTemplate` have no template store and no snippet API in the native editor;
`code.pasteFromHistory` has no copy event to record history from; `file.openProject` has no picker
that yields an OS path; `file.projectStructure` needs a roots table the settings dialog does not
generate; `run.updateApplication` needs a session model the Run panel does not have. They stay
unregistered and their reasons stay in the modules' own comments.

What did get wired is the Edit menu. `crates/ide-host/src/menu.rs:388-402` names six ids for the
Windows and Linux menu bar, `edit.undo`, `edit.redo`, `edit.cut`, `edit.copy`, `edit.paste` and
`edit.selectAll`, with Ctrl hints; the desktop frontend registers them as hidden actions
(`src/features/app/appActions.ts:169-174`), and nsh registered none of them, so the menu items
rendered and the click logged `no action registered for edit.undo` and stopped. They now live in
`nsh/src/actions/editor.ts` and run the native editor's own commands through `EditorRef.run`, which
is the mechanism `code.moveStatementUp` and its neighbours already use.

Proven on two packaged web bundles against the same `openidea-server --web` and the same project,
caret at 30:7 after typing a marker: in the base bundle Find Action for Select All and for Undo
both left the caret at 30:7, so neither did anything; in the new bundle Select All reports `165:1
(4467 chars, 164 line breaks)`, Undo takes the marker out of the buffer and leaves the caret at
30:1, and Redo puts it back. The file on disk is unchanged (4461 bytes) throughout. The 360 menu-id
count is unchanged by this: those six ids are `hinted(...)` items, which that grep does not count,
so 225 of 360 still resolves. Registered actions go from 243 to 249 and the declared ids under
`nsh/src/actions/` from 227 to 233.

## Wave 12

A parity round run as five delegated audits (editor surfaces, panel depth, chrome and menus, the
dead shortcuts, and the PR docs against the tree) with the fixes in eight lanes, one file set
each. No new surface: the wave is all defects the audits found in code that was already there.

- **Unsaved typing no longer gets lost.** Four server-driven edits ran against the backend buffer
  while the editor held unsaved keystrokes, then wrote the server's answer over the tab. Show
  Context Actions and the refactor picker (`nsh/src/actions/editorSurface.ts`), Problems › Quick
  Fix (`nsh/src/panels/problemsFixes.ts`), and the safe delete and rename flows
  (`nsh/src/actions/code.ts`) now push the live text with `doc_edit` before they ask the server,
  the pattern `code.unwrap` already used. The regression tests script the server socket and
  assert the wire order: `doc_snapshot`, `doc_edit`, `lsp_code_actions`, with `baseVersion` 1 and
  the typed text inserted (`nsh/src/actions/editorSurface.test.ts`,
  `nsh/src/panels/problemsFixes.test.ts`); the first fails without the fix.
- **File › Save All saves every tab** (`nsh/src/platform/actions.ts`): it saved the focused buffer
  alone. Each dirty tab now goes through its own path, the focused one through the editor and a
  background one by pushing its stored text first, and one failure does not stop the rest.
- **The Git window's Delete really deletes** (`nsh/src/panels/git.tsx`, `nsh/src/panels/project.tsx`):
  the changed-file context menu called `runAction("file.delete")`, an id registered nowhere, so the
  press did nothing. It now runs the project tree's own confirm-and-delete flow, shared as
  `deletePath`, and reloads the status.
- **Request ids come from the one allocator** (`nsh/src/panels/git.tsx`, `nsh/src/panels/commit.tsx`):
  both panels counted from 1 again, and the server cancels whatever holds the id it is given, so a
  commit could cancel another panel's first request. `nextRequestId()` now backs both.
- **The branch shown is the project's branch** (`nsh/App.tsx`): the title bar and status bar always
  read `main`, because the signal behind them was never set. It now comes from `vcs_branch_info`,
  stays fresh on `vcsChanged` and on a project switch, and a project with no git shows no branch.
- **The encoding and line-ending status items can render** (`nsh/src/editor/tabs.ts`,
  `nsh/src/editor/EditorArea.tsx`, `nsh/src/workbench/statusBar.ts`): both read signals nothing ever
  filled, and the line-ending item's `editor.toggleLineEnding` action is registered nowhere, so a
  press did nothing. The open document now carries `encoding` and `lineEnding` from `doc_open` and
  the `docEncoding` event, shown as `LF` / `CRLF` / `CR` as the reference labels them, and the dead
  action is gone: the item is plain text with a hint, like the indent item beside it.
- **The position widget reports the real selection** (`nsh/src/editor/EditorArea.tsx`,
  `nsh/src/editor/selectionSize.ts`): a selection across lines read `(1 selected)`. It now counts
  the selected characters and the line breaks in them, worded as the reference's caret status does.
  A review of the round caught the first cut reporting a negative count for a same-line selection
  dragged right (the two ends were ordered by line only), so that case is pinned in
  `nsh/src/editor/selectionSize.test.ts` both ways.
- **Smaller defects, each with its own line:** View Breakpoints started a debug session instead of
  showing the breakpoint list (`nsh/src/actions/debugExtra.ts`); Reverse Lines computed an end
  column of -1 on a newline-terminated file (`nsh/src/actions/tasks.ts`); Collapse Block did
  nothing on unfolded code because `folds()` lists only folded ranges
  (`nsh/src/actions/tasks.ts`); the find bar's toggles were on `onMouseUp`, so the keyboard could
  not reach them (`nsh/src/editor/findBar.tsx`); endpoints replay and clearHistory swallowed a
  failure (`nsh/src/panels/endpoints.tsx`); a terminal kill dropped its error
  (`nsh/src/panels/terminal.tsx`); Pull Requests › Checkout asked for the number it had selected
  (`nsh/src/panels/pullRequests.tsx`, `nsh/src/actions/shell.ts`); and `unboundShortcuts`'s comment
  claimed a start-up call that does not exist (`nsh/src/platform/keymap.ts`).
- **The docs were checked against the tree** by a fifth audit, and five figures did not reproduce:
  `commands.snap` holds 1281 commands (1062 host, 219 desktop), the branch is 42,139 insertions,
  `nsh test` covers 56 files, and the reference's 2923 action ids count only when the empty
  `id: ""` match is left out. Those are corrected, and 29 em dashes in the lines this branch adds
  to `docs/` were replaced.

## Wave 11

Two more dead shortcuts now answer, each proven in the packaged web build served by a real
`openidea-server --web` against the same scratch project.

- **Refactor › Safe Delete** (`nsh/src/editor/safeDelete.ts`, `refactor.safeDelete`, ⌘⌦): the
  reference's flow over the wires this shell already drove: `doc_outline` names the declaration at
  the caret, an `AlertDialog` asks `Delete '<name>'?`, `lsp_references` says whether usages remain
  (empty: delete; not empty: the reference's Usages Detected dialog with View Usages / Delete
  Anyway / Cancel), then the deletion takes whole lines, the doc comments and annotations attached
  above, and the trailing blank line, as one edit, synced through `doc_edit`. The pure part
  (`deletionRange`, `outlineItemAt`, `usagesOutside`) is ported from the reference over a plain
  string with UTF-16 offsets, and its comment tokens come from the `languages` answer (`//` and
  `/* */` when unknown). `lsp_references` asks with `includeDeclaration: false`, as the
  reference's own `findUsages` does, so a server that reports the declaration's name range does not
  count it as a usage that blocks the delete; View Usages hands its computed list to the Find
  Usages panel (`showUsages` in `nsh/src/panels/usages.tsx`, kept while that same file stays
  focused, `keepsHandedUsages` in `usagesView.ts`) instead of revealing a panel that would search
  the caret again and drop the list. Proven live: the caret on `fn add` in a two-function Rust file
  asked `Delete 'add'?`, and confirming removed the function and left `Deleted 'add'` in the
  balloon, the file on disk holding the `main` function alone; Safe Delete on `format_price` in
  `fixtures/rust-app` reported `'format_price' has 5 usages in 2 files`, and View Usages listed
  that same five in `lib.rs` (3) and `main.rs` (2).
- **A dialog defect fixed** (`nsh/src/editor/promptText.ts`): nsh hands the focus back to the editor
  when its `AlertDialog` closes, so the Enter that confirmed an alert with a text field reached the
  buffer as a newline at the old caret and shifted every offset below it. `promptText` blurs the
  editor around the alert; every one of the eight input-dialog helpers (Rename, Put Label, Go to
  Line:Column, the ten prompts in `shell.ts` from New Scratch File through Checkout Pull Request,
  debug's Evaluate Expression, the project tree's New File / New Folder / Rename / Copy / Save As,
  the commit view's New Branch / New Tag / Edit Commit Message, Rename Bookmark, and Export to Text
  File) goes through it, and it only blurs and refocuses when the editor actually had the focus
  (`editorHasFocus`), so a prompt opened from a panel does not steal it. Proven live:
  Go to Line:Column to `111` confirmed with Enter left `fixtures/rust-app/src/lib.rs` byte-identical
  (4461 bytes, no leading newline, which the same flow added before), and typing after the alert
  still lands in the buffer at the caret.
- **Code › Surround With** (`nsh/src/editor/surround.ts`, `code.surroundWith`, ⌥⌘T): the
  reference's surrounder tables ported whole (all 27 bodies, every language key the reference
  answers: java, kotlin, python, go, zig, rust, the JS/TS family and the shared C-family set) with
  the live-template expander subset they need: `$SELECTION$` dedented by the first line's indent
  and re-indented by the body's own tabs, `$END$` removed and turned into the caret position, each
  declared variable taking its default with a quoted placeholder unquoted. The action reads the
  selection, gates statement and expression entries the way the reference's `surroundersFor` does,
  opens the picker when several apply, applies as one edit and syncs through `doc_edit`. Proven
  live: `work();` selected in a Rust file, ⌥⌘T listed `if`, `if / else`, `if let`, `while`, `loop`,
  `for`, `{ }`, `unsafe { }` and the spaced region, and picking `while` wrote `while  {\n\twork();\n}`
  to disk with the caret at 3:2.
- **A keymap defect fixed** (`nsh/src/platform/keymap.ts`): `refactor.safeDelete` is bound to
  ⌘⌦, a delete key the focused text field owns, so it never fired from the editor until the
  binding passed `when: "always"`; `keymap.test.ts` now pins it with the other chords that ask for
  the key back.
- **Code › Move Statement Up / Down** (`nsh/src/actions/tasks.ts`, ⌘⇧↑ / ⌘⇧↓): those two chords had
  the same defect the wave-10 note recorded as a control (`nsh/src/platform/keymap.ts`): arrows move
  the caret, so the focused editor kept ⌘⇧↑ and the binding never fired, while the same actions ran
  from Find Action. Both bindings now pass `when: "always"` and `keymap.test.ts` pins them in
  `needAlways`. Proven live: the caret on `lib.rs` line 30 moved `30:1 -> 29:1` for ⌘⇧↑ and
  `30:1 -> 31:1` for ⌘⇧↓ and the saved file differed (the closing brace at line 29 moved to 30, the
  blank line at 30 to 31), where both chords had left the caret and the file untouched before.
- **The rest of that class, fixed with it** (`nsh/src/platform/keymap.ts`, all in `needAlways`):
  `navigate.nextMethod` (⌃⇧↓), `navigate.previousMethod` (⌃⇧↑), `navigate.relatedSymbol` (⌃⌘↑),
  `navigate.back` / `navigate.forward` (⌘[ / ⌘], ⌥⌘← / ⌥⌘→), `editor.nextTab` / `editor.prevTab`
  (⌃→ / ⌃←) and the four `toolwindow.resize*` (⌃⌥arrows). Measured on two bundles served by the same
  `openidea-server --web` against the same scratch project, one built from the commit before the
  fix and one after: on the old bundle ⌘[ and ⌥⌘← changed nothing at 30:1, ⌃→ moved the caret
  inside the buffer (`30:1 -> 31:8`, the editor's own word move) instead of switching tabs, and
  Next Method from 30:1 and Previous Method from 40:1 both left the caret where it was while Find
  Action runs them (`Next Method` to 31:1, `Previous Method` to 27:1); on the new bundle ⌘[ and
  ⌥⌘← took the caret `30:1 -> 1:1`, ⌃→ / ⌃← switched the two open tabs, Next Method moved
  `30:1 -> 31:1`, Previous Method `30:1 -> 27:1`, and Related Symbol and the resize chords changed
  the layout (with the Project window showing, Stretch to Left widened it to `1160px` from
  `1136px`, where the old bundle stayed at `1136px`; Stretch to Top and Stretch to Bottom apply to
  the terminal, the bottom-anchored window). Back and Forward round trip on the new bundle: Go to
  Line `30` left the caret at 30:1, ⌘[ took it to 1:1 and ⌘] put it back at 30:1, where on the old
  bundle ⌘[ stayed at 30:1 and ⌘] moved the caret to 30:5 by indenting. `navigate.back` and
  `navigate.forward` also need `overFocused`, because nsh's editor binds ⌘[ and ⌘] itself: before
  the fix ⌘] indented the line to `30:5` and changed the file, after it the chord reaches the
  binding and the file is untouched. ⌥⌘← / ⌥⌘→ answer with `always` alone, measured separately
  before `overFocused` was added. The same class, one key over: `navigate.lastEditLocation`
  (⌘⇧⌫) is bound by the editor as a delete, so from editor focus it removed the blank line above
  the caret and moved to 99:43 instead of walking the edit history; with `always` and `overFocused`
  it reaches the binding, proven by typing a character at 30:1, moving to line 100 and pressing
  ⌘⇧⌫, which lands back at 30:1 where the old bundle went to 99:43. `code.deleteLine` (⌘⌫) was
  measured in the same pass and removed the same line on both bundles, so it was left as it was.
- **`toolwindow.hideActive` (`⇧Esc`), the same class one key over** (`nsh/src/platform/keymap.ts`):
  Escape blurs the focused text field, so with the Project window showing and the editor focused the
  chord fired only on the second press (the first moved the focus `TEXTAREA` to `BODY` and left the
  tree at `300x896`, the second hid it). With `when: "always"` the first press hides the window and
  the focus stays in the editor, where `overFocused` alone was measured and changed nothing.
  Measured on two bundles served by the same `openidea-server --web` against the same project, one
  built from the commit before the fix and one after; the file stayed at 4461 bytes and typing
  afterwards still landed in the buffer. With nothing showing the chord now reports `No tool window
  is showing` instead of nothing, and inside the Go to Line input it hides the window behind the
  dialog, which is the trade-off the other `always` bindings already carry.
- **The alt+arrow pair, the same class with the editor's own line moves in the way**
  (`nsh/src/platform/keymap.ts`): the editor binds `alt+Up` / `alt+Down` as Move Line Up / Down,
  so `code.extendSelection` (⌥↑), `code.shrinkSelection` (⌥↓), `code.moveLineUp` (⌥⇧↑) and
  `code.moveLineDown` (⌥⇧↓) never reached their own actions from editor focus. On the old bundle,
  with the caret at 30:1: ⌥↑ ran the editor's line move (`30:1 -> 29:1`, line 29 `    }` replaced by
  an empty line), ⌥↓ ran the other one (`30:1 -> 31:1`, the empty line 30 filled with
  `pub fn total_value`), and ⌥⇧↑ and ⌥⇧↓ both inserted a stray blank line at line 31 (165 lines became 166) with the caret left at 30:1 and 31:1. Their Find Action entries do something else: Extend
  Selection `30:1 -> 31:1`, Shrink Selection stays at `30:1`, Move Line Up `30:1 -> 29:1` moving the
  line rather than blanking it, Move Line Down `30:1 -> 31:1`. With `always` and `overFocused` the
  four chords match those: ⌥↑ `30:1 -> 31:1`, ⌥↓ `30:1 -> 30:1`, file untouched by both, ⌥⇧↑
  `30:1 -> 29:1` and ⌥⇧↓ `30:1 -> 31:1`, each moving its line with the file staying at 165 lines.
  `always` alone was measured and the four chords behaved exactly as on the old bundle, so the key
  the editor takes back needs `overFocused` as well as `always`. Trade-off, measured on the same
  bundles with the Find Action field focused and `move line` typed: on the old bundle ⌥↑ moved the
  field's caret to 0 and ⌥⇧↑ did the same, on the new bundle the chords reach their actions instead
  and the field keeps its caret, the file unchanged either way.
- What is left dead is 15 of 166. The scout that chose these two re-checked the other 15 against
  this tree and found no honest path for them: no split-pane model in the shell
  (`editor.splitRight` / `nextSplitter` / `prevSplitter`), no grouped-window concept
  (`window.*`), no column mode in the native editor (`editor.toggleColumnSelection`), no clipboard
  history (`code.pasteFromHistory`), no completion kind (`code.smartTypeCompletion`), no
  live-template store (`code.insertLiveTemplate`, `code.surroundWithLiveTemplate`), the folder
  picker's capability ungranted and it never yields the folder's own path (`file.openProject`), no
  structured settings editor (`file.projectStructure`), and no build-output tracking for the
  JVM-class redefinition command that exists on the wire (`run.updateApplication`).

## Wave 10

Three more places the reference has and the port did not, each proven in the packaged web build
served by a real `openidea-server --web` against a scratch project with an `.editorconfig`.

- **Code › Move Element Left / Right** (`nsh/src/editor/moveElement.ts`, `code.moveElementLeft` /
  `code.moveElementRight`): the reference's `cm/moveElement.ts` ported to a pure string module:
  `elementSwap` finds the innermost comma-separated list with more than one element around the
  caret (walking outward up to 16 levels), swaps the element with its neighbour and returns the new
  caret offset inside the moved element. Bracket matching tracks quotes and line/block comments
  instead of CodeMirror's tree, which is the one honest difference and is stated in the header. The
  action reads the caret, applies both edits as one, sets the caret and syncs the buffer through
  `doc_edit`. Proven live: `f(alpha, beta)` with the caret in `alpha` became `f(beta, alpha)` and
  back, caret landing inside the moved element both ways.
- **View › Recent Changes** (`nsh/src/platform/recentChanges.ts`, `localHistory.recentChanges`):
  the reference's Local History listing over `history_list_dir` on the project root, newest first,
  consecutive revisions of one file with the same label collapsed, capped at 40. A pick restores
  that snapshot through `history_restore`; a label entry has no blob behind it
  (`HistoryKind::Label => e.id.is_empty()` in `ide-workspace`, and `history_restore` rejects a
  non-hash id), so a label row only says so instead of calling the command. Proven live: after one
  saved edit the picker listed `src/main.rs (Saved)` and `src/main.rs (Original)`, and picking the
  older one put `fn main() {` back on disk with `Restored src/main.rs` in the balloon.
- **Status bar: indentation and the read-only attribute** (`nsh/src/workbench/statusBar.ts`,
  `nsh/src/editor/tabs.ts`, `nsh/src/editor/EditorArea.tsx`): `editor.indent` (right, 50) and
  `editor.readOnly` (right, 55), the reference's own alignments and priorities. The indent label is
  the backend's `editorconfig` pair mapped to the reference's wording (`4 spaces`, `Tab (2)`) and
  shown only when the wire carries one; no default is invented. The read-only item says
  `Read-only` when the open document is, and nothing otherwise. Neither has an action: this shell
  has no indent-change command and the reference's lock widget toggles a writable bit through
  `file.toggleReadOnly`, which stays out of scope here (its header entry says why). Proven live: a
  file with `indent_size = 4` in its `.editorconfig` showed `4 spaces` in the bar, and the same file
  `chmod 444` showed `Read-only`.
- **Status item hints are tooltips now** (`nsh/src/workbench/Workbench.tsx`): the `StatusItem` type
  had a `hint` field with nothing reading it, so the two new items would have shipped without their
  reference tooltips. `StatusEntry` renders it as the bar's tooltip and keeps it as the accessible
  name of a pressable item.
- **A buffer-sync defect fixed** (`nsh/src/actions/code.ts`): both `doc_edit` write-backs read
  `openDocument()` after an await and wrote the result into whatever document was focused by then,
  so a tab switch while the server was busy could paste the old text into the new tab's model.
  Only the document the edit belongs to takes the new text now.
- **A keymap defect fixed** (`nsh/src/platform/keymap.ts`): `code.moveElementLeft/Right` and
  `localHistory.recentChanges` never fired while the editor had the focus, because arrows move the
  caret (which the text field owns) and `Alt+Shift+C` types a character on macOS. The three
  bindings now pass `when: "always"`, as the file's own rule says editor chords must, and
  `keymap.test.ts` pins them. Control: the pre-existing `code.moveStatementUp` (`mod+shift+up`),
  which also lacked the flag and did nothing from editor focus, was left as it was in this wave and
  fixed in wave 11.
- Wave 10 takes the dead-shortcut set from 20 of 166 to 17: `code.moveElementLeft`,
  `code.moveElementRight` and `localHistory.recentChanges` now answer. The 17 that remain, listed in
  `nsh/src/platform/keymap.test.ts`: `code.insertLiveTemplate`, `code.pasteFromHistory`,
  `code.smartTypeCompletion`, `code.surroundWith`, `code.surroundWithLiveTemplate`,
  `editor.nextSplitter`, `editor.prevSplitter`, `editor.splitRight`, `editor.toggleColumnSelection`,
  `file.openProject`, `file.projectStructure`, `refactor.safeDelete`, `run.updateApplication`,
  `window.next`, `window.nextTab`, `window.previous`, `window.previousTab`.

## Wave 9

Three shortcuts that the keymap named but nothing answered now wire to real work, and a fourth
action was fixed at its root. Each was proven in the packaged web build served by a real
`openidea-server --web` against `fixtures/rust-app`, driven by Playwright.

- **Code › Unwrap/Remove** (`nsh/src/editor/unwrap.ts`, `code.unwrap`): the reference's
  `unwrapOptions` ported over the syntax-tree chain (`syntax_node_at`), so the `if` / loop / `try`
  around the caret is replaced by its own body, an `else` / `catch` branch keeping that branch. One
  candidate applies at once, several go through the picker. Proven live: the caret inside a nested
  `if` listed `Unwrap 'if'` and `Unwrap 'for'`, and picking the first rewrote the buffer with the
  caret left at 5:9; the edit went through `doc_edit` so Save keeps it.
- **Find › Replace in Path** (`nsh/src/panels/find.tsx`, `nsh/src/panels/replaceSummary.ts`): a
  Replace toggle, a replacement field, Preserve Case and Replace All over `replace_in_files` with
  `targets: []` and `allInScope: true`, then the search re-runs so the list shows what disk holds.
  Proven live on the fixture: `inner` replaced by `outer` reported `Replaced 1 match in 1 file`, and
  the file on disk held `let outer = i;` (restored afterwards).
- **Navigate › Custom Folding Regions** (`nsh/src/editor/customRegion.ts`): the reference's
  `cm/regions.ts` marker parser ported verbatim and its region listing ported to plain text, so
  `//region Name` blocks in the open buffer become a picker with the name and its line; picking one
  puts the caret on the marker line. The reference adds the first non-space column and shows the
  name at the caret; here the caret lands on the line and the name is a notification. Proven live: a
  probe file's two regions listed as `Alpha :1` and `Beta :11`, and picking Beta moved the caret to
  11:1.
- **A re-root defect fixed** (`nsh/src/platform/session.ts`, `nsh/src/panels/project.tsx`):
  `file.openRecentProject` called `open_project` and left the window on the old project, because the
  root was only ever set at boot. The new `session` module owns the switch: it closes the tabs
  (guarded: a cancelled save leaves the project as it was), sends `open_project`, then moves the
  root signal. The tree clears its cached listings on a root change, and its row component now reads
  its row where it is used: nsh's `List` recycles cells, so a row destructured at render time kept
  the previous project's file names. Proven live: header `rust-app` → `go-app`, the tree showing
  `go.mod`, `cmd`, `internal`, and the open tab closed.
- **A keymap defect fixed** (`nsh/src/platform/keymap.ts`): nsh hands the focused text field the keys
  that type, move the caret or delete, and the native editor also binds `mod+l` itself (select
  line), so `code.unwrap`, `navigate.findAction` and `navigate.gotoLine` never fired from the editor,
  which is where all three are used. The bindings now pass `when: "always"`, and Go to Line passes
  `overFocused: true` as well. Proven live from editor focus: the palette opens, Go to Line opens
  its dialog and jumps to 4:9, Unwrap opens its picker. `keymap.test.ts` pins the three options.
- Deliberate refusals kept and re-measured: `code.smartTypeCompletion` stays dead (the expected-type
  filter is 287 lines plus completion resolve and an inheritance graph), `editor.toggleColumnSelection`
  stays dead (the native editor has no column mode), `file.openProject` stays dead (no folder picker
  returning an absolute path).

## Wave 7

Five panels gained operations their reference window has, each on real wire commands and each proven
live on a served `openidea-server --web` against `fixtures/rust-app` (websocket frames watched,
screenshots in the lane's scratch directory). `git` was the one rated a shell in
`docs/audits/panel-depth.md`.

- **Git** (`nsh/src/panels/git.tsx`, `gitModel.ts`): a commit row opens its details (`vcs_log_details`
  for the message and containing branches, `vcs_commit_files` for the changed files) with a back
  button, the reference's commit context menu (Copy Revision Number, Copy Commit Message, Create
  Patch, Cherry-Pick, a Checkout submenu of containing branches plus `Revision '<id>'`, Reset to
  Here, Revert, Undo Commit, Edit Message, New Branch, New Tag) and branch switching through a
  filterable picker on `vcs_branches` + `vcs_checkout`. Proven live: details open with a real file
  row, the menu shows all 12 labels, the picker lists branches, no accidental checkout.
- **Terminal** (`terminal.tsx`, `terminalSessions.ts`): a tab strip of PTY sessions, one emulator per
  session hidden rather than destroyed, `+` for a new one, a close per tab that kills its PTY, the
  empty state when the last one closes, re-attach on remount through `term_list` + `term_attach` with
  `reconcilePlan` binding panes to the tabs that already list them (a tool window switch no longer
  duplicates a tab), and `terminalExited` dropping a tab whose shell exited.
- **Problems** (`problems.tsx`, `problemsFilters.ts`, `problemsFixes.ts`): a quick fix per row from
  the server's own code actions at the problem's own position, whichever file it is in
  (`doc_open` when no tab holds it, `lsp_code_actions`, `lsp_apply_code_action`, `doc_snapshot` to
  re-read the buffer, `doc_close` after), severity toggles and a text filter with Clear, and the
  reference's copy gestures. Proven live: a missing import's fix applied, the file changed on disk
  and the diagnostic left the panel.
- **Structure and Usages** (`structure.tsx`, `structureView.ts`, `usages.tsx`, `usagesView.ts`): the
  Structure window gains the reference's View Options menu anchored at its button (source order,
  alphabetical, by kind, by visibility, Show Fields, Show Non-Public) and a type-to-filter field; the
  Usages window gains Rerun (cancelling the stale request), the three toggles that map onto the real
  `lsp_references` flags and Export to a text file in the scratches directory. Proven live: every
  flag combination read off the websocket, the menu anchored at the Sort button, the export file
  written.
- **A wire bug fixed** (`nsh/src/actions/editorSurface.ts`, `problemsFixes.ts`): `lsp_code_actions`
  takes `only: Vec<String>`, and a `null` argument fails deserialisation (`argument only: expected a
  sequence`), so the callers send `[]` for every kind. `code.showIntentions` had shipped broken.
- Refused in the modules' headers with reasons: Analyze Stack Trace and the inspection entries (no
  menu-group commands on the wire), the Problems grouping switches, terminal split and in-terminal
  find (no pane-splitting or search primitive), occurrence highlighting and a Usages preview pane.
  The Usages option labels and "Copy Problem with Location" are this port's own words, not copied
  reference strings, and say so where they are defined.

## Wave 6

- **Inlay hints** (`nsh/src/editor/inlayHints.ts`) as empty-range `EditorDecoration` labels: nsh's
  editor has no hint prop, and its decoration `label` is documented for exactly this ("parameter
  hints"). Proven live: `lsp_inlay_hints` is sent for the whole document and the hint text `: &Sku`,
  which appears in no source line, is rendered. rust-analyzer answers type hints for this fixture
  and no parameter-name hints, so the `sku:` case stays unshown.
- **Code lens** as `EditorBlock` rows (`nsh/src/editor/codeLens.tsx`), press running the lens
  command through `lsp_execute_command`. The command is proven sent; rust-analyzer returns no lenses
  for this fixture, so no row could be captured live and its layout and press are unit-tested only.
- **Document links** (`nsh/src/editor/documentLinks.ts`), with a Mod+press fallback to a link when no
  definition answers. Command proven sent; the fixture has no link-bearing file, so the follow is
  unit-tested only.
- Decorations compose: diagnostics keep their own prop, hints go in `decorations`, lens in `blocks`,
  so neither overwrites the other.

- **Side-by-side diff** in the Compare window: clicking a changed file opens two panes of that file,
  the revision's text from `vcs_file_at` against the working tree from `fs_read_text`, laid out by
  `vcs_diff_hunks`. Proven live for an added line (`+1 -0`, the new comment highlighted on the right)
  and a modified line (both panes filled, modify ink). The row layout has seven unit tests, one of
  which caught a real bug of mine: trailing common rows were counted as additions because the walk
  had no left cursor past the last hunk.
- One trap worth recording: the changed-file list is relative to the **git repository**, while every
  document command resolves against the **project**. When the repository sits inside the project
  (`fixtures/rust-app` in this worktree) the two disagree and `doc_open`/`fs_read_text` answer
  `os error 2`. The index is the authority: `find_files` returns the absolute path the document API
  accepts, and both the diff and the read go through it.

## Wave 5

- **Inline (ghost) completion** is bound: the editor's `onInlineCompletionRequest` answers through
  `lsp_inline_completion` and `presentInlineCompletion`, proven on the wire (`pos` correct,
  `automatic: true`, `doc` 1). The answer is empty on this fixture because rust-analyzer's stable
  build does not advertise `inlineCompletionProvider`, which `crates/ide-lsp/src/lib.rs:2697`
  filters on. The port owes the wire; the suggestion is the server's.
- **Rename proven end to end** from the keyboard alone: Shift+F6 on `Item::total_value` in
  `fixtures/rust-app/src/lib.rs` opens the prompt preselected with the current name, and typing the
  new one renames the declaration and its call site in `Inventory::total_value`, leaving the
  same-named `Inventory` method and the test name alone. The fixture is restored byte-identical.
  Two mistakes of my own during the proof, both worth recording: `lsp_prepare_rename` refuses with
  "No references found at position" when the caret sits on the `fn` keyword rather than inside the
  name, and Control+A on macOS moves to line start, so it appends instead of replacing.
- **Call hierarchy** answers: the Hierarchy window queries `lsp_call_hierarchy` and navigates a row
  to its file and line. Proven live: ctrl+alt+h lists four real callers of `Inventory::add`, and the
  Callees direction shows the root alone. Type hierarchy asks `lsp_type_hierarchy`; rust-analyzer
  refuses it, and the window says so rather than showing an empty tree.
- **Signature help** (`code.parameterInfo`) shows the server's signature at the caret with the
  active parameter emphasised.
- **Agent permission prompts**: `agent_respond` was never called, so a session asking permission
  stalled forever. The panel now pins the request above the composer and answers with the
  backend's own option ids (`null` cancels); the transcript renders through `TextView`'s markdown
  instead of plain text.
- **Find bar Escape** was broken: a `keymap.bind` did not reach it while the editor held the focus,
  so the bar stayed open. It is an `Overlay` anchored to the editor now, which takes Escape
  natively; proven closed after Escape.
- The backend exposes far more than the port calls: `lsp_rename`, `lsp_prepare_rename`,
  `lsp_signature_help`, `lsp_call_hierarchy`, `lsp_type_hierarchy`, `lsp_inlay_hints`,
  `lsp_code_lens` and the refactor family were all unbound. That is the wave-5 work.

## Closed in wave 4

- **Editor tabs** (`nsh/src/editor/tabs.ts`, `EditorArea.tsx`): documents are a list with a focused
  index, the strip shows one tab per file with its icon and close button, and the reference's tab
  actions (`editor.nextTab`, `editor.prevTab`, `editor.closeTab` and the close family) run through
  `nsh/src/actions/editorTabs.ts`. Proven live: three files open as three tabs.
- **In-buffer find and replace** (`nsh/src/editor/findBar.tsx`) on the native editor's `search` and
  `onSearchChange`: ⌘F floats the bar over the buffer's top-right without moving the text, the
  readout counts matches (`1 of 31` on `lib.rs`), ⌘R adds the replace row, and the matching,
  highlighting and wrapping are the editor's own.
- **Quick documentation and context actions** (`nsh/src/actions/editorSurface.ts`): F1 shows
  rust-analyzer's markdown for the symbol at the caret (proven: `InventoryError` with its variants
  and `no Drop`), the intentions picker lists and applies the server's own code actions.
- **Editor zoom** (`nsh/src/editor/zoom.ts`): the reference's ⌃⌥= / ⌃⌥- / reset keys move the
  buffer's font size through a fixed table; proven by pixel diff against a no-op control.
- **Panel context menus** on 8 panels, the project tree first: New File, New Folder, Rename,
  Delete, Copy Path, Copy File Name, Reload from Disk, Open in Terminal, each on a working command.
- **Tool windows complete by name**: `graphql` and the four Flutter DevTools windows are declared,
  registered and drawn (count 50 against the reference's 49 registrations).
- **Settings depth**: search, per-node sections and a per-leaf reset.

## Fixed in wave 4 (bugs, not gaps)

- `App.tsx` never registered `shell.ts`, `tasks.ts`, `editor.ts`: 94 ids dispatched only from tests,
  so the window logged `no action registered` for all of them.
- 90 of 166 bound shortcuts answered nothing. `⌘1`…`⌘0`, `Alt+F12`, `⌘F`, `⌘R`, `⌘B`, `⌥⌘B`,
  `⌘U` now work; each tool window key was proven live to reveal its panel. 88 remained dead after
  that wave and 15 are dead now, listed explicitly in `nsh/src/platform/keymap.test.ts` so the set
  can only shrink.
- `dark-hc` is generated now (`gen-theme.mjs`), 275 tokens differing from `dark`.
- Coverage claims in `docs/parity.md` were wrong and are corrected there with the reason.

## Closed in waves 2 and 3

Editor surfaces the audit rated absent or partial and which now answer, counted from
`docs/audits/editor-surfaces.md`: #17 diagnostic squiggles, #18 hover tooltip, #19 completion
popup, #22 intentions menu, #28 find/replace widget and #32 quick documentation are full, each
proven live against rust-analyzer; #2 editor tabs and #40 font zoom are partial (no tab reorder or
tab context menu; zoom has no wheel gesture and no size indicator). The audit file's own count of
the 51 wave-3 surfaces is 4 full, 5 partial, 42 absent; the wave-8 re-rate of the same 51 gives 8
full, 14 partial, 29 absent, and 12/18/31 over the 61 surfaces it lists. The 10/5/36 this sentence
used to carry matches neither, so it is dropped.

- **Editor hooks bound** (`nsh/src/editor/lsp.ts`): `diagnostics`, `onHover` / `onHoverEnd`,
  `onCompletionRequest` + `presentCompletions`, `onDefinitionRequest` + `presentDefinitionLink`.
  Proven live against rust-analyzer on `fixtures/rust-app`: a hover popup carrying rust-analyzer's
  own `no Drop` note, a completion list of the 8 real `Inventory` methods, an unused-import
  squiggle from the server's diagnostics.
- **Context menu primitive** (`nsh/src/ui/contextMenu.tsx`), `Overlay` anchored to the press point,
  `MenuItem` / `Submenu` rows, one level. Proven live on the tool window stripe.
- **Window header actions** on 7 windows (`git`, `pullRequests`, `githubIssues`, `nuget`,
  `unitTests`, `remoteHost`, `compare`) plus the ⋮ menu that reuses the stripe's four ids.
- **List picker** (`nsh/src/ui/pickOne.tsx`) rebuilt as an `Overlay` with a filter field, arrow
  keys, Enter to pick and a single-key server search mode; Go to File / Class / Symbol now open one
  overlay and narrow as you type, proven by opening `lib.rs` from the keyboard alone.
- **Settings dialog** (`nsh/src/ui/settingsDialog.tsx`), schema-driven from `settings_get`, writing
  leaves through `settings_set` (proved: `tabSize` 4 to 6 and back).
- **Status bar** registry (id, align, priority, text, action, icon) with the caret bound to the
  editor's selection, and the branch / info widgets carrying the reference's icons.
- **Icons** 46 to 123, `fileIconFor` for 57 file types, drawn in the project tree, window headers
  and the status bar.

## Wave 8 parity check: measured answer

Re-measured on `08c229fb7` against reference `20484f0c9` with five independent read-only audits
(full reports under `$JCODE_SCRATCH_DIR/parity/w8/`: `panel-depth.md`, `editor-surfaces.md`,
`actions-menus-shortcuts.md`, `features-views.md`, `chrome.md`). The answer to "is it all
migrated" is **no**, and it cannot be. (The 46.2k LOC this line used to give for `nsh/src` does not
reproduce: at `08c229fb7` the tree holds 28.6k lines of `nsh/src` including tests, and the current
tree has 32,070 lines without them.)
The menu-ids, action-ids and keymap rows carry the later re-measure (225 of 360, 233 ids, 151 of
166 answering); the other rows are the `08c229fb7` figures.

| Axis                                            | Reference                                   | nsh                                                     | Coverage                                    |
| ----------------------------------------------- | ------------------------------------------- | ------------------------------------------------------- | ------------------------------------------- |
| Tool windows by id                              | 50 static ids + dynamic `plugin.*`          | 50 declared, 50 `addPanel` calls                        | **100% of the static ids**                  |
| Window depth (rubric: "primary job doable")     | 50 windows                                  | 20 full, 29 partial, 1 shell, 1 missing (`plugin.*`)    | **39% full**                                |
| Window depth (wave 7 rubric: "every operation") | 50 windows                                  | 3 full, 44 partial, 3 shell                             | **6% full**                                 |
| Editor surfaces                                 | 61 (51 wave-3 list + 10 found now)          | 12 full, 18 partial, 31 absent                          | **20% full**                                |
| Features (`src/features/` entries)              | 63 (60 dirs + 3 files)                      | 1 full, 38 partial, 24 absent                           | **1.6% full**                               |
| Menu items                                      | 360 distinct action ids                     | 225 resolve at runtime                                  | **62.5%**                                   |
| Reference action ids                            | 2854 namespaced ids                         | 233 declared                                            | **8.2%**                                    |
| Keymap ids                                      | 553 declared, 391 with strokes, 420 strokes | 166 ids, 175 strokes; 151 answer, 15 dead               | **26% of the reference's bound ids answer** |
| Status bar items                                | 23                                          | 7                                                       | **30%**                                     |
| Settings pages                                  | 126 static pages                            | 109 keys reachable in one flat schema dialog, 17 absent | **86% of keys, 0 structured editors**       |
| UI primitives                                   | 43 components                               | 18 used, 12 more in `nsh/base` unused, 14 no equivalent | **42% used**                                |
| Editor kinds / banners                          | 43 kinds, 19 banners                        | 0, 0                                                    | **0%**                                      |
| Icons                                           | 1305 SVGs                                   | 129                                                     | **9.9%**                                    |
| Themes                                          | 5 built-ins + plugin themes                 | 3 generated, light/dark only at runtime                 | **2 of 5**                                  |
| Dialogs asked by chrome                         | 17                                          | 8 in reduced form                                       | **47%**                                     |

Two caveats worth keeping honest. The 39% window figure and the wave 7 6% figure rate the same
code: wave 7 required every operation of a window, wave 8 accepts the primary job. Neither is a
regression; they are different bars, so the number to quote must name the bar. The keymap "420
strokes" is the reference at `e40669431` counted per declared id: 420 inline over 391 ids, plus
five entries that share a const array of 2 each, 430 strokes over 396 ids in all. The 418 in the
older row is the same rule on a reference two commits earlier (`633392d1d4`, 2026-12-18), not a
different bar.

The reconciliation: the wave-7 text still says 51 editor surfaces (10/5/36), 62 feature
dirs (3/29/30), 162 menu ids and 418 strokes. The re-measure gives 61 editor surfaces (12/18/31),
63 feature entries (1/38/24), 220 of 360 menu ids resolving at runtime and 553 keymap ids. Where
they disagree the counted value replaces the estimate; the docs above keep the wave-7 text as
the dated record. The static menu spec itself holds 376 distinct `act`/`accel`/`hinted`/`toggle`
ids, which is a wider bar than the 360 the runtime dump sees; the wave-8 "163 menu ids" was
that wave's count and is superseded by the 220 above.

### What is still missing, ranked by visibility

1. **No image, hex, media or Markdown viewer**: a PNG shows nothing, a README shows raw text
   (`src/features/viewers/index.ts:239,245,251,257`).
2. **Editor splits, sticky scroll, breadcrumbs, editor context menu**: one buffer, one view
   (`src/editor/core/view/EditorArea.tsx:310-349`, `cm/stickyScroll.ts:1-6`,
   `core/contextMenus.ts:54`).
3. **Gutter work**: no breakpoint, VCS change bar, blame, bookmark, run or colour-preview gutter,
   and no diagnostics overview ruler (`src/features/debugger/editor/breakpointGutter.ts:1-5`,
   `src/editor/core/cm/lanes.ts:2-8`).
4. **`nuget` is the one shell**: it lists versions and cannot search, install, update or remove
   (`src/features/dotnet/edit.ts:25-31` vs `nsh/src/panels/nuget.tsx:15`).
5. **No plugin system**: no plugins page, no plugin views, no plugin themes
   (`src/features/plugins/settingsPages.ts:29`, `views/viewWindows.tsx:192`).
6. **No project trust dialog** (`src/features/project-trust/index.tsx:30`).
7. **Search Everywhere and Run Anything** do not exist, and `Shift Shift` cannot be spelled in
   nsh's keymap (`src/platform/keymaps/intellij-macos.ts:11`, `src/features/run-anything/index.ts:12`).
8. **Status bar is 7 items of 23**: no run config, memory indicator, LSP status, interpreter,
   recording, no task progress with cancel (`src/workbench/StatusBar.tsx:344`).
9. **15 dead shortcuts remain of 166 bound** (`nsh/src/platform/keymap.test.ts`): the refactor
   extract family, `code.generate` / `code.insertLiveTemplate` / `code.surroundWithLiveTemplate`,
   the split/window ids, and the configuration pickers. Closed since this list was written:
   `code.completion` (Ctrl+Space), `code.extendSelection`, `code.shrinkSelection`,
   `navigate.gotoLine` (Cmd+L), `navigate.findAction` (Cmd+Shift+A), `code.optimizeImports`
   (Ctrl+Alt+O), `navigate.selectIn` (Alt+F1, reveals the open file in the Project tree; the
   reference's chooser over several targets is skipped for that one destination),
   `navigate.showFilePath` (Cmd+Alt+F12, copies the path: there is no reveal-in-file-manager
   command to open a file manager on it), `code.moveStatementUp` / `code.moveStatementDown`
   (Cmd+Shift+Up/Down, the native line move; the reference moves by syntax tree when it can) and
   `navigate.back` / `navigate.forward` / `navigate.lastEditLocation` (Cmd+[ / Cmd+] /
   Cmd+Shift+Backspace over the ported navigation and edit histories; one pane, no input
   targets, so Back never returns to a search box or a terminal, which the reference's history
   does), `navigate.recentLocations` (Cmd+Shift+E, the same history in the picker; the
   reference's Recent Files popup and its edited-only filter are not ported) and
   `run.chooseConfig` / `run.chooseDebugConfig` (Ctrl+Alt+R / Ctrl+Alt+D, pickers over the run
   and debug panels' own configuration lists; the reference's popup also offers Edit and Add) and
   `code.showErrorDescription` (Cmd+F1, the diagnostics at the caret in a notification rather than
   the reference's anchored hint), `debug.showExecutionPoint` (Alt+F10, the Debug window's frame
   selection now also opens the frame's source; the window's own frame rows still do not) and
   `db.openConsole` (Cmd+Shift+L, the Database window's single SQL field takes the focus; the
   reference opens a console tab per data source, which this port does not have) and
   `code.implementMethods` / `code.overrideMethods` (narrowed from the server's own code actions,
   as the reference does; no separate dialog, the picker already there) and the refactor family
   `refactor.thisMenu` / extract / inline / move / changeSignature (the reference's catalog ported;
   Safe Delete stays out: it needs its dialog, and Rename is registered on its own name prompt
   rather than through the catalog) and `navigate.nextMethod` /
   `navigate.previousMethod` (the document outline's methods and types, walked from the caret)
   `code.pasteAsPlainText` (the clipboard's text inserted at the caret through the native
   editor's own insert) and `navigate.toggleBookmarkWithMnemonic` (a picker over the Bookmarks
   window's 36 mnemonics; taking one moves the bookmark that held it, as the reference's
   per-project uniqueness implies), `code.expressionTypeInfo` (Ctrl+Shift+P, the hover's code
   block reduced to the symbol's type in the popup the pointer's hover already uses; the reference
   builds its own popup from the same text) and `navigate.superMethod` (⌘U, up to three levels of
   supertypes through `lsp_type_hierarchy`, then the files' outlines; servers without a type
   hierarchy answer nothing, which is why rust-analyzer gets no super method here, and a hit in
   a library source the server provides, a `jdt://` document, is reported rather than opened
   because this port has no viewer for virtual documents),
   `debug.quickEvaluate` (the selection, else the expression at the caret from the line's text,
   evaluated with the "watch" context and shown in a notification; the reference shows a value
   hint and reads an operator's expression from its parse tree, which this editor does not
   expose) and `project.copyElement` (F5, the tree's selected row or the open file, copied beside
   itself under a name suggested the reference's way; the reference's Copy dialog also picks a
   destination folder and can open the copy in the editor) and `file.saveAs` (the open file's
   buffer copied to a new name in the same folder through `doc_copy_as`, unsaved edits included;
   the reference's dialog also picks a folder and a Java class's name must be renamed with it) and
   `navigate.relatedSymbol` (the C family's other side, header ↔ source, by name through
   `find_files_named`; the reference's provider registry for component files, Python stubs and
   framework counterparts is not ported) and `run.editConfigs` (the Run window's Edit button and
   the Configurations editor: name, kind, command, arguments, working directory and environment
   over `run_save_configs`; only user configurations are written, an edited detected one becomes
   a user override, and removed detections are suppressed; the reference's dialog also has
   folders, templates, per-type fields and `.vscode/launch.json` import) and
   `debug.toggleTemporaryBreakpoint` (the project's
   breakpoints are a per-file map with a `temporary` flag, toggled at the editor's caret line, and
   a breakpoint stop spends the temporary one that the top frame hit; the reference also keeps
   the list in localStorage across a restart, which this port does not), `debug.forceStepInto`
   (Alt+Shift+F7, the same step in as Step Into: DAP has no ignore-filters flag, and the
   reference itself maps it that way), and `code.cyclicExpandWord` /
   `code.cyclicExpandWordBackward` (Alt+/ and Alt+Shift+/, the caret's word prefix completed from
   the open file's words and the other open editors', cycling on repeated presses; the native
   editor has no hippie completion, so the action runs it on the text the editor shows),
   `code.generate` (the server's code actions narrowed to the generate family by kind, title or
   java-analyzer's `implement_methods` data id; the reference's per-language generate entries are
   not ported), `code.quickDefinition` (the definition's target read with `fs_read_text` and shown
   as a few lines in the hover popup; the reference peeks it in an editor of its own) and
   `layout.restoreCurrent` (Shift+F12, the default layout: this port stores no named layouts, so
   the default is the one it restores, as the reference does when none is active) and
   `navigate.methodHierarchy` (the class hierarchy of the method's class, the outline naming the
   method and the server resolving its declaring type; each class is marked by whether it declares
   the method, and stays unmarked where the outline cannot tell, as Rust nests methods under an
   `impl` block), `view.quickSwitchScheme` (the reference's picker reduced to its Theme section:
   Light, Dark and Follow System over `setColorScheme`, since this port has one keymap, one
   generated theme and no view modes; only the effective appearance is readable, so Follow System
   never carries the Current marker), `run.runContext` / `run.debugContext` (a Rust file's Cargo
   target derived from `run_cargo_targets` the reference's `cargoTargetProduction` way, one target
   run directly and several offered in a picker, Debug dropping a bench target because it has no
   debug adapter; the reference also derives targets for Go, Python,
   JVM and script files and picks tests and elements inside a file, which this port has no lookup
   for) and `navigate.gotoTest` (the reference's naming conventions per language plus the Rust
   `#[cfg(test)]` module as a candidate, resolved through `find_files_named`; this port has no
   source/test roots to rank by and no file templates, so "Create New Test…" is not offered),
   `code.unwrap` (the syntax-tree chain at the caret, one candidate applied at once and several
   through the picker, with the edit going through `doc_edit`), `find.replaceInPath` (a Replace
   toggle, a replacement field, Preserve Case and Replace All over `replace_in_files` with
   `allInScope`, then the search re-runs; single-match replace and the file mask fields are not
   ported) and `navigate.customRegion` (the buffer's region markers picked by name with their
   line, picking one putting the caret on the marker line; the reference's hint popup at the caret
   is a notification here, and the reference also adds the first non-space column, which the
   native editor's reveal does not).
   Still unbound: Cmd+G (find next), Shift+Enter, Ctrl+Shift+J.
10. **Editor kinds and settings structure**: notebooks, Docker logs, GitHub issues and DB tables
    have no editor kind (0 of 41), and every list-valued settings page is read-only
    (`nsh/src/ui/settingsDialog.tsx:14-17`).

## What parity actually requires

Written before wave 2 and left in place as the plan of record. What each item became: hooks are
bound (waves 2, 3, 5, 6), the context menu primitive exists with 8 panels on it (waves 4 and 7),
header actions exist on 9 windows and not 32, overlays and the settings dialog ship with the 28
pages still absent, and the five missing windows were declared in wave 4. The list below still
marks the order of what remains.

1. **Bind the native editor's hooks**: completion, hover, diagnostics, decorations, folds, search,
   context menu. The API exists; this alone moves the editor from 8% to most of its surface.
2. **A `showContextMenu` equivalent** plus per-item enabled/checked state, used by the tree, the
   lists and the editor. This unlocks the operations behind most of the 33 partial windows.
3. **Header actions**: the action row and ⋮ menu on each window, so 32 windows gain their own
   operations.
4. **Overlay + settings surfaces**: the 6 missing primitives, then the 28 pages.
5. Icons (682 names), the status bar, and the five missing windows. Mechanical, large.

## Wave 14 re-measure (be4076c2fa)

Read-only audits re-ran the editor and status bar axes on this head. The two rows they
replace above are stale in both directions: the editor is further along than the "61
surfaces" line says, and the status bar is thinner than "the status bar" as a pending item
suggests.

| Axis             | Measured on this head                                 | Method                                                    |
| ---------------- | ----------------------------------------------------- | --------------------------------------------------------- |
| Editor surfaces  | 16 full, 6 partial, 29 absent of the 51 itemized rows | `docs/audits/editor-surfaces.md` note, prop wiring grep   |
| Status bar items | 24 registered by the reference, 7 drawn by the port   | `nsh/src/workbench/statusBar.ts`, reference registrations |

Editor rows that landed after the table was written: tabs, find and replace, completion,
inline completion, signature help, hover, quick documentation and definition peek,
diagnostic squiggles, code lens, inlay hints, Go to Line, font zoom, the editor status items
and the diff tab. Still absent: splits, every gutter marker, the overview ruler,
breadcrumbs, sticky scroll, the editor text context menu, column selection, occurrence
highlight, rainbow brackets, whitespace rendering, fold preview, rendered docs, the merge
editor, notebook cells, overwrite mode and drops.

The native editor's gutter mark strip, overview ruler and `onLineNumberPress` exist in the
API and no caller uses them; `nsh/src/actions/editor.ts` names them now.

Status bar: the reference hides items with nothing to say, which is why a live probe at
1440x900 showed four boxes from 24 registrations. Portable and absent in the port:
`code-insight.servers` (language servers, `lsp_servers`), `editor.breadcrumbs`
(`doc_outline`), `workbench.tasks` (`IdeEvent::Task`, `cancel_task`) and
`editor-lsp.usagesStatus`. Not portable without a feature the port lacks: `vim.mode`,
`unity.pipeline`, `macros.recording`, `mcp.background`, `remote.*`, `app.lightEdit`,
`plugin.<key>`.

## Wave 15 re-measure (0f0c67b2e8 plus this round)

Four port lanes on the wave-14 audit lists: the editor gutter marks, the editor text context
menu, ten settings pages that rendered empty, and the six dead menu ids the wave-14 audit
ranked highest. The gutter, the menu and the ruler are the three editor rows wave 14 listed
as absent and the native API already had.

| Axis                         | Wave 14                                    | This head                                         |
| ---------------------------- | ------------------------------------------ | ------------------------------------------------- |
| Served distinct menu ids     | 388, 234 resolve, 154 dead                 | 388, 253 resolve, 135 dead                        |
| Registered actions (runtime) | 258                                        | 284                                               |
| Editor gutter marks          | absent                                     | breakpoint dot per line, diagnostics on the ruler |
| Editor text context menu     | absent                                     | the reference's rows over registered ids          |
| Settings pages               | every list-valued page read-only (0 of 41) | `languageServers` and `tools` rows from commands  |

The served count comes from `menu_model` over the websocket on a packaged server on port
8997; the registered count from a runtime dump of `registeredActions()` after the same
`register*` calls `App.tsx` makes at boot, so both sides are the running program and not a
grep. The dead 135 are the same families the wave-14 audit listed as not portable (splits,
Subversion, remote hosts, live templates) plus the four it named as wirable and this round
did not reach: `editor.resetFontSizeAll`, `code.quickTypeDefinition`,
`analyze.runInspectionByName`, `debug.setNextStatement`.

What landed, by lane:

- **Editor gutter and ruler** (`nsh/src/editor/gutterMarks.ts`): a breakpoint's dot beside
  its line, faded when disabled and solid when enabled, through the native
  `EditorDecoration::gutter`; the file's diagnostics as centre-lane ruler stripes through
  `EditorDecoration::overview_ruler`. A press on a line number toggles the breakpoint there
  through `debug_set_breakpoints`, which the tests drive at the wire. The breakpoint store
  moved from the Debug panel to the leaf `nsh/src/panels/breakpoints.ts`, which is the
  reference's own `store.ts` split and what keeps the editor out of an import cycle with
  the panel.
- **Editor text context menu** (`nsh/src/editor/editorMenu.ts`): the reference's
  `editor/core/contextMenus.ts` order, labels and separators, Cut, Copy and Find in Files
  under its own selection condition, and every row the registry cannot run dropped,
  including a whole submenu whose ids are all unregistered. Refactor shows the port's own
  `extractField` and `extractParameter` beside the reference's extract rows, and Folding
  shows `code.foldToggle` where the reference has `code.fold` and `code.unfold`, which this
  port does not register. Live on the packaged server: the menu draws Show Context Actions,
  Paste, Copy / Paste Special, Find Usages, Go To, Folding, Rename, Refactor, Generate,
  Local History and Git, with no Cut or Copy while the caret has no selection.
- **Folding levels** (`nsh/src/editor/foldLevels.ts`, `nsh/src/actions/folding.ts`): the ten
  `code.expandToLevel1-5` and `code.expandAllToLevel1-5` ids, with the reference's own
  difference between scoping to the caret's smallest region and to the whole file. The
  computation is pure and unit-tested; the action layer reads `doc_folding` and applies the
  result with `setFolds`.
- **View and editor toggles** (`nsh/src/actions/view.ts`, `nsh/src/workbench/appearance.ts`):
  Status Bar, Toolbar and Tool Window Bars each flipping one boolean leaf of
  `AppearanceSettings` through `settings_set` and redrawing the workbench from signals;
  Soft-Wrap now reaches the native editor's own prop, `file.toggleReadOnly` flips the
  focused tab's flag, and `editor.resetFontSize` runs the same reset `view.resetZoom` does.
  Live: toggling Status Bar off removes the bar and writes `showStatusBar = true` or the
  refusal puts the toggle back; the round trip lands in `settings.toml` under `[appearance]`
  in camelCase, which is the wire format `settings_set` takes.
- **Settings pages** (`nsh/src/ui/settingsPages.tsx`): `languageServers` and `tools` render
  rows from `lsp_servers`, `languages` and `tools_list` where the tree alone gave an empty
  map, with an enabled checkbox and a tool path input written back through the dialog's own
  leaf path. The seven bare array groups carry the reference's empty sentence verbatim; the
  plugins page stays on its honest empty text because `plugin_list` is a stub.

The bands that remain open from this round are the ones the lanes deferred with reasons:
VCS annotations in the gutter (no blame API for the native decoration), sticky scroll,
rainbow brackets, the merge editor, and every settings page whose backend keys exist with no
UI page yet.

## Wave 16 re-measure (3178dcf3db plus this round)

| Axis                          | Wave 15                    | This head                                                       |
| ----------------------------- | -------------------------- | --------------------------------------------------------------- |
| Served distinct menu ids      | 388, 253 resolve, 135 dead | 376, 265 resolve, 111 dead on the same 376                      |
| Registered actions (runtime)  | 284                        | 296                                                             |
| Navigation Bar                | status bar item only       | three positions, in the status bar, above the editor, or hidden |
| Keymap Reference              | dead menu id               | dialog over the live bindings and registry                      |
| Local editor appearance       | absent                     | line numbers, whitespace marks, indent guides                   |
| Doc comment folding           | absent                     | Collapse and Expand Doc Comments                                |
| Quit, full screen, power save | dead menu ids              | registered over `Application`, `windows()`, and `settings_set`  |

Twelve ids landed: `app.quit`, `window.toggleFullScreen`, `file.togglePowerSave`,
`view.navigationBarTop`, `view.navigationBarStatusBar`, `view.navigationBarHidden`,
`help.keymapReference`, `editor.toggleLocalLineNumbers`, `editor.toggleLocalWhitespaces`,
`editor.toggleLocalIndentGuides`, `code.collapseDocComments`, `code.expandDocComments`. The
served count falls from 388 to 376 because the probe this round ran against the staged
v0.1.61 server rather than a freshly built one: the twelve ids the two servers disagree on
are Subversion, coverage, javadoc and similar families this port does not register either
way, so the comparison that matters is both registered sets over the same 376 served ids:
253 resolve before, 265 after, 123 dead before, 111 after. The method is the wave-15 one,
`menu_model` over the websocket plus a runtime dump of `registeredActions()` after the same
`register*` calls `App.tsx` makes.

What landed, by lane:

- **App and window ids** (`nsh/src/actions/appWindow.ts`): Quit through `Application.quit`,
  Toggle Full Screen reading `windows()` and `state()?.mode` and calling `setMode`, Power
  Save Mode flipping `general.powerSaveMode` with the appearance pattern's optimistic write
  and rollback. `window.next` and `window.previous` stay unregistered with the reason in the
  `shell.ts` list: one window, nothing to cycle. Live: the toggle writes
  `powerSaveMode = true` then `false` under `[general]` and the notification follows it.
- **Navigation Bar position** (`nsh/src/workbench/navigationBar.ts`,
  `nsh/src/actions/navigationBar.ts`): the three-way leaf and the three radio rows in the
  gear menu under the reference's wording. Live: choosing Top draws a 26 point row above the
  editor island (`id:navigationbar` at y 43, 874 wide), Don't Show removes the chain from
  both places, Status Bar returns it to the status item, and `settings.toml` carries
  `navigationBar = "top"` then `"statusBar"`.
- **Keymap Reference** (`nsh/src/ui/keymapReference.tsx`): the reference's builder rules
  over the port's own bindings and registry, with the macOS glyph formatter, the filter, the
  category sections and the count. Live: the dialog reads `Keymap: IntelliJ IDEA (macOS) ·
  151 shortcuts`, filters to `1 shortcut` with `⇧⌘O` on "Go to File". The reference lists
  every id its keymap names; this port lists only the ones `bindDefaultKeymap` installs,
  because the other 15 are shortcuts nothing answers.
- **Local editor appearance** (`nsh/src/editor/localAppearance.ts`): line numbers, whitespace
  marks and indent guides reach the native editor's own props. Live: toggling whitespace
  marks puts the `·` marks into the buffer. `editor.toggleLocalGutterIcons` stays
  unregistered: the decoration strip is the native editor's and this shell draws no icons of
  its own to hide.
- **Doc comment folding** (`nsh/src/editor/docComments.ts`, `nsh/src/actions/folding.ts`):
  the backend's comment-kind folds minus the file header, with the reference's
  `firstCodeLine` rule and the language's comment tokens from `languages`. Verified against
  the real `doc_folding` answer for a Python file with two docstrings: the module docstring
  at lines 0-3 is the header and is excluded, the function docstring at 7-10 collapses and
  expands, and a folded region at 6-11 is left alone either way.

Still dead after this round, the families the screen pinned as not portable with what the port
has: split editors (one buffer, one editor group), Subversion, deployment, remote hosts,
plugins' live templates and macros, the structural search, and the window management the
desktop app does natively.

## Wave 17 re-measure (wave 16 head plus this round)

The user reported "git tree is not rendered". The cause was general: the port drew almost
every hierarchical panel as a flat `List`, or as `Each` rows with hand-rolled
`paddingLeft: 8 + depth() * 12`, while the reference draws a real `Tree`. Measured 2026-12-29
against `/Users/alejandro.blanco/Documents/projects/openidea`:

| Axis                                | Before | This head                                   |
| ----------------------------------- | ------ | ------------------------------------------- |
| Panels using the nsh `Tree`         | 1      | 26                                          |
| Panels faking depth with padding    | 10     | 0                                           |
| Tool window default bottom size     | 260    | 280, the reference's `DEFAULT_SIZES.bottom` |
| `nsh test`                          | 442    | 505                                         |
| Panels the reference trees, no tree | 24     | 0                                           |

The 26 are agents, bookmarks, build, coverage, database, databaseOutput, debug, duplicates,
endpoints, find, git, gradle, hierarchy, inspection, maven, nuget, problems, profiler,
project, remoteHost, run, sbt, structure, todo, unitTests and usages. `problems.tsx` was the
only one before this round, which is how the gap was missed: one working example made the
rest look done.

The `Tree` primitive, read from `nsh/.nsh/types/nsh/base.d.ts` and spiked before any lane ran:
`items: TreeItem[]` with `{ id, label, children?, expandable?, disabled? }`, `expanded:
string[]` controlled through `onExpandedChange`, `selected` through `onSelectedChange`,
`onAction` (Return on a leaf or a double press), `onItemPress` (single press, `clicks`),
`onExpand` / `onCollapse`, `ref` with `revealItem(id)`, and `itemClass` with `selected:`,
`aria-expanded:`, `focus:`, `focus-visible:` and `group`. It nests three levels and reports a
real `depth`, and it draws NO chevron on macOS, so a row that needs one draws its own.

What landed, by lane, each with a pure tree module and its tests so the nesting is provable
without a backend:

- **VCS, search and todo** (`gitTree.ts`, `findTree.ts`): the Git window's branch tree
  (HEAD, Local, Remote per remote, Tags, `feat/x` grouped into folders, favorites first,
  tags newest version first) and its staged/unstaged change tree; Structure, Bookmarks, Find
  and TODO grouped by file with their own children.
- **Analysis, build, run and debug** (`usagesTree.ts`, `inspectionTree.ts`,
  `duplicatesTree.ts`, `profilerTree.ts`, `buildTree.ts`, `runTree.ts`, `debugTree.ts`):
  Find Usages summary > file > usage, Inspection severity > inspection > file > problem,
  Duplicates clone group > fragment, the Profiler call tree, Build root > file > message,
  Run and Unit Tests run > class > test from `run_test_reports`, and Debug's Variables as a
  lazy tree (`expandable: true`, `debug_variables` on expand).
- **Right side panels** (`agentsTree.ts`, `coverageTree.ts`, `endpointsTree.ts`,
  `databaseTree.ts`, `nugetTree.ts`, `remoteHostTree.ts`): Agents, Coverage, Endpoints,
  Database, NuGet and Remote Host, each on the reference's own nesting.
- **Project and build tools** (`hierarchyTree.ts`, `buildToolTreeItems.ts`): the Project
  file tree, Hierarchy, Maven, Gradle, sbt and Database Output.

Also fixed this round, found while measuring:

- **A `WARN nsh_js::protocol: a string in a <View> is not shown` on every Structure open.**
  `structure.tsx`'s `HeaderButton` put `{props.label}` straight inside a `<View>`. It is a
  `<Text>` now; a headless run that opens Structure logs no warning. That warning was the
  first sign something was wrong in the panel tree, and it had been there since the header
  was written.
- **The bottom island opens 280 tall**, the reference's `DEFAULT_SIZES.bottom`, not 260: at
  260 the Git window's branch tree sat below the fold under its branch bar, filters and
  commit box.
- **The Git branches pane sits beside the changes and the log.** The 280 default alone was
  not enough: stacking both trees in one column left each a 19 point viewport (measured: two
  858x19 scroll frames at y 598 and 625). The reference splits it horizontally (`BranchesPanel`
  at 18%, 120 points minimum, then the commits pane), so the port does now: measured after the
  change, two 46 point viewports side by side (160 and 690 wide) and the branch rows `main`
  and `release-thin-lto` drawn instead of clipped. The Git window still carries its own commit
  box, which the reference keeps only in the Commit window.

Verified live on the merged tip against the staged v0.1.61 server: pressing `src` in the
Project tree reveals `lib.rs`, `main.rs`, `parser.rs` between `src` and `tests`; pressing
`Local` in the Git window's branch tree reveals the `Remote` group; Structure opens with no
runtime warning. Gates: `nsh check` clean, `nsh test` 505/505, oxlint 0 warnings 0 errors on
266 files, oxfmt clean on 270 files, no em dashes in the diff.

The band still open, and the next wave's first job: the reference puts a Tabs strip in the
tool window header for 15 windows (`headerContent`: build, commit, compare, coverage, debug,
find, githubIssues, hierarchy, problems, profiler, run, services, terminal, todo, usages) and
the port renders one in only `problems.tsx`. `git.tsx` shows "Changes" and "Commits" as
section rows inside one tree instead of as tabs.

## Wave 18: the tool window header tab strip

Measured against the reference first: 15 windows carry a `headerContent` `Tabs` strip in
their tool window header, and the port drew one in only `problems.tsx`. The reference's
`src/ui/Tabs.tsx` takes `items`/`activeId`/`onSelect`/`onClose`/`variant="compact"`; nsh's
`Tabs` is a list of `Tab` children, so one shared module owns the shape.

**One shared strip, `src/panels/panelTabs.tsx`** (`TabStrip`, `HeaderTab`). A `Tabs` row of
`Tab` children, one Tab stop with arrow keys, an optional close button per tab
(`accessibilityLabel="Close <label>"`), and, from the usages lane, the reference's pin state
(`onTogglePin`, `pinned` swaps the close button for the pin icon), a `tooltip`, middle-click
close, and IDEA's content-tab context menu (Close Tab, Close Other Tabs, Close All Tabs, Pin
Tab / Unpin Tab). Every panel with header tabs uses this module rather than its own copy.

Windows with a strip now, all driven by the reference's own rules for when it shows:

- **Commit**: `Commit | Stash` with the shelf and stash counts, and the shelf/stash bodies
  (Apply, Pop, Drop, Unshelve, Delete, create through the same prompt the reference uses).
- **Compare**: one closable tab per comparison, `comparisonTitle`, closing moves selection to
  the neighbour the reference picks.
- **Build**: `Build Output | Sync`, shown only once a sync ran, as the reference's `BuildTabs`
  returns null before that; the Sync body is the reference's sync tree (`build_sync`).
- **TODO**: `Project | Scope Based | Changes`, with the Scope Based body over `search_start`.
- **Terminal**: one closable tab per session plus the strip's own New Session button.
- **Find Usages**: one closable tab per search, labelled from the search scope (the port's
  `lsp_references` answers no symbol name), capped at 8 as the reference, replace the selected
  tab unless it is pinned, and closing selects the neighbour.
- **Hierarchy**: one tab per hierarchy, saved trees swapped on selection, labels from
  `hierarchyTitle` and the root's `Class.method`.
- **Coverage**: one tab per suite with the merged pseudo-suite first when active, suite labels
  from the runner and time.
- **Find, Run, Debug**: the fourth lane's work (per-search find log tabs, one tab per run plus
  Console, one per debug session).

Windows with no strip, and why:

- **Services**: the reference registers three service views (Services, Database, HTTP Client)
  in one window and hides the strip below two. In the port `database` and `endpoints` are
  standalone tool windows with their own stripe buttons, so this window hosts Docker only and
  the reference's own rule hides the strip. A strip whose tabs jumped to other tool windows
  was rejected: the reference has no such control.
- **Cancelled or empty lists draw nothing**, as the reference does: `UsagesTabs` returns null
  with no active search, `CoverageTabs` with no suites, so a fresh window has no strip.

Verified live headless against a private `openidea-server` on port 8942 with the rust-app
fixture, attached with `nsh test --attach`: TODO drew `Project | Scope Based | Changes` in a
210x22 frame (`id:todo-tabs`), and switching to Scope Based listed real TODOs in
`src/parser.rs` while Changes reported zero in changed files; Terminal drew `Local` with a
close button and `+` (99x31), and New Session added `Local (2)` (the strip 186 wide); Commit
drew `Commit | Stash` with the stash count; Build, Find Usages, Coverage and Services drew no
strip for the reasons above. Gates: `nsh check` clean, `nsh test` 543/543, oxlint 0 warnings
0 errors on 280 files, oxfmt clean on 284 files, no em dashes. The port's Git window still
carries its own commit box, which the reference keeps only in the Commit window, and
`githubIssues` header tabs, which need a GitHub session to draw, are still open.

**A strip that mounted empty never appeared.** Measured live after the fourth lane merged:
the Find window ran a real search, listed `25 matches in 4 files`, and the header still had
no strip. `id:find-tabs` answered null before the search and null after it. The cause is
nsh's own rule, "a component runs once": `FindTabs` read `tabs.state()` in its body and
returned null while the list was empty, so that empty branch was the only thing it ever
drew. Coverage, Run, Debug, Hierarchy and Usages had the same shape. All six now read their
gate and items inside JSX (`<If when={…}>`, `items={…}`, accessors for handlers), which nsh
re-evaluates. Verified live after the fix: `find-tabs` null before the search, then drawn at
`x 732 y 495 w 123 h 22` with the tab `'parse' in Project`. A failing-first mounted test
covers it (`headerTabs.test.tsx`, seeded through the harness after mount, as a live search
arrives): it failed with the old `return null` and passes now. Gates: `nsh check` clean,
`nsh test` 565/565, oxlint 0/0, oxfmt clean. Also fixed the same commit: the port had no pin
icon, so a pinned tab's unpin button drew nothing; `assets/icons/pin.svg` is the reference's
`src/ui/expui/general/pin.svg`, registered as `pin` with a test that fails without it.

## Wave 19: the last three tool window header strips

Wave 18 covered the windows with a `headerContent` strip that were already ported; three were
left, and the reference's source shows all three do have one.

- **Git.** The reference registers the `git` window with `headerContent: GitTabs`
  (`src/features/vcs/vcsToolWindow.ts`, drawn in `GitLog.tsx:110`), and the order comes from
  `gitTabs.ts`: `changes` Local Changes, the stash tabs in the modal commit interface,
  `log` Log, `console` Console, `worktrees` Worktrees, then `svnInfo` and one closable tab per
  extra log tab. The port now draws `Local Changes | Log | Worktrees` in the header
  (`gitTabs.ts`, tested for the order, the fallback to `log` for an unlisted id and the log tab
  labels). Local Changes keeps the wave-17 layout with the commit box, Log is the commits tree,
  and Worktrees is a real tree over `vcs_worktrees` with the reference's actions this wire runs:
  New, Remove (with the forced retry), Move, Lock/Unlock and Prune, plus Copy Name, Branch and
  Path on the row menu. Left out, with the reason in the module header: Console, because the
  wire has no `vcs_console` or console-line command and an empty fake console was not drawn;
  Incoming, `svnInfo` and Subversion Update Info, because this shell has no Subversion; the
  stash tabs, because the Commit window owns them; and per-target log tabs, because there is no
  editor log tab store to open them from.
- **Pull Requests and GitHub Issues.** The reference gives both windows a repository tab
  (`PullRequestsTabs`, `IssuesHeaderTabs`): the repository's display name, `owner/name` as the
  tooltip, not closable, hidden while there is no connection (`if (!connection) return null`).
  Both ported: `pullRequestsTabs.ts` and `issuesHeaderTabs.ts` gate on `gh_availability` being
  `ready`, label the tab with the bare repository name (the reference's
  `repositoryDisplayName` with one remote) and keep the existing Refresh and Checkout/Refresh
  buttons beside the strip. The reference's per-PR `#<number>` tabs and its create tab stay out:
  the wire has no `gh_pr_open` and no PR detail or create view to fill them.

Verified live headless against a private `openidea-server` with the rust-app fixture, attached
with `nsh test --attach`: the Git window drew `Local Changes | Log | Worktrees` in a 207x22
frame (`id:git-tabs`), and pressing Worktrees listed this repository's real worktrees from
`vcs_worktrees` with their branches. The two GitHub windows drew no strip on that fixture, which
has no GitHub connection: the gate is the reference's. Gates: `nsh check` clean, `nsh test`
573/573 (565 at the wave-18 tip, 8 new), oxlint 0 warnings 0 errors on 292 files, oxfmt clean on
296 files, no em dashes. Still open: the 111 served menu ids that resolve to no action, recorded
with the wave-15 method in the table above.

## Wave 20: the dead served menu ids

Wave 19 left one band open: 111 of the 376 served menu ids resolved to no action. This wave
classified all 111 against the reference handlers, the port's surfaces and the wire
(`commands.snap`, placement column included) and ported every one that had both a surface and a
command: **5 portable, 8 partial, 98 refused**. The recomputed numbers on this tip: 296 registered
actions before, **301 after**, of the 111 dead ids **5 now resolve and 106 stay dead**.

What landed:

- **`deployment.uploadToDefault` / `downloadFromDefault`** ("Upload to Default Server" /
  "Download from Default Server", reference `features/deployment/actions.tsx:749`/`:785`):
  `settings.deployment.defaultServer` via a pure `resolveDefaultServer` (the reference's
  `resolveServer`), sharing the existing `deploy_coverage` gating and the streaming
  `deploy_upload` / `deploy_download` path. A default naming a configured server transfers without
  the picker; an unset or unknown default falls back to the picker, as the reference does. The
  reference's default-server _group_ path stays out: this port's settings carry no groups surface.
- **`navigate.sourceDefinition`** ("Go to Source Definition"): the wire's `lsp_source_definition`
  (`crates/ide-host/src/ops/lsp.rs:1502`, unused before), jump on one hit, picker on several, the
  jump recorded in `navigation`. The editor's text context menu now carries the row where the
  reference has it, gated on a TypeScript/JavaScript language.
- **`layout.save` / `layout.saveCurrent`** over a new named tool window layout store
  (`nsh/src/workbench/toolWindowLayouts.ts`): snapshots of `active`, `shown` and `sizes` shared by
  every project and persisted through nsh `Storage` (`openidea.toolWindowLayouts.v1`), malformed
  entries dropped as the reference's read drops them. `Save Current Layout as…` asks the name
  (empty rejected) and makes the saved layout active; `Save Changes in Current Layout` overwrites
  the active layout and is refused with a notice when none is active; `layout.restoreCurrent`
  restores the active saved layout now and falls back to the default as before. `Workbench.tsx`
  needed no edit because the store reads the same signals the default reset touches.
- **What stays out, with the reason recorded:** the 8 partial ids need a view this port does not
  have (remote-side diff for `deployment.compareWith`/`syncWith`, a structural pattern dialog for
  `find.structural`, snapshot tabs for `profiler.openSnapshot`, a Compare tab model over the
  clipboard for `diff.compareWithClipboard`, a workspace surface for `workspace.create`), and the 98
  refused ids are the families already refused in `actions/shell.ts`, `actions/editor.ts` and
  `actions/localAppearance.ts` (splits, Subversion, refactor dialects, macros, live templates,
  remote/SSH, GitHub dialogs, window groups, file and folder pickers, zoom, bytecode, zen mode),
  plus four ids checked this round and refused on the merits: `editor.toggleLocalGutterIcons`
  (nsh's `Editor` exposes `lineNumbers`, `showWhitespaces` and `indentGuides`, no gutter-icons
  prop), `view.toggleCompactMode` and `view.togglePresentationAssistant` (no density leaf, no
  assistant overlay), `coverage.hide` (no editor coverage highlight to hide).

Verified live headless against a private `openidea-server` on the rust-app fixture: the runtime
registry lists `Save Current Layout as…` (`Action layout.save`), `Upload to Default Server`,
`Download from Default Server` and `Go to Source Definition` as palette rows. The `layout.save`
name dialog answers without drawing its field headless, so the save itself is proven by the store
tests and the harness tests through `app.onDialog`. Gates: `nsh check` clean, `nsh test` 594/594
(573 at the wave-19 tip), oxlint 0 warnings 0 errors on 297 files, oxfmt clean on 301 files, no em
dashes.

## Wave 21: the partial menu ids

Wave 20 left 8 of the 111 dead served ids as partial: the wire existed but the port had no view for
them. This wave checked each again and ported the five that turned out to be honest, plus the
editor menu row for the clipboard comparison. On this tip: 301 registered actions before, **307
after**; of the 111 dead ids from wave 20, **10 resolve and 101 stay dead**.

- **`find.structural` / `find.replaceStructural`** ("Search Structurally…" / "Replace Structurally…"):
  over the wire's own pipeline, `structural_languages` for the language picker (the open document's
  language first), `structural_validate` before the run and `structural_search` streamed with
  `StructuralQuery` (`pattern`, `language`, `replacement` template, `maxMatches` 0 for the backend's
  5000 default) and `SearchScope` project-wide. Results reveal in the existing Find Usages window,
  as the reference's `find.showUsageResults` routing does; a replacement is applied through
  `prepare_workspace_edit` + `apply_workspace_edit` after one confirmation naming the match and file
  counts, and `limitHit`/`cancelled` are honoured. Left out: per-match include/exclude checkboxes and
  the per-match preview diff (no surface lists matches before the apply here; the module's
  `buildReplaceEdit` is ready for one), and scope fields beyond project-wide, which matches the
  port's other searches.
- **`profiler.openSnapshot`** ("Open Snapshot…") plus the hidden `profiler.openInProfiler`: the file
  choice is a picker over the project's `.cpuprofile` / `.pstats` / `.prof` / `.jfr` files through
  `find_files`, falling back to a typed path, because this shell has no platform file picker. Each
  file is read with `profiler_collect`'s `ProfileSpec::SnapshotFile { path, root, mode }`
  (`crates/ide-profiler/src/lib.rs:163`), and the Profiler window now keeps one header tab per
  snapshot over the shared `TabStrip`, so several opened snapshots stay. The reference's failure
  notice ("Cannot open the profiler snapshot") is kept. Left out: the flame graph, the yappi thread
  selector, JVM live-objects mode and the editor banner.
- **`workspace.create`** ("New Workspace…") over a new dialog (`nsh/src/ui/workspaceDialog.tsx` with
  the pure form in `nsh/src/editor/workspaceForm.ts`): name, location, the projects it links, then
  `workspace_create`; `workspace_discover_projects` backs Add Projects, and the wire's two answers
  for an existing workspace (open it, or replace it) and its trust refusal are shown as the wire
  reports them. The reference's folder-picker buttons stay out: this shell has no folder picker, so
  the location is typed.
- **`diff.compareWithClipboard`** ("Compare with Clipboard") as a second Compare tab kind: the
  clipboard side is read through nsh's `Clipboard`, the file side from the open buffer or
  `fs_read_text`, and the rows come from `vcs_diff_hunks(oldText, newText)` (trust `always`, a plain
  two-text diff with no git revision), titled as the reference's `clipboardDiffData` names them. The
  editor's text context menu now carries the row where the reference has it, and its menu order
  test was updated. Left out: the reference's editable clipboard side (this Compare window is
  read-only for both tab kinds) and `diff.compareWith`, which still needs a picker the shell has not
  built.

The three deployment partials (`deployment.compareWith`, `compareWithDefault`, `syncWith`) stay out:
each needs a view of the remote copy at a different path, `deploy_compare` answers only the sync
entry list, and this port has no remote-side diff surface. The remaining 101 dead ids keep their
per-id reasons in the wave-20 classification.

Verified live headless against a private `openidea-server` on the rust-app fixture: Search
Everywhere lists `Search Structurally…` (`Action find.structural`), `Replace Structurally…` (`Action
find.replaceStructural`), `Open Snapshot…` (`Action profiler.openSnapshot`), `New Workspace…`
(`Action workspace.create`) and `Compare with Clipboard` (`Action diff.compareWithClipboard`). Gates:
`nsh check` clean, `nsh test` 632/632 (594 at the wave-20 tip), oxlint 0 warnings 0 errors on 312
files, oxfmt clean on 316 files, no em dashes.

### Wave 21 structural search, verified against a real server

The action's own prompts cannot be driven headless (nsh's `AlertDialog` answers without drawing its
field, and picker rows are not pressable by text), so the flow was checked in two halves against a
live `openidea-server` on the rust-app fixture. Through the UI: `Search Everywhere` lists `Search
Structurally…`, and the language picker lists all 70 bundled grammars sorted by display name. Through
the port's own `runStructural` against that server: `structural_validate` accepts
`fn $NAME($$$A) { $$$B }` and `structural_search` answers 11 matches in 4 files (`src/lib.rs` 6,
`src/main.rs` 1, `src/parser.rs` 2, `tests/integration.rs` 2); `let $A = $B;` answers 11 in 4 files;
`$A` answers 1501 in 4 files; and `buildReplaceEdit`'s edit (4 files, 11 edits) prepares and applies
through `prepare_workspace_edit` + `apply_workspace_edit`.

Two things measured while doing it. The backend normalizes IDEA-style placeholders
(`crates/ide-analysis/src/structural.rs` `normalize_placeholders`), so the reference's `$a$.equals`
placeholder works here and the prompt keeps it verbatim; only ast-grep's `$$$name` multi-metavariable
form needs uppercase. And an identity replacement template is not a byte no-op: replacing
`fn $NAME($$$A) { $$$B }` with itself re-indents each matched body (4 fixture files, 45 insertions and
67 deletions), because ast-grep rebuilds the node from the template. The confirmation dialog's
"Replace N matches" is therefore always a real edit; the fixture was restored after the probe.

### Wave 22 deployment compare and sync, verified against a real server

The three remaining deployment ids are ported: `deployment.compareWithDefault` ("Compare with
Deployed Version"), `deployment.compareWith` ("Compare with Deployed Version on…") and
`deployment.syncWith` ("Sync with Deployed to…"). The id tally moves from 307 to 310 registered in
the shell, and of the 111 served ids that were dead after wave 20, 13 now resolve (the ten wave 21
answered plus these three). 98 stay dead.

The comparison is the reference's `compareWithServer` + `openPreview` over the real wire:
`deploy_compare(path, server, request)` answers `SyncEntry[]`, the entry for the file is matched on
its project-relative path with a local side, the remote copy is read with `remote_read_bytes`
(base64, capped at 16 MiB, no edit-cache write and no save race, where the reference downloads
through `remote_open` + `fs_read_text`), and the two texts go through `vcs_diff_hunks` into the
Compare window's third tab kind, titled with the entry's path. Refusals keep the reference's own
notices: no coverage, "Binary files cannot be shown as text", "This file is too large to compare."
(the reference's 8 MiB `PREVIEW_LIMIT` from `comparison.ts`), and the local side's own binary and
size probes. A server whose settings carry no usable connection refuses rather than comparing
against invented text.

Measured live against an `openidea-server` on the rust-app fixture with a **Local** deployment server
(the fixture's own `settings_get` had no servers, and a `Local` server needs no SSH):

| step                                                                                                                | live answer                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `settings_set` `deployment.servers` + `deployment.defaultServer` (project scope)                                    | one server, `kind: "local"`, default set                                                                                                                |
| `deploy_coverage` on the absolute path                                                                              | covered, no skips                                                                                                                                       |
| `deploy_compare` on `src/lib.rs`                                                                                    | one entry, `status: "remoteNewer"`, sizes 4461 local / 4481 remote                                                                                      |
| the port's `deploymentConnection`                                                                                   | `{ kind: "local" }`                                                                                                                                     |
| the port's `compareWithServer`                                                                                      | text: title `src/lib.rs`, sides `Local: src/lib.rs` and `Local Deployed: <remote path>`, 165 vs 166 lines                                               |
| `vcs_diff_hunks` over those texts                                                                                   | 1 hunk                                                                                                                                                  |
| a remote copy with a NUL head                                                                                       | `binary`                                                                                                                                                |
| a 9 MB remote copy                                                                                                  | `tooLarge`                                                                                                                                              |
| a file that exists only locally                                                                                     | text, right side `(does not exist)` and empty text                                                                                                      |
| the sync chain (`deploy_coverage` → `deploy_compare` per path → `initialSyncChoices` → `syncSteps` → `deploy_sync`) | 2 entries (`remoteNewer`, `localOnly`), steps `download` + `upload`, report `{files: 2, skipped: 0, errors: []}`, and both sides really changed on disk |

Through the app UI, attached headless: Search Everywhere lists "Compare with Deployed Version"
(`Action deployment.compareWithDefault`), "Compare with Deployed Version on…"
(`Action deployment.compareWith`) and "Sync with Deployed to…" (`Action deployment.syncWith`); running
the first with no file open posts the reference's "Select a file to compare its contents".

Left out, and why: the reference's sync window lets the user edit each row's choice and has a
`hideSame` toggle. This shell's only chooser is single-choice `pickOne`, so the sync run uses the
reference's own `defaultSyncAction` per status, shows the counts in a confirm gate, and only then
sends `deploy_sync`. Also not ported: `openComparison`'s whole-project comparison window (this port
compares the selected path) and the reference's `syncWithDefault` id, which the wire does not serve.

A mounted test covers the Compare window's deployed tab (`nsh/src/panels/deployedTab.test.tsx` over
`deployedTabHarness.tsx`): labels and title draw, and it fails when the pane's gate is switched off.
Gates: `nsh check` clean, `nsh test` 647/647, oxlint 0 warnings 0 errors, oxfmt clean, no em dashes.

### Wave 23 pinned editor tabs and zen mode, and the remaining dead ids classified

Two more served ids are ported: `editor.pinTab` ("Pin / Unpin Tab") and `view.toggleZenMode` ("Enter
Zen Mode" / "Exit Zen Mode", the title following the mode). Registered ids move from 310 to 312, and
96 of the 111 served ids that were dead after wave 20 stay dead.

The pin follows the reference exactly, which took a correction measured in the reference source: in
`src/ui/Tabs.tsx:206` `protectPinned` is `variant !== "editor"`, so a pinned _editor_ tab is not
close-protected. `editor.pinTab` moves the tab to the end of the pinned group
(`model/tabs.ts:266`, the focus following the tab), Close Others keeps pinned tabs
(`closeOthers`), and Close Tab, Close All and the middle click close a pinned editor tab like any
other (`closeAll` defaults to `keepPinned: false`). The tool window header strips keep their own
protection, which is what the reference does for the non-editor variant. The strip draws the
reference's swap too: a pinned tab's close button becomes an unpin one, and the tab menu carries
"Pin Tab" / "Unpin Tab".

Left out, and why: the tool-window half of the reference's `editor.pinTab` (it pins the selected
content tab of a focused Find or Usages window). Each panel creates its tab state inside its own
module and this shell has no focused-tool-window concept, so the action covers the editor strip
only. `view.toggleZenMode` hides the panels and leaves the stripes, which is the whole mode here:
this shell has no full screen surface.

Live headless against a private `openidea-server` on the rust-app fixture, Search Everywhere lists
`Pin / Unpin Tab` (`Action editor.pinTab`) and `Enter Zen Mode` (`Action view.toggleZenMode`).

The 96 still-dead served ids were re-classified against the current port and wire, in three lanes
(`~/.jcode/scratch/parity-wave23/classification.tsv`, one row per id): **20 portable-now**, **50
needs-new-surface**, **26 refused-for-good**. The portable ones are `code.quickTypeDefinition`,
`code.rearrange`, `code.smartTypeCompletion`, `debug.toggleFieldWatchpoint`, `deployment.configure`,
`editor.resetFontSizeAll`, `file.new`, `file.newProjectsSettings`, `file.renameProject`,
`github.openInBrowser`, `run.updateApplication`, `svn.lock`, `svn.relocate`, `svn.switchUrl`,
`svn.unlock`, `svn.updateOptions`, `vcs.operations`, `view.showBytecode`,
`view.togglePresentationAssistant` and `welcome.recentProjects`. The 50 need a surface this shell
lacks (10 split editor groups, 6 a folder picker, 4 a template store, 2 a hierarchy member table, 2
a file picker, and one each a workspace dialog, a Vim engine, a three-way merge, a share dialog, a
revision checkbox list, a repository browser and rendered doc comments). The 26 refused for good are
the seven `window.*` ids (one window here), the five `macro.*` ids (no macro recorder), the four
remote-development ids, the `file.*` import/export/sync ids whose commands the web server does not
dispatch, `app.installCli`, `app.uninstallCli` and `ssh.startSession`.

The placement column in `commands.snap` was measured and is not the whole story: `Placement::Desktop`
means the desktop backend serves a command for a remote window, and 34 of the 239 "desktop" rows
are commands the web server dispatches itself (`crates/ide-host/src/web_server/commands.rs`),
`recent_projects`, `menu_model`, `languages`, `project_rename` among them. A live probe through the
port's own IPC settled it: `window_new`, `remote_connect`, `settings_export`, `app_cli_install`,
`ssh_open_terminal` and `mobile_devices` all answer "command ... is not available", while
`project_rename` reached its argument check, which is why `file.renameProject` is portable and the
other desktop-placed refusals stand.

Gates: `nsh check` clean, `nsh test` 656/656, oxlint 0 warnings 0 errors, oxfmt clean, no em dashes.

### Wave 24: sixteen of the twenty portable ids ported, in three lanes

The wave-23 classification's portable set is ported, sixteen ids in all: **328 action ids** are
registered (312 before), and **16 of the 96 served ids that were dead after wave 23 now resolve**,
leaving 80 dead (`~/.jcode/scratch/parity-wave24/registered-after.txt` is the id dump).

Three lanes, disjoint files, merged in order (svn, code and view, menus):

- **code and view** (`9204863b9c`): `code.quickTypeDefinition` ("Quick Type Definition", in the
  hover popup this shell uses as its peek surface, as `code.quickDefinition` already does),
  `code.smartTypeCompletion` (`nsh/src/editor/smartType.ts`, the reference's Python-only list),
  `code.rearrange` ("Rearrange Code" over `doc_rearrange`, the reference's own language list,
  unsaved editor text reaching the backend first), `debug.toggleFieldWatchpoint` (the Java source
  line's field through `debug_data_breakpoint_info` + `debug_set_data_breakpoints`),
  `editor.resetFontSizeAll` (the one editor, so "all" is the same reset) and
  `view.togglePresentationAssistant` (`nsh/src/platform/presentationAssistant.ts`, a `runAction`
  subscription and a transient popup naming the action and its keys).
- **menus** (`cf10bc3058` and `7b6a4de1d6`): `file.new` (the tree's selected folder and
  `fs_create_file`), `github.openInBrowser` ("Open on GitHub" from the PR panel's selected row or
  the repository), `vcs.operations` ("VCS Operations…" as a chooser over the port's own VCS
  actions), `deployment.configure` ("Deployment Configuration…", the settings dialog's deployment
  page) and `file.newProjectsSettings` ("Settings for New Projects…", the settings dialog's global
  layer) and `file.renameProject` ("Rename Project…" over `project_rename`, the id the placement
  measurement made portable).
- **svn** (`3e2f9238fe`): `svn.lock`, `svn.unlock`, `svn.relocate` and `svn.updateOptions`, all four
  as real dialogs (`nsh/src/ui/svnDialog.tsx`) over `svn_lock`, `svn_unlock`,
  `svn_repository_info` + `svn_relocate` and the streaming `svn_update_options`, with the
  reference's own titles, labels and checkbox rows ("Steal existing locks", the force flag) and the
  update's streamed output.

Left out, and why: the watchpoint's Variables-view path (it needs the paused frame's variables
from the debug panel's internals; only the Java source-line path is live); `code.smartTypeCompletion`
is Python-only as the reference's list is; the svn dialogs act on the open document because this
shell has no `focusedPaths` selection; `svn.switchUrl`, `run.updateApplication`, `view.showBytecode`
and `welcome.recentProjects` stay for wave 25 (offered to the lanes, not reached).

Gates on the merged branch: `nsh check` clean, `nsh test` **701/701**, oxlint 0 warnings 0 errors on
329 files, oxfmt clean on 333 files, no em dashes.

### Wave 25: the four portable ids wave 24 left, and the still-dead list at 76

The wave-23 portable set is fully ported: **332 action ids** are registered (328 before) and **all four**
ids that were still portable now resolve, leaving **76 dead** of the 96 that wave 23 classified
(`~/.jcode/scratch/parity-wave25/registered-after.txt` is the dump). Four lanes, one id each, disjoint
files:

- **`run.updateApplication`** (`2d562d97a6`, `nsh/src/actions/applicationUpdate.ts`): the Spring Boot
  update path over `java_resolve_launch`, `run_application_build` and `run_application_publish`, with the
  reference's `updateAllowed` modes and its own "Resources updated" wording (and the classes-mode body).
  The classes mode hands compiled classes to `debug_redefine_classes` when a debug session exists and
  says so when there is none; restart stops the console's session and starts the configuration again.
  The Tomcat branch needs the reference's deployment model (`run_tomcat_artifacts` plus per-deployment
  sync and build around `run_tomcat_update`), which this shell has no surface for, so a Tomcat
  configuration is refused with a notice naming the command rather than half-run.
- **`svn.switchUrl`** (`781fcaa86b`, in `nsh/src/ui/svnDialog.tsx`): the reference's Switch-to-URL dialog
  (`Switch Working Copy URL`, `To URL`, `Revision`, `Depth`, `Ignore ancestry`, `Cancel`, `Switch`) with
  the branch picker fed by `svn_branch_layout` (trunk first, then tag and branch rows). When the layout
  read is refused the dialog still opens with the URL typed by hand, which is what a fixture that is not
  a working copy measures.
- **`view.showBytecode`** (`7b57b26544`, `nsh/src/actions/bytecode.ts`): `java_class_file` locates the
  class for the caret's enclosing types (the reference's `enclosingTypes`, outermost first, and
  `binaryName` from the package plus the `$` chain), then `doc_open_virtual` opens the `javap:` document
  read-only. The document directory heuristic is the reference's: the part before `src/{main,test}/…`,
  else the closest Maven or Gradle configuration's working directory. Missing and stale class files
  offer Build Module, as the reference does; a caret outside a type says so.
- **`welcome.recentProjects`** (`34445eb4e8`, `nsh/src/actions/welcome.ts`): `Manage Projects…`, the
  reference's own title for the id, as a chooser over `recent_projects` that opens the picked project;
  the empty case says `No recent projects` rather than drawing an empty list.

Left out, and why: the Tomcat update branch and the frame-deactivation update policy (no deployment
model, no window focus events in this shell); the bytecode document cache invalidation and caret-sync
wait (this shell opens a fresh virtual document and holds one buffer); the reference's recent-projects
overlay component (the chooser is a picker, as the port's other choosers are, and `pickOne` cannot be
driven headless so its behaviour is pinned by a mounted test).

Gates on the merged branch: `nsh check` clean, `nsh test` **730/730**, oxlint 0 warnings 0 errors on
336 files, oxfmt clean on 340 files, no em dashes.

Live on the rust-app and java-app fixtures: Search Everywhere finds `Show Bytecode`,
`Manage Projects…` and `Switch to URL…`; with `Cargo.toml` open the switch dialog draws its own form;
with `Order.java` open and the caret on the record, Show Bytecode runs the whole chain and opens a
read-only `Order.javap` with javap output (`Compiled from "Order.java"`, the class declaration and the
field descriptors). With the caret on the `package` line instead it says `No class at the caret to show
the bytecode of`, the reference's own notice. The next wave is the 50 ids that need a new surface, of
which the 6-id folder picker and the 10-id split editor groups are the two clusters named in
`~/.jcode/scratch/parity-wave25/WAVE26-GROUPS.md`.

### Wave 26: the folder picker, and the six directory ids it unlocks

The folder-picker cluster is ported, all six ids, on one new surface this shell lacked: **338 action
ids** are registered (332 before) and **six more of the dead served ids resolve**, leaving **70 dead**
(`~/.jcode/scratch/parity-wave26/registered-after.txt` is the dump). Five lanes: the browser first, then
the ids that need it.

**Why a new surface was needed, measured.** The reference asks the OS for a directory
(`open({directory: true})`) and nsh 0.11.1 has no such picker: its current types carry `Picker.pickImages`
and `Picker.pickFiles` only, and the older copy that had a `pickFolder` returned files with a
folder-relative path, never the absolute directory. So the lanes browsed the file system over
`fs_read_dir`, which lists any absolute path: measured live, the home directory answered 111 entries,
`/Applications` 19, `/` 22, and a missing path failed with `No such file or directory (os error 2)`.
`open_project` and `workspace_attach` take any absolute path too.

- **The browser** (`fc8421686c`, `nsh/src/ui/folderPicker.tsx` + pure `folderBrowse.ts`): a `Dialog`
  with `pickFolder(title, start?)` returning the chosen absolute directory or null on cancel; the path
  field, the breadcrumb, an Up button, a scroll of folder rows (directories only, dot-folders hidden
  behind the `Show hidden folders` checkbox, never a `..` row), `Cancel` and `Choose`. A refused read
  shows the wire's message in the dialog instead of an empty list.
- **`file.openProject`** ("Open…") and **`workspace.open`** ("Open Workspace…") (`4dd216d8cf`,
  `nsh/src/actions/openProject.ts`): pick a folder, then `openProject(path)`. The reference's "Open
  project in" policy reduces to this window, since the shell has one.
- **`svn.export`** ("Export from Subversion…", `cf1053cc66`, in `svnDialog.tsx`): the reference's
  export dialog over `svn_export`, with the shared picker behind its `Browse…` row.
- **`vcs.clone`** ("Get from Version Control…") and **`vcs.cloneProject`** ("Project from Version
  Control…", `a438ceb792`, `nsh/src/ui/cloneDialog.tsx` + pure `cloneRules.ts`): URL, parent directory
  from the picker, the folder name from `cloneDirName`, `vcs_clone` streaming its progress with Cancel,
  then the cloned folder opened.
- **`project.attach`** ("Attach Project…", `462015bb82`, `nsh/src/actions/attachProject.ts`):
  `workspace_attach` then `project_current`, and an honest notice when the tree cannot draw the attached
  folder.

Left out, and why: the attached-member list in the project tree (the tree draws the primary root's own
folders, so an attach outside it is real on the server and said so in the notice, not drawn); the
reference's clone-window of its own, its GitHub account sources, shallow depth, background handoff and
recent-URL list (one window here, no account store); the svn export's own `pickSvnRemoteTarget` browser
(the dialog takes a typed source, the picker covers the destination); the reference's `project.reveal`
of the attached path and its drop handlers.

Gates on the merged branch: `nsh check` clean, `nsh test` **773/773**, oxlint 0 warnings 0 errors on
352 files, oxfmt clean on 356 files, no em dashes.

Live: Search Everywhere finds all six titles; `Open…` draws the picker and choosing a folder switches
the project (`fixtures` measured: the header and tree followed); `Export from Subversion…` and
`Get from Version Control…` draw their own forms and the export dialog's `Browse…` opens the shared
picker over it; `Attach Project…` opens the same picker.

## Wave 27: split editor groups (10 ids)

The editor grew a group model. `nsh/src/editor/editorGroups.ts` (pure, from the reference's
`model/tabs.ts` split section, `3a6642df70`) keeps the layout tree: panes, row/column splits with
their children's percentages, one document list per group, and the rules the split ids drive:
split, remove, unsplit all, orientation flip, maximize / equalize, the opposite-group and splitter
walks, and a tab moving between groups. Left out of the model: drag-and-drop of a tab between
groups, the preview / one-tab-per-group policy, pane swap / rotate, and the `editor.splitAndMove*`
ids.

Ten ids, all with the reference's titles: `editor.splitRight` ("Split Right"), `editor.splitDown`
("Split Down"), `editor.unsplit` ("Unsplit"), `editor.unsplitAll` ("Unsplit All"),
`editor.changeSplitOrientation` ("Change Splitter Orientation"), `editor.maximizeInSplit`
("Maximize Editor / Normalize Splits"), `editor.nextSplitter` ("Go to Next Splitter"),
`editor.prevSplitter` ("Go to Previous Splitter"), `editor.moveToOppositeGroup` ("Move to Opposite
Group"), `editor.openInOppositeGroup` ("Open in Opposite Group").

Three of them gained live shortcuts without a keymap change: the port already bound
`editor.splitRight` to mod+\, `editor.nextSplitter` to alt+tab and `editor.prevSplitter` to
alt+shift+tab, so registering the ids turned those chords from dead keys into working ones. The
reference's macOS keymap carries exactly those three and no other of the ten.

`EditorArea` keeps the active pane in `tabs.ts`'s `openDocuments` / `focusedIndex` (so the 28
`editorRef()` callers and every panel keep working untouched) and the other groups plus the layout in
its own state; each group draws its own native `Editor` and its own tab strip. The editor context
menu's `Split Right` row answers now that the id does.

Gates on the merged branch: `nsh check` clean, `nsh test` **814/814**, oxlint 0 warnings 0 errors on
358 files, oxfmt clean on 362 files, no em dashes.

Live (`fixtures/rust-app`, probe server + headless app): `Split Right` draws two groups side by side
(main x=286 w=437, pane1 x=723 w=437, same y) with both buffers rendered; `Split Down` on the right
pane keeps the outer halves and stacks two 437x361 groups; `Maximize Editor / Normalize Splits`
takes the active pane to 874x722 and a second press restores the exact sizes; `Change Splitter
Orientation` turns the inner column into a row while the outer halves hold (437 / 218.5 / 218.5);
`Go to Next Splitter` moves the active strip to the next pane in visual order; `Unsplit All` returns
to one 874px group with one buffer. One bug found live and fixed with a fail-first render test: a
nested split used a fixed `flex: 1` and overtook its sibling's percentage share (`main` grew to
1098px, the two right groups crushed to 22px); `SplitBody` now carries its own share.

Remaining after this wave: 60 dead ids of the reference's served menu (26 refused for good, 34
needing a surface this shell does not have yet). Registered: 348. Bound shortcuts: 9 of 166 answer
nothing with the app's full registration set (measured at this tip; the keymap test's own list still
names 12 ids because it registers fewer actions than the app does).

## Wave 28: the file picker cluster (2 ids)

Wave 28 ports the two ids the wave 20 audit filed as "needs-new-surface: file picker". Both need the
same new surface: a file chooser that returns absolute paths. nsh's own `Picker.pickFiles` was measured
and is not it: it returns bytes plus name and size, never a path, and `nsh/nsh.json` declares no
`picker` capability. So the wave extends the folder browser wave 26 built over `fs_read_dir`
(`nsh/src/ui/folderBrowse.ts` for the pure rules, `nsh/src/ui/folderPicker.tsx` for the dialog, mounted
once by the shell): the file mode lists directories and files (directories first, dot entries behind
`Show hidden files`), a directory row still navigates, a file row selects, and the multi-select variant
keeps the picked set and confirms once. `pickFile(title, start?, extensions?)` and `pickFiles(...)`
resolve with absolute paths; the folder mode keeps its labels and behaviour unchanged.

On it: `file.openFile` ("Open File…") picks one or more files and opens each with the editor's own
`openFile(path)` (the reference's `openFiles(await pickFiles(title))`, `windows.ts:699`); and
`vcs.applyPatch` ("Apply Patch…") picks a file with the reference's `Patch` filter (`patch`, `diff`),
reads it with `vcs_read_patch` and applies it with `vcs_apply_patch`, the same apply-and-notify its
already-ported clipboard variant uses (`vcs.applyPatchFromClipboard`, `nsh/src/actions/shell.ts:925`).

Left out, and why: the reference's file chooser is the OS dialog (`@/platform/dialog`), which nsh does
not expose without a `picker` capability and which would return bytes anyway; the reference's full
ApplyPatchDialog (patch preview with a per-file include list, repository choice, changelist target,
excluded files and path mappings: `src/features/vcs/patches.tsx:726`) needs a changelist store and a
staging area this shell does not have, so the patch is applied whole with the clipboard variant's
message; and `file.openFile`'s light-edit window of its own (one window here).

Gates on the merged branch: `nsh check` clean, `nsh test` **834/834**, oxlint 0 warnings 0 errors on
364 files, oxfmt clean on 368 files, no em dashes.

Live (`fixtures/rust-app`, probe server + headless app): `Open File…` draws the file dialog with
directories and files in one list and opened `Cargo.lock` as a new tab beside `Cargo.toml`; `Apply
Patch…` draws the same shell in single mode, and on a standalone scratch repo the picked
`w28-demo.patch` applied for real (`Applied to 1 file(s)`, the file on disk changed, `git status` shows
it modified); an empty patch says `The patch file is empty` and applies nothing. On `fixtures/rust-app`
the wire refused honestly (`src/main.rs: does not exist in index`) because that fixture lives inside the
outer worktree repo, so a patch written relative to the project root does not match its index paths.

Remaining after this wave: 58 dead ids of the reference's served menu (26 refused for good, 32 needing a
surface this shell does not have yet). Registered: 350.

## The surface tracker (`docs/nsh-surfaces.json`)

Wave numbers count ids; they do not say whether a panel, dialog or button is right. The tracker is the
file that does: `docs/nsh-surfaces.json` holds one row per user-visible surface (panels, dialogs,
editor surfaces, shell chrome, menu families), each carrying the same five axes, and
`docs/nsh-surfaces.md` is the rendered view. The workflow is in `docs/nsh-surfaces-guide.md`.

Commands: `pnpm surfaces` renders the view, `pnpm surfaces:check` fails when the tree has a panel or
dialog no row lists and when an axis cell is malformed, `pnpm surfaces:next` lists the rows that still
have an axis to settle, `pnpm surfaces:seed` refreshes the derived facts (source file, tool window
title, the header's own ported and not-ported sentences) while keeping every recorded judgement. A repo
test (`scripts/nsh-surfaces.test.ts`) runs `--check` and proves the rendered view matches the state.

First pass, 84 surfaces across 5 kinds, recorded 2026-12-30:

- Shell chrome measured live at 1200x800 and against a reference capture at 1440x900: titlebar 40 high
  (reference 40, widgets 30 at y6; nsh has no Main Menu widget), statusbar 32 (reference 32, 32 control
  items against nsh's 7 registered), stripes 40 wide at both edges (reference left 7 buttons, right 3),
  tool window header 41 (`--h-toolwindow-header`).
- Panels: 14 rows carry a live observation (six opened from the stripe, several from the More Tool
  Windows menu), including `git` (three tabs, four action buttons, commit log rows) and `pullRequests`
  (real PR rows: number, review state, branch pair, adds/dels, author, draft).
- The Keymap Reference dialog measured (title, filter field, shortcut rows, 4482 chars).
- The rest of the dialogs and panels are recorded `not recorded` or `not-run`, never guessed.

Left out, and why: per-button rows inside a panel (one row per control would be thousands, so a
panel's row records its controls in prose instead), and any surface the reference draws that the port
does not have at all (those live in the wave sections above, not as rows here).
