# GPUI port status — wave-34 close + boot repair + wave-35 (2026-12-12 18:10 UTC)

Temporary branch annotation: port status, in-flight work, next steps.
Author: chick (coordinator session). Supersedes docs/gpui_port.md and
docs/gpui-migration.md (both removed this commit; their wave-1/3-era
content is fully outdated).

## Where the port stands

Branch gpui. Pushed tip on origin: `4978a5b6a` (wave-34 close, 35
commits: 25 payloads + 3 forward-merges + 6 merges + 1 bindings commit,
range 85436fc7f..4978a5b6a). Local-only commits after the push (await
Gate24-green push):

- `70613a758` W34R test fix: origin 9f283c529's body_includes test port
  (all 5 cases, mcp/http.rs tests module, ADAPTED-cited, Gate24-validated).
- `26c047477` turnRail CSS repair: wave-32 `00bbf727da` dropped the
  `.turnRail` selector wrapper inside `@container (max-width: 560px)`
  (Session.module.css), bare declaration broke lightningcss bundling;
  first dogfood build caught it, gates never did (no pnpm build step).
- Boot-crash repair commits (this session, below).

## Boot-crash incident (user-reported: openidea_rust aborts at launch)

First live boot since Dec 9-10 commits; two latent defects, both now fixed:

1. **IdeHost global race.** `Shell::new` (runs synchronously inside
   `open_window`, BEFORE the worker thread installs the host via
   `set_host_on_main`) read `ipc::host` unguarded at 3 sites added Dec
   9-10: macros::load (622df0183), ssh password-migration notice +
   register_saved_macro_actions (ca65a2f70), active_tasks snapshot
   (7160eebc9). Design (main.rs boot comment, D1) opens the window
   before the host lands and polls; these blocks lacked the poll.
   FIX: all four blocks moved into one `cx.spawn` with the established
   `try_host` 5ms poll loop (same pattern as the boot-open spawn).
   Every test harness calls `set_host` manually, so all suites pass;
   the race only loses in a real cold boot.

2. **Ambient tokio runtime panic.** `ops::blocking` (ide-host) uses
   ambient `tokio::task::spawn_blocking`; the GPUI executor polls
   command futures with no ambient reactor ("there is no reactor
   running", ops/mod.rs:165 via TodoToolWindow::refresh_changelists ->
   vcs_changelists_load). 452 ambient sites in ops; Tauri/server always
   run inside a runtime so only the shell hits it.
   FIX: process-wide fallback. `ops::AMBIENT` OnceLock registered in
   `Host::new` (host.runtime); `blocking`/`blocking_value` use
   `Handle::try_current()` first, falling back to the registered handle.
   Also `vcs_changelists_load` now uses `host.blocking` explicitly.

Proof: release rebuild + boot-smoke (timeout-guarded launch, expect
exit 124 survival, not 134 abort). Evidence in
~/.jcode/scratch/w44/bootfix-*.log.

**BOOT SMOKE GREEN at 1e8408159.** Release binary rebuilt (28m15s, exit
0), launched in an empty temp dir under `timeout 10`:
`EXIT=124`, empty log (no panic output). Log:
~/.jcode/scratch/w45/bootsmoke-1e8408159.log. The binary is
`target/release/openidea_rust` (316783056 bytes, 18:09).

3. **Four ambient-sleep sites** (`1e8408159`). Same defect class as (2):
   `tokio::time::sleep` inside `cx.spawn` loops (perf poll, pair-dialog
   countdown, plugin-host poll, libraries debounce) needed a reactor the
   GPUI executor does not have. All four now use
   `cx.background_executor().timer(..)`.

## Binary builds handed to the user

- `/Applications/openidea_dogfood.app` (Tauri, 407 MiB) from 26c047477-era tip.
- `worktrees/openidea/gpui/target/release/openidea_rust` (GPUI shell,
  317 MiB) rebuilt after the boot fixes; smoke result in the commit
  message evidence.

## Wave-35 in flight (parallel lanes, 2026-12-12 18:09 UTC)

Five independent lanes on separate worktrees, all based on 1e8408159,
disjoint file sets. Each reports its own commit; merges are serial and
coordinator-owned.

| Lane          | Worktree             | Branch            | Files owned                              |
| ------------- | -------------------- | ----------------- | ---------------------------------------- |
| ambient fix   | ../gpui-ambient      | gpui-ambient      | ide-gpui-shell call sites + jupyter      |
| private_temp  | ../gpui-privatetemp  | gpui-privatetemp  | ide-core module + 20 consumers           |
| xcode sigterm | ../gpui-xcodesigterm | gpui-xcodesigterm | ide-run/src/xcode.rs test only           |
| csv cell edit | ../gpui-csvcell      | gpui-csvcell      | database/csv_view.rs (+csv.rs if forced) |
| db tree rows  | ../gpui-dbtree       | gpui-dbtree       | database/tree.rs, objects.rs             |

ambient fix closes the last known crash class: 9 sites where an op
body needs an ambient reactor but the shell polls it on the GPUI
executor (vcs_remote, vcs_operation, vcs_update_branches,
debug_heap_capture, debug_heap_open, debug_fetch_source,
notebook_restart, notebook_interrupt, notebook_variables). Audit:
~/.jcode/scratch/w45/ambient-audit.md.

private_temp ports c4b2d24d7 (the 97-line `ide_core::private_temp`
module plus 23 production call sites); it also removes the d5b6ee78c
`std::env::temp_dir().join("openidea-claude")` workaround, which existed
only because the module was missing.

xcode sigterm ports f2c2b11d5's wider budget (20s deadline, 10s margin)
to the existing stub test, which had no recorded pass and was the
standing Gate24 flake risk.

csv cell edit ports 7002ae96f (editing in the CSV data view); db tree
rows ports 0e9cabce9 (alphabetical data sources) and 1f4a757aa (drop
exactly the confirmed databases).

## Wave-35 merged (2026-12-12 18:56 UTC)

Five lanes landed on top of 1e8408159, all verified before merge, all
`--no-ff`, all with clean `merge-tree` prechecks:

| Lane           | Commit                   | What it does                                                                                                                                                                                                                          |
| -------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| private_temp   | `ee6853762` (+3)         | ports c4b2d24d7: `ide_core::private_temp` byte-identical, 22 files converted, `d5b6ee78c` workaround removed. Proof: check/clippy/fmt green, 585/586 nextest (1 failure = the xcode test, fixed separately below, reproduced on base) |
| xcode sigterm  | `585efd651`              | ports f2c2b11d5's budget: 20s + 10s margin, byte-identical to the origin hunk. Proof: target test PASS 20.089s then 10.957s at load ~100; the old 8s assert would have failed                                                         |
| imports filter | `14c6cd501`, `dc1fe49dc` | ports ad311ce0b (Show Import Statements toggle, SVGs byte-identical, 57/57 ported tests) + knip CSS composes fix. Proof: typecheck/lint/format/knip/build all exit 0                                                                  |
| ambient fix    | `1037f4c8f`              | all 9 audited reactor sites hop to `host.runtime.spawn`; no ide-host semantics changed. Proof: check + clippy (shell and host) + fmt green, nextest `-p ide-gpui-shell` 2310/2310                                                     |
| csv cell edit  | `c51997639`              | ports 7002ae96f into `csv_view.rs` reusing the DB grid editor; `csv.rs` untouched. Proof: clippy exit 0 after one `cloned_ref_to_slice_refs` fix, fmt exit 0, nextest csv 27/27                                                       |

Still open: db tree rows (`f78306fff` alphabetical sources, `827f28ae0`
drop exactly the confirmed databases) — code complete, compile proof
running; it found and fixed one call-site break from its own signature
change during review.

## Gate24 (rewritten for this port)

Runbook: ~/.jcode/scratch/w45/gate24-runbook.md. Two steps are new and
not in CI: **pnpm build** (bundling; the wave-32 turnRail CSS defect
survived typecheck and vitest and only failed here) and the **GPUI
boot smoke** (124 = alive, 134 = abort on boot).

Gate results on the merged tip `a78b9400a`:

- typecheck 0, lint 0, format:check 0, knip 0 (was 1 before the imports
  lane fixed the CSS composes graph), locale 82/9/0, `pnpm build` 0.
- `pnpm test`: 1702 passed, 1 skipped, 2 failed. Both failures are load
  flakes (`copyString`, `quickReviewAndRail`), each passing in
  isolation. Evidence: gate24-test3.log, iso-2.log.
- `pnpm test` also caught two REAL defects, both fixed here:
  (1) the composer activity strip CSS family was never ported (the TSX
  half of 7b480f361 landed without the 100-line stylesheet block, so
  five `styles.*` reads had no rule); (2) `.overview > * + *` in
  Swarm.module.css restyled whole subtrees, now `.overview >
  :not(:first-child)`. Commit `a78b9400a`.
- **Boot smoke GREEN on a78b9400a**: release build exit 0, then
  `timeout 10 openidea_rust` in an empty dir -> `EXIT=124`, empty log.
  Evidence: ~/.jcode/scratch/w45/bootsmoke-a78b9400a.log.
- Rust battery at f063b64dd (code identical to a78b9400a):
  `cargo fmt --all --check` 0, `cargo clippy --workspace --all-targets
  -- -D warnings` 0, bindings `export_bindings` idempotent (two runs,
  tree clean both).
- `cargo nextest run --workspace` = 11093 run, 11085 passed, 8 failed,
  293 skipped. All 8 are timing-sensitive tests proven to pass in
  isolation (iso-xcode, iso-svn, iso-copilot, iso-sdk logs). The same
  carousel exists at the base commit 1e8408159: 11087 run, 11077
  passed, 10 failed, of which 7 are different tests and 4 shared. Which
  eight fail depends on machine load, not on the tree. Evidence:
  g-nextest2.log vs base-full.log.
- `CI=1` must NOT be used for this gate: it makes the svn suite demand
  `svnserve` and the dotnet suites demand `dotnet`, none installed
  here, producing 239 spurious failures (g-nextest.log).

## Wave-35 closed: gate green, pushed, cleaned (2026-12-12 23:53 UTC)

Origin/gpui tip = `a65d328a3`; 27 commits pushed (boot repair +
wave-35 + gate fixes + status). Gate24 green with the two new steps.
All seven lane worktrees and their branches removed; the reference
binaries stay in `target/release`.

Composition: 6 lanes (8 payload commits + 5 coordinator merges), 3
follow-up fixes (activity strip CSS, swarm selector, gate status),
2 wave-34 carry-overs (body-includes test, turnRail CSS).

## Why gates missed both boot defects (Gate24 additions, standing lessons)

- No gate step launches the app. All steps are static (fmt, clippy,
  nextest, typecheck, vitest, locale, bindings). The gate "uitest" hits
  are parser unit tests, not live boots.
- No `pnpm build` step either: the CSS bundling defect (turnRail) was
  invisible until the dogfood build.
- Gate24 runbook MUST add: (1) `pnpm build` step; (2) boot-smoke step —
  launch `target/release/openidea_rust` under a 10s timeout in an empty
  dir, REQUIRE exit 124 (timeout kill = alive) NOT 134 (abort).
- Test-harness pattern to watch in review: globals registered manually
  in every harness hide production registration-order defects.

## Wave-36 in flight (2026-12-12 23:55 UTC)

Four lanes on separate worktrees from a11ac5d07, disjoint files:

| Lane         | Worktree          | Branch             | Origins                         |
| ------------ | ----------------- | ------------------ | ------------------------------- |
| csv search   | ../gpui-csvsearch | gpui-w36-csvsearch | aad1588d5 + 1db5da346/f25ea998b |
| grid font    | ../gpui-gridfont  | gpui-w36-gridfont  | 5129c45c0                       |
| db import    | ../gpui-dbimport  | gpui-w36-dbimport  | 122ddb349                       |
| grid colours | ../gpui-griddiff  | gpui-w36-griddiff  | 7cbd61965 + f7975431c           |

The wave rule this time is scope honesty over coverage: a lane that cannot
port a feature whole must port the complete coherent part and report the
rest as blocked. The db import lane carries that instruction explicitly
because it maps a foreign IDE's format into the port's model.

## Wave-36 merged (2026-12-13 00:55 UTC)

Four lanes from a11ac5d07, all `--no-ff`, all clean prechecks:

| Lane         | Commit      | What landed                                                                                                                                                                                                                                                                                           |
| ------------ | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| grid colours | `f40b982f5` | ports 7cbd61965: the db execution banner's ink takes the editor scheme's `fg_editor`, because its background is the editor wash. f7975431c proven NOT APPLICABLE (no TS selector re-filter exists in the port; output is already per-console with no filter). Proof: check/clippy/fmt 0, database 248 |
| grid font    | `fcac265e9` | ports 5129c45c0: `grid_row_height` = `max(24, round(fontSize*1.6))`, formula identical to the origin, live via a `settingsChanged` watcher. Proof: check/clippy/fmt 0, database 249                                                                                                                   |
| csv search   | `9b95eff2e` | ports aad1588d5 + f25ea998b + 1db5da346 (all one feature) as a find bar over the CSV table, reusing the shared `console_find` bar; per-file remembered search. Proof: check/clippy/fmt 0, csv 30/30, locale 48/9                                                                                      |
| db import    | `5fec5f4df` | ports 122ddb349: `options/dataSources.xml` + `.local.xml` parsed with a hand-rolled XML reader (no new deps), mapped to the port's data source model, plus the tool-window flow. Proof: check/clippy/fmt 0, database 255/255                                                                          |

Stated gaps, left as gaps by design: the shared find bar's Filter-rows
checkbox and its Alt+C/W/X/F3 arms stay that bar's own gaps; the
JetBrains importer covers the settings folder only, not `settings.zip`
(no zip dep in this shell), and not a main-window action.

## Gate24 on wave-36 (2026-12-13 00:35 UTC, tip eba31f5d8)

| Check                                              | Result                                                |
| -------------------------------------------------- | ----------------------------------------------------- |
| cargo fmt --all --check                            | 0                                                     |
| cargo clippy --workspace --all-targets -D warnings | 0 (0 warnings)                                        |
| nextest --workspace                                | 11105 run, 11104 passed, 1 failed, 293 skipped (365s) |
| pnpm typecheck                                     | 0                                                     |
| pnpm lint                                          | 0 (11 warnings, 0 errors)                             |
| pnpm format:check                                  | 0                                                     |
| pnpm knip                                          | 0, `{"issues":[]}`                                    |
| pnpm build                                         | 0 (bundle + Safari 15.4 syntax checks)                |
| pnpm test                                          | 23100 tests, 6 files failed, 4 tests failed           |

Both red counts are load artifacts, and each was adjudicated by rerun:

- nextest: the one failure is `ide-svn cli::tests::the_timeout_counts_silence_…`,
  a 400ms watchdog over a shell loop that emits every 100ms. It passes 3/3
  alone (`1 test run: 1 passed`). `ide-svn` has zero wave-36 diff
  (`git diff a11ac5d07..HEAD` touches no `crates/ide-svn` file).
- pnpm test: `quickReviewAndRail` (5206ms), `logLoading` (5791ms),
  `previewScroll` (1113ms), `dogfood` (738ms) are timeout/IO assertions;
  `lsp.test.ts` and `versionCatalog.test.ts` failed whole-file with mock
  initialisation errors (`Cannot access 'tauri' before initialization`,
  `No "isTauri" export defined on the @/platform/ipc mock`) which is
  pooled-worker cache poisoning, not module state. All six pass together in
  isolation: `2 passed (2) / 12 passed` and `4 passed (4) / 54 passed`.
  Machine load at the time was 60.12 (rustc flood plus mediaanalysisd).

Boot smoke and flake arbitration close this gate; see below.

**BOOT SMOKE GREEN at 308ee6752.** `cargo build -p ide-gpui-shell --release`
exit 0 (29m49s, 317550560 bytes at 02:36). Launched in an empty temp dir under
`timeout 12`: `EXIT=124`, 9-byte log (the exit line only, no panic). Log:
~/.jcode/scratch/w46/bootsmoke-308ee6752.log. Note for future gates: the shell
binary is `-p ide-gpui-shell` (bin name `openidea_rust`); `-p openidea` builds
the Tauri app and produces no shell binary.

## Wave-37 in flight (2026-12-13 02:00 UTC)

Base `308ee6752`. Census of the 128 upstream commits since `8eaf8c9cc`:
63 PORTABLE-NOW, 25 NEEDS-DECISION, 24 BLOCKED (20 of them mobile/phone),
12 TRIVIAL, 4 ALREADY-LANDED. Report with per-commit port notes and file:line
targets: ~/.jcode/scratch/census20/census20.md. Lane briefs, with the rules and
the ownership split: ~/.jcode/scratch/w46/w37-briefs.md.

| Lane                    | Branch              | Assigns | State                                |
| ----------------------- | ------------------- | ------- | ------------------------------------ |
| L1 vcs                  | gpui-w37-vcs        | 7       | MERGED `1cad463ed`, verified PASS    |
| L2 build tools          | gpui-w37-buildtools | 8       | 7 commits, last assign in flight     |
| L3 editor/structure/csv | gpui-w37-editor     | 4       | MERGED `33777a9e8`, boundaries fixed |
| L4 agents               | gpui-w37-agents     | 6       | MERGED `ff0db8653`, verified notes   |
| L5 plugins/run          | gpui-w37-plugins    | 9       | MERGED `43f80e310`, verified notes   |

L1 evidence: verifier diffed all six crates halves against the origins with only
`index` lines and `@@` markers normalised: zero differing lines, zero
adaptations, so six byte-identical ports. `57ce180ad` NOT-APPLICABLE confirmed
(a branch's menu in its own repository needs a multi-repository branch list; the
shell serves one repository at a time and `Branch` has no repo field).
`ide-vcs` 509/509. The four new test files are the origins' own, same line
counts.

Coordination notes from this wave:

- The census sha `e19eb3f79` was a typo for `e19fb3f79`; the port is against the
  real commit.
- `ide-host/src/ops/build.rs` is shared by L2 (`9b3bdbf35` Maven discovery
  exclusions, lines 123-150 and 326) and L5 (`6aa96d20c` exploded WAR, the
  `load_synced` visibility at 128). Disjoint regions, both allowed, L2 ordered
  to keep off the signature line.
- L3 got a narrow window on `main.rs` (the one `A::ReorderLines` arm) and
  `csv_view.rs` (the `csv_field` call site whose signature 208939927 changes),
  because both are the origin's own call sites rather than new surface.
- One lesson: a lane can hold 337 lines uncommitted while reporting no commits.
  Ask for per-origin commits as each lands, not one batch at the end.

Coordination fixes the gate caught, all after the lanes reported:

- L3's commits did not bisect. The repo's `lint-staged` has a `*` glob and
  re-stages the whole index on every commit, so `9114559a2` carried the reorder
  code (declaring `pub mod lines;` before `lines.rs` existed) and `a932759a3`
  carried the AXAML call sites (calling a 2-arg `swatches` that did not exist yet).
  A worker rebuilt the five commits with `--no-verify` boundaries, proved each one
  compiles, and proved `git diff` against the old tip is empty. Lane rule now: use
  `git commit --no-verify` when a commit boundary matters.
- L4 left `installs_in` and `install_version` dead: 044adbf65 reads them from
  `Provider::executables()`, which the fork does not have. `clippy -D warnings`
  failed on them. Now `installs_in` is `cfg(test)` with the ported origin test that
  exercises it; the unused `install_version` wrapper is gone.
- L3's own proof was check + nextest, no clippy, so five lints reached the gate:
  `chars_next_cmp`, `len_zero`, and `single_range_in_vec_init` on test fixtures.
  Fixed; the range lint is allowed once on that test module with a reason.
- L5 dropped origin work it should have carried: the `plugins/README.md` prose for
  1.23 (now ported byte-identical) and the `plugin_release_package_preview`
  command, without which a cancelled or failed install preview leaks its staging
  folder. The command is now ported, registered, and the bindings and commands
  snapshot regenerated.

Rust battery at the wave tip (`73c42bc4d`): fmt 0, `clippy --workspace
--all-targets -D warnings` 0, `nextest --workspace --no-fail-fast` 11186 run,
11185 passed, 1 failed, 293 skipped. The one failure is
`ide-svn cli::tests::the_timeout_counts_silence_and_lines_come_as_written`, which
is the same test that failed at wave-36 and which fails roughly 4 in 5 runs at the
wave-36 base too, with `crates/ide-svn` byte-identical to upstream and untouched
by this wave (`git diff 308ee6752..HEAD -- crates/ide-svn` empty). It is a
pre-existing host-timing flake, not wave-37 work; recorded as a standing item.

## Gate24 on wave-37 (2026-12-13 06:00 UTC)

| Check                                              | Result                                            |
| -------------------------------------------------- | ------------------------------------------------- |
| cargo fmt --all --check                            | 0                                                 |
| cargo clippy --workspace --all-targets -D warnings | 0                                                 |
| nextest --workspace --no-fail-fast                 | 11186 run, 11185 passed, 1 failed, 293 skipped    |
| pnpm typecheck                                     | 0                                                 |
| pnpm lint                                          | 0                                                 |
| pnpm format:check                                  | 0                                                 |
| pnpm knip                                          | 0                                                 |
| pnpm build                                         | 0 (bundle + Safari 15.4 checks)                   |
| pnpm test                                          | 21580 tests, 1 failed, 44 skipped                 |
| bindings                                           | no diff on regeneration                           |
| boot smoke                                         | release build exit 0 (22m), `EXIT=124`, empty log |

Both single failures are the documented standing items: `ide-svn`'s 400ms
watchdog under load, and the Sunday-only `svnToolWindowParity` calendar
assertion. Neither touches this wave's files.

The gate then found three real wave-37 defects that the lane verifiers missed:

1. `menu::tests::every_menu_item_has_a_catalog_label` fails: L5's port of
   `192d8fb74` added the Tools row `mobile.pair` in `crates/ide-host/src/menu.rs:883`
   without the `menu.mobile.pair` entry in `en.json`/`zh.json` that the test
   asserts. Fixed in `gpui-w48-menu-label`.
2. L2's port of `89521f312` (`run_cargo_targets`) committed neither the
   regenerated `src/bindings.ts` nor `src-tauri/tests/commands.snap`. Both were
   regenerated, confirmed idempotent, and committed as `22350dcb1`.
3. The same port is a half-port: the backend op and the new
   `crates/ide-gpui-shell/src/run/cargo_targets.rs` landed, but nothing in the
   shell ever calls `watch_cargo_targets`/`cargo_targets_for_file`, so the run
   gutter still cannot show an icon for a Cargo target declared by directory
   layout or by a Cargo.toml path. The visible fix of the upstream commit is
   absent. Being completed in `gpui-w48-cargo-wiring`.

Five real defects were caught during this wave's integration, all fixed before
the gate closed:

1. L3's commits did not bisect (lint-staged `*` glob swept later content into
   earlier commits); rebuilt with `--no-verify` boundaries and each commit proved
   to compile, tree identical to the verified tip.
2. L4 left two helpers dead because the fork lacks `Provider::executables()`;
   `clippy -D warnings` failed. `installs_in` is now `cfg(test)` with the origin
   test ported, the unused wrapper is gone.
3. L3 skipped clippy, so five lints reached the gate (`chars_next_cmp`,
   `len_zero`, `single_range_in_vec_init`); fixed, the range lint allowed once on
   that test module with the reason.
4. L4 added a required `createdMs` binding without updating the TS fixtures, so
   `pnpm typecheck` failed; the origin's own fixture change is now ported.
5. L5 dropped origin work: the 1.23 `plugins/README.md` prose (now byte-identical)
   and `plugin_release_package_preview`, whose absence leaks a cancelled install's
   staging folder. Command, registration, bindings and commands snapshot landed.

## Next steps (in order)

1. Land the last wave-37 commit (the Gradle version catalog, a lane finisher is
   on it), re-run fmt/clippy/nextest for that crate, then push origin/gpui.
2. Standing item: `ide-svn` 400ms-watchdog test fails under this host's load
   even at the wave-36 base; it needs a wider budget or a deterministic clock, in
   its own change, not as a gate exception.
3. Standing item: `svnToolWindowParity` test "M10: follows the UI's language"
   fails whenever the suite runs on a Sunday. It asserts that a revision
   `Date.now() - 8*DAY` old groups as "Last Week", and `dateGroup`
   (`src/features/vcs/svnIncoming.tsx:44-49`) compares Sunday-first week starts, so
   eight days back is two week starts back on a Sunday. Measured directly:
   2026-12-13 (Sunday) false, 2026-12-12 true, 2026-12-10 true, 2026-12-07 true.
   The test and the function are byte-identical to upstream, so this is an upstream
   latent bug plus a date-dependent assertion, not a port defect.
4. Needs a decision: `csv.worker.ts` large-file parsing, DataView
   Aggregates surface, port-only `openidea-*` temp users, and the
   `settings.zip` half of the JetBrains import.
5. Standing gate lesson from this wave: `CI=1` cannot be used for
   nextest here (it demands svnserve/dotnet), and the workspace suite
   has a load-dependent flake carousel that must be adjudicated by
   isolation, not counted.

## Wave-38 (2026-12-13 07:00 UTC)

Census of `7b846e883..61bd8fc63` (16 commits, merge-base `03ce26744`):
PORTABLE-NOW 10, BLOCKED 4, TRIVIAL 2, NEEDS-DECISION 0, ALREADY-LANDED 0
(patch-id matched, none already in the fork). Deliverable:
`~/.jcode/scratch/w48/census21.md`.

Blocked, with the reason each needs a prerequisite that is not here:
`ec7db5143` needs `aec29472f` (#9754, 553 lines, scoped Maven reload);
`4644a6b7b` and `42601b029` are phone-only (`src/phone`, `src-tauri/src/mobile.rs`,
`src/workbench/mobile` all absent); `570d6b1c9` needs `d48e8a41e`/`6df61e701`
(`smoothScroll.ts` never existed here). The two TRIVIAL commits cancel each
other (`943d801a1` adds the agents master toggle, `f03a91937` reverts it;
`git diff 943d801a1^ f03a91937` is empty).

Lanes, all merged:

- B TS close/autosave (`dea2ce9d5`): `59d10159d` `aab1619ba`, `004c9d119`
  `61bd8fc63`. Verifier PASS, all hunks byte-identical. The upstream path
  `workbench/contributions/editor.ts` does not exist here, so the
  `suspendAutoSave?()` row went into the `EditorService` interface in
  `src/workbench/contributions.ts:920`.
- C TS vcs/cm/agents (`2f9667d93`): `e555e8053` `393f5edd1`, `8c7ee4fde`
  (the three-file #9080 subset: `repoBranches.ts`, `RepoColor.tsx`,
  `common.module.css`), `aa68b471b` `82751ff8a`, `1605e9923` `152a9aaad`.
  Verifier PASS. `RepoColor.tsx` and `FormCard.test.tsx` byte-identical to
  upstream; the colours come from the existing `--project-color-<slot>`
  tokens, no hex.
- D TS database INSERT mappings (`e1ffbac71`): `c1dbcffb3` `5c8b88f76`,
  9 files. Verifier PASS-WITH-NOTES: 8 of 9 patch-identical, the fork's
  one-line guard survived at `console.tsx:1048`, the old local `valuesInfo`
  is gone. The note is a pre-existing divergence (the fork's react-virtual
  mock lacks upstream's `measure` line, from #8798 which is not ported).

Lane checks on the merged tree: 190/190 tests across the seven lane test
files, `typecheck` 0, `lint` 0, `knip` 0, `format:check` 0.

Open follow-ups this wave:

- Two copies of `RepoColor`/`RepoSwatch` now exist: the exported one in
  `RepoColor.tsx` and the un-exported one in `PathsFilterPopup.tsx:13-35`.
  The popup's copy also misses the `styles.repoColor` class. A follow-up
  should point the popup at the shared component.
- `06018f5e5` (lane A) adds a relay at a bare IP over HTTPS for every
  pairing. Reversible via one constant, but whether the fork advertises it
  is a product call, not a porting one.

- A shared Rust, merged `c0176a686`: `91338d908` `894015ea5` history flush
  window, `b0dc31ab3` `6c45f3bff` rust-analyzer mise fallback, `e85045611`
  `06018f5e5` China relay, `e90968af2` `c7c2f0717` reuse a live server for
  library sources. Verifier PASS-WITH-NOTES; the adaptations are the fork's
  import style, the fork's `server_for` fallback (no
  `java_workspace_folders` here) and the dropped `mobile/` files. On the
  merged tree: 526 unit tests across `ide-workspace`/`ide-lsp`/`ide-pair`
  and 283 `mock_server` integration tests, all green.
  Two notes: the ported desktop-restart port-release wait sits inside a test
  a pre-existing commit already `#[ignore]`d, so it never runs; and the relay
  is a bare HTTPS IP added to every pairing's relay map via one `const`.

Expected shell-side gaps the TS lanes cannot cover: `393f5edd1` and
`5c8b88f76` fix the Tauri CodeMirror surfaces and have no GPUI counterpart
(the shell's inlays are line-end only). Recorded, not silently dropped.

## Wave-38 close (2026-12-13 10:15 UTC)

The cargo-target feature of upstream `89521f312` needed two more pieces after
the wave-37 half-port, both now in:

- GPUI shell consumer (`9499d324d`, lane `gpui-w48-cargo-wiring`, three
  commits): `641313c40` pins the missing behaviour with three tests that I
  reproduced as failing at that commit (`FAILED. 21 passed; 3 failed`),
  `d31948c20` ports `cargoDirTarget`/`cargoRoots`/`mainConfigFor` and the
  metadata-driven marks, `e55c2138b` feeds the run-configuration snapshot and
  wires the fs/roots invalidation plus the per-pane watch. Verifier
  PASS-WITH-NOTES, whole crate 2368/0 and clippy clean.
- Tauri webapp half (`e24211ddc`, lane `gpui-w38-cargots`, one commit):
  `8c25c0632` ports the 13 TS files of the same upstream commit, including
  `src/features/run/cargoTargets.ts` byte-identical to upstream. `pnpm
  vitest run src/features/run/` 1747/0 against a 1736/0 baseline, typecheck,
  lint, format and knip all 0.
- One defect the verifier caught and I fixed myself in `2d3643948`: the fs
  watcher ignored `FsChanged.modified`, while upstream watches
  `created + modified + removed` for Cargo files, so editing an existing
  `Cargo.toml` never refreshed the marks. `.rs` stays create/remove only, as
  upstream has it.

Parity notes that remain, all deliberate and recorded:

- The shell gutter draws one icon per row where upstream lists every target a
  file belongs to (`producers.test.ts` "offers Cargo targets from both
  packages that own the same source file" has no shell equivalent: the shell
  has no per-row multi-target picker).
- The shell keeps its synthetic cargo run/test template where upstream returns
  null (pre-existing simplification, kept to avoid breaking existing marks).
- The Tauri half does get the full multi-target choice list, because that is
  the webapp UI upstream built.

## Gate25 on wave-38 (2026-12-13 08:20 UTC)

| Check                                              | Result                                          |
| -------------------------------------------------- | ----------------------------------------------- |
| cargo fmt --all --check                            | 0                                               |
| cargo clippy --workspace --all-targets -D warnings | 0                                               |
| nextest --workspace --no-fail-fast                 | 11275 run, 11264 passed, 11 failed, 293 skipped |
| pnpm typecheck / lint / knip / format:check        | 0 / 0 / 0 / 0                                   |
| pnpm test                                          | 21595 tests, 2 failed, 44 skipped               |
| boot smoke                                         | `EXIT=124`, empty log                           |

The 11 Rust failures are all load-sensitive timeouts, none a wave-38 file:

- Nine in `crates/ide-agent` (`native::tests`, `node_runtime::tests`,
  `provider::tests`). `ide-agent` is untouched by wave-38
  (`git diff --stat dcb5ee7c2..HEAD -- crates/ide-agent` is empty) and passes
  659/659 alone on this tree, 639/639 at the wave-38 base `14c80428b`.
  They fail only in the parallel workspace run: the assertion that fails is
  `assert_eq!(newest_install_in(...), new.join("agent"))` returning the bare
  command `"agent"`, which is exactly the fallback taken when the
  `--version` probe of a shell-script fixture times out under load.
- `ide-host` `plugin_data_tools`, a 250 ms plugin command budget. The test
  file says so itself at `plugin_data_tools.rs:93`: "a slow runner's first
  calls can exceed 250 ms".
- `ide-svn`'s 400 ms watchdog, the documented standing item.

`pnpm test`'s two failures are the documented pair: the Sunday-only
`svnToolWindowParity` calendar assertion, and `AllProjectsSection` which
passes 18/18 in isolation.

## Gate26 on wave-38 close (2026-12-13 11:11 UTC)

Run under host load 39-46 with 27-29 rustc processes from other sessions (not
this worktree). That load matters for the classification below.

| Check                                 | Result                                            |
| ------------------------------------- | ------------------------------------------------- |
| cargo fmt --all --check               | 0                                                 |
| clippy --workspace -D warnings        | 0 (before the TS merge; `ide-gpui-shell` 0 after) |
| nextest --workspace --no-fail-fast    | 11279 run, 11275 passed, 4 failed, 293 skipped    |
| pnpm typecheck / lint / format / knip | 0 / 0 / 0 / 0                                     |
| pnpm test                             | 21606 tests, 7 failed, 44 skipped                 |
| pnpm vitest run src/features/run/     | 1747/1747                                         |

Every failure adjudicated by isolation, none in a wave-38 file:

Rust, 4:

- `ide-svn`'s 400 ms watchdog: the documented standing item, still fails alone,
  `crates/ide-svn` byte-identical to upstream and untouched by wave-38.
- `ide-android` `an_emulator_that_fails_at_once...`: passes 32/32 alone. The
  test writes a shell script's output file and reads it immediately.
- `ide-agent` `native::copilot` timeout test: passes in the 659-test crate run
  in earlier gates; it spawns a Python stub with a 500 ms budget and asserts a
  timeout path, so it flips under load.
- `ide-agent` `claude_commands_share_catalog...`: failed once in the parallel
  run, passed in the crate's own run in the same session.

Frontend, 7:

- `svnToolWindowParity` M10: the documented Sunday-only calendar assertion, and
  today is Sunday.
- Five others (`linkedTags` JSX, `angular/inline`, `vcs/logLoading`,
  `quickReviewAndRail`, `markdown/previewScroll`): I ran the exact same batch of
  five files twice on the closing tree. First time 4 failed, second time
  125/125 passed, and the same batch is 125/125 at the pre-wave-38 base
  `14c80428b`. Load-sensitive, not a regression.

## census20 NEEDS-DECISION triage (2026-12-13 12:00 UTC)

The 25 commits census20 parked for a decision were re-triaged against the
current tree instead of being left as they were: `~/.jcode/scratch/w48/needs-decision-triage.md`.
Result: **2 portable now, 22 blocked on a missing subsystem, 1 product call.**

Decisions taken:

- **`747e29f89` (remove 19 unused desktop commands): skipped.** The shell calls
  eight of them for working surfaces, so taking the commit deletes features
  that work today: `gh_pr_create` (`github/create.rs:39`),
  `gh_pr_view`/`gh_pr_review_comments`/`gh_pr_comment` (`github/timeline.rs`,
  `github/review.rs`), `doc_save_all` (`editor/save_all.rs:14`). Upstream could
  remove them because its callers are gone; here they are not. Nothing to do
  until those surfaces are dropped for their own reasons.
- **`171b87fbe` and `3e4a68b1c`: ported and merged** (`64fe64c97`, lane
  `gpui-w39-decision-a`): `f2d7ba2a4` Kotlin data-class signature reflow in
  Quick Documentation, `67ece59e3` Code Vision rows below doc comments and
  above attributes. `cargo test -p ide-gpui-shell` 2381/2381 on the merged
  tree, clippy and fmt clean. Both ports deviate where the shell has no
  counterpart, each marked `// ADAPTED`: the `sourceLines` link-scoping
  weakmap (the shell resolves links from `entry.source`), the
  `languageSemantics` hook table (one consumer here, so the gate is a direct
  `doc.language == "kotlin"`), and the upstream `groupLenses` stage (no
  grouping in the shell, so the walk runs at the two row-placement points).
  The Rust regex also needed explicit `header.start() == 0` anchoring,
  because `regex::find` returns the leftmost match where the JS `^` anchor
  is exact.
- The other 22 stay parked with a named missing subsystem each, in the triage
  file. The recurring ones are real subsystems rather than individual
  features: a multi-root vcs store, a package-chain compaction, an
  inheritance graph, symbol links in agent replies, a placeable panel model,
  editor windows, a vcs refresh scheduler, and an icls parser.

Three corrections to census20 that came out of the triage, worth remembering
because the census reasons were read as authoritative for two waves:

- `1767a6d3f`'s bug does not exist here at all: the shell's `join!` applies
  status regardless of a branch failure (`vcs/mod.rs:871-884`), so there is
  nothing to fix until the multi-root store lands.
- `8662686e0` is missing UI only, not backend: `PluginHost::secrets` exists
  (`ide-host/src/plugins/mod.rs:2114-2135`) and there are zero "secret" hits
  in `settings/plugins_page.rs`.
- `b92ba9220` has both the backend and the setting; what is missing is the
  tree's decoration seam (`tree/mod.rs:239-246` Row has no secondary text),
  so flipping the default renders nothing.

## Standing rules reminders

- The upstream TS checkout is the sole source of truth for ported webapp
  code: read it as blobs (`git show <sha>:<path>`) and never edit it. Editing
  the fork's own `src/` is normal port work.
- Fresh-context verify before every merge; serial merges with
  merge-tree precheck AND --no-ff ("Merge commit '<sha>' into gpui").
- Bindings are coordinator-owned; lanes report gen:bindings deltas only.
- One heavy cargo at a time via slot DM; mini-cargo lanes use the
  load<10 fallback with log evidence.
- Push to origin at each gate-green wave close.
- Full wave-by-wave history: ~/.jcode/scratch/w25/status.md.
