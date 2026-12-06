# GPUI port control board

Branch `agent/continue-porting-migrating-the-o`. Live index of port progress.
Plan and history live in `docs/gpui-migration.md`; per-slice definitions and
survey data in `$JCODE_SCRATCH_DIR/gpui-evidence/heavy-features-survey/`
(the scratch copy is the master until slices finish, then this file cites them).
This file changes every session: keep each row's status current, add rows as
slices are defined, never delete history — supersede instead.

## Update rules

- A slice moves to Done only after the standalone gate battery passes on its
  commit (check --all-targets, test --lib, clippy -D warnings, fmt --check,
  nextest), the coordinator verified, no worker self-report trusted.
- An Action item is one worker lane; disjoint files, exact paths pinned in the
  brief; worker never commits, never touches locales, no migration-narration
  comments in code. Whole-file `git add` is forbidden on shared files — stage
  by hunks (`git apply` of a filtered patch, list ALL hunk starts).
- A Blocked row moves only when the maintainer ruling lands in
  `docs/gpui-migration.md` risks.
- Fresh gates re-run over the whole live branch tip, not the slice commit.

## Wave status

| Wave                                | Status      | Evidence                                                                                                                                                                    |
| ----------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0-1 platform + spike                | Done        | merge 60bd6a5, unit tests 71 green                                                                                                                                          |
| 2 theme/host consolidation          | Done        | commits c512c7280, 2248c4d24, 7ca459b8b, f46a9588d, fb4fec815, 8346e055b                                                                                                    |
| 3 actions/keymap retrofit           | Done        | commits 7ca459b8b (dispatch through registry), c94ab814f (when-clause keys), f5085261e, a8035f350, 52a6890e8, 7fe0e5856                                                     |
| 4 i18n + chrome                     | Done        | commits 6db66990f, 0186405c9, 8c53aa153, 82b77c9bd, 18f1f8944; doc :216-233                                                                                                 |
| 5 editor hardening + small features | Done        | commits 5b6872cb3, a19b7cdf8, 5b71cb6d2, 5dd40a645, c38388379, f709d994e, 21069b371, 121814919, 69f818fc3, f03700067, 1ad8cf22d, 45b279bfd, 149f7ab0a, c479a9ee5, 1cd70f8a3 |
| 6 heavy features                    | In progress | below                                                                                                                                                                       |
| 7 cutover                           | Not started | needs maintainer sign-off (webBridge decision, remote-dev verification)                                                                                                     |

## Wave-6 slices

| Slice                                                                             | Status      | Landed as                                                                                                                                                                         |
| --------------------------------------------------------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| debugger S1-S4 (actions/keymap, gutter+conditions, watches, frames/run-to-cursor) | Done        | 504fb6174, 340f11f69, 9d94a6e62, 4cdbb1b73                                                                                                                                        |
| debugger S5-S6 (attach popup, exception/function/data breakpoints)                | Done        | b15c95811 (attach popup + config chooser), 9d94a6e62 (exception filters + watchpoints)                                                                                            |
| debugger C6-C7 (View Breakpoints dialog)                                          | Done        | 0a2985f86                                                                                                                                                                         |
| agents S1-S2 (lifecycle actions + composer send/prompt)                           | Done        | b893b99d7                                                                                                                                                                         |
| agents S3 (interruption control)                                                  | Done        | 728a7f05b                                                                                                                                                                         |
| agents S4 (changes review depth: rollback + branch checkout)                      | Done        | 728a7f05b                                                                                                                                                                         |
| agents S5 (MCP registry+skills+plugins marketplace+custom agents)                 | Done        | 8417b4fdc                                                                                                                                                                         |
| agents S6 (automations editor+schedules)                                          | Done        | ef79fd61a                                                                                                                                                                         |
| agents S7 (assets, external/import, HomeEditor, unread)                           | Done        | 10affe420 (external_sessions/import/base_text in assets.rs; unread badge main.rs:1027; home.rs HomeEditor port)                                                                   |
| agents S8 (aux task windows + login/CLI PTY)                                      | Blocked     | risk 16 (aux-window ruling), survey agents.md S8                                                                                                                                  |
| database S1-S4 (catalog/DDL, results tabs+explain, transactions, data editing)    | Done        | d901e392d, 9c395e297, 856a07b49                                                                                                                                                   |
| database S5 (source dialogs: JDBC profiles, ducklake, tunnel approve)             | Partial     | drivers landed (65e0a0a3f); external-tunnel/desktop-only portion blocked on risk 15                                                                                               |
| database S6 (export/dump tooling)                                                 | Blocked     | risk 15 (10 desktop-only ops in src-tauri db.rs)                                                                                                                                  |
| database S7 (editor execution marks + console run state)                          | Done        | b431fd213                                                                                                                                                                         |
| database S8 (sql lexer/reformat/unsafe + ER diagram)                              | Done        | a1229295e                                                                                                                                                                         |
| database S9 (console pane wiring + explain flow)                                  | Done        | b23412435 + d3d362e8f (plan title i18n fix)                                                                                                                                       |
| database settings page                                                            | Done        | c783f709b                                                                                                                                                                         |
| github S1-S5 (gate, list depth, timeline, PR create, changes tree)                | Done        | 243111eef, 7d3d627fd, 146039b9e, f53dcde51                                                                                                                                        |
| github S6 (review-mode editor wiring)                                             | Action      | `github/review.rs` model + hook API done (28ad9b650); `ReviewHook` has zero consumers outside github module — wire it into the diff view (rhino's lane checkpoint never happened) |
| github S7 (issues tool window + share/gist)                                       | Not started | scope candidate, survey github.md S7                                                                                                                                              |
| welcome 5-6                                                                       | Done        | 1cd70f8a3                                                                                                                                                                         |
| debugger S7/S8 (JVM heap/memory, language-specific)                               | Blocked     | survey scope question, doc :316-321                                                                                                                                               |

## Wave-6 parity checklists (survey `parity-checklists.md`)

| Surface          | Gaps listed by the survey                                                                                                                                                                             | Status      |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| run              | config editor (EditConfigsDialog/ConfigForm/ConfigChooser), runList/applySettings/attach/test reports, producers, services pane rows, Tomcat/JVM panels, test tree, console links/filters, remote run | Not started |
| vcs              | branch ops (create/checkout/rebase/stash/shelf/push/pull), log+graph, blame, shelf/patches, SVN browser, BranchWidget, commit amend/recent messages/author override, DiffEditor depth                 | Not started |
| settings         | keymap editor page, appearance/theme pages, per-language pages, fileTypes, list row kind (risk 13)                                                                                                    | Not started |
| terminal         | link detection (OSC 8 + URL click), font zoom, find-in-terminal, scrollback setting, splits verify, shell-integration marks                                                                           | Not started |
| problems/history | not surveyed (small surfaces)                                                                                                                                                                         | Unverified  |

## Todo (next actions)

1. Wire `ReviewHook` into the diff view — github S6 finish. Files: `vcs/diff` render path + `main.rs` event drain. Proof: nextest + uitest; the ReviewHookEvent::Moved flow emits `file`/`line` and diff view must consume it.
2. Settings keymap page — from parity checklists. TS `settingsPages.ts` + pages/keymap. Files: `settings/model.rs` (page registry), new `settings/keymap_page.rs`. Blocks the debugger config picker breadth too.
3. VCS branch ops — BranchWidget + branch create/checkout/stash/push/pull via `vcs/` ops. TS branchOps.ts 1941 LOC as reference.
4. Terminal link detection — OSC 8 + URL click in `terminal/grid.rs`. Smallest terminal gap.
5. Run config editor — EditConfigsDialog port. Blocks debugger launch picker and the producers' full parity.
6. Github S7 (issues/gist) — after maintainer scope ruling; lowest value per survey.
7. Agents S8 + database S5/S6 + debugger S7/S8 — parked on risks 15/16 and the scope question; revisit after maintainer rulings.

## Gate battery

Run over the live branch tip after every lane lands:

```
export PATH="$HOME/Library/Application Support/mbx/bin:$PATH"
cargo check --workspace --all-targets
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Shell lib-only round: `cargo nextest run -p ide-gpui-shell --lib` (1158 tests).

## Notes

- Scratch surveys: `$JCODE_SCRATCH_DIR/gpui-evidence/heavy-features-survey/` (agents.md, database.md, github.md, debugger survey, parity-checklists.md, README.md with slice orders and traps).
- Registration trap: a `pub mod` lands with its owner lane's commit (sql/diagram in fox's, breakpoints_dialog in the debugger lane).
- Shared-file discipline: `actions/mod.rs`, `main.rs`, `settings/model.rs`, `uitest/mod.rs` are contested; additive rows only, hunk-level staging.
- Workers inherit cwd; workers never commit. Released lanes (worker gone) hand ownership back to the coordinator, who gates and commits.
- Everything user-visible goes through `tx()`; key-echo closures are parity bugs (the plan-title fix d3d362e8f was one).
- VCS is the largest unsurveyed surface but the parity-checklist gaps are one-to-one; scheduling it as a fresh survey brief is fine if the todo list runs dry.
