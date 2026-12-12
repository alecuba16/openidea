# Wave 11: vcs-github, editor-lsp, run-debug, services, settings-chrome, viewers, languages

Census: `~/.jcode/scratch/gpui-evidence/ui-parity-round/census-w11-hatchling.md` (122 gap rows:
BUILDABLE 77, NEEDS-BACKEND 5, VERBATIM-TS-REGRESSION 36, APPROXIMATION 4 accepted).
Base commit for all lanes: `ce5b64a16`. Eight lanes, disjoint scopes; only A and D touch
main.rs drain arms. NEEDS-BACKEND rows (agents.moveToNewWindow, spelling quick-fixes,
coverage, profiler, notebook) are excluded from lanes; listed for backend tickets later.

| Lane  | Scope (from census section)                                                                                                                                                                                         | Files touched                                     |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| W11-A | GitHub dialogs host + issue/PR/actions actions, vcs.gutter annotate/blame menu group (census VCS + GitHub rows)                                                                                                     | vcs/github dirs, main.rs drain arms               |
| W11-B | editor-lsp dialogs/usagesStatus, refactor catalog, code.* wiring, python/cpp intentions, lsp gutters, search popup hosts, bookmarks, templates/scratch, project-tree overlays                                       | editor/, editor-lsp/, templates/                  |
| W11-C | agents actions/status/automations/import, mcp confirm/background, macros recorder UI                                                                                                                                | agents/, mcp/, macros/                            |
| W11-D | run overlays/widgets/gutters, debugger menu groups, build menu groups, build-tools sbt/pom, dotnet suite, deployment                                                                                                | run/, debugger/, build_tools/, main.rs            |
| W11-E | docker action suite, remote-dev extras, ssh, tools.install, logcat, plots, database console extras, http actions, graphql actions                                                                                   | run/services.rs, docker, ports, db, http, graphql |
| W11-F | settings hosts (projectStructure, presentationAssistant, assignShortcut, openModuleSettings), toolbar/tasks/color banners, status widgets, app termination/invalidateCaches/lightEdit, layout actions, perf overlay | settings/, chrome files                           |
| W11-G | viewers.* (hex/media/rst/svg/associatedApps), web preview suite                                                                                                                                                     | viewers/, web/                                    |
| W11-H | cucumber, django, jinja, jni, pytest, thymeleaf, colorPreview, todo highlight, dependency-versions, codeInsight.eslint, libraries                                                                                   | languages/, per-feature modules                   |

VERBATIM-TS-REGRESSION rows are folded into the lane that owns the file (fix the port to
match TS verbatim; test expectations encode TS behavior, not the port's current drift).

## Landing status

| Lane  | Commit    | Merge                    | State               |
| ----- | --------- | ------------------------ | ------------------- |
| W11-A | c319ab0f8 | c319ab0f8 (fast-forward) | landed              |
| W11-B | e195eb438 | 3b2abb9b1                | landed              |
| W11-C | 3eeaa5e9d | 1bb4f4870                | landed              |
| W11-D | 347e630b4 | 0a8cb6dac                | landed              |
| W11-E | 73830467c | 270ab91c5                | landed              |
| W11-H | e61f1040f | 3393ed893                | landed              |
| W11-F | f3c2150f3 | 8bb6580af                | landed              |
| W11-G | -         | -                        | running (sunflower) |

Battery after A+C+E+B+D+H+F merges (tip 8bb6580af): 2076 tests green (178 ide-gpui +
1895 shell lib + 2 + 1). Locale ledger EN 8529 / ZH 13522, no new zh gaps.
F-merge union fixes: with_agents_attention fn body restored after marker-split;
menu-rows test count 9 -> 10 (F's perf.memory titled widget over C's base).
