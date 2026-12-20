# Parity: what is actually done, and what is not

Numbers here are counted with the command shown next to each one, on branch `feat/nsh-shell`.
This file exists because an earlier version of `docs/parity.md` measured one axis (menu action ids)
and implied the port was nearly finished. It is not. Measure of record: **the port is a working
skeleton with the wiring done and most of the interface missing.**

## The five axes, measured

| Axis            | Reference                                                                              | nsh                                       | Verdict            |
| --------------- | -------------------------------------------------------------------------------------- | ----------------------------------------- | ------------------ |
| Tool windows    | 26 registered (test fixtures `alpha`/`zeta`/`late` excluded)                           | 45 panels, every reference window present | **complete**       |
| Menu action ids | 360 menu items                                                                         | 149 menu items dispatch                   | **41%**            |
| Editor surfaces | 51                                                                                     | 4 full, 5 partial, 42 absent              | **8%**             |
| Icons shipped   | 1297 SVGs in `src/ui`, 735 named in the icon map                                       | 46                                        | **3.5%**           |
| Settings pages  | 27                                                                                     | 0                                         | **0%**             |
| UI primitives   | 72 components in `src/ui`                                                              | 0 of its own (2 files); uses nsh/base     | **not comparable** |
| Source scale    | ~594k LOC (`src/ui` + `src/workbench` + `src/editor` + `src/features`, tests excluded) | ~19.7k LOC                                | **3%**             |

Commands:

```
# windows
grep -rh "registerToolWindow({" -A3 src/ | grep -oE 'id: "[a-zA-Z]+"' | sort -u | wc -l   # 26 real
grep -rhoE '^\s+id: "[a-zA-Z]+"' nsh/src/panels/*.tsx | sort -u | wc -l                  # 42 (+3 not in the reference)
# menu ids
comm -12 /tmp/menu-ids.txt <(grep -rhoE 'id: "[a-zA-Z]+\.[a-zA-Z.]+"' nsh/src/actions/*.ts nsh/src/platform/actions.ts) | wc -l
# icons
find src/ui -name "*.svg" | wc -l ; ls nsh/assets/icons/*.svg | wc -l
# settings
ls src/features/settings/pages/*.tsx | wc -l ; grep -rln "settings" nsh/src/panels/*.tsx | wc -l   # panels that read settings, none edits them
```

## What the four audits said

Each audit was run by a separate agent with its own context, and its central claim was checked
against the file rather than trusted.

- **Editor: 51 reference surfaces, 4 full, 5 partial, 42 absent.** Full = line numbers, multi-cursor,
  bracket matching, indent guides, all from the native widget for free. Root cause is narrow:
  `nsh/src/editor/EditorArea.tsx:143-156` passes six props and nothing else, while the native editor
  exposes hooks for completion, hovers, decorations, diagnostics, search, folds and context menus that
  nobody bound. Verified by reading those lines.
- **Panels: see `audit-panels` report.** Every window exists by name; the question answered there is
  depth, window by window.
- **Chrome: see `audit-chrome` report.** Icons, menus, toolbars, shortcuts, overlays.
- **Orphan features: see `audit-orphans` report.** Reference features with no nsh surface at all,
  including behavioural ones a window count cannot show.

## The worst five, in the order a user meets them

1. **The editor cannot be used to write code.** No completion, no signature help, no diagnostics
   marks, no find in the buffer, no tabs. A code editor without completion and squiggles is a viewer.
2. **The window header has no actions.** 32 reference windows declare `headerActions`; nsh has zero,
   so a window can show data but the operations that belong to its header are not reachable.
3. **No in-app menu on the web target.** `MenuBar.tsx` uses `nsh/desktop` only, so the menu is the
   native macOS menu; the served bundle draws no menu bar at all. The reference draws a 490-line
   in-page menu with overflow handling.
4. **No settings UI.** 27 reference pages against zero. Every setting is reachable only through an
   action or the menu.
5. **The status bar is two labels.** Two `Text` nodes (`Workbench.tsx:124-131`) against 71 status
   items in the reference (VCS, run config, cursor position, encoding, line ending, inspections,
   memory, profile, zoom, and so on).

## Fixed in this wave, because they were bugs rather than gaps

- `App.tsx` never registered `shell.ts`, `tasks.ts`, `editor.ts` — 94 ids dispatched only from tests.
  Now all seven registrars run before `bindDefaultKeymap()`.
- 90 of 166 bound shortcuts answered nothing. `⌘1`…`⌘0`, `Alt+F12`, `⌘F`, `⌘R`, `⌘B`,
  `⌘Alt+B` and `⌘U` now work: the tool window keys reveal their panel (proven live: each of
  `⌘1`, `⌘3`, `⌘5`, `⌘7`, `Alt+F12` puts its window on screen), find opens the Find window,
  and the three jumps use `lsp_goto` with the right kind. 88 remain dead, now listed explicitly in
  `nsh/src/platform/keymap.test.ts` so the set can only shrink.
- Coverage claims in the older sections of `docs/parity.md` were wrong (96 "live" ids when the
  register calls were absent); corrected there with the reason.

## What parity would require

Not more wiring. Three surfaces that do not exist yet:

1. Bind the native editor's own hooks (completion, hover, diagnostics, decorations, folds, search,
   context menu). The API is there; this is the single highest-value piece of work in the port.
2. A window-header/action-row system, so 32 windows gain their own operations.
3. Overlay primitives (`Dialog`, `PickerPopup`, `Popup`, `Tooltip`, `Menu` popup) drawn by the shell
   so settings pages, refactor dialogs, quick docs and completion have somewhere to live — plus the
   27 settings pages themselves.

Then icons and the status bar, which are mechanical but large.
