# Wave-10 inventory board

Base: tip `b2234c69b` (wave-9 closed: compile/fmt/clippy 0, battery
10209/10206/3 = known environmental set, no new failures).

Wave-10 folds three censuses:

- C1 chrome verify (census-w10-c1-chrome.md): pending.
- C2 pool triage (census-w10-c2-pool.md): settings families D/E/F/H/I
  and chrome families triaged at tip. Nearly all settings rows
  BUILDABLE-NOW over live ide-core structs (53 pages exist; D/E/F/H/I
  families absent). Chrome BUILDABLE: Python Console/Packages, Build
  window + build.running, Inspection Results/Duplicates, HTTP client
  UI, Ports, macro recorder, Services/Docker, libraries roots,
  graphql (schema-less slice), LSP dialogs, gear pickers, toolbar
  customization. PARTIAL/BLOCKED with named asks: coverage/profiler
  execution halves (ide-run executor registry), live templates
  (snippet.rs linked editing), completion section dividers (kit),
  NuGet/dotnet (dotnet extension), agents.chat (chat pane),
  auto-apply merge pref (ide-vcs).
- C3 blocked recheck (census-w10-c3-blocked.md, coordinator
  reconstruction from the worker's response): DirectoryCompare
  UNBLOCKED (fs_compare_directories fs.rs:65), ImageDiff UNBLOCKED
  (gpui::Img in vendor/gpui-base, avatar.rs:70 precedent; C2's
  BLOCKED verdict searched only gpui-component, coordinator
  overruled), HTTP engine partially unblocked (http_execute live,
  results pane missing), Query Plan verified live at tip
  (console.rs:1776), commit-graph hollow HEAD resolved. Still
  blocked: ICU, action args, merge3, run.deleteConfig,
  file-drop/image-pick, macro/templates/notebook engines (macro
  recording surface per C2 is in-shell buildable; engine rows stay
  hidden until it lands), hex/media TS-only surfaces. Audit finding:
  githubPrTab never published but gates github.refresh
  (actions/mod.rs:5549-5557) — real gap, rides a chrome lane.

## Wave-10 lanes

All dispatched from the wave-10 board commit; workers build in
../uiw10x lanes, never commit (coordinator lands).

| Lane | Worker | Branch | Scope | Status |
| ---- | ------ | ------ | ----- | ------ |

Lane pool (C2 proposal, coordinator-adjusted; final table lands when
C1 folds):

- W10-A settings JVM build + tools + remote (~9 rows): build.gradle,
  build.maven, tools.actionsOnSave, externalDiff, externalTools,
  downloadSources, remoteDevelopment, sshConfigurations,
  deployment(+options).
- W10-B settings languages + formatters + code style (~19 rows):
  8 language pages, 4 formatter pages, python docstrings/testing
  moves, black/ruff, editor.codeStyle + .other, dynamic per-language
  code-style page family (first dynamic page pattern).
- W10-C settings general/remote remainder (~7 rows):
  presentationAssistant, httpProxy (check-connection + password
  plumbing), settingsSync, updates (honest-row rule), notifications
  (dynamic groups), python interpreters, icon-theme rows,
  inspections profile ops, Color Scheme (design-heavy, scope with
  coordinator).
- W10-D tool windows python + build + analysis: Python Console REPL
  (run_stdin), Python Packages (sdk_pip/pypi), Build window +
  build.running, Inspection Results + Duplicates.
- W10-E chrome breadth: Services/Docker branch + log editor kind +
  compose gutter, Ports window, LSP message dialogs, graphql
  schema-less window, libraries tree roots, HTTP client editor
  experience (largest single item).
- W10-F gear + editor chrome remainder: theme picker, keymap picker,
  toolbar customization (MainToolbarSettings), macro recorder,
  quickDoc history + doc-links, githubPrTab publication fix,
  DirectoryCompare (fs_compare_directories), ImageDiff (gpui::Img).

Sizing note from C2: W10-B is many trivial rows; W10-D/E fewer but
bigger windows. Coordinator may split HTTP client out of E.

## Locale ledger

Base at dispatch: EN 8215, ZH 13457, 0 dups (verified at 653ad901d).
Unions on merge; dedupe check after every landing (last-wins values).

## Merged-tip gates

(pending)
