# GPUI port status — wave-34 close + boot-crash repair (2026-12-12 17:40 UTC)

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

## Binary builds handed to the user

- `/Applications/openidea_dogfood.app` (Tauri, 407 MiB) from 26c047477-era tip.
- `worktrees/openidea/gpui/target/release/openidea_rust` (GPUI shell,
  317 MiB) rebuilt after the boot fixes; smoke result in the commit
  message evidence.

## Why gates missed both defects (Gate24 additions, standing lessons)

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

## Next steps (in order)

1. Boot-smoke pass on the fixed release binary (in flight at writing).
2. Commit the boot fixes (descriptive titles, 8bccc4a06 precedent; no
   TS origin carries these subjects) + this status fold + docs removal.
3. Gate24 on the local tip (add the two steps above; runbook base:
   ~/.jcode/scratch/w39/gate23-runbook.md, baselines: nextest 11036+/11033,
   vitest 21473+, locale 82/9/0, bindings idempotent at tip).
4. Gate-green push of 70613a758 + 26c047477 + boot fixes to origin/gpui.
5. Census20/triage20 inputs: c4b2d24d7 private_temp gap as own lane
   (ide_core::private_temp 97-line module never landed; BL214/BL215
   ADAPTED fallbacks cite d5b6ee78c); xcode-sigterm idle-watch still
   polling (no pass record anywhere, log
   ~/.jcode/scratch/w40/xcode-sigterm-idle-rerun.log); TS-tip
   CsvEditor/DataView ahead-of-port cluster candidates.

## Standing rules reminders

- TS repo sole source of truth, blob reads only; never touch the TS tree.
- Fresh-context verify before every merge; serial merges with
  merge-tree precheck AND --no-ff ("Merge commit '<sha>' into gpui").
- Bindings are coordinator-owned; lanes report gen:bindings deltas only.
- One heavy cargo at a time via slot DM; mini-cargo lanes use the
  load<10 fallback with log evidence.
- Push to origin at each gate-green wave close.
- Full wave-by-wave history: ~/.jcode/scratch/w25/status.md.
