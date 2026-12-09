# Wave-6 inventory board

Base: tip `af9ce9c65` (wave-5 closed: fmt 0, clippy 0, battery 10033/10036,
3 failures = known environmental set).

Wave-6 folds three censuses:

- C1 tool windows (census-w6-c1-toolwindows.md): Structure PARTIAL (M),
  Maven GAP (L), Gradle GAP (L), Endpoints GAP (L), stripe badges PARTIAL (S).
- C2 editor/palettes (census-w6-c2-editor-palettes.md): npm run gutters GAP (L),
  SE scope tabs partial (M-L), non-project toggle GAP (S), drag-drop GAP (M),
  empty-editor rows partial (S).
- C3 backlog triage (census-w6-c3-backlog.md): 35 rows, 17 closeable now,
  6 needs-machinery, 11 stays-open; Rename File confirmed buildable
  (fs_rename ops/fs.rs:424).

| Lane | Worker      | Branch | Scope                                                                                                                   | Status   |
| ---- | ----------- | ------ | ----------------------------------------------------------------------------------------------------------------------- | -------- |
| W6-1 | squid       | uiw61  | Maven tool window (reusable build_tools module, W6-2 extends later)                                                     | building |
| W6-2 | swan        | uiw62  | Endpoints tool window (op check first)                                                                                  | building |
| W6-3 | t-rex       | uiw63  | Structure depth (expand/collapse, View Options, inherited) + stripe badges (99+ cap, setting, chip shape, model wiring) | building |
| W6-4 | tiger       | uiw64  | package.json Run/Debug gutters (npmGutter/runGutter port)                                                               | landed   |
| W6-5 | turkey      | uiw65  | SE scope tabs Classes/Endpoints/Actions + non-project toggle + Right Split/Project Files nuances                        | building |
| W6-6 | (staggered) | uiw6a  | Run/debug tabs deepening (per-tab console buffers, memory/disasm, stack-trace tabs)                                     | building |
| W6-7 | whale       | uiw67  | Strip context menus (terminal Rename Session, Find/Usages per-tab, ConfigChooser row)                                   | building |
| W6-8 | (staggered) | -      | Editor tab menu completion (Open In rows, Git submenu, Copy Reference, Rename File dialog via fs_rename)                | waiting  |
| W6-9 | turtle      | uiw69  | Tree/TODO/DB bridges (SelectOpened, notices, properties dialog, TODO Changes feed)                                      | landed   |

Stagger rule: W6-6 and W6-8 touch main.rs/editor heavily and wait for the
first batch to land (W5-1's tab menu + W6-7's strip menus land first, then
W6-8 extends; run/debug deepening waits for W6-4's gutter work).

## Lane landings

- W6-4 `0c9c38b02` merged `90e311325`: gutter.rs NpmScriptLineDecorations
  (objectEntries scanner port), editor marks+refresh, main.rs subscribe arm
  with the package.json dir relative to root (npmGutter.ts:237); Debug real
  via js-debug adapter. Coordinator fixed an inverted strip_prefix at source.
- W6-9 `276510db8` merged `1727b2a97`: SelectOpened dead arm removed,
  tree options verified already notice-draining, Select Opened bridge parity,
  Data Source Properties dialog (General subset, db_test/db_save_sources/
  db_set_password), TODO Changes feed off the VcsToolWindow. en.json +6 keys,
  zh SSH/SSL added raw (TS renders it untranslated).

## Locale ledger

Base at dispatch: EN 7820, ZH 13384 (verified at af9ce9c65 after dedupe).
At 1727b2a97: EN 7841, ZH 13387, 0 duplicate keys in both files.
Unions on merge; dedupe check after every landing (the c89005180 precedent:
keep effective last-wins values).

## Merged-tip gates

(pending; chain discipline: cancel and relaunch whenever a merge lands
mid-battery)
