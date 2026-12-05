# GPUI port status — wave-6b checkpoint (2026-12-05 13:54 UTC)

Temporary branch annotation: port status, in-flight work, next steps.
Delete after folding into execution-plan-6b.md or the wave log.
Author: rhino (coordinator session).

## Where the port stands

Branch gpui-port, HEAD `e26c5b95`, tree clean. Corpus gate 31/31 PASS at HEAD.
Shell test suite 593/593, ide-host 1428/1428, clippy --all-targets -D warnings
clean, fmt clean. Wave-6b opening landed in three commits:

- `199f4dd8` B0: PluginHost GPUI wiring (main.rs worker thread, ipc.rs
  PluginHostGlobal + PLUGIN_EVENTS channel with drop-until-installed
  semantics, set_plugin_host_on_main; shell owns the Arc because Host stores
  Weak).
- `c61a3081` B1: database grid model over ide_db::QueryResult (grid.rs +
  model.rs, 20 unit tests; per ruling 6 no standalone surface yet —
  grid_rows/grid_cell verbs + corpus scripts land with B7/B8).
- `e26c5b95` B2 + B9 + B0-fix: Agents tool window (TaskStore, AgentsPane,
  right stripe slot, badge, agents.showToolWindow action, script 30) and
  GitHub PR tool window (GateState honest-absence gate, PR list + checkout,
  LeftWindow::Github + github.pullRequests action, refresh on show,
  scripts 30/31). B0's data_dir E0382 fix folded in (capture derived paths
  before HostConfig takes ownership).

Gates history this session: corpus run1 30 PASS + 31 abort (refresh never
ran on show) → fixed via useOnShown shape; run2 31 panicked in
ide-host ops/mod.rs:160 ("no reactor running") → fixed by hopping gh ops
through host.runtime.spawn (GPUI executor has no tokio reactor); run3
31+30 PASS with 21/24 load-flakes; run4 GATE PASS 31/31. Scripts 19/21/24
rehearsed standalone: 19 and 24 pass clean (concurrent-load flakes), 21 is
the documented fresh-stage rust-analyzer flake (abort/pass/abort across runs
on untouched semantic code — c7-closure-and-6b-handoff.md:16).

Key lesson banked: ALL host ops must run inside host.runtime
(tokio); awaiting them on GPUI's cx.spawn executor panics. Every dispatched
brief now carries this constraint.

## In flight (three workers, all resuming after a server reload)

- mouse (B3 — agents session + stream + changes, lane:3): NEW files
  agents/session.rs (task-as-editor-tab model, TaskStatusMark, lifecycle
  ops), agents/stream.rs (conversationRows.ts port, question form for
  needsInput), agents/changes.rs (changes tab over agent_changes/
  agent_grouped_changes, accept/rollback, diff open via event). Canned
  fixture sessions per ruling 3 (agent_import_session); agent_send_prompt
  live verb deferred. Reading Stream.tsx/conversationRows.ts/TaskStatusMark.
- otter (B7 — database sources + schema tree, lane:3): NEW files
  database/sources.rs (db_sources/db_save_sources/db_test/db_connect/
  disconnect + transaction state machine, SQLite/Postgres/MySQL subset),
  database/tree.rs (schema tree over shell tree/ primitive: db_databases/
  schemas/tables/schema_objects/table_details/ddl). 2/8 todos, studying
  tree/mod.rs idioms. SQLite fixture path for the gate (no external DB).
- panda (B10 — github timeline + review mode, lane:3): NEW files
  github/timeline.rs (timeline/model.ts port + editor-kind render,
  comments via gh_pr_comment/gh_pr_review), github/review.rs (review-mode
  state machine, next/prev change navigation, gh_pr_prepare_diff,
  gh_pr_review_comments; diff/ integration confined to a hook rhino wires —
  no diff/ edits). Canned/offline posture per ruling 4. Reading
  timeline/model.ts + reviewMode/.

Workers own only their NEW lane files + lane mod.rs. rhino owns all frozen
files (main.rs, actions/mod.rs, uitest/mod.rs, lib.rs, catalogs, scripts,
presets.json, diff/, editors/).

## Registration prep banked (rhino, ready to apply at integration)

- B3 rows: agents.openTaskInEditor "Open Agent Task in Editor" (hidden,
  taskActions.ts:324), agents.findInConversation "Find in Conversation"
  (when agentSessionFocus, index.ts:320; Meta+F preset bound in all 8
  profiles, contextual double-bind with find.inFile).
- B7 rows: db.showToolWindow "Database" (preset-bound in all 8),
  db.newDataSource "New Data Source…", db.pluginConnect.
- B10 rows: github.pullRequest.showTimeline "View Timeline",
  github.pullRequest.submitReview "Submit Review…",
  github.pullRequest.reviewMode, github.pullRequest.showInToolWindow
  (reviewMode/index.ts:65-81). No default keybindings in TS for github PR
  ids — action rows only.
- Catalog: ~62 B3 session keys + database + review sets verified in zh.json
  (full TS catalog); new-to-en keys append at tail at integration (Find in
  conversation, Next Occurrence, Connected, Go to DDL, Review Mode,
  Next/Previous Comment, Configure review mode + worker-reported usage).
- Corpus scripts: 32-agent_session (B3), 35-database_sources_tree (B7),
  next free for B10; GREEN rows land in run-commit-b.sh per chunk.

## Next steps (ordered)

1. Collect B3/B7/B10 reports as each worker finishes; verify each against
   the working tree (report beats claims: cargo check --lib + lane tests).
2. Integration per chunk (rhino): compile fixes, catalog keys
   (en.json append-at-tail, semantically grouped — never json.dump),
   action rows, uitest verbs (expect_conversation_rows, grid/tree reuse,
   expect_timeline_rows), main.rs wiring, corpus script + GREEN row.
3. Gates per chunk: cargo test -p ide-gpui-shell, fmt, clippy -D warnings,
   commit, corpus run-commit-b.sh at the new SHA (mbx-free CLEAN_PATH
   launch; SKIP_SIMPLE_GIT_HOOKS=1 for commits).
4. Then dispatch B4 (New Task page + composer — disjoint files from B3:
   session/changes vs composer/home, second agents worker) and B6
   (automations, same lane as B2) once agents/mod.rs contention clears.
5. B5 (settings pages consuming B0's PluginHost) next on a free worker;
   B8 (query console + results views consuming B1 grid) after B7.
6. B10 integration needs the diff/ review hook wiring — rhino does it in
   main.rs/diff/ at integration, keep diff/ changes minimal.

## Standing rules reminders

- Corpus: bash ~/.jcode/scratch/wave3-gap/uitest-corpus/run-commit-b.sh <FULL_SHA>.
- Rehearse aborting scripts standalone before calling regression
  (19/21/24 class); 21 is load-flaky by record.
- en.json is semantically grouped, append at tail; all tx() keys TS-exact
  and present in BOTH en.json and zh.json.
- One wave, commit + corpus gate per chunk (no 6b-1/6b-2 split).
- Server reloads stop idle headless workers — respawn only in-flight ones;
  horse/lion stopped post-restart are DONE lanes, not losses.
