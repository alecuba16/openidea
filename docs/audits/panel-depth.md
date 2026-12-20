# Panel depth audit: nsh port vs `src/` reference

Repo: `/Users/alejandro.blanco/Documents/projects/worktrees/openidea/nsh-shell` (branch `feat/nsh-shell`).
Read-only: no repo file was edited. All measurements are from the working tree.

This table is the snapshot taken at commit `47c0d6e47`, when 45 of the 49 windows had a panel. The
re-rate after wave 7 is at the end, under "Re-audit after wave 7": 50 windows, 3 full, 44 partial,
3 shell, 0 missing.

## Method

1. `grep -rh "registerToolWindow({" -A3 src/` → 49 non-test registrations (the task brief guessed ~26; the real
   number is 49 once the Flutter DevTools family and GraphQL are counted). Test fixtures `alpha`, `zeta`, `late`,
   `hidden-tool`, `plugin.k8s.view:kubernetes` are excluded.
2. Ref LOC = `find <feature dir> -name "*.ts*" | grep -vi test | xargs cat | wc -l`. Where a feature directory
   serves several windows (`vcs`, `code-insight`, `search`, `github`, `run`, `database`, `debugger`, `build-tools`),
   the column shows the window-specific slice I measured; the whole-feature number is in parentheses in the notes.
   There is no clean split for shared plumbing (stores, action files), so treat ref LOC as an order of magnitude,
   not a precise ratio.
3. nsh LOC = `wc -l nsh/src/panels/<id>.tsx`.
4. Class:
   - FULL = the operations the window exists for are all present.
   - PARTIAL = the main loop works, a whole interactive class is absent (or read-only where the reference writes).
   - SHELL = fetches/lists data; the window's main action is absent or reduced to "open in browser".
   - MISSING = no panel.
5. Every row's "missing" cells were checked in the reference source and in the nsh panel body, not inferred from
   the panel's header comment. Where the header admits a gap, the reference line proving the operation exists is
   cited.

## The table

| window                      | ref LOC        | nsh LOC | class   | key operations missing (checked in reference)                                                                                                                                                                                                            |
| --------------------------- | -------------- | ------- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| project                     | 3,123 (13,084) | 198     | PARTIAL | New File/Folder (`project-tree/contextMenu.ts:111`), Rename (`project-tree/actions.ts:424`), Delete (`:466`), Move, Copy Path, Find in Folder. nsh: `fs_read_dir` + `openFile` only (`project.tsx:67,132`), zero context menus                           |
| problems                    | 1,019          | 191     | PARTIAL | Quick fixes on ⌥⏎ (`ProblemsView.tsx:290,552`), severity/scope filters, Analyze Stack Trace, copy. nsh: tree + open file, nothing else (`problems.tsx:170-180`)                                                                                          |
| usages                      | 1,557          | 225     | PARTIAL | Rerun (`code-insight/index.ts:187`), export to text file (`:196`), occurrence highlighting, preview pane, search options. nsh: one implicit run, grouped list                                                                                            |
| hierarchy                   | 1,211          | 209     | PARTIAL | Type hierarchy (`code-insight/index.ts:223`), expand an item further (second request per item). nsh: callers/callees with an open action only                                                                                                            |
| terminal                    | 8,067          | 113     | PARTIAL | New session/tab (`terminal/index.ts:234`), split right/down (`:358`), Find (`:429`), close session (`:467`), move to editor. nsh: exactly one PTY per panel instance (`terminal.tsx:35-105`)                                                             |
| git                         | 7,930 (83,058) | 253     | SHELL   | Every log operation: rollback (`vcs/actions.tsx:878`), show diff (`:937`), checkout, cherry-pick, reset, revert, branch menu (`vcs/log/commitMenu.ts`), log filters/columns. nsh: rows are `Text`, a commit row has no press handler (`git.tsx:177-190`) |
| commit                      | 3,829          | 290     | PARTIAL | Commit checks (`vcs/applyCommitChecks.tsx`), amend target menu, partial-line staging, change lists, delete/rollback from the change list (`CommitView.tsx:453-562`), diff editor. nsh: stage/unstage/commit/amend + plain-text diff                      |
| compare                     | 704            | 184     | SHELL   | The diff itself (`vcs/compareTool.tsx:171` → side-by-side editor), swap sides, two-revision compare. nsh lists changed files and opens them (`compare.tsx:76`)                                                                                           |
| find                        | 3,797          | 278     | PARTIAL | Replace in files with preview (`search/find/replaceFlow.ts:188`, `FindInFiles.tsx:47,155`), file masks, scopes, export. nsh: pattern + case/word/regex                                                                                                   |
| structure                   | 1,432          | 172     | PARTIAL | Sort menu (`StructureView.tsx:61`), kind filter, group by kind, text filter. nsh: outline + reveal line                                                                                                                                                  |
| bookmarks                   | 1,709          | 201     | PARTIAL | Named lists (`search/index.ts:595`), file/folder bookmarks (`:576`), next/prev navigation. nsh: line bookmarks with mnemonics                                                                                                                            |
| todo                        | 2,023          | 308     | PARTIAL | Copy location/text (`todo/index.ts:72`), editor highlight (`:36`), refresh (`:51`), Scope Based and Changes tabs. nsh: project/current-file scan                                                                                                         |
| agents                      | 2,188 (58,394) | 489     | PARTIAL | Permission and question prompts (`agents/session/QuestionForm.tsx:420`, `agent_respond`), model/provider pickers (`ConfigPickers.tsx:703`), images, markdown, forks, subagent transcripts, settings/MCP/skills pages (171 action ids in the reference)   |
| run                         | 1,446 (37,411) | 218     | PARTIAL | stdin (`run/ConsoleView.tsx:365`), multiple sessions/tabs, rerun, env editing, build routing, PTY terminal sessions. nsh: start/stop + read-only console                                                                                                 |
| unitTests                   | 1,309          | 255     | SHELL   | Test discovery (`run/unitTests.ts:87`), per-test tree and statuses (`TestTreeView.tsx`, 667 LOC), jump to source, debug/coverage launch. nsh lists run configurations (`unitTests.tsx:1-15` says so)                                                     |
| build                       | 1,609          | 252     | PARTIAL | Build Module (`build/index.ts:111`), Compile File (`:125`), rebuild, artifacts, message tree, rerun. nsh: Build Project + stream + cancel                                                                                                                |
| maven                       | 2,553          | 482     | PARTIAL | Reload/`build_sync` (`build-tools/index.ts:453`), Execute Goal popup (`:486`), dependency analyzer (`:331`), profile toggles, offline/skip-tests, linkage                                                                                                |
| gradle                      | 2,553          | 443     | PARTIAL | Analyzer (`build-tools/index.ts:317`), `gradle.reload`, `gradle.executeTask`, offline/skip-tests, linked builds                                                                                                                                          |
| sbt                         | 2,553          | 429     | PARTIAL | `sbt.linkProjects`/`unlinkProjects`, settings, context menu, sync output history. nsh does have Reload                                                                                                                                                   |
| database                    | 6,540 (35,239) | 982     | PARTIAL | Row editing (`db.editCell` → `database/cellActions.ts:113`; `db_apply_edits`), source create/edit + credentials, SQL completion, export, explain, history, result tabs, dumps. nsh grid is read-only by design                                           |
| databaseOutput              | 35,239         | 314     | PARTIAL | Result tabs/grids, follow active console, parameters, manual commit/rollback, copy/save of the log                                                                                                                                                       |
| services                    | 10,128         | 632     | PARTIAL | Remove (`services/index.ts:227`), logs (`:246`), inspect (`:312`), exec shell (`:339`), pull (`:360`), prune, compose editor, dashboards/layers/processes, context menus                                                                                 |
| pullRequests                | 6,263          | 239     | SHELL   | Checkout (`github/index.ts:136`, `gh_pr_checkout`), diff/review (`github/diff/ReviewDiff.tsx`), details/timeline, create PR, comments. nsh row's only action is `openUrl` (`pullRequests.tsx:138-142`)                                                   |
| githubIssues                | 1,292          | 388     | SHELL   | New Issue (`github/index.ts:65`), context menu (copy URL, create branch), details, comments, search history. nsh: list + filters + open in browser                                                                                                       |
| githubActions               | 399            | 540     | PARTIAL | Rerun failed jobs (`github/index.ts:187`), rerun single job (`:204`), open in browser (`:212`), 15 s polling                                                                                                                                             |
| coverage                    | 1,322          | 259     | PARTIAL | Editor gutter (`coverage/index.ts:30`), project-tree badges, manage reports overlay, per-class tree. nsh: import/collect + file list                                                                                                                     |
| debug                       | 5,411 (22,366) | 862     | PARTIAL | Watches (`debugger/ui/DebugToolWindow.tsx:39`), breakpoint conditions/logpoints in the gutter, memory/disassembly/threads dumps, session tabs, evaluate input, ANSI console. nsh has step/stop/variables/evaluate-through-action                         |
| flutter-property-editor     | 272            | 277     | FULL    | — (editable arguments via `lsp_editable_arguments`/`lsp_edit_argument`; missing only auto-apply of server edits)                                                                                                                                         |
| flutter-widget-preview      | 255            | 119     | PARTIAL | Per-window tab strip, look parameters beyond `theme` (`debugger/ui/FlutterDevTools.tsx:210`)                                                                                                                                                             |
| profiler                    | 609 (1,402)    | 400     | PARTIAL | Flame graph (`profiler/ProfilerView.tsx:114` `FlameRect`, keyboard zoom `:98`), call tree, snapshot tabs (`:95`), open saved profile                                                                                                                     |
| endpoints                   | 893            | 337     | PARTIAL | The endpoint list itself: framework/module/type filters (`EndpointsView.tsx:35,151`), generated request (`:31`), run from row (`:32`), jump to source. nsh is a free-text HTTP console: it cannot list a single endpoint (`endpoints.tsx:8-22`)          |
| remoteHost                  | 3,417          | 270     | SHELL   | Upload (`deployment/actions.tsx:665`), download (`:708`), sync with deployed (`:736`), delete on server (`:765`), mkdir/rename (commands exist, no prompt). nsh browses and opens files (`remoteHost.tsx:97-136`)                                        |
| remote.ports                | 3,435          | 242     | FULL    | Core forward/list/stop/open present (`ports.tsx:73-141`); missing saved ports per host and devcontainer `forwardPorts`                                                                                                                                   |
| notifications               | 453            | 118     | PARTIAL | Groups and "Don't Show Again" (`Notifications.tsx:44-50`), mark all read (`:10`)                                                                                                                                                                         |
| documentation               | 676            | 238     | PARTIAL | Pin, history back/forward, doc links, find bar (`DocView.tsx:33`), font zoom (`:37`)                                                                                                                                                                     |
| logcat                      | 1,175          | 333     | PARTIAL | Query language and `package:mine`, iOS simulator picker, saved filters. nsh: substring filter                                                                                                                                                            |
| jupyterVariables            | 86             | 244     | FULL    | Variables of the kernel are shown; missing saved Jupyter servers (`notebook/index.ts:91`) and active-tab binding                                                                                                                                         |
| plots                       | 238            | 127     | PARTIAL | Zoom viewer / fit / 1:1, Save as PNG (`PlotsView.tsx:107`), Copy (`:110`)                                                                                                                                                                                |
| pythonConsole               | 597            | 399     | PARTIAL | Execute selection, Show Variables, ANSI colour, input() answers, Django console                                                                                                                                                                          |
| pythonPackages              | 936            | 359     | FULL    | Install/upgrade/uninstall + PyPI lookup present; missing outdated check and search                                                                                                                                                                       |
| nuget                       | 5,184          | 352     | SHELL   | Install/update/remove (`dotnet/index.ts:256` `dotnet.managePackages`), search (`:273`), update check (`:305`), audit (`:245`). nsh parses `.csproj`/`assets.json` and lists (`nuget.tsx:164-200`)                                                        |
| unityProject                | 993            | 360     | PARTIAL | Play/pause/step (`unity/index.ts:102,114,126`), recompile (`:148`), add package, screenshots. nsh is a read-only model viewer + Refresh                                                                                                                  |
| inspection                  | 884            | 222     | PARTIAL | Apply quick fixes from results, scope picker, export, grouping. nsh: run/stop/stream/open file                                                                                                                                                           |
| duplicates                  | 356            | 245     | PARTIAL | Side-by-side group preview (`DuplicatesView.tsx:43,163`), scope picker, compare/exclude context actions                                                                                                                                                  |
| graphql                     | 2,321          | 0       | MISSING | Whole window: schema discovery, query editor, environment dialog (`graphql/GraphQLView.tsx`, `EnvironmentDialog.tsx`)                                                                                                                                    |
| flutter-deep-links          | 445            | 0       | MISSING | Dynamically registered DevTools window (`debugger/flutter/devTools.ts:26-33`)                                                                                                                                                                            |
| flutter-devtools            | 445            | 0       | MISSING | Same (`devTools.ts:35-42`)                                                                                                                                                                                                                               |
| flutter-devtools-extensions | 445            | 0       | MISSING | Same (`devTools.ts:43-50`)                                                                                                                                                                                                                               |
| flutter-inspector           | 445            | 0       | MISSING | Same (`devTools.ts:51-58`)                                                                                                                                                                                                                               |

For the four Flutter entries, ref LOC is the shared `flutter/devTools.ts` + `ui/FlutterDevTools.tsx` slice (190 + 255).

PANELS: 49 windows, 4 full, 33 partial, 7 shell, 5 missing

## Corrections to the premise

- "All reference tool windows exist by name" is false. `graphql` and the four dynamically registered Flutter
  DevTools windows (`flutter-deep-links`, `flutter-devtools`, `flutter-devtools-extensions`, `flutter-inspector`)
  have no nsh panel. `grep -rn "flutter-inspector\|graphql" nsh/src` returns nothing.
- nsh has 45 panels because it adds `notebook` (`nsh/src/panels/notebook.tsx`, 489 LOC), which is **not** a
  reference tool window: the reference opens notebooks as an editor kind (`notebook/index.ts:124-132`). Counting
  the 5 missing and this 1 extra gives 49 - 5 + 1 = 45, which is why the file counts looked complete.
- The reference registers **49** windows, not ~26. The brief's count was taken before the GitHub (3), Flutter (6),
  build-tool (3) and notebook/plots/ports families were counted.

## Cross-cutting gap: no context menus anywhere

The reference's windows are driven by context menus as much as by buttons: `showContextMenu`/`<MenuItem` occurs
145 times in `project-tree`, 268 in `vcs`, 138 in `run`, 83 in `agents`, 83 in `debugger`, 72 in `database`,
60 in `github`, 28 in `build-tools`, 12 in `services`. In all of nsh (`nsh/src`) the same grep finds **2 hits**,
both in `workbench/MenuBar.tsx` (the native app menu). `nsh/src/ui/` contains only `metrics.ts` and `pickOne.tsx`.
Every per-row operation that the reference reaches through a right-click (stage this hunk, checkout this commit,
copy path, show diff, exec into this container, apply this quick fix) therefore has no entry point in the port.
That single missing primitive is the mechanical cause of most PARTIAL/SHELL rows below.

## Worst depth gaps, ranked

Depth-zero first, for completeness: `graphql` and the four Flutter DevTools windows are absent (2,321 + 445×4
ref LOC, 0 nsh LOC). They are not ranked below because nothing was built to compare.

1. **agents** — 2,188 LOC of view code (58,394 for the whole feature, 171 action ids) against 489. The core loop
   runs, but `agent_respond` and `agent_answer_question` are not wired: a turn that asks permission or a question
   cannot be answered from nsh, so the agent stalls with no UI to unblock it. No model picker, so every task runs
   on the configured default.
2. **nuget** — 5,184 ref LOC, 35 ref actions; nsh 352 and cannot install, update, remove or search a package. The
   window reads `.csproj` and `obj/project.assets.json` and renders a tree: it is a package _inspector_ wearing a
   package manager's name.
3. **pullRequests** — 6,263 ref LOC of list, details, timeline, review diff and checkout; nsh 239 and the only
   operation on a row is `openUrl` (`pullRequests.tsx:140`). `gh_pr_checkout` exists on the wire per the panel's
   own header; it is not called.
4. **git** — 7,930 ref LOC (log 6,452 alone) against 253. Commit rows are `<Text>` with no press handler
   (`git.tsx:177-190`): no details, no diff, no checkout, no cherry-pick, no reset, no revert, no branch menu.
   This is the reference's main VCS surface reduced to a two-column list plus a commit box.
5. **unitTests** — 1,309 ref LOC of discovery and per-test status trees; nsh 255 lists run configurations and
   streams a console. A user cannot see a single test name or result, only "the config ran".
6. **remoteHost** — 3,417 ref LOC of deployment; nsh 270 browses and opens. Upload, download, sync, delete,
   mkdir and rename all exist as commands (`deployment/actions.tsx:665-765`, `remote_mkdir`/`remote_rename`)
   and none is reachable. A deployment window that cannot deploy.

Runners-up worth naming: `compare` (the diff, the window's whole point, is absent), `githubIssues` (no New Issue),
`endpoints` (a different feature under the same title), `projects` (93 ref action ids, 0 in nsh).

## What the numbers do not say

Several panels are deliberate, honest reductions with the gap documented in their header
(`bookmarks`, `compare`, `database`, `databaseOutput`, `nuget`, `remoteHost`, `unitTests`, `endpoints`, `agents`).
The port does not fake operations it lacks, which is better than the alternative and is worth keeping. The audit's
finding is not dishonesty, it is that the doc comment is now the feature: 7 of 49 windows are shells and 33 more
are missing a class of operation the reference treats as basic.

## Re-audit after wave 7

Re-rated on the tip of `feat/nsh-shell` against the same class definitions, from the panel source and
not from header comments. Every one of the 50 declared ids is rated (the four Flutter DevTools ids come
from `flutterDevTools.tsx`), so nothing is MISSING.

**Totals: 50 windows, 3 FULL, 44 PARTIAL, 3 SHELL, 0 MISSING.**

What moved since the table above:

- SHELL to PARTIAL: `git`, `compare`, `unitTests`, `pullRequests`, `remoteHost`.
- MISSING to present: `graphql` (rated SHELL) and the four Flutter DevTools windows (PARTIAL).
- FULL to PARTIAL: `pythonPackages`, because `sdk_python_pip` is sent with `upgrade: false`
  hardcoded and its rows offer install and uninstall only.
- Unchanged FULL: `remote.ports`, `jupyterVariables`, `flutter-property-editor`.
- Still SHELL: `githubIssues` (list, filters and open-in-browser, no New Issue) and `nuget`
  (file-based package listing plus an outdated check, no install or remove).
- Context menus: 8 panel files now call `showContextMenu` (bookmarks, find, git, problems, project,
  structure, unitTests, usages), against 2 hits in all of `nsh/src` at the time of this audit.

The per-panel evidence lines and the SHELL comparison are in the re-audit report kept outside the
repository, in the session scratch directory.
