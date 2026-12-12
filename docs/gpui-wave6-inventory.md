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

| Lane | Worker      | Branch | Scope                                                                                                                   | Status |
| ---- | ----------- | ------ | ----------------------------------------------------------------------------------------------------------------------- | ------ |
| W6-1 | squid       | uiw61  | Maven tool window (reusable build_tools module, W6-2 extends later)                                                     | landed |
| W6-2 | swan        | uiw62  | Endpoints tool window (op check first)                                                                                  | landed |
| W6-3 | t-rex       | uiw63  | Structure depth (expand/collapse, View Options, inherited) + stripe badges (99+ cap, setting, chip shape, model wiring) | landed |
| W6-4 | tiger       | uiw64  | package.json Run/Debug gutters (npmGutter/runGutter port)                                                               | landed |
| W6-5 | turkey      | uiw65  | SE scope tabs Classes/Endpoints/Actions + non-project toggle + Right Split/Project Files nuances                        | landed |
| W6-6 | (staggered) | uiw6a  | Run/debug tabs deepening (per-tab console buffers, memory/disasm, stack-trace tabs)                                     | landed |
| W6-7 | whale       | uiw67  | Strip context menus (terminal Rename Session, Find/Usages per-tab, ConfigChooser row)                                   | landed |
| W6-8 | (staggered) | uiw68  | Editor tab menu completion (Open In rows, Git submenu, Copy Reference, Rename File dialog via fs_rename)                | landed |
| W6-9 | turtle      | uiw69  | Tree/TODO/DB bridges (SelectOpened, notices, properties dialog, TODO Changes feed)                                      | landed |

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
- W6-1 `a60e1af3e` merged `bfb9fbf3d`: build_tools/mod.rs pane (BuildNode
  tree, sync stream, settings persistence), ShellAction::BuildToolAction,
  12 maven.* registry rows, Maven stripe slot, ide-build dep. en.json +21
  keys (zh pre-existing).
- W6-3 `60835f9d0` merged `028cc4be7` (+ coordinator `253d06759` union fix):
  Structure expand/collapse, View Options popup, inherited members;
  badge machinery (BadgeValue 99+ cap, StripeEntry, bottom_stripe,
  BottomStripeBadges, five live sources). Union with W6-1's Maven stripe
  needed a BadgeValue signature reconcile in right_stripe_with_maven/
  with_build_tools. en.json +9 keys.
- W6-5 `7fe932449` merged `fecfa2cc0`: SE Classes/Actions scope tabs,
  non-project toggle, scope chooser, Open In Right Split footer link,
  Accepted{in_split}/RunAction drain arms. en.json +4 keys.
- W6-7 `f923f1e33` merged `ed277d00a`: terminal Rename Session + tab menu
  (Move to Editor disabled honestly), Find/Usages per-tab close/pin menus,
  ConfigChooser Run/Debug/Pin row menu, NewTab toggle. en.json +3 keys
  (Edit…, Pin, Unpin; zh pre-existing from TS catalog).
- W6-6 `bf669ae6c` merged `959a9e221`: per-tab console buffers keyed by
  tab id, memory/disassembly view tabs over debug_read_memory/
  debug_disassemble, Analyze Stack Trace dialog + stack-trace tabs.
  en.json +7 keys (zh pre-existing, values match TS zh exactly).
- Coordinator fixes on the merged tip: `253d06759` BadgeValue signature
  reconcile (squid's Maven stripe wrappers vs t-rex's badge machinery),
  `01a50d3aa` badge_count 3-arg rows call after turtle's W6-9 signature
  change (textual auto-merge casualty).
- W6-2 `3cc3f04fc` merged `76057d0b9`: endpoints/ module (window, model
  over ops/routes.rs spring/python/php sources), RightWindow::Endpoints
  - stripe slot threaded through the builder chain (coordinator union
    reconcile: theme clone, exhaustive match arm, argument order).
    en.json/zh.json +1 key each (Request sent).
- W6-8 `df441cc9c` merged `36ffdcf7b`: Open In Terminal/Associated
  Application rows, Git rows (Branches…/Compare with Branch…/Show History/
  Annotate), Copy Reference path:line, RenameFileDialog (fs_rename, stem
  validation, tab retarget). en.json +5, zh.json +2.
- W6-6 merge clippy fixes `cbf5c4e7c` (coordinator): conditional
  Memory/Disassembly tab rows per DebugToolWindow.tsx:289-291 (fixes
  dead-code), let-chains collapsible_if.

## Locale ledger

Base at dispatch: EN 7820, ZH 13384 (verified at af9ce9c65 after dedupe).
At 1727b2a97: EN 7841, ZH 13387, 0 duplicate keys in both files.
At ed277d00a (after W6-1/3/5/7 batch): EN 7879, ZH 13387, 0 dups.
At 959a9e221 (after W6-6): EN 7886, ZH 13387, 0 dups.
At 36ffdcf7b (wave complete, after W6-2/W6-8): EN 7892, ZH 13390, 0 dups.
Unions on merge; dedupe check after every landing (the c89005180 precedent:
keep effective last-wins values).

## Merged-tip gates

Wave closed at `36ffdcf7b` (board `2e606ec81`): fmt EXIT=0, clippy
EXIT=0, battery 10085 run / 10082 passed / 3 failed, the 3 = the known
environmental set (agent_automations pair + ide-sdk virtualenv).
Isolated reruns during the wave re-classified direnv, plugins api14,
ide-android, ide-agent claude_commands, remote_plugins stage3 + views,
ide-run xcode as load flakes (all pass isolated).
(Chain discipline: gates relaunched on every tip move during the wave.)
