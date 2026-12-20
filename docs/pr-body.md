# feat/nsh-shell: the nsh port of the workbench

Draft body for the pull request. `docs/parity-status.md` is the honest scorecard; the four audits it
cites are in `docs/audits/`.

## What and why

The desktop workbench's UI had been ported to nsh for the window chrome only: 50 tool windows
existed by name, but the editor could not complete, hover, find, or keep two files open, no panel had
a context menu, no window had its own actions, and roughly 90 of the bound shortcuts answered
nothing. This branch builds the missing surfaces on wires the backend already had, and records what
is still absent instead of claiming parity.

## How it was verified

Run on the final commit of the branch:

- `cd nsh && nsh check` → `No type errors in .`
- `cd nsh && nsh test` → `90 tests: 90 passed, 0 failed` (22 test files)
- `pnpm exec oxlint nsh/` → `0 warnings and 0 errors` (114 files)
- `pnpm exec oxfmt --check nsh/src nsh/App.tsx` → clean
- Working tree clean; nothing pushed beyond this branch.

Every claim below was proven in the packaged web build (`nsh package --target web`) served by a real
`openidea-server --web` with real rust-analyzer against `fixtures/rust-app`, driven by Playwright.
The web target draws to canvas, so proofs are keyboard/mouse driven with `document.body.innerText`
and screenshots, and the websocket frames were watched to confirm each command's arguments.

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
  of 51 editor surfaces, 169 of 2869 reference action ids, 77 bound keys still answering nothing
  (each listed in `nsh/src/platform/keymap.test.ts` so the set can only shrink), and context menus on
  8 of 50 panels.
- Several refusals are deliberate and documented in module headers: extract/inline/move refactors
  (no nsh dialog surface), `lsp_hierarchy_members` (Java-only), NuGet install (desktop-only helper),
  and per-row PR checkout (the panel has no selection state).
- The branch's own footprint outside `nsh/` and `docs/` is 16 files, all of them serving the port:
  three host commands the web client needs (`android_devices`/`android_logcat` in
  `crates/ide-host/src/ops/android.rs`, `profiler_*` in `ops/profiler.rs`, `ports_*` in `ops/ports.rs`),
  the web server's port proxy, the regenerated `src/bindings.ts` and `commands.snap`, and
  `.oxlintrc.json`. No backend crate and no translated README is changed by this branch.
- Correction to an earlier draft of this description: measuring `git diff origin/main..HEAD` counts 71
  upstream commits the branch does not have, so it reported 725 files and a `crates/ide-agent` delta
  that are not the branch's. Against the merge base the branch is 139 commits and 275 files
  (+31,640 / -77). The branch needs a rebase onto `origin/main` before it merges.

## Scope note

The repository's template says a PR that does not fit its description is probably too big. The
template's split check is the honest one to answer here, and measured against the merge base the
answer is that the branch is one change:

- 139 commits, 275 files, 249 of them under `nsh/` (the port itself), 10 under `docs/` (the scorecard
  and four audits), 16 the host commands and bindings the port needs.
- Nothing in the branch is a backend feature that stands alone: each of the three `crates/ide-host`
  additions (8 commands: 2 android, 3 profiler, 3 ports) is a command the ported UI calls, and the
  profiler/logcat/ports ones only exist because the nsh port needed them on the server side.

So there is no clean two-PR split to offer: the port and its host commands are one change. The
renamed `HostForwardedPort` and the `desktop_body` split for the profiler commands are inside that
same change, not a separate cleanup.

## Rust gates

Run on the branch after fixing two build breaks the ports and profiler commits had left behind (16
E0428 duplicate command declarations, one per generated symbol of the five commands declared both
as a desktop command and a host one; and two `ForwardedPort` types colliding in the bindings):

- `cargo check -p openidea` → clean.
- `cargo fmt --all --check` → clean.
- `cargo clippy -p ide-host -p openidea --all-targets -- -D warnings` → exit 0, 0 errors.
- `cargo nextest run -p openidea -p ide-host` → 2437 tests, 2436 passed, 113 skipped. The one
  failure is `ide-sdk tests::a_virtualenv_inherits_the_base_packages_only_when_asked`, which is
  machine-local: `which python3` on this box is a virtualenv, and the test asserts the refusal.
- `cargo test -p ide-host --test language_smoke -- --ignored --exact rust` → ok.
- `pnpm smoke smoke/run.test.ts -t rust` → 3 passed, 7 skipped.
- `src/bindings.ts` and `src-tauri/tests/commands.snap` regenerated and committed with the change.

One full-workspace `cargo nextest run --workspace` pass was cut short by that same python test
before the last 2400 tests ran; the `openidea` and `ide-host` suites were then run whole and passed
apart from it.
