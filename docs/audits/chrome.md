# Chrome audit: nsh port vs reference

Read-only audit. Repo: `/Users/alejandro.blanco/Documents/projects/worktrees/openidea/nsh-shell`
(branch `feat/nsh-shell`, HEAD `98feafe47`). Reference = `src/` (React/Tauri); port = `nsh/`.

Scope: everything that is not a tool-window body or the editor. All numbers below were
measured on this checkout with the commands quoted beside them.

---

## 1. Icons

|                          | Reference                                                                                                          | nsh                                                                                                  |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| SVG files                | 1297 (`find src/ui -name "*.svg" \| wc -l`; 1298 in all of `src/`)                                                 | 46 (`ls nsh/assets/icons/*.svg \| wc -l`)                                                            |
| Icon-name map            | 706 entries in `ICONS` + 22 `SymbolKind` fallbacks = 728 `IconName` values (`src/ui/icons.tsx:35-761`, `:769-836`) | 46 entries (`nsh/src/workbench/icons.ts:55-102`)                                                     |
| Icon renders in app code | 782 `<Icon name=…>` + 1236 `icon="…"` props                                                                        | 2 `<Image>` uses total: `nsh/src/workbench/Workbench.tsx:69` (stripe), `nsh/src/panels/plots.tsx:64` |

**Coverage.** nsh's 46 SVGs are the reference's 16px tool-window icons copied under the window
id (`nsh/src/workbench/icons.ts:1-6`). Every one of the 45 catalogue windows resolves an icon;
`changes.svg` is shipped but no window uses it. So the icon set covers exactly one surface:
the stripes.

**Where icons are missing (nsh text-only where the reference is icon-only):**

- Menu items. `nsh/src/workbench/MenuBar.tsx:41-47` builds `{label, shortcut, checked, onSelect}`
  and never sets `icon`, although the native `MenuItem` supports `icon?: ImageAsset | string`
  (`nsh/.nsh/types/nsh/desktop.d.ts:213`). Reference resolves an icon per row
  (`src/ui/Menu.tsx:138`) and draws it (`:490`).
- Tool-window title rows. 36 panel files draw their own header row (`grep -rl metrics.toolwindowHeader nsh/src/panels`),
  each with a text title and no title-level icon buttons; the shell adds one more for the
  window frame (`nsh/src/workbench/Workbench.tsx:140-142`). The reference header carries icon buttons:
  contributed actions + `more` + `minus` (`src/workbench/toolwindows/ToolWindows.tsx:793-822`).
- Buttons. 110 `<Button>` in `nsh/src`, 0 with an `<Image>` child. Example: Debug's start/stop
  are text buttons `"Start"`/`"Stop"` (`nsh/src/panels/debug.tsx:522-545`); the reference's
  Debug window has a `Toolbar` of icon buttons (`src/features/debugger/ui/DebugToolWindow.tsx`).
- Status bar. Two `<Text>` nodes and a spacer (`nsh/src/workbench/Workbench.tsx:124-131`);
  the reference renders 23 contributed status items with icons (`src/workbench/StatusBar.tsx:67-92`).
- Compact shell tab bar. Text labels only (`nsh/src/workbench/Shell.tsx:65`); the reference phone
  bar is icon tabs (`src/workbench/mobile/MobileShell.tsx:122-180`).
- Glyphs used across the reference and absent here: `chevron-right/down`, `check`, `more`,
  `minus`, `close`, all file-type and symbol icons, all run/debug action icons. `IconName`
  covers 728 names, nsh ships 46 → 682 names have no asset.
- Fallback: a stripe window without an asset draws the title's first letter
  (`nsh/src/workbench/Workbench.tsx:77-79`). In practice unreachable, since all 45 have one.

**Mechanism difference.** Reference: one inline-SVG component, `currentColor` rewriting for
monochrome, `_dark`/`@20x20` variants, plugin-contributed icons (`src/ui/icons.tsx:12-34`).
nsh: file imports + native `Image` with `tintColor` (`Workbench.tsx:69-76`), which recolours a
single file for normal and selected states, so one asset serves both. That is why the shipped
set is 46 rather than 1297: no dark variants needed, but no icon vocabulary either.

---

## 2. Menu

nsh renders **no menu itself**. `installMenu()` fetches `menu_model` and hands it to the native
menu (`nsh/src/workbench/MenuBar.tsx:57-70`, `Menu.setApplicationMenu` at `:69`). On macOS that
is the system bar; on the web/phone target the app draws nothing, because nsh never mounts the
`MenuBar` primitive that exists for exactly this case (`nsh/.nsh/types/nsh/base.d.ts:4708`, 0
usages).

| Feature                                  | Reference                                                                                                                                                           | nsh                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Trees, submenus                          | `MenuNode` kept as data and rendered (`src/workbench/MainMenu.tsx:19-24,78-95`) and native                                                                          | Built recursively `MenuBar.tsx:48-52`. OK                                                                                                                                                                                                                                                                                                                                                                                          |
| Separators                               | `Menu.tsx:439`                                                                                                                                                      | `MenuBar.tsx:37-38`. OK                                                                                                                                                                                                                                                                                                                                                                                                            |
| Check marks                              | `role="menuitemcheckbox"`, `aria-checked`, `Icon name="check"` (`Menu.tsx:457-459,490`); state from the action's `toggled` (`Menu.tsx:141`)                         | `checked: node.checked ?? undefined` (`MenuBar.tsx:45`), but the backend leaves `checked` unset for spec toggles on purpose — "the frontend menu reads their state from the action (`toggled`)" (`crates/ide-host/src/menu.rs:1335-1336`). nsh has no `toggled` in its `Action` type (`nsh/src/platform/actions.ts:15-20`), and never sends the frontend-listed `statusBarWidgets` slot, so checkable items can never show a check |
| Disabled items                           | Per-item from registry (`Menu.tsx:140`) plus live sync of the focused window's disabled ids (`src/features/app/menuBridge.ts:300-314` → `menu_set_disabled`)        | Only placeholders are dimmed (`MenuBar.tsx:39-40`). Actions are never given `disabled` (`:41-47`). `menu_set_disabled`, `menu_refresh` and `menu_set_remote_recent` have **0 callers** in `nsh/`, so menu enablement is frozen at boot                                                                                                                                                                                             |
| Icons                                    | `Menu.tsx:138,490`                                                                                                                                                  | never set (`MenuBar.tsx:41-47`)                                                                                                                                                                                                                                                                                                                                                                                                    |
| Shortcut hints                           | `shortcutLabel(action)` from the keymap (`Menu.tsx:139`, drawn `:504`)                                                                                              | `shortcut: node.hint ?? undefined` (`MenuBar.tsx:44`). The backend only fills `hint` on 6 items (`crates/ide-host/src/menu.rs:392-400`, `hinted(...)` × 6 of 372 `act(...)`), so ~6 of 372 actions show a hint; the rest show none                                                                                                                                                                                                 |
| Mnemonics                                | Alt-letter per top-level menu, underlined, settings-gated (`MainMenu.tsx:29-38,165,335,421,446`); numeric 1-9 mnemonics in popup lists (`Menu.tsx:198-228,398-406`) | none                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Dynamic recent lists                     | Backend expands Open Recent per section, with placeholders (`crates/ide-host/src/menu.rs:1431-1467`); re-installed on project switch via `menu_refresh`             | `MenuBar.tsx:60` gets the same expanded list, but `installMenu()` runs once (`nsh/App.tsx:55`), so the list never refreshes after boot                                                                                                                                                                                                                                                                                             |
| Submenu `current` marker (saved layouts) | read from `MenuNode.current` (`MainMenu.tsx:78`)                                                                                                                    | declared in the type (`MenuBar.tsx:16`) and dropped in `toItem` (`:48-52`)                                                                                                                                                                                                                                                                                                                                                         |
| Drawer/overflow, title-bar hamburger     | `MainMenu.tsx:399-484`                                                                                                                                              | none                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Keyboard                                 | arrows, Home/End, Left/Right, typeahead, Enter/Space (`Menu.tsx:371-419`)                                                                                           | native menu bar only                                                                                                                                                                                                                                                                                                                                                                                                               |

**State: native-only, degraded.** Structure survives (13 top-level menus, submenus, separators,
labels, args for Open Recent). Lost: icons, reliable shortcut hints, live enablement, check
state, mnemonics, refresh, and any menu at all on the non-macOS target.

---

## 3. Toolbars

Reference, measured:

- `<Toolbar>` primitive: `src/ui/Toolbar.tsx` (WAI-ARIA roving focus). 28 renders in 21 non-test
  files (`grep -rn '<Toolbar\b' src --include=*.tsx | grep -v test`): 19 tool-window/editor
  surfaces, 1 dialog (`src/editor/refactor/ChangeSignatureDialog.tsx`), 1 settings page
  (`src/features/settings/languages/ProjectStructurePage.tsx`).
- `BarButton` (text widget button with tooltip + shortcut): 24 files, 40+ uses — title-bar and
  status-bar widgets (`src/ui/BarButton.tsx:1-33`).
- `FloatingToolbar`: `src/ui/FloatingToolbar.tsx`, used by 6 editors (web, android preview, svg,
  markdown, rst, plugin editor layout).
- Per-window header chrome: 18 `headerActions:` + 17 `headerMenu:` contributions across 16
  feature index files (`grep -rn 'headerActions:\|headerMenu:' src`), rendered by
  `ToolWindowActionsBar` (`src/workbench/toolwindows/ToolWindows.tsx:764-822`) with the
  standard `more` / `minus` icon buttons and a Maximize/Hide menu.
- Main window toolbar: `src/workbench/mainToolbar.ts` + `TitleBar.tsx:102-260`, laid out
  left/centre/right, customizable (`MainToolbarDialog.tsx`), hideable via
  `appearance.showMainToolbar` (`Workbench.tsx:135,154`).

nsh, measured:

- `nsh/base` exports `Toolbar`, `ToolbarGroup`, `ToolbarSeparator`
  (`nsh/.nsh/types/nsh/base.d.ts:5896,5908,5914`) and **the port uses none of them**
  (0 hits for `Toolbar` in any `from "nsh/base"` import).
- The only toolbar-ish code is two local `function Toolbar()` rows of `Select` + `Button`
  inside panels: `nsh/src/panels/debug.tsx:522` and `nsh/src/panels/profiler.tsx:238`.
  They are not `Toolbar`s (no roving focus, one Tab stop, arrow keys), just flex rows.
- 36 panels draw a bare header row of `metrics.toolwindowHeader` height, most with text buttons
  and no title-level `more`/`hide` affordance.
- No main toolbar: `TitleBar` is project name + branch text
  (`nsh/src/workbench/Workbench.tsx:111-122`), no run widget, no VCS widget, no search entry,
  no gear, no customization.

**Windows with a toolbar: reference 19, nsh 2** (Debug, Profiler), plus the reference's main
window toolbar and 6 editor floating toolbars which have no counterpart.

---

## 4. Shortcuts

`nsh/src/platform/keymap.ts` ports the macOS IntelliJ preset.

|                   | Reference                                                                                                        | nsh                                                                                                                                                            |
| ----------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Presets           | 13 (`intellij-macos`, `-windows`, `-classic`, eclipse ×2, netbeans ×2, resharper ×2, visualstudio ×2, vscode ×2) | 1                                                                                                                                                              |
| Bound ids         | 548 in `intellij-macos` (553/565 in vscode)                                                                      | 166 declared                                                                                                                                                   |
| Keystrokes        | 418 in `intellij-macos`                                                                                          | 175 declared                                                                                                                                                   |
| Effectively bound | 548                                                                                                              | **78** ids / **81** keystrokes: `bindDefaultKeymap` skips any id `getAction()` cannot find (`keymap.ts:207-214`), and 88 of the 166 ids are registered nowhere |

**Dropped keystroke forms** — the header says so outright (`keymap.ts:4-5`: "Keystrokes nsh
cannot spell (chords, double modifiers, mouse buttons) and keys nsh reserves are dropped, not
invented"). Measured against the preset, 21 of 418 strokes have no nsh spelling (5.0%):

- 6 mouse-button strokes: `Button2`, `Button4`, `Alt+Button1`, `Alt+Shift+Button1`,
  `Meta+Alt+Button1`, `Alt+Button1`;
- 1 gesture: `SwipeRight`;
- 4 double-tap modifier sequences: `Shift Shift` (Search Everywhere), `Ctrl Ctrl`,
  `Alt Alt+Up`, `Alt Alt+Down`;
- 10 multi-caret placeholders: `Meta+* 1..5`, `Meta+Shift+* 1..5`.

The bigger loss is not spelling but context: nsh's keymap has no contexts
(`keymap.ts:7-8,15-16`), so where the reference splits a key between focused views only the
global winner is kept, and any id whose action is not registered is dropped rather than
swallowing the key. That accounts for the 88 dead entries — including whole families:
`navigate.findAction`, `navigate.back/forward`, `code.completion`, `code.quickDocumentation`,
`code.parameterInfo`, `refactor.*` (9 of 11), `debug.forceStepInto`, `view.zoom*`,
`file.settings`, `file.projectStructure`, `editor.nextTab/prevTab`, `window.*`.

**Shortcut hint in menus: yes in the reference, mostly no in nsh.** Reference derives the label
from the keymap per row (`src/ui/Menu.tsx:139` via `shortcutLabel`, `src/platform/keymap.ts:566-569`).
nsh can only pass through the backend's `hint`, which exists on 6 edit items; nsh's `Action`
type has no shortcut field, so no other row can show one.

---

## 5. Settings

Reference: 27 page modules in `src/features/settings/pages/*.tsx` (+11 in `pages/editor/` = 38),
registered through `src/features/settings/pages/registry.tsx`, hosted by
`src/features/settings/dialog/SettingsDialog.tsx` and `window/SettingsWindow.tsx`, with a
search index (`searchIndex.ts`) and per-page runtimes.

nsh: **no settings UI at all.** Evidence:

- `ls nsh/src/panels | grep -i sett` → nothing; `nsh/src/ui` is `metrics.ts` + `pickOne.tsx`.
- No dialog or page registry: the only `Dialog` uses are the generic pick list
  (`nsh/src/ui/pickOne.tsx:74`) and confirmations (`AlertDialog` in actions).
- `nsh/src/actions/shell.ts:16-18` states it directly: "`file.settings` / `projectStructure` /
  `newProjectsSettings` / `togglePowerSave` / `exportSettings` / `importSettings` /
  `importJetBrains*` / `syncSettings`: no settings surface exists in this port."
  `file.settings` is declared in the keymap (`nsh/src/platform/keymap.ts:121`) and registered
  nowhere, so ⌘, does nothing.
- The 56 `settings` hits in `nsh/src` are backend reads (`settings_get` in
  `panels/remoteHost.tsx:197`, `actions/tasks.ts:177,241,692`, `panels/services.tsx:280`) and
  comments, never a UI.

So the app can read settings but a user cannot change any: theme, keymap, editor, VCS, run,
toolchains, plugins, SSH, updates are all reachable only through the backend's stored config.

---

## 6. Overlays and popups

Reference primitive set (`src/ui/*.tsx`, 43 components) vs nsh. "nsh equivalent" means an
available primitive in `nsh` or `nsh/base`, named; "used" says whether the port calls it.

| Reference primitive                                                        | nsh equivalent                                                                                                                                          | Used?                                                                                                                                  |
| -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `PickerPopup` (`src/ui/PickerPopup.tsx`)                                   | `pickOne` / `PickDialog` over `Dialog`+`List` (`nsh/src/ui/pickOne.tsx:70-114`)                                                                         | yes, 8 call sites                                                                                                                      |
| `Popup` (`src/ui/Popup.tsx`, anchored, floating-ui)                        | `nsh/base` `Popover` (`base.d.ts:4974`), `Overlay` (`index.d.ts:738`)                                                                                   | no                                                                                                                                     |
| `Tooltip` (`src/ui/Tooltip.tsx`)                                           | `nsh/base` `Tooltip` (`base.d.ts:5952`)                                                                                                                 | yes, 11 uses (3 files)                                                                                                                 |
| `FloatingToolbar`                                                          | none (`nsh/base` has `Toolbar` only)                                                                                                                    | no                                                                                                                                     |
| `SearchEverywhere` (`src/features/search/everywhere/SearchEverywhere.tsx`) | none; `navigate.findAction`/`searchEverywhere` unregistered (`nsh/src/actions/navigate.ts:8-14`)                                                        | no                                                                                                                                     |
| Find Action popup                                                          | none                                                                                                                                                    | no                                                                                                                                     |
| Quick documentation / Quick definition popups                              | none; explicitly deferred (`nsh/src/actions/tasks.ts:33-35`)                                                                                            | no                                                                                                                                     |
| Parameter info / intentions popup                                          | none; deferred (`tasks.ts:33-34`)                                                                                                                       | no                                                                                                                                     |
| Completion popup                                                           | `Editor` exposes `completionMenu`/`completionItem`/`onCompletionRequest` (`base.d.ts:957-1019`)                                                         | no: `EditorArea` wires none (`nsh/src/editor/EditorArea.tsx:139-155`)                                                                  |
| Notifications toast                                                        | `NotificationStack` (`nsh/src/platform/notifications.tsx:1-116`), plus `nsh/base` `Toast`/`ToastStack` (`base.d.ts:5828,5846`)                          | yes                                                                                                                                    |
| Drag/drop (tree, tabs, editor)                                             | nsh core `dragValue`/`onDrop`/`onFileDrop` (`nsh/.nsh/types/nsh/types.d.ts:1034,1087,188`)                                                              | no, 0 uses                                                                                                                             |
| `Splitter` (`src/ui/Splitter.tsx`)                                         | `nsh/base` `ResizablePanelGroup`/`ResizablePanel` (`base.d.ts:5076,5050`), `SplitView` (`:5465`)                                                        | no; dock sizes are constants (`Workbench.tsx:30-34`)                                                                                   |
| `Tabs` (`src/ui/Tabs.tsx`, 689 lines: close, drag, overflow, pinned)       | `nsh/base` `Tabs`/`Tab` (`base.d.ts:5623,5541`)                                                                                                         | no; the "tab strip" is one `<Text>` title (`nsh/src/editor/EditorArea.tsx:124-133`)                                                    |
| `Tree` with reorder (`src/ui/Tree.tsx:194-195,449`)                        | `nsh/base` `Tree` (`base.d.ts:6009`) — no reorder prop in `TreeProps`                                                                                   | `Tree` yes (Problems, `panels/problems.tsx:161`); Project uses a virtualized `List` instead (`panels/project.tsx:147-173`); reorder no |
| `Scrollbar` with annotations                                               | `nsh/base` `Scrollbar` (`base.d.ts:5203`) — no marks; annotations exist on `Editor` (`renderAnnotation`, `base.d.ts:722`) and `DiffView` hunks (`:614`) | both no                                                                                                                                |
| `LogPane` (`src/ui/LogPane.tsx`, ANSI, links, follow)                      | none; panels hand-roll a `List` of lines (`panels/build.tsx:29-40`), 0 ANSI handling in `nsh/src`                                                       | no                                                                                                                                     |

Further reference primitives absent with no equivalent in use: `BarButton`, `Chip`,
`ChoiceGroup`, `ColorInput`/`ColorPicker`, `ConsoleFindBar`, `DependencyPicker`,
`EditableCombo`, `Feedback`, `FontZoomIndicator`, `HiddenTabsPopup`, `HighlightedText`,
`Kbd`, `Mnemonic`, `OutputConsole`, `SearchHistoryMenu`, `SourcePreview`, `Spinner`, `T`.
Also unused although available: `ContextMenu` (`base.d.ts:3672`, 0 uses → **no context menus
anywhere in the port**), `HoverCard`, `DataTable`, `DockArea`, `DiffView`-as-primitive.

**Full equivalents 7/16; partial 3** (completion surface exists but unwired; `Tree` without
reorder; `Scrollbar` without annotations); **absent 6** (FloatingToolbar, SearchEverywhere,
Find Action, quick docs, parameter info, LogPane).

Mechanism difference: the reference composes overlays from `Popup`/`PickerPopup` + a focus
scope + `popupDocument` (focus and Escape routing, `src/ui/popupDocument.ts`,
`src/ui/popupState.ts`). nsh gets modal behaviour from `Dialog`/`AlertDialog` and non-modal
anchoring from nothing; every remaining popup need is expressed as a `Dialog` (that is what
`pickOne` does) or a native menu.

---

## 7. Themes

Reference set (`src/platform/themes.ts:7-13`): **5 built-in** ids — `light` (Islands Light),
`dark` (Islands Dark), `dark-hc` (High Contrast), `solarized-light`, `solarized-dark` — plus
runtime plugin themes (`plugin:<id>/<theme>`, `themes.ts:28-60`), glass/background-image
appearance per theme, and 16 `data-theme` / `data-color-theme` / `data-plugin-theme` blocks in
`src/styles/tokens.css` with 1577 custom-property declarations.

nsh (`nsh/openidea-theme.json`, generated by `nsh/scripts/gen-theme.mjs` from the same
`tokens.css`):

- 3 sections: `theme` (3 vars), `light` (481 vars), `dark` (440 vars). **No `dark-hc`, no
  solarized, no plugin themes** (`grep solarized|dark-hc` → 0 hits).
- The generator only collects the base rule and `:root[data-theme="light"]`
  (`gen-theme.mjs:64-65`), which is why the high-contrast and solarized blocks are out by
  construction: they are separate selectors.
- Runtime switching is a single `setColorScheme("light" | "dark")`, toggled by
  `view.toggleTheme` (`nsh/src/actions/shell.ts:189-193`). No theme list, no picker, no
  per-theme appearance (glass/background image), no persistence choice beyond the OS scheme.

Verdict: **2 of 5 themes**, and only as light/dark variants of Islands; high contrast and both
solarized schemes are unsupported, and there is no UI to choose any of them.

---

## Counts

```
CHROME: icons 46/728 shipped, menus native-only (no icons, no live enablement, no refresh), toolbars 2/19 windows, shortcuts 78 bound, settings pages 0/27, primitives 7/16
```

Supporting numbers behind that line:

- icons: 46 SVGs / 46 map entries vs 1297 SVGs / 728 icon names; 682 names absent; 110 buttons,
  0 with an icon.
- menus: 13 top-level menus reach the native bar with submenus/separators/args; icons,
  checkmarks from toggles, live `disabled`, `current`, mnemonics and refresh are missing;
  shortcut hints only where the backend supplies `hint` (6 items).
- toolbars: reference 19 window surfaces (21 files render `<Toolbar>`, 28 instances) + main
  toolbar + 6 floating; nsh 2 local rows (Debug, Profiler), 0 uses of `nsh/base` `Toolbar`.
- shortcuts: 166 declared / 175 keystrokes, 78 ids actually bind (81 keystrokes); 88 dead ids;
  21 of 418 reference strokes unspellable; 382 of 548 reference ids have no nsh binding.
- settings: 0 nsh pages vs 27 (+11 editor) reference pages and a full dialog/window host.
- primitives: 7 full (PickerPopup→pickOne, Popup→Popover, Tooltip, toast, drag/drop,
  Splitter→ResizablePanelGroup, Tabs), 3 partial, 6 absent of the 16 audited.
