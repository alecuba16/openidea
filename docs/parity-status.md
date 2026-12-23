# Parity: what is done, what is not

Numbers are counted on branch `feat/nsh-shell`, command beside each. This file exists because
`docs/parity.md` measured one axis (menu action ids) and let that read as "nearly finished".

**Verdict: the port is a working skeleton with the wiring done and most of the interface missing.**
Every tool window has a panel and the backend calls work; the surfaces that make an IDE an IDE —
editor intelligence, context menus, settings, header actions — are largely absent.

## Measured

| Axis                 | Reference                                                | nsh                                          | Verdict            |
| -------------------- | -------------------------------------------------------- | -------------------------------------------- | ------------------ |
| Tool windows         | 49 registered                                            | 50 declared, all with a panel                | **100% by name**   |
| Window depth         | 49 windows                                               | 3 full, 44 partial, 3 shell of 50 re-audited | **6% full**        |
| Menu action ids      | 360 distinct action ids                                  | 220 resolve to a registered action           | **61.1%**          |
| Reference action ids | 2821                                                     | 222                                          | **7.9%**           |
| Editor surfaces      | 51                                                       | 10 full, 5 partial, 36 absent                | **20%**            |
| Icons shipped        | 1297 SVGs, 728 `IconName`s                               | 129                                          | **9.9%**           |
| Settings pages       | 27                                                       | 1 dialog: search, sections, per-leaf reset   | **one surface**    |
| Shortcuts            | 418 strokes (macOS IntelliJ)                             | 146 of 166 bound ids answer                  | **26%**            |
| Features (62 dirs)   | 62                                                       | 3 full, 29 partial, 30 absent                | **5% full**        |
| Overlay primitives   | 16 audited                                               | 7                                            | **44%**            |
| Context menus        | 153 files call `showContextMenu`                         | primitive, stripe, 8 panels                  | **started**        |
| Themes               | 3 built-in (`light`, `dark`, `dark-hc`) + solarized      | 3 after this wave                            | **built-ins done** |
| Source scale         | ~594k LOC (ui + workbench + editor + features, no tests) | ~30.7k LOC                                   | **5.2%**           |

Wave 7 numbers, re-counted on the tree after its four lanes landed: 372 `act("...")` items in
`crates/ide-host/src/menu.rs`, 176 namespaced action ids in `nsh/src/actions/*.ts`, and 162 menu
ids that resolve to one of them. The menu and action-id rows above carry the current re-measure
(360 distinct menu ids, 198 resolving, 190 action ids); the wave-7 figures stay quoted here as the
dated record. The reference action-id count moved from 2869 to 2821 because the
reference checkout was updated in between (its HEAD is `e40669431`), not because the counting rule
changed; both numbers come from the same `id: "..."` grep over `src/`. The dead-shortcut count is
42 of 166 bound ids (124 answer), and it lives in `nsh/src/platform/keymap.test.ts` so the set
can only shrink.

Full reports: `docs/audits/editor-surfaces.md`, `panel-depth.md`, `chrome.md`, `features.md`.

Re-measured on this tree after wave 9, same commands: 222 namespaced ids in
`nsh/src/actions/*.ts` (264 across `nsh/src`, tests excluded; both rules count `id: "..."` with the
`id` key, over every non-test `.ts`/`.tsx`), **220 of 360** menu ids resolve to a registered action
(a runtime dump of `registeredActions()`, not the static id list), and **146 of 166** bound
shortcuts answer, 20 dead. The wave-8 section below keeps the numbers it measured on `08c229fb7`;
these are the current ones. The earlier 208 / 250 and 215 of 360 figures did not reproduce on the
tree they were written for either: re-counted at `aa30642afc` the same rules give 222, 264 and 220,
so those pairs were estimates. The registered-action total is 238 at runtime: 222 declared under
`nsh/src/actions/` and 16 more registered by a panel or a catalog (`find.replaceInPath` and the
refactor family among them); 18 of the 238 are not named by any menu item.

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
4. **No settings UI.** 27 pages against zero; `file.settings` is bound to ⌘, and registered nowhere.
5. **The status bar is two labels** (`Workbench.tsx:124-131`) against 71 reference status items.

Also, at that measurement: no menu bar at all on the web target (`MenuBar.tsx` uses `nsh/desktop`
only), and seven windows were shells that list data without their main action: `git`, `pullRequests`,
`githubIssues`, `nuget`, `unitTests`, `remoteHost`, `compare`. `agents` was the sharpest: 489 LOC
against 2,188 of reference view code, and `agent_respond` was not wired, so a session that asks
permission stalled.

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
  that wave and 23 are dead now, listed explicitly in `nsh/src/platform/keymap.test.ts` so the set
  can only shrink.
- `dark-hc` is generated now (`gen-theme.mjs`), 275 tokens differing from `dark`.
- Coverage claims in `docs/parity.md` were wrong and are corrected there with the reason.

## Closed in waves 2 and 3

Editor surfaces the audit rated absent or partial and which now answer, counted from
`docs/audits/editor-surfaces.md`: #17 diagnostic squiggles, #18 hover tooltip, #19 completion
popup, #22 intentions menu, #28 find/replace widget and #32 quick documentation are full, each
proven live against rust-analyzer; #2 editor tabs and #40 font zoom are partial (no tab reorder or
tab context menu; zoom has no wheel gesture and no size indicator). That is 10 full, 5 partial and
36 absent of 51.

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
reproduce: at `08c229fb7` the tree holds 28.6k lines of `nsh/src` including tests, and 30.7k
without them on the current tree.)
The menu-ids, action-ids and keymap rows carry the later re-measure (220 of 360, 222 ids, 146 of
166 answering); the other rows are the `08c229fb7` figures.

| Axis                                            | Reference                                   | nsh                                                     | Coverage                                    |
| ----------------------------------------------- | ------------------------------------------- | ------------------------------------------------------- | ------------------------------------------- |
| Tool windows by id                              | 50 static ids + dynamic `plugin.*`          | 50 declared, 50 `addPanel` calls                        | **100% of the static ids**                  |
| Window depth (rubric: "primary job doable")     | 50 windows                                  | 20 full, 29 partial, 1 shell, 1 missing (`plugin.*`)    | **39% full**                                |
| Window depth (wave 7 rubric: "every operation") | 50 windows                                  | 3 full, 44 partial, 3 shell                             | **6% full**                                 |
| Editor surfaces                                 | 61 (51 wave-3 list + 10 found now)          | 12 full, 18 partial, 31 absent                          | **20% full**                                |
| Features (`src/features/` entries)              | 63 (60 dirs + 3 files)                      | 1 full, 38 partial, 24 absent                           | **1.6% full**                               |
| Menu items                                      | 360 distinct action ids                     | 220 resolve at runtime                                  | **61.1%**                                   |
| Reference action ids                            | 2854 namespaced ids                         | 222 declared                                            | **7.8%**                                    |
| Keymap ids                                      | 553 declared, 391 with strokes, 420 strokes | 166 ids, 175 strokes; 146 answer, 20 dead               | **26% of the reference's bound ids answer** |
| Status bar items                                | 23                                          | 5                                                       | **22%**                                     |
| Settings pages                                  | 126 static pages                            | 109 keys reachable in one flat schema dialog, 17 absent | **86% of keys, 0 structured editors**       |
| UI primitives                                   | 43 components                               | 18 used, 12 more in `nsh/base` unused, 14 no equivalent | **42% used**                                |
| Editor kinds / banners                          | 41 kinds, 19 banners                        | 0, 0                                                    | **0%**                                      |
| Icons                                           | 1305 SVGs                                   | 129                                                     | **9.9%**                                    |
| Themes                                          | 5 built-ins + plugin themes                 | 3 generated, light/dark only at runtime                 | **2 of 5**                                  |
| Dialogs asked by chrome                         | 17                                          | 8 in reduced form                                       | **47%**                                     |

Two caveats worth keeping honest. The 39% window figure and the wave 7 6% figure rate the same
code: wave 7 required every operation of a window, wave 8 accepts the primary job. Neither is a
regression; they are different bars, so the number to quote must name the bar. And the keymap
"420 strokes" is mine (top-level arrays only, `intellij-macos.ts`), against the 418 in the older
row; the difference is a const-referenced array counted either once or twice.

The reconciliation: the wave-7 text still says 51 editor surfaces (10/5/36), 62 feature
dirs (3/29/30), 162 menu ids and 418 strokes. The re-measure gives 61 editor surfaces (12/18/31),
63 feature entries (1/38/24), 163 menu ids at runtime and 553 keymap ids. Where they disagree the
counted value replaces the estimate; the docs above keep the wave-7 text as the dated record.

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
8. **Status bar is 5 items of 23**: no run config, memory indicator, LSP status, interpreter,
   recording, no task progress with cancel (`src/workbench/StatusBar.tsx:344`).
9. **20 dead shortcuts remain of 166 bound** (`nsh/src/platform/keymap.test.ts`): the refactor
   extract family, `code.generate` / `code.surroundWith` / `code.insertLiveTemplate`, the
   split/window ids, and the configuration pickers. Closed since this list was written:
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
header actions exist on 9 windows and not 32, overlays and the settings dialog ship with the 27
pages still absent, and the five missing windows were declared in wave 4. The list below still
marks the order of what remains.

1. **Bind the native editor's hooks** — completion, hover, diagnostics, decorations, folds, search,
   context menu. The API exists; this alone moves the editor from 8% to most of its surface.
2. **A `showContextMenu` equivalent** plus per-item enabled/checked state, used by the tree, the
   lists and the editor. This unlocks the operations behind most of the 33 partial windows.
3. **Header actions** — the action row and ⋮ menu on each window, so 32 windows gain their own
   operations.
4. **Overlay + settings surfaces** — the 6 missing primitives, then the 27 pages.
5. Icons (682 names), the status bar, and the five missing windows. Mechanical, large.
