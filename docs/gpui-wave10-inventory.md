# Wave-10 inventory board

Base: tip `b2234c69b` (wave-9 closed: compile/fmt/clippy 0, battery
10209/10206/3 = known environmental set, no new failures).

Board commits: `c6011674f` (C2+C3 fold draft), this commit (C1 fold

- final 7-lane table).

## Census folds

- C1 chrome verify (hatchling, census-w10-c1-chrome.md): all 6 wave-9
  landings verified at tip (registered, drained, rendered, tested;
  re-runs green: splits 14, run_gutter 16, run_entries 7,
  run::services 5, menu-spec 1, page-list 1, database 216). No inert
  rows. Approximation audit: shared TabsList is acceptable v1 but
  diverges on every multi-tab workflow (new row, M-L);
  maximizeInSplit=unsplit-all is lossless only while shared tabs hold
  (new row: size-based toggle, M, lands with or after per-group tabs).
  New findings: lspMessageRequest has zero shell consumers despite
  complete backend (ide-lsp message_requests.rs, handler 20s
  timeout, answer op lsp.rs:2552) so server questions silently time
  out, a functional regression vs TS, promoted to named row (rides
  lane E); viewers editor-kind family becomes an explicit pool row
  (hex S-M, image rides lane F ImageDiff, media needs a rendering
  story); "Show Log in Finder"/"Quit OpenIDEA" title catalog dents
  (trivial, rides lane G); terminal strip "Move to Editor" context
  row still disabled with a stale comment (trivial, rides lane G).
  run.services.openBrowser stays hidden-inert by declared gap
  (accurate). en-only stratum 103 (down from 105); ledger EN 8215 /
  ZH 13457 confirmed at tip.
- C2 pool triage (wyvern, census-w10-c2-pool.md): settings families
  D/E/F/H/I nearly all BUILDABLE-NOW over live ide-core structs (53
  pages exist, D/E/F/H/I families absent; all 21 struct anchors
  coordinator-verified at tip, both desktop commands verified).
  Chrome BUILDABLE: Python Console/Packages, Build window +
  build.running, Inspection Results + Duplicates, HTTP client UI,
  Ports, macro recorder, Services/Docker, libraries roots, graphql
  schema-less, LSP dialogs, gear pickers, toolbar customization.
  PARTIAL/BLOCKED with named asks: coverage/profiler execution halves
  (ide-run executor registry), live templates (snippet.rs linked
  editing), completion section dividers (kit), NuGet/dotnet (dotnet
  extension), agents.chat (chat pane), auto-apply merge pref
  (ide-vcs).
- C3 blocked recheck (calf, census-w10-c3-blocked.md, coordinator
  reconstruction from the worker response): DirectoryCompare
  UNBLOCKED (fs_compare_directories fs.rs:65), ImageDiff UNBLOCKED
  (gpui::Img in vendor/gpui-base, avatar.rs:70 precedent;
  coordinator overruled C2's BLOCKED verdict, which had searched only
  gpui-component), HTTP engine partially unblocked (http_execute
  live, results pane missing), Query Plan verified live at tip
  (console.rs:1776), commit-graph hollow HEAD resolved. Still
  blocked: ICU, action args, merge3, run.deleteConfig,
  file-drop/image-pick, templates/notebook engines, hex/media
  TS-only surfaces. Audit finding: githubPrTab never published but
  gates visible github.refresh rows (actions/mod.rs:5549-5557), rides
  lane F.

## Lanes (dispatched from this board)

| Lane  | Worker  | Worktree | Branch     | Scope                                                                                                                                                                                                  | Status             |
| ----- | ------- | -------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------ |
| W10-A | ibex    | uiw101   | gpui-w10-a | Settings: JVM build + tools + remote. gradle, maven, actionsOnSave, externalDiff, externalTools, downloadSources, remoteDevelopment, sshConfigurations, deployment + options                           | landed             |
| W10-B | jackal  | uiw102   | gpui-w10-b | Settings: 8 language pages, 4 formatter pages, python docstrings/testing, black/ruff, codeStyle + other, dynamic per-language code-style family                                                        | landed             |
| W10-C | kudu    | uiw103   | gpui-w10-c | Settings remainder: presentationAssistant, httpProxy, settingsSync, updates (honest-row rule), notifications, python interpreters, icon-theme rows, inspections profile ops. Color Scheme default SKIP | landed             |
| W10-D | loris   | uiw104   | gpui-w10-d | Tool windows: Python Console, Python Packages, Build window + build.running, Inspection Results + Duplicates                                                                                           | wiring (respawned) |
| W10-E | marmot  | uiw105   | gpui-w10-e | Chrome breadth: Services/Docker, Ports, lspMessageRequest subscription + dialogs, graphql schema-less, libraries roots, HTTP client experience (last priority)                                         | running            |
| W10-F | narwhal | uiw106   | gpui-w10-f | Gear + editor chrome: theme/keymap pickers, toolbar customization, macro recorder, quickDoc history + doc-links, githubPrTab fix, DirectoryCompare, ImageDiff                                          | landed             |
| W10-G | ocelot  | uiw107   | gpui-w10-g | Split model parity: per-group TabsList + editor surface, size-based maximizeInSplit, terminal Move-to-Editor row enable, 2 title catalog appends                                                       | landed             |

Blocked tail (unchanged, named asks): executor registry
(coverage/profiler execution), snippet linked editing (templates),
completion section dividers (kit), dotnet extension (NuGet,
languages.dotnet), chat pane (agents.chat), ide-vcs auto-apply
merge, ICU, action args, merge3, run.deleteConfig,
file-drop/image-pick, notebook engine. New explicit pool row (no
lane this wave): viewers editor-kind family (hex S-M, image rides
ImageDiff, media needs a rendering story).

## Locale ledger

Base at dispatch: EN 8215, ZH 13457, 0 dups. Unions on merge;
dedupe check after every landing (last-wins values).

## Merged-tip gates

(pending)
