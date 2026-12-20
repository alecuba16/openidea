Related: l0ng-ai/openidea#11647. `docs/parity-status.md` is the honest scorecard; the four audits
it cites are in `docs/audits/`.

## What and why

One TSX codebase renders the workbench on two targets: a native macOS window (`nsh package --target
macos`) and the static bundle `openidea-server --web` serves. It replaces both frontends: the React
UI inside the Tauri window and the UI the web server serves today.

The shell had been ported to nsh for the window chrome only. All 50 tool windows exist by name and
have a panel, but the editor could not complete, hover, find, or keep two files open, no panel had a
context menu, no window had its own actions, and roughly 90 of the bound shortcuts answered nothing.
This branch builds the missing surfaces on wires the backend already had, and records what is still
absent instead of claiming parity.

The Rust backend is untouched except where a served client genuinely could not reach a capability:

- `ide-host/src/ops/profiler.rs`, `ops/android.rs`: the profiler and device-log commands were
  `#[desktop_command]` in `src-tauri` because they read `AppState`; everything they need is on
  `Host`, so they answer for a served client too. The web dispatcher's always-empty `android_devices`
  stub is gone.
- `ide-host/src/ops/ports.rs` and a `/api/port/<remote_port>/<rest>` proxy in the web server: the
  desktop forwards a remote port to its own loopback from a tunnel in `AppState`, which a served
  client can neither open nor reach, so the web server publishes it instead, behind the same auth
  gate as `/api/ws`.

## How it was verified

Run on the rebased branch, on `origin/main` `8095649bf`:

- `cd nsh && nsh check` → `No type errors in .`
- `cd nsh && nsh test` → `126 tests: 126 passed, 0 failed` (29 test files)
- `pnpm exec oxlint nsh/` → `0 warnings and 0 errors` (125 files)
- `pnpm exec oxfmt --check nsh/src nsh/App.tsx` → clean
- `pnpm typecheck` → exit 0; `pnpm knip` → exit 0; `pnpm lint` → 0 errors, 10 warnings, all 10 in
  files this branch does not touch
- `cargo fmt --all --check` → clean
- `pnpm vitest run src/features/remote-dev/ports.test.tsx` → 12 passed (the one root frontend test
  affected by the new host `HostForwardedPort` type)
- Working tree clean, on branch `feat/nsh-shell` off `origin/main` `8095649bf`.

Every claim below was proven in the packaged web build (`nsh package --target web`) served by a real
`openidea-server --web` with real rust-analyzer against `fixtures/rust-app`, driven by Playwright.
The web target draws to canvas, so proofs are keyboard/mouse driven with `document.body.innerText`
and screenshots, and the websocket frames were watched to confirm each command's arguments. The
native target was driven too: `OpenIDEA.app` built from the same source, typing lands in the buffer,
and `mod+s` reaches `doc_edit` + `doc_save` with the text on disk. A sweep of the then-45 ported
windows against the served bundle recorded no problems, no missing resources and no page errors
(`docs/parity.md`). The five windows added after that sweep (graphql and the four Flutter DevTools)
were proven to open individually, not swept.

Two honest limits, written down rather than papered over: a balloon's rendering was verified once
with a temporary trigger that was then reverted (a test's `notify` reaches the test's own bundle,
not the app under test); and with no `adb` and no SSH host on this machine the Logcat and Ports
windows were verified on their real empty and error paths, not their populated ones.

Defects found and fixed while verifying, each with a test or a wire probe (recorded in
`docs/panel-audit.md`): request ids collided backend-wide; `sbt_sync` sent `request: null` where a
`RequestId` is required; three menu actions called commands with no arguments; panels leaked backend
jobs and PTYs on unmount; the socket never reconnected after a server restart; the notification store
kept no history.

Real data, not mocks: GitHub Issues and GitHub Actions list the repository's own issues, runs, jobs
and job log through `gh_*`; the Profiler produced a real profile of the project's own `pnpm run
build` config (`node --cpu-prof · 3.28 s`, functions ranked by self time).

Code intelligence on the fixture:

- Hover shows rust-analyzer's own markdown for `Inventory`, including the literal note `no Drop`.
- Completion after `Inventory::` lists the eight real methods.
- An unused import produces the server's diagnostic squiggle.
- F1 on `InventoryError` shows its variants and `no Drop`.
- Rename of `Item::total_value` by keyboard alone renames the declaration and its call site, leaving
  the same-named `Inventory` method and the test name alone; the fixture is restored byte-identical.
- Call hierarchy on `Inventory::add` lists four real callers; type hierarchy reports that
  rust-analyzer does not support it rather than showing an empty tree.
- Inlay hints: `lsp_inlay_hints` is sent for the whole document and the hint text `: &Sku`, which
  appears in no source line, is rendered.
- Inline completion is sent (`automatic: true`, correct position); rust-analyzer stable does not
  advertise `inlineCompletionProvider`, so the empty answer is the server's.
- Side-by-side diff in Compare: an added line shows `+1 -0` with the new line highlighted; a modified
  line fills both panes.

Interaction, keyboard first: ⌘1…⌘0 and Alt+F12 reveal each tool window, ⌘F floats the find bar over
the buffer with a live match count and Escape closes it, ⌘W closes a tab, ⇧F6 renames, the picker
(⌘⇧O/⌘O/⌘N) filters as you type and picks with Enter, and the project tree's right-click menu runs
New File, New Folder, Rename, Delete, Copy Path, Copy File Name, Reload from Disk and Open in
Terminal.

## Review focus

- `docs/parity-status.md` states what is still missing, with numbers: 10 full / 5 partial / 36 absent
  of 51 editor surfaces, 76 bound keys still answering nothing (each listed in
  `nsh/src/platform/keymap.test.ts` so the set can only shrink), and context menus on 8 of 50 panels.
  The action-id coverage is counted there against the reference tree rather than restated here.
- Several refusals are deliberate and documented in module headers: extract/inline/move refactors
  (no nsh dialog surface), `lsp_hierarchy_members` (Java-only), NuGet install (desktop-only helper),
  and the pull request's own diff view (`gh_pr_prepare_diff` is unbound; checking a PR out is wired).
- `nsh/` is linted by the repo gate. Its panel directory carries four rule overrides with the reason
  beside each: six `await`s inside loops are ordered work, and `react/static-components`,
  `react/immutability`, `react/globals` assume React's re-run-the-body model, which nsh does not have.
- The Tauri app still builds and runs, so both frontends can run side by side during review. Three
  `src-tauri/src/commands` files changed for the host commands above (the android and profiler
  desktop bodies went to the derived adapters, and `commands/mod.rs` re-exports two of them).
- The branch's own footprint outside `nsh/` and `docs/` is 16 files, all of them serving the port:
  three host commands the web client needs (`android_devices`/`android_logcat` in
  `crates/ide-host/src/ops/android.rs`, `profiler_*` in `ops/profiler.rs`, `ports_*` in `ops/ports.rs`),
  the web server's port proxy, the regenerated `src/bindings.ts` and `commands.snap`, and
  `.oxlintrc.json`. No backend crate and no translated README is changed by this branch.
- Correction to an earlier draft of this description: measuring `git diff origin/main..HEAD` before the
  rebase counted 71 upstream commits the branch did not have, so it reported 725 files and a
  `crates/ide-agent` delta that are not the branch's. The branch now sits on `origin/main`
  (`8095649bf`) and is 285 files changed, about +33.7k insertions against 77 deletions.
- Rebase note: upstream commit `795bd2b75` did the same class of migration independently. It moved
  `lsp_restart_named`, `http_requests`/`http_from_curl`, the route and cucumber sources and hot
  reload into `ide-host::ops`, and deleted `src-tauri/src/commands/{debug,lsp,nav}.rs` with their
  desktop entries. The branch's three host additions (android, profiler, ports) are disjoint from
  those, and the rebase onto `origin/main` applied all 158 commits with no conflict, so
  `src-tauri/tests/commands.snap` lists 1256 commands, 1038 on the project host and 218 desktop,
  with no name declared twice.

## Scope note

The repository's template says a PR that does not fit its description is probably too big. The
template's split check is the honest one to answer here, and measured against the merge base the
answer is that the branch is one change:

- 285 files changed, 260 of them under `nsh/` (the port itself), 9 under `docs/` (the scorecard
  and four audits), 16 the host commands and bindings the port needs. The commit count is not listed
  because it moves with every edit to this description; the file footprint does not.
- Nothing in the branch is a backend feature that stands alone: each of the three `crates/ide-host`
  additions (8 commands: 2 android, 3 profiler, 3 ports) is a command the ported UI calls, and the
  profiler/logcat/ports ones only exist because the nsh port needed them on the server side.

So there is no clean two-PR split to offer: the port and its host commands are one change. The
renamed `HostForwardedPort` and the `desktop_body` split for the profiler commands are inside that
same change, not a separate cleanup.

## Rust gates

Re-run on the branch after the rebase onto `origin/main` (`8095649bf`), which also put the branch on
top of the upstream migration commits; before the rebase the ports and profiler commits had left two
build breaks behind (16 E0428 duplicate command declarations, one per generated symbol of the five
commands declared both as a desktop command and a host one; and two `ForwardedPort` types colliding
in the bindings), fixed earlier on this branch.

- `cargo check -p openidea` → clean.
- `cargo fmt --all --check` → clean.
- `cargo clippy -p ide-host -p openidea --all-targets -- -D warnings` → exit 0, 0 errors.
- `cargo nextest run -p openidea -p ide-host --no-fail-fast` → 2461 tests run, 2461 passed,
  113 skipped. One earlier run of this suite failed `ide-host::project_smoke rust_app`, which is
  machine-local rather than the branch's: `fixtures/rust-app/target` was a symlink into the mbx build
  cache and the test's recursive `fs::copy` refuses it. `mbx clean fixtures/rust-app` removed the
  adopted target, and the suite then passed whole.
- `cargo test -p ide-host --test language_smoke -- --ignored --exact rust` → ok.
- `pnpm smoke smoke/run.test.ts -t rust` → 3 passed, 7 skipped.
- `src/bindings.ts` and `src-tauri/tests/commands.snap` regenerated and committed with the change.

## CI on this PR

On the head commit (`3bf8d763c`) `Language smoke` passed, and in `CI` every job except a re-running
`Rust (windows-latest)` had passed when this note was written; the checks panel is the authority for
the final state. Four jobs failed or timed out on the way there, none in code this branch touches, and each
was re-run rather than patched around:

- `Frontend` failed one test out of 27,678 on the first attempt: `src/features/dotnet/aspire.cli.test.ts`
  raised `ENOTEMPTY: directory not empty, rmdir /tmp/oi-nuget-*/ws` from its own sandbox teardown
  (`src/features/dotnet/cliTestkit.ts:101`) after its assertions had run. The branch touches neither
  that file, its feature nor the testkit, and the file is skipped locally without SDK 10.
- `Rust (ubuntu-latest)` failed `ide-ai::model_services anthropic_model_list_follows_pagination` with
  `Provider request failed` from its own loopback mock (`crates/ide-ai/tests/model_services.rs:235`).
  The crate is untouched by the branch and the suite passes 10/10 locally; the whole job passed on
  re-run.
- `E2E (1/4)` on the previous head hit the job's 45 minute timeout while its shard was still passing
  tests (397 of 465 done, no failure). The same shard passes on re-run, and a main-branch run
  (`50600962358`) hit the same timeout, so it is CI timing rather than this change.
- `Rust (windows-latest)` hit its 75 minute timeout on the first attempt of this head (it took 71
  minutes to pass on the previous head), and is re-run with no change to the code.

`PR check` is skipped on drafts by design, so its absence is expected while this PR is a draft.
