# GPUI port status — wave-6b close (2026-12-05 15:05 UTC)

Temporary branch annotation: port status, in-flight work, next steps.
Delete after folding into execution-plan-6b.md or the wave log.
Author: rhino (coordinator session).

## Where the port stands

Branch gpui-port, HEAD `6989baff`, tree clean (PORT-STATUS-TEMP.md
excepted until this fold). All wave-6b lanes landed:

- `199f4dd8` B0: PluginHost GPUI wiring (main.rs worker thread, ipc.rs
  PluginHostGlobal + PLUGIN_EVENTS channel with drop-until-installed).
- `e26c5b95` B2 + B9: agents + github tool windows wired into the shell.
- `73f44db1` status checkpoint (superseded by this fold).
- `b21f3902` B3 + B7 + B10 (one commit — registration hunks interleave
  all three lanes): agents session/stream/changes (54 agents tests),
  database sources + schema tree (SQLite fixture committed at
  fixtures/rust-app/.openidea/data-sources.toml + inventory.db), github
  timeline + review (canned posture), B7 registration (LeftWindow::Database
  - db.showToolWindow row + database_open_window/expect_db_tree/
    expand_db_tree verbs + corpus script 35), 14 en.json keys appended.
- `28ad9b65` + `14b661d5` clippy rounds on the B3/B7/B10 lane files.
- `ab2b8b8b` catalog rebuild: 43 en + 28 zh keys appended (B5/B8 lane
  keys), identity fixes (`Aa` raw glyph, rename detail raw), dead keys
  dropped (`Git`, `{old} -> {new}` — no t() caller anywhere in TS;
  upstream e45d4487c still carries them). Staged via hash-object +
  update-index from scratch-built blobs after the escape spiral (python
  json.dump ensure_ascii=True default had churned every unicode line).
- `c030cfeb` B5: agents settings pages (mcp/skills/memory/registry,
  4,419 lines, palmtree).
- `ac4192ebc` B8: database query console + result tabs
  (console.rs/results.rs, 2,035 lines, herb; fixture-sqlite gate test).
- `d5631f903` B4: new-task home + composer with commandArg parity
  (Completion::CommandArg, command_choices/match/find, arg suggestions
  - hint, 20 composer tests, evergreen).
- `0eda66bef` B6: automations (1,241 lines, evergreen).
- `6989baffb` clippy round on B4-B8 lane files (18 lints: is_multiple_of,
  collapsible if, trim-split, redundant closures, field-reassign, Tx
  type alias for results.rs, useless vec, too_many_arguments allow per
  find/mod.rs precedent).

Gates at the final tail: fmt clean, clippy -D warnings clean, shell lib
tests 762/762. Corpus 32/32 GATE PASS at ab2b8b8b (the gate-worktree fix:
run-commit-b.sh WORKTREE defaults to the shared tree which carries
in-flight lane files — must point at /tmp/gate-4a6eb584). Corpus at
6989baffb in flight at writing.

## Merge to alecuba16 (user-ordered switch)

Tigress's integration line alecuba16 = b21f3902 + agents-orchestration
chain + upstream 13b80245 (pushed at `e45d4487c`), plus one fix batch
committing (catalog stales sweep 89 en + 108 zh deletions, worktree.rs
brace fix, gen-gpui-keymaps typing, i18n exemptions, jump.ts dead-click,
test harness, gitignore anchor). Merge mechanics agreed:

- One merge commit: gpui-port b21f3902..6989baffb tail into alecuba16
  final SHA; no rebase, no cherry-pick.
- My tail conflicts are catalog keys + contributions.ts only (Rust side
  clean per tigress's pin diff: main.rs, actions, uitest, agents/mod.rs,
  database/mod.rs, editors/ untouched upstream since b21f3902e).
- Catalog resolution via scratch 3-way merge script
  ($JCODE_SCRATCH_DIR/catalog-fix/union-merge-catalogs.py): value
  3-way (ours==base → theirs), honour theirs deletions unless ours
  changed, dead keys dropped, UTF-8 output. Validated at e45d4487c:
  en 6,327 / zh 13,048, 0 conflicts, 2 zh upgrades (newer upstream
  translations of 比较窗口 keys).
- I switch my worktree to alecuba16 in place after tigress detaches her
  worktree (post-push); merge locally, own frozen-file conflicts, rerun
  corpus + locale suite at the merge commit, then tigress pushes.

## Open chunks (post-merge, next wave)

- Editor-kind tab generalization (rhino, frozen files): TabsList beyond
  PathBuf, agents.openTaskInEditor + findInConversation +
  github.pullRequest.* rows, expect_conversation_rows/
  expect_timeline_rows verbs, corpus scripts 32/36, B10 review
  diff-hook wiring in diff/.
- B8's deferred table data editor (db_table_page, db_apply_edits),
  Query Plan tab, CSV viewer mode.
- Evergreen's registration asks (editor-kind ids, event listeners)
  ride the tab-generalization chunk.
- B5/B8 settings/console surfaces registered via settings page editors
  (frozen settings surface) — same chunk.

## Standing rules reminders

- Corpus: WORKTREE=/tmp/gate-4a6eb584 bash
  ~/.jcode/scratch/wave3-gap/uitest-corpus/run-commit-b.sh <FULL_SHA>.
- Rehearse aborting scripts standalone before calling regression
  (19/21/24 class); 21 is load-flaky by record.
- en.json is semantically grouped, append at tail; all tx() keys TS-exact
  and present in BOTH en.json and zh.json.
- One wave, commit + corpus gate per chunk.
- Catalog edits: build blobs in scratch, stage via hash-object +
  update-index --cacheinfo (never plain git add during ghost periods).
