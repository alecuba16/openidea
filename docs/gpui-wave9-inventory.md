# Wave-9 inventory board

Base: tip `508c3343e` (wave-8 closed: fmt 0, clippy 0, battery
10145/10142/3 = known environmental set, no new failures).

Wave-9 folds three censuses:

- C1 stays-open re-triage (census-w9-c1-staysopen.md): 22 rows
  re-triaged. Key reclassifications: run-gutter family BUILDABLE-NOW
  (TS regex detection, no LPS lenses; gutter machinery landed W7/W8);
  DB result extras BUILDABLE per-extra (db_table_page/db_apply_edits/
  db_explain ops wired in ide-host db.rs:439/695/753, coordinator
  ruling: the wave-8 editors freeze was a wave-8-era constraint, rhino
  long landed, lifted); split-editor buildable over the kit dock
  (coordinator kit check: gpui-component 0.12 dock exposes
  split_frame/render_split_handle/resize handles, dock.rs:60-90; the
  dock model IS the split surface); drag-reorder tabs, runContext
  resolver, Services tool window BUILDABLE. Still blocked with named
  asks: ICU formatter (ide-gpui i18n), action arg plumbing
  (registration), 3-way merge/DirectoryCompare (ide-vcs ops),
  run.deleteConfig (ide-host op), file-drop/image-pick (ide-gpui
  window extension), review flow + TODO review tabs, TS-only
  surfaces. Stale "build.executeGoal" notice string main.rs:8611
  flagged for retirement.
- C2 settings sweep (census-w9-c2-settings.md): shell 25 pages (PageId
  model.rs:15-53) vs TS ~98 builtin + 2 dynamic families; ~73 missing,
  nearly all rows over existing ide-core structs. Headline corrections
  to wave-8: Code Style is BUILDABLE (CodeStyleSettings
  editor_settings.rs:575, LanguageCodeStyle :505, mounted
  settings.rs:1608) and Deployment is BUILDABLE (DeploymentSettings +
  server/group/mapping structs remote_settings.rs:92-186); editor
  sub-pages have dedicated structs (editor_settings.rs:12-482), so all
  TS editor sub-pages are BUILDABLE-NOW. Coordinator spot-verified 12
  struct anchors at source (EditorGeneralSettings :12, SmartKeys :293,
  InlineCompletion :466, BuildSettings wf:514, DebuggerSettings wf:578,
  ActionsOnSave wf:774, VcsMappings wf:112, ShelfSettings wf:435,
  IssueLink wf:442, MarkdownSettings :1846, RustSettings :2107,
  TypeScriptSettings :2359).
- C3 chrome verify (census-w9-c3-chrome.md): pending.

## Candidate lanes (from C2; final after C1/C3 fold)

| Lane | Worker | Branch | Scope | Status |
| ---- | ------ | ------ | ----- | ------ |

Lane pool from C2 (settings, BUILDABLE rows only):

- A "editor depth" (7): editor.general, .appearance, .autoImport,
  .breadcrumbs, .codeCompletion, .codeFolding, .editorTabs.
- B "editor depth 2" (7): .gutterIcons, .richTextCopy, .smartKeys,
  .inlineCompletion, .stickyLines, editor.codeEditing,
  editor.inlayHints (flat rows only).
- C "build/execution/debugger" (8): build.compiler, .cmake,
  .toolchains, .console, .debugger, .pythonDebugger, .run,
  .runTargets.
- D "build jvm + tools" (7): build.gradle, build.maven,
  tools.actionsOnSave, tools.externalDiff, tools.externalTools,
  tools.downloadSources, tools.remoteDevelopment.
- E "languages breadth" (8): typescript, rust, zig, swift, php, ruby,
  flutter, markdown.
- F "formatters + python sub" (7): prettier, oxfmt, biome, dprint,
  python.docstrings, python.testing, python.black/ruff.
- G "vcs remainder + scopes search" (5): vcs.shelf, vcs.issueNavigation,
  vcs.mappings, editor.fileEncodings, FileColors/ScopesPage
  search-label follow-up; also removes the stale model.rs:1194 comment
  (ShelfSettings/IssueLink/VcsMappings now exist).
- H "general/remote" (7): appearance.presentationAssistant,
  general.httpProxy, general.settingsSync, tools.sshConfigurations,
  build.deployment (+options), general.updates (partial),
  notifications gap-fill.
- I "code style" (2, M/L): editor.codeStyle + .other rows over
  CodeStyleSettings, then dynamic per-language pages from the backend
  language list; scheme copy/rename ops deferred.

Stays BLOCKED / PARTIAL (not in lanes): editor.colorScheme per-key
color tree UI + import/export ops (data model exists, design task);
editor.inspections profile ops; python.interpreter/interpreters;
languages.dotnet (needs new struct keys); agents.chat; icon-theme
dynamic pages; code-style scheme management ops.

C1 adds a non-settings lane pool:

- W9-1 split-editor / GroupLayout (L): 6 pieces (layout tree model,
  per-group tab strip + focus routing, SE Accepted{in_split} consumer,
  Split Right/Down + Split and Move drain arms, Move to Editor
  re-parent, editorSplit publication flip) over the kit dock split
  machinery + gear view-mode picker slice.
- W9-2 run-gutter + runContext (L): runGutter/launchSettings/markdown
  regex target detection + ▶ marks + Run/Debug popup +
  run/debug/modifyContext resolver un-hide + drag-reorder tabs.
- W9-3 settings slice 2 (M/L): Code Style / Color Scheme / Deployment
  pages + Tools/Build families + theme/keymap gear pickers + color
  RowKind if kit color_picker (gpui-component has color_picker.rs).
- W9-4 Services + DB extras (M/L): Services tree + badge + run.services.*
  un-hide; DB extras slice 1 (in-place edit + table page over
  db_table_page/db_apply_edits, Query Plan tab over db_explain).
- W9-5 editor/diff chrome polish (M): completion docs panel (kit popover
  suffices), quickDoc history/doc-links, ImageDiff slice (shell pins
  image 0.25 png), stale notice cleanup main.rs:8611.

## Locale ledger

Base at dispatch: EN 7986, ZH 13399, 0 dups (verified at 508c3343e).
Unions on merge; dedupe check after every landing (last-wins values).

## Merged-tip gates

(pending)
