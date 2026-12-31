Related: l0ng-ai/openidea#11647. `docs/parity-status.md` is the honest scorecard; the four audits
it cites are in `docs/audits/`.

## What and why

One TSX codebase renders the workbench on two targets: a native macOS window (`nsh package --target
macos`) and the static bundle `openidea-server --web` serves. It replaces both frontends: the React
UI inside the Tauri window and the UI the web server serves today.

The macOS bundle is self-contained: `nsh.json` `assets` ships `openidea-server` and a stub web
directory inside the `.app`, and the app spawns the server itself on launch, on an ephemeral port
with a per-launch token, then reopens the last recent project. Quitting the app stops the server.
A server someone names through `OPENIDEA_SERVER` or `host.params` is still used as it is, so the
same bundle drives a backend elsewhere.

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

Run on the rebased branch, on `origin/main`:

- `cd nsh && nsh check` → `No type errors in .`
- `cd nsh && nsh test` → `318 tests: 318 passed, 0 failed` (59 test files)
- `pnpm exec oxlint nsh` → `0 warnings and 0 errors` (188 files)
- `pnpm exec oxfmt --check nsh` → clean (192 files)
- `pnpm typecheck` → exit 0; `pnpm knip` → exit 0; `pnpm lint` → 0 errors, 14 warnings, all 14 in
  files this branch does not touch (checked file by file against the branch diff)
- `cargo fmt --all --check` → clean
- `pnpm vitest run src/features/remote-dev/ports.test.tsx` → 12 passed (the one root frontend test
  affected by the new host `HostForwardedPort` type)
- Working tree clean, on branch `feat/nsh-shell` off current `origin/main`.

The self-contained macOS app, built from the final branch and launched from `~/Applications`:
`openidea-server --web --host 127.0.0.1 --port 0 --token <uuid>` starts from
`Contents/Resources/nsh/assets/worker/openidea-server`, the app log records its listening line and
`opened …/fixtures/rust-app in window main`, `/api/health` answers `{"protocol":5,"status":"ok"}`,
the window shows the workbench with `connected` and the reopened project, and quitting the app
leaves no server process behind. The Tauri `~/Applications/OpenIDEA.app` is untouched. Repackaged
and reinstalled after the measured round: the window reads Project, Commit, Structure and the lower
Terminal, Problems, Git with `connected` in the status bar (background OCR of the installed app).

One real defect from that launch, found by sampling the bundled server: the window sat on
`Connecting to openidea-server…` for good. `boot()` awaited `recent_projects`, which reads each
recent project's `.git/HEAD` in the blocking pool; macOS holds that `open()` behind its Documents
prompt, so the command never answered and the shell never reached its workbench. Boot now waits at
most 5 s for the project restore and the menu, then paints either way, and a late answer still
opens the project (`nsh/src/platform/boot.ts` `within`, the welcome line following `status()`).
Proven live: a harness that answered `window_take_launch` 8 s late got `menu_model` exactly 5000 ms
after it, the window painted `No project open`, then switched to the project's workbench when the
late answer landed. The other half is proven too: run from a context that already has Documents
access, the final installed build logs `opened …/tinyproj in window main` and draws the workbench
with `connected` in the status bar. `nsh.json` `macos.infoPlist` now carries
`NSDocumentsFolderUsageDescription` so the prompt explains itself. The web target still packages
from the same source (13.0 MB).

The package is signed with an identity, not ad hoc, so the grant survives rebuilds: an ad hoc
signature makes the designated requirement the binary cdhash, so every rebuild looked like a new app
and macOS asked for Documents again. With an identity `codesign -d -r -` prints `identifier
"dev.openidea.nsh" and certificate leaf = H"aacb139c…"`, byte-identical on two consecutive builds,
and `codesign --verify --deep --strict` passes (the nested server is signed too). `nsh/README.md`
carries the command.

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
`docs/panel-audit.md`): a stalled backend command could hold the whole window on its welcome screen
for good; request ids collided backend-wide; `sbt_sync` sent `request: null` where a
`RequestId` is required; three menu actions called commands with no arguments; panels leaked backend
jobs and PTYs on unmount; the socket never reconnected after a server restart; the notification store
kept no history; `file.openRecentProject` re-rooted the backend and left the window on the old
project (the root was only set at boot, and the tree's recycled list cells kept the old file names);
three shortcuts that are only useful from the editor never fired there, because nsh hands the
focused text field the keys that type, delete or move the caret, and the native editor binds `mod+l`
itself; the same class of failure on the editor's own chords, each now asking for the key back or
for the key before the editor's binding: Move Element Left/Right, Recent Changes, Safe Delete, Move
Statement Up/Down, Next/Previous Method, Related Symbol, Back/Forward (`⌘[` and `⌘]`, which the
editor also binds, so they need `overFocused` too), Next/Previous Tab (`⌃→`/`⌃←`) and the four
Stretch to Left/Right/Top/Bottom chords; and a `doc_edit` write-back that read the
focused document after an await, so a tab switch
while the server was busy wrote the old buffer's text into the new tab's model.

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
- Code › Unwrap/Remove, from editor focus with ⌘⇧⌦: the caret inside a nested `if` lists `Unwrap 'if'`
  and `Unwrap 'for'`, and picking the first rewrites the buffer and leaves the caret at 5:9.
- Find › Replace in Path (⌘⇧R): a Replace toggle, a replacement field, Preserve Case and Replace All;
  replacing `inner` with `outer` reported `Replaced 1 match in 1 file` and the file on disk held
  `let outer = i;` (restored afterwards).
- Navigate › Custom Folding Regions (⌥⌘.): a probe file's two `//region` blocks listed as `Alpha :1`
  and `Beta :11`, and picking Beta moved the caret to 11:1.
- Switching project through `file.openRecentProject` moves the header from `rust-app` to `go-app`,
  reloads the tree (`go.mod`, `cmd`, `internal`) and closes the open tab.
- Code › Move Element Left / Right (⌥⇧⌘← / →): in `f(alpha, beta)` with the caret inside `alpha`,
  Right made it `f(beta, alpha)` and Left put it back, the caret staying inside the moved element.
- View › Recent Changes (⌥⇧C): the picker listed `src/main.rs (Saved)` and `src/main.rs (Original)`
  after one saved edit, and picking the older snapshot put `fn main() {` back on disk.
- Status bar: a file whose `.editorconfig` sets `indent_size = 4` shows `4 spaces` in the bar, and
  the same file made read-only with `chmod 444` shows `Read-only`.
- Refactor › Safe Delete (⌘⌦): the caret on `fn add` in a two-function Rust file asked
  `Delete 'add'?`, and confirming removed the function from the file on disk with `Deleted 'add'`
  in the balloon.
- Safe Delete on `format_price` in `fixtures/rust-app`: the usages dialog reported
  `'format_price' has 5 usages in 2 files`, and View Usages listed that same five, `lib.rs` (3)
  and `main.rs` (2), in the Find Usages panel (`lsp_references` now asks with
  `includeDeclaration: false`, as the reference does, and the panel takes the computed list
  instead of searching the caret again).
- A dialog defect fixed: confirming an alert that has a text field (Go to Line:Column among them)
  used to leave a newline in the buffer at the old caret, because nsh hands the focus back to the
  editor and the same Enter landed there. With `promptText` blurring the editor around every one of
  the eight input-dialog helpers, Go to Line:Column to `111` confirmed with Enter leaves
  `fixtures/rust-app/src/lib.rs` byte-identical (4461 bytes, no leading newline, which the same
  flow added before) and typing after the alert still lands at the caret.
- Code › Surround With (⌥⌘T): `work();` selected in a Rust file listed `if`, `while`, `loop` and
  the rest of the Rust table, and picking `while` wrote `while  {` / `work();` / `}` to disk with
  the caret inside the block.
- Code › Move Statement Up / Down (⌘⇧↑ / ⌘⇧↓): with the caret on line 30 of `lib.rs`, ⌘⇧↑ moved it
  to 29:1 and ⌘⇧↓ to 31:1, each moving that line in the saved file (the closing brace at 29 moved to
  30, the blank line at 30 to 31); before the `always` fix both chords left the caret and the file
  untouched, while Find Action ran the same two actions.
- The rest of that swallowed-chord class, on two bundles served by the same server against the same
  project (one built before the fix, one after): ⌘[ and ⌥⌘← changed nothing at 30:1 before and now
  take the caret to 1:1, ⌘] used to indent the line to `30:5` (changing the file) and now leaves the
  file untouched, ⌃→ used to move the caret inside the buffer (`30:1 -> 31:8`) and now switches the
  two open tabs, Next Method moved `30:1 -> 31:1` and Previous Method `30:1 -> 27:1` where the old
  bundle had left the caret at 30:1 and 40:1, and Stretch to Left widened the Project window to
  `1160px` from `1136px`, where the old bundle stayed at `1136px`. Back and Forward round trip after
  Go to Line 30: ⌘[ to 1:1 then ⌘] back to 30:1, where the old bundle stayed at 30:1 and indented
  instead. Last Edit Location (⌘⇧⌫) used to delete the blank line above the caret and land at
  99:43; with the fix it walks back to the edit made at 30:1 (typed a character, moved to line 100,
  pressed ⌘⇧⌫).
- Hide Active Tool Window (⇧Esc): same class again, one key over. With the Project window showing
  and the editor focused, the old bundle needed two presses (the first only blurred the editor,
  leaving the tree at `300x896`, the second hid it); the fixed bundle hides the window on the first
  press, keeps the focus in the editor and still types into the buffer afterwards. `overFocused`
  alone was measured and changed nothing; `when: "always"` is what the chord needed.
- The alt+arrow pair (⌥↑ / ⌥↓, ⌥⇧↑ / ⌥⇧↓): the editor binds `alt+Up` / `alt+Down` as line moves,
  so Extend Selection, Shrink Selection, Move Line Up and Move Line Down never fired from the
  editor. With the caret at 30:1 on the old bundle, ⌥↑ ran the editor's line move (`30:1 -> 29:1`,
  leaving line 29 blank), ⌥↓ ran the other (`30:1 -> 31:1`, the blank line 30 filled with
  `pub fn total_value`), and ⌥⇧↑ / ⌥⇧↓ each inserted a stray blank line at line 31 (165 lines became
  166); Find Action's entries do something else (Extend Selection `30:1 -> 31:1`, Shrink Selection
  staying at 30:1, Move Line Up `30:1 -> 29:1` moving the line instead of blanking it, Move Line
  Down `30:1 -> 31:1`). With `always` and `overFocused` the four chords match those, and the file
  stays at 165 lines. `always` alone behaved exactly as the old bundle did.

A second parity round ran as five delegated audits over the code that was already there, with the
fixes in eight lanes of one file set each. What it found and fixed, all in the shell:

- Unsaved typing was lost by four server-driven edits: Show Context Actions and the refactor
  picker, Problems Quick Fix, safe delete and rename each asked the server against the backend
  buffer and then wrote the answer over the tab. They now push the live text with `doc_edit`
  first. Two new tests script the server socket and assert the wire order
  (`doc_snapshot`, `doc_edit`, `lsp_code_actions`); the editor surface one fails without the fix.
- File Save All saved only the focused buffer; every dirty tab is saved now, and one failing tab
  does not stop the rest.
- The Git window's Delete row called an action id registered nowhere and did nothing; it runs the
  project tree's confirm-and-delete flow now.
- The Git and Commit panels counted request ids from 1 again, which can cancel another panel's
  in-flight request; both use `nextRequestId()`.
- The branch in the title bar and status bar was always `main` because the signal behind it was
  never set; it now reads `vcs_branch_info`, follows `vcsChanged` and project switches, and shows
  nothing for a project without git.
- The encoding and line-ending status items read signals nothing filled, and the line-ending one
  pointed at an action that does not exist; both show the open document's real values now and the
  dead action is gone.
- A multi-line selection read `(1 selected)` in the position widget; it counts the selection now.
- Smaller ones: View Breakpoints started a debug session, Reverse Lines wrote an end column of -1,
  Collapse Block did nothing on unfolded code, the find bar toggles were mouse-only, endpoints
  replay and a terminal kill dropped their errors, and Pull Requests Checkout asked for the number
  it already had.

A third round audited the seven dead shortcuts the second one left, and wired the one defect among
them the backend could support: the Edit menu. Undo, Redo, Cut, Copy, Paste and Select All
(`crates/ide-host/src/menu.rs:388-402`) were rendered items running ids nothing registered, so each
press only logged `no action registered for edit.undo`; they now run the native editor's own
commands. The other six need surfaces nsh does not have, and their reasons are recorded in
`docs/parity-status.md`.

A fourth round stopped reading code and measured the drawn shell instead: the reference served its
own `dist/` from an `openidea-server --web --no-auth` on `fixtures/rust-app`, the port ran
`nsh run --headless` against the same project, and both sides were read at 1440x900 in dark. The
port already had nsh's layout introspection, so every difference below is a number from
`app.layout`/`app.viewStyle`, not an eyeball. What it found and fixed:

- The port drew the wrong stripe buttons. Compare, Maven, Gradle, sbt, Unity Project and the six
  Flutter windows are pinned but project-gated, so a Rust project draws left Project, Commit,
  Structure, More; right Notifications, Agents, Endpoints; lower Terminal, Problems, Git. The gates
  follow the reference's own registration: `build_model` per build system, `project_current.unity`,
  and the Flutter windows only while the root `pubspec.yaml` contains `sdk: flutter`. A first
  attempt gated Flutter on a Dart file appearing in the index, which left Flutter Inspector on the
  right stripe of a Rust project and was caught by measuring again.
- The port ignored `appearance.theme`, which `~/.openidea/config/settings.toml` sets to `dark`, so it
  drew Islands Light against the reference's Islands Dark: every colour read as wrong, including the
  selected stripe button's ink. It now maps the theme id (and `syncWithOs`, and the `system` theme)
  onto the host's own light/dark switch, re-reading after `settings_set` as well.
- The frame geometry was the old one: `--island-gap` is 6 and `--island-edge` 3, the stripes are
  flush at the window edge rather than inset by a padding, and the default left panel is 240 wide,
  not 300. Measured after the fix: stripes at x 0 and x 1400, 40 wide, y 40, h 828; tool window
  header x 40, y 43, 240x41; status bar y 868, h 32.
- Two stripe ordering defects the reference does not have: the separator now sits between the
  primary and split groups and shows only while both have a button, and the lower group is pushed to
  the foot of the stripe by the same spacer the reference uses.
- A real interaction bug the narrower panel exposed: at 240px the git tool window's own header
  buttons (Refresh, Fetch, Pull, Push) are wider than the header and pushed the kebab out of the
  island, where it could not be pressed. The actions now take the remaining width and scroll, as the
  reference's `.headerContributedActions` does. The kebab is at x 239 inside the 240px island again.

The chrome tests now assert the measured set rather than the registry: the pinned windows drawn,
right-stripe order, the separator's place, the lower group's foot, the gated windows the project
does not have, and the theme kind mapping. The separator and lower-group assertions were shown to
fail with the fix reverted.

A fifth round measured the title bar, the tool window headers and the status bar the same way. The
reference's own title bar at 1440 draws twelve things; the port drew three. What it found and fixed:

- The title bar's metrics were the port's own, not the reference's: `padding: 2px 8px 0 10px` and a
  10px `--toolbar-item-gap`, 13px `--fg-strong` for the project and branch labels (the port drew
  them 12px semibold), and `--titlebar-tool-button` 30x30 for the gear, which was 28. The tool
  window header's gap is `--space-1` 4, not 8, and its title is 13px `--fg-strong`, not 12px
  semibold. The status bar pads `0 10px 3px` with a 4px inset per item and draws its items at
  13px `--fg-muted`, where the port had 12px padding and 11px text.
- The reference's frameless Main Menu button was missing. It now draws the backend's whole menu
  model (`menu_model`, 13 menus three levels deep) as a native popup at the press, so the cascade is
  the platform's own. Shown only on the web target, which is the reference's own rule
  (`showMainMenu = framelessTitleBar || isWebMode()`, and `framelessTitleBar` is Windows/Linux
  only): a desktop keeps its native menu bar.
- The run widget was missing entirely. The title bar now draws the reference's right group in its
  order: Build, the configuration combo (`cargo run inventory` on the fixture, from `run_configs`),
  Run and Debug naming the configuration, Stop only while something runs, then More Actions, then
  the gear last. Every button runs the same action id the menus do, and `run.reloadConfigs` was
  registered so the More Actions entry is not dead. Verified live: pressing the title bar's Run
  started the fixture's program and the console printed its output.
- A real defect the round exposed: the Run window's first `run_configs` can fire before `connect`
  resolves, and the panel kept `not connected to openidea-server` for good while the status bar
  said connected. Its effect now reads the connection status, the port's pattern for every panel's
  first read, so the list fills as the socket comes up.

The chrome tests now assert these too: the title bar's paddings and the 30x30 gear, the Main Menu's
platform rule, the run widget's order and the combo's label. The padding and gear assertions were
shown to fail with the fixes reverted.

Measured live on two bundles served by the same `openidea-server --web`, the commit before this
round and after it, against the same projects (`fixtures/rust-app`, a scratch crate, and a git repo
on `trunk-check`):

- Status bar, with `lib.rs` open and two lines selected: the old bundle showed `main`, no line
  ending, no encoding and `32:1 (1 selected)`; the new bundle shows `LF`, `utf-8` and
  `32:1 (40 chars, 2 line breaks)`. A same-line selection of five characters with Shift+Arrow read
  `31:5 (1 selected)` on the old bundle and reads `31:5 (5 chars, 1 line break)` now, the same
  dragged left as dragged right.
- Branch widget: with the same project on branch `trunk-check` the old bundle showed `main` (the
  fallback), the new bundle shows `trunk-check`. Against the scratch crate with no git the new
  bundle shows `Version Control`, which is what the widget says when there is no branch.
- The regression tests: `editorSurface.test.ts` fails without the `doc_edit` push
  (`expected ["lsp_code_actions"] to equal ["doc_snapshot", "doc_edit", "lsp_code_actions"]`)
  and passes with it; `problemsFixes.test.ts` covers the same order plus the not-open path.
- Edit menu, the same two bundles with `lib.rs` open and a marker typed at line 30: Find Action for
  Select All and for Undo both left the caret at `30:7` on the old bundle; the new one reports
  `165:1 (4467 chars, 164 line breaks)` for Select All, Undo takes the marker out of the buffer
  and leaves the caret at `30:1`, and Redo puts it back. `nsh/src/actions/editor.test.tsx` pins the
  six ids and that a press with no editor reports it instead of doing nothing.

Interaction, keyboard first: ⌘1…⌘0 and Alt+F12 reveal each tool window, ⌘F floats the find bar over
the buffer with a live match count and Escape closes it, ⌘W closes a tab, ⇧F6 renames, the picker
(⌘⇧O/⌘O/⌘N) filters as you type and picks with Enter, and the project tree's right-click menu runs
New File, New Folder, Rename, Delete, Copy Path, Copy File Name, Reload from Disk and Open in
Terminal.

## Review focus

- `docs/parity-status.md` states what is still missing, with numbers: 15 of 166 bound shortcuts still
  answer nothing (each listed in `nsh/src/platform/keymap.test.ts` so the set can only shrink),
  225 of 360 menu ids resolve to a registered action, and 233 action ids are declared. The rest of
  the coverage is counted there against the reference tree rather than restated here.
- Several refusals are deliberate and documented in module headers: extract/inline/move refactors
  (no nsh dialog surface), `lsp_hierarchy_members` (Java-only), NuGet install (desktop-only helper),
  the pull request's own diff view (`gh_pr_prepare_diff` is unbound; checking a PR out is wired), and
  the 15 remaining dead shortcuts, each with the thing nsh lacks named in `docs/parity-status.md`.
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
  `crates/ide-agent` delta that are not the branch's. The branch sits on current `origin/main` and
  is 336 files changed, 42,342 insertions against 78 deletions, re-measured against `origin/main`
  at `85685bd942` after the merge recorded at the end of this section.
- Rebase note: upstream commit `795bd2b75` did the same class of migration independently. It moved
  `lsp_restart_named`, `http_requests`/`http_from_curl`, the route and cucumber sources and hot
  reload into `ide-host::ops`, and deleted `src-tauri/src/commands/{debug,lsp,nav}.rs` with their
  desktop entries. The branch's three host additions (android, profiler, ports) are disjoint from
  those, and the rebase onto `origin/main` applied all 158 commits with no conflict, so
  `src-tauri/tests/commands.snap` lists 1327 commands, 1088 on the project host and 239 desktop,
  with no name declared twice.
- Merge of `origin/main` at `85685bd942` (2026-12-24, the only merge in the branch's current
  history; earlier integrations with main were rebases): one
  conflicting file, `crates/ide-host/src/web_server/mod.rs`, where both sides had appended tests at
  the end of the test module - the branch's port proxy tests and upstream commit `395c1f19b4`'s
  `a_burst_of_diagnostics_does_not_disconnect_a_slow_browser` with its `sink_under_test` helper.
  Both blocks are kept. On the merged tree: `cargo check -p ide-host -p openidea --all-targets`
  finished with no warning and no error, `cargo test -p ide-host --lib web_server` passed 25 of 25,
  and `cargo test -p openidea --test export_bindings` regenerated `src/bindings.ts` and
  `src-tauri/tests/commands.snap` with no diff. The merge changes no file under `nsh/`.

## Scope note

The repository's template says a PR that does not fit its description is probably too big. The
template's split check is the honest one to answer here, and measured against the merge base the
answer is that the branch is one change:

- 336 files changed, 311 of them under `nsh/` (the port itself), 9 under `docs/` (the scorecard
  and four audits), 16 the host commands, bindings and lockfile the port needs. The commit count is
  not listed because it moves with every edit to this description; the file footprint does not.
- Nothing in the branch is a backend feature that stands alone: each of the three `crates/ide-host`
  additions (8 commands: 2 android, 3 profiler, 3 ports) is a command the ported UI calls, and the
  profiler/logcat/ports ones only exist because the nsh port needed them on the server side.

So there is no clean two-PR split to offer: the port and its host commands are one change. The
renamed `HostForwardedPort` and the `desktop_body` split for the profiler commands are inside that
same change, not a separate cleanup.

## Rust gates

Re-run on the branch after rebasing onto `origin/main`, which also put the branch on top of the
upstream migration commits; before the rebase the ports and profiler commits had left two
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

On head `f80b87eb2d` (the `origin/main` merge), `PR check` run `51553364992` is green, `CI` run
`51553365016` was still queued and `Language smoke` run `51553364996` in progress when this was
written, so their results are not in this description. Later heads on this branch carry docs-only
commits on top of that merge; each CI record below names the head it was measured on.

The record below is for head `25c53f63ad` (the Edit menu fix).

On head `25c53f63ad` (the Edit menu fix), `CI` run `51483964377` finished with four red jobs, none
of them this branch's code. `CI` checks out the merge with current `main`, which is 733 commits past
this branch's merge base `23924e6196`:

- green: `Changes` `159103128325`, `Cargo deny` `159103230912`, `Remote server (linux musl)`
  `159103230666`, `Frontend` `159103230798` (2329 files passed, 4 skipped, 0 failed; 35,864 tests
  passed) and `Rust (ubuntu-latest)` `159103230856` (11,647 tests run, 11,647 passed, 318 skipped).
  `Text catalog` `159103233383` and `Plugins (SDK, fixtures)` `159103233645` were skipped by path.
  The ubuntu job is the one that failed 12 times on the Maven `429` rate limit on the previous head
  and is green here, which confirms those were runner flakes.
- `E2E (3/4)` job `159103230782` failed 1 of 518 (`514 passed`, plus 3 flaky that passed on retry:
  `e2e/gitResetLayout.spec.ts:93`, `e2e/gitSettingsLayout.spec.ts:3`,
  `e2e/markdownLivePreview.spec.ts:243`). The one failure is `e2e/markdownLink.spec.ts:3`, Create
  Link: `expect(locator).toHaveText` got `"word"` where it wanted `"[word](https://example.com/guide)"`.
  That spec does not exist in this branch's tree (no `markdownLink` file anywhere in it); it comes
  from the upstream commit `0951b890fd` ("feat(markdown): add Create Link to the text editor
  (#13084)"), which is in `origin/main`. The branch touches no file of that feature, and main's own
  run `51478438481` on `a78731973a` fails the same `e2e/markdownLink.spec.ts:3` test in its job
  `159118629330` (1 failed, 517 passed).
- `E2E (1/4)` job `159103230774` was cancelled by its own 60-minute `timeout-minutes` gate at
  02:37:19 with `##[error]The operation was canceled.` and no failure listed: 516 tests passed, 0
  failed, log ends mid-run. `E2E (2/4)` `159103230799` and `E2E (4/4)` `159103230858` both passed
  (516 each, with 2 and 1 flaky recoveries on retry).
- `Rust (windows-latest)` job `159103230754` was cancelled at its 75-minute timeout: nextest reports
  `9333/10528 tests run: 9327 passed, 6 failed, 307 skipped` and `1195/10528 tests were not run due
  to interrupt`. The 6 are 3 failed tests plus 3 `ide-vcs::integration` runs the CTRL+C aborted
  (`with code 0xc000013a: {Application Exit by CTRL+C}`). The 3 named failures are
  `ide-agent tests::lists_the_sessions_of_every_worktree_of_the_repository_with_their_branches`,
  `ide-host::integration file_language::resolves_like_the_text_editor_from_the_files_head` and
  `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre`, the same three the previous
  head failed. The first two do not exist in this branch's tree and are present at `origin/main`.
- `Rust checks` job `159140678722` is the gating check and is red only because it reads the
  cancelled Windows job: its log says `changes: success, rust: cancelled`.

`Language smoke` run `51483964370` failed only its jvm job `159107984502` and only on kotlin, the
same way as on the previous head and on `main`: `test kotlin` timed out after 420 s with the line
`servers: ["kotlin-lsp (Crashed)", "java-analyzer (Stopped)", "kotlin-language-server (Missing)",
"kmp-lsp (Missing)"]`; `test java`, the three `jdk`/`maven_sync`/`maven_launch_classpath` tests and the two
gradle tests all passed. Its `Changes` `159103128709`, `Build` `159103232439`, `systems`
`159107984556` and `scripting` `159107984577` jobs are green. `PR check` run `51483970219` is green
(a second one, `51483964342` on the same head, was cancelled 3 s after it started with no step run).

On head `c1eda6622f` (the wave 12 fixes `c31725c867`, `2d42fc7d3c`, `977d6cec2b` plus docs
`58c6baf0df`, `2b22e0d0d6`, `3f946c8ab9`, `c1eda6622f`), `CI` run `51468159278` finished with eight
red jobs, none of them this branch's code (CI checks out the merge with current `main`, which is 676
commits past this branch's merge base `23924e6196`):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`. `Text catalog` and
  `Plugins (SDK, fixtures)` were skipped by path.
- `Frontend` job `159050358873` failed 2 vitest files of 2305 (`2 failed | 34917 passed | 44
  skipped` of 34963 tests). `scripts/smoke-paths.test.ts` ("runs every language when a file the
  frontend smoke loads changes") fails because the language smoke workflow's path filters miss
  files the frontend smoke loads; the branch touches neither file, and `main`'s own job
  `159036148599` (run `51463946034`) fails that same test with 2300 passed of 2305. The second is
  `src/editor/core/cm/linkedTags.test.ts`, which also fails on `main`'s own push job `158940471071`
  (run `51425374332` on `8da0b9b28e`, the only failure there of 2260 files).
- `Rust (ubuntu-latest)` job `159050358884` ran 11,610 tests: 11,598 passed, 318 skipped, 12
  failed. Every one is Maven Central answering `429 Too Many Requests` to the runner: nine
  `ide-build jbuild::tests::*`, one `ide-coverage plan::tests::gradle_init_script_configures_each_project`,
  one `ide-run::integration gradle_init_scripts::run_debug_and_test_scripts_configure_each_project`
  and one `ide-host::integration java_build::maven_launch_runs_process_classes_and_reuses_an_unchanged_build`.
  Each failure block names the download it could not make; the log has 18 `Too Many Requests (429)`
  lines from maven and 2 `Received status code 429 from server` lines from gradle, over
  `maven-resources-plugin:3.4.0` and `3.3.1`, `maven-antrun-plugin:3.1.0` and
  `junit-jupiter:5.11.0`. This branch touches no file in those crates.
- `Rust (windows-latest)` job `159050359163` ran 10,495 tests: 10,492 passed, 307 skipped, three
  failures: `ide-agent tests::lists_the_sessions_of_every_worktree_of_the_repository_with_their_branches`,
  `ide-host::integration file_language::resolves_like_the_text_editor_from_the_files_head` and
  `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre` (the last one also failing on
  the previous heads). The first two tests do not exist in this branch's tree: `git grep` finds no
  `lists_the_sessions_of_every_worktree...` in `crates/ide-agent/src/tests.rs`, no `file_language`
  file anywhere, and both are present at `origin/main`; they arrive from upstream in the merge. The
  branch touches no file in `crates/ide-agent`. `Rust checks` job `159083315828` is red only
  because it gates on this job.
- `E2E (1/4)` job `159050359250` failed 2 of 516: `e2e/checkRegExp.spec.ts:31` and
  `e2e/colorPreview.spec.ts:133`. `E2E (2/4)` job `159050359048` failed 1 of 516,
  `e2e/cssShorthand.spec.ts:3`, with `e2e/commitMessageGuide.spec.ts:98` and
  `e2e/debugToolbarLayout.spec.ts:3` flaky and passing on retry. `E2E (3/4)` job `159050358987`
  failed 6 of 515: the two
  `e2e/markdownHeadingLink.spec.ts:23` cases, `e2e/markdownReformatTable.spec.ts:3`,
  `e2e/markdownTableEdits.spec.ts:3`, `e2e/markdownStyle.spec.ts:3` and `e2e/goTagStyle.spec.ts:3`
  (one that failed its retry too). `E2E (4/4)` job `159050358995` failed 1 of 515:
  `e2e/surroundWithEmmet.spec.ts:4`. Every one of these specs lives under `e2e/` or `src/`, which
  the branch does not touch, apart from `src/bindings.ts` being generated; `main`'s run
  `51463946034` fails the same `goTagStyle`, both `markdownHeadingLink` cases,
  `markdownReformatTable`, `markdownStyle`, `markdownTableEdits` (job `159036148720`),
  `cssShorthand` (job `159036148658`) and `surroundWithEmmet` (job `159036148724`).
- `Language smoke` run `51468159270` failed only its jvm job `159057129428`, and only on kotlin:
  `test kotlin` timed out after 420 s with `servers: ["kotlin-lsp (Crashed)", "java-analyzer
  (Stopped)", "kotlin-language-server (Missing)", "kmp-lsp (Missing)"]`, the same failure `main`'s
  job `158919044578` records on `main`. In that job `test java` and the three
  `jdk`/`maven_sync`/`maven_launch_classpath` tests passed, and the two gradle tests that ran after
  the kotlin block (`gradle_sync`, `android_gradle_sync`) passed; the scripting and systems jobs
  are green, as is `Build` `159050376789`.
- `PR check` run `51468164264` green.

On head `6e539a68a5` (the hide-active chord and the alt-arrow fixes `06fabfe711` plus docs
`6e539a68a5`, `562b516d76`, `57512b0b71`), `CI` run `51436080737` finished with eight red jobs,
none of them this branch's code (CI checks out the merge with current `main`):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`. `Text catalog` and
  `Plugins (SDK, fixtures)` were skipped by path.
- `Frontend` job `158941216286` failed one vitest file of 2260:
  `src/editor/core/cm/linkedTags.test.ts` (renames and restores root tags past the initial parse
  frontier). `main`'s own run `51425374332` (job `158940471071`) fails that same test with the same
  totals, 1 failed and 2255 passed of 2260.
- `Rust (ubuntu-latest)` job `158941216551` ran 11,524 tests: 11,523 passed, 317 skipped, one
  failure in `ide-build compile::structure::tests::incremental_structure_build_compiles_only_changed_and_affected_files`,
  which `main`'s job `158940471260` also fails (11,519 tests). This branch touches no file in
  `crates/ide-build`.
- `Rust (windows-latest)` job `158941216430` ran 10,408 tests: 10,405 passed, 306 skipped, three
  failures: the same `ide-build` test, `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre`
  (also failing on earlier heads and on `main`), and
  `ide-host::integration file_language::resolves_like_the_text_editor_from_the_files_head`
  (`other.conf9` resolved as `xml` where the test expects `json`). That last test does not exist in
  this branch's tree: `git ls-tree HEAD` finds no `file_language.rs` under `crates/ide-host/tests`, it
  arrives from upstream in the merge. It waits up to five seconds for a project setting to take
  effect, so the failure is a timing flake rather than this branch's code. `Rust checks` job
  `158978457385` is red only because it gates on that job.
- `E2E (1/4)` job `158941216440` failed 2 of 509: `e2e/checkRegExp.spec.ts:31` and
  `e2e/colorPreview.spec.ts:133`. `E2E (2/4)` job `158941216598` failed 2 of 509:
  `e2e/cssShorthand.spec.ts:3` and `e2e/githubIssuesLayout.spec.ts:4`. `E2E (3/4)` job
  `158941216511` failed 4 of 508: the two `e2e/markdownHeadingLink.spec.ts:23` cases,
  `e2e/markdownReformatTable.spec.ts:3` and `e2e/markdownTableEdits.spec.ts:3`. `E2E (4/4)` job
  `158941216607` failed 3 of 508: the two `e2e/settingsFormLayout.spec.ts:133` cases and
  `e2e/surroundWithEmmet.spec.ts:4`. All of these spec files live under `src/` or `e2e/`, which the
  branch does not touch, apart from `src/bindings.ts` being generated. `e2e/goTagStyle.spec.ts:3`
  also failed once in `E2E (3/4)` and passed on retry.
- `Language smoke` run `51436080896` failed only its jvm job `158948159486`, and only on kotlin:
  `test kotlin` timed out after 420 s with no language server. `test java` passed there, and
  `main`'s own job `158919044578` fails the same two lines, `test java ... ok` then the 420 s kotlin
  timeout with the same `no running language server supports go to definition`.
- `PR check` run `51436086192` green.

On head `63efdfe1a9` (the Last Edit Location fix `b9ecd1735c` plus docs `63efdfe1a9`,
`947cb3f2f2`), `CI` run `51411474285` finished with six red jobs, none of them this branch's code
(CI checks out the merge with current `main`):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`, `Frontend`. `Text catalog` and
  `Plugins (SDK, fixtures)` were skipped by path.
- `Rust (ubuntu-latest)` job `158856615470` ran 11,478 tests: 11,477 passed, 317 skipped, one
  failure in `ide-build compile::structure::tests::incremental_structure_build_compiles_only_changed_and_affected_files`,
  the same test the two previous heads and `main`'s latest run `51407510196` (job `158853649625`,
  11,473 tests, same failure) trip on. This branch touches no file in `crates/ide-build`.
- `Rust (windows-latest)` job `158856615436` was cancelled at 21:11 by the run's timeout, so it is
  not claimed either way. `Rust checks` job `158911596785` is red only because it gates on it.
- `E2E (1/4)` job `158856615567` failed 2 of 505: `e2e/checkRegExp.spec.ts:31` and
  `e2e/colorPreview.spec.ts:133`, both also failing on `main` job `158853649939`. `E2E (2/4)` job
  `158856615645` failed 1 of 505: `e2e/cssShorthand.spec.ts:3`, also failing on the previous head.
  `E2E (3/4)` job `158856615505` failed 4 of 503: `e2e/markdownHeadingLink.spec.ts:23` (two cases,
  both failing on `main` job `158853649825`), `e2e/markdownReformatTable.spec.ts:3` and
  `e2e/markdownTableEdits.spec.ts:3`; the two `e2e/gitMergeLayout.spec.ts` cases in this shard
  failed once and passed on retry. `E2E (4/4)` job `158856615585` failed 1 of 505:
  `e2e/surroundWithEmmet.spec.ts:4`, which is also failing on `main` job `158853649864`.
  `e2e/markdownHeadingLink.spec.ts` and `e2e/surroundWithEmmet.spec.ts` are not in this branch
  (upstream commits only); the branch touches no file under `src/` except `src/bindings.ts`.
- `Language smoke` run `51411474227` failed only its jvm job `158864964605`, and only on kotlin:
  `test kotlin` timed out after 420 s with no language server, the same failure `main`'s job
  `158761720881` records. `test java` and both maven cases passed on this head (job `158812752602`
  on the previous head had timed out and hit Maven Central `429`).
- `PR check` run `51411476130` green.

On head `2411fcadeb` (the swallowed arrow chords `7cefffb326` plus docs `2411fcadeb`,
`0d0d2bd2ca`), `CI` run `51396241875` finished with six red jobs, none of them this branch's code
(CI checks out the merge with current `main`):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`, `Frontend`. `Text catalog` and
  `Plugins (SDK, fixtures)` were skipped by path.
- `Rust (ubuntu-latest)` job `158803588441` ran 11,454 tests: 11,453 passed, 317 skipped, one
  failure in `ide-build compile::structure::tests::incremental_structure_build_compiles_only_changed_and_affected_files`
  (`crates/ide-build/src/compile/structure.rs:2077`, the plan expected 5 of 6 files and 2 tests files
  where the build planned 1). The branch touches no file in `crates/ide-build`. `main`'s own run
  `51379306613` fails that same test plus nine `jbuild` tests (job `158757843202`, twelve failures
  besides it).
- `Rust (windows-latest)` job `158803588623` ran 10,345 tests: 10,341 passed, 306 skipped, three
  failures and one 300 s timeout. The failures are
  `compile::structure::tests::incremental_structure_build_compiles_only_changed_and_affected_files`
  (same as ubuntu), `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre` (as on the
  two previous heads, `primary\runner-jdk` against `primary/runner-jdk`), and
  `ide-workspace memory::tests::measures_this_process` (`crates/ide-workspace/src/memory.rs:1345`,
  reading `0ns` for the process on the Windows runner). The timeout is
  `plugin_syntax_decorations::the_code_insight_limit_gates_the_provider_without_a_fixed_character_ceiling`.
  `Rust checks` job `158846903631` is red only because it gates on this job.
- `E2E (1/4)` job `158803588682` failed 2 of 501: `e2e/checkRegExp.spec.ts:31` and
  `e2e/colorPreview.spec.ts:133` (both failing on `main` run `51370498071`). `E2E (2/4)` job
  `158803588606` failed 1 of 500 plus one flaky test: `e2e/cssShorthand.spec.ts:3` (same as before)
  and `e2e/githubIssuesLayout.spec.ts:4`, which the CI records further down already list as failing
  on docs-only heads and on `main`. `E2E (3/4)` job `158803588678` failed 2 of 501:
  `e2e/markdownReformatTable.spec.ts:3` (same as before) and its new sibling
  `e2e/markdownTableEdits.spec.ts:3`, which arrived with upstream `31afe84c91` (not in this branch).
  `E2E (4/4)` job `158803588566` shows cancelled.
- `Language smoke` run `51396241994` failed only its jvm job `158812752602`: `test java` timed out
  after 300 s on go to definition (`jdtls: textDocument/definition timed out`), `test kotlin` timed
  out after 420 s with no language server (`main`'s run `51379306359`, job `158761720881`, fails the
  same kotlin case), and the two maven cases failed on Maven Central rate limiting
  (`status code: 429, reason phrase: Too Many Requests` for `maven-help-plugin:3.5.1`). This branch
  touches none of that.
- `PR check` run `51396248314` green.

On head `fba0ecd012` (the statement-move chord fix `0a877d6f12` plus docs `fba0ecd012`,
`b74f1553f3`, `c3b1f67af6`), `CI` run `51374080003` finished with four red jobs, none of them this
branch's code (CI checks out the merge with current `main`):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`, `Frontend`, `Rust (ubuntu-latest)`,
  `E2E (4/4)`. `Text catalog` and `Plugins (SDK, fixtures)` were skipped by path.
- `E2E (1/4)` job `158726496029` failed 2 of 497: `e2e/checkRegExp.spec.ts:31` and
  `e2e/colorPreview.spec.ts:133`, plus one flaky `[webkit]` `e2e/paneHighlightDrag.spec.ts:75` that
  passed on retry. `E2E (2/4)` job `158726496321` failed `e2e/cssShorthand.spec.ts:3`, and `E2E
  (3/4)` job `158726496041` failed `e2e/markdownReformatTable.spec.ts:3`. All four specs fail the
  same way on `main`'s own run `51370498071` (jobs `158715981333`, `158715981394`, `158715981422`) and
  came in through upstream commits `ba77cd7375`, `3c4dd6b92d`, `9d860e066d` and `e55f96ab85`. The
  branch touches no file under `src/` except `src/bindings.ts`.
- `Rust (windows-latest)` job `158726495872` ran 10,317 tests: 10,316 passed, 306 skipped, one
  failure in `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre`
  (`crates/ide-sdk/src/tests.rs:1033`, comparing `primary\runner-jdk` against
  `primary/runner-jdk`), the same failure the previous head recorded and added by upstream
  `43bed17fcb`. `Rust checks` job `158770573533` is red only because it gates on this job.
- `PR check` run `51374097496` green; `Language smoke` run `51374079858` green.

On head `836b4d7a2f` (the wave 11 fixes: `43e9a4f4b9` code, `098c87bb98`, `21d9c806e8`, `63f0afbbed`,
`836b4d7a2f`), `CI` run `51353054027` finished with three red jobs, none of them this branch's code
(CI checks out the merge with current `main`, and two of the reds come from that merge):

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)`, `Frontend`, `Rust (ubuntu-latest)`,
  `E2E (2/4)`, `E2E (3/4)`, `E2E (4/4)`. `Text catalog` and `Plugins (SDK, fixtures)` were skipped
  by path.
- `E2E (1/4)` job `158653543151` failed 2 of 497: `e2e/checkRegExp.spec.ts:31` (also failing on
  `main`'s own run `51342324816`, job `158617534219`) and `e2e/colorPreview.spec.ts:133`,
  "Alt+Enter converts a CSS color between hex, rgb() and hsl()", which arrived through the merge from
  upstream commit `3c4dd6b92d` (not in this branch). The branch touches no file under `src/` except
  `src/bindings.ts`.
- `Rust (windows-latest)` job `158653543173` ran 10,313 tests: 10,311 passed, 306 skipped, with one
  300 s timeout (`ide-host::integration::plugin_agent_limits::agent_usage_limits_enforces_grants_and_delivers_change_events`,
  a file this branch does not touch) and one failure in `ide-sdk tests::a_workspace_member_inherits_the_maven_runner_jre`,
  a test added by upstream `43bed17fcb`, comparing `runner-jdk` against `primary/runner-jdk` with a
  mixed path separator. `Rust checks` is red only because it gates on this job.
- `PR check` run `51353062986` green; `Language smoke` run `51353054004` green.

On head `5ff79cfa66` (wave 11 code plus its docs commits, before the fixes below):

- `CI` run `51339359460` finished with one red job. Green: `Changes`, `Cargo deny`, `Frontend`,
  `Remote server (linux musl)`, `Rust (ubuntu-latest)`, `E2E (1/4)`, `E2E (2/4)`, `E2E (3/4)`,
  `E2E (4/4)`. `Text catalog` and `Plugins (SDK, fixtures)` were skipped by path.
- `Rust (windows-latest)` job `158606911898` ran 10,285 tests: 10,284 passed, 306 skipped, and one
  timed out at 300 s, `ide-host::integration::plugin_inline_completion::the_servers_and_plugins_variants_are_one_list`.
  The branch touches none of that test's file (`crates/ide-host/tests/integration/plugin_inline_completion.rs`)
  and none of the code it drives (inline completion, plugin host, `lsp_inline_completion`); its
  `ide-host` diff is the android, ports and profiler command modules, a `port_forwards` field on
  `Host`, the web server's port proxy with its auth helpers, and a symlink guard in the `vcs_flow`
  test helper. `main` job `158549604261` on `1864529092` passed the same job. `Rust checks` is
  red only because it gates on this job.
- `PR check` run `51339359452` green; `Language smoke` run `51339359442` green on all four jobs
  (`Changes`, `Build`, `Language smoke (jvm)`, `(scripting)`, `(systems)`).

That head was superseded by the fix commits below (`43e9a4f4b9` code, `098c87bb98`, `21d9c806e8`
docs, plus `63f0afbbed`), which are pushed together so CI runs once on the result.

On head `63e6c2b201` (the wave 10 code plus its docs commit, `CI` run `51331715312`), the run was
cancelled in the middle by the wave 11 push, after `Frontend` had already failed:

- green: `Changes`, `Cargo deny`, `Remote server (linux musl)` and `E2E (4/4)`; the rest were still
  in flight when the run was cancelled, so they are not claimed either way.
- `Frontend` failed one test of 29,287: `src/editor/core/cm/linkedTags.test.ts:453`, "PHP restore:
  expected false to be true" in the case that types past the initial parse frontier over an 8 KB
  PHP overlay document. The branch touches no file under `src/editor`, and `main` job `158549604225`
  on `1864529092` (the same reference head) is green. Upstream has had to widen parse-budget waits
  in this same test family before; this one is a timing test on the 20 ms `parseMixed` budget.
- The wave 11 head `d6d623e396` started its own `CI` (`51338161630`) and `Language smoke`
  (`51338161576`) runs; their results are not recorded here yet.

On head `9f1d6a9e2d` (`CI` run `51309567994`), three of the eleven jobs that run were red and none
of them touches the branch's code:

- green: `Changes`, `Cargo deny`, `Frontend`, `Remote server (linux musl)`,
  `Rust (windows-latest)`, `E2E (1/4)`, `E2E (2/4)`, `E2E (4/4)` and the `PR check` gate. The
  `Language smoke` run `51309568036` is fully green: `Build`, `Language smoke (jvm)`,
  `Language smoke (scripting)`, `Language smoke (systems)`.
- `E2E (3/4)` fails `e2e/openProject.spec.ts:59`, `expect(await ipcCalls(page,
  "close_project")).toHaveLength(1)` receiving an empty array on the original run and the retry.
  `main` job `158325683578` on `113488b68d` fails the same assertion.
- `Rust (ubuntu-latest)` failed 12 of 11,392 tests, every one of them waiting on Maven Central:
  18 `status code: 429` / `Too Many Requests` answers while resolving
  `org.apache.maven.plugins:maven-resources-plugin:3.4.0` and
  `org.junit.jupiter:junit-jupiter:5.11.0`. Eleven are in `ide-build` (`jbuild::tests::*` nine,
  `plan::tests::gradle_init_script_configures_each_project`,
  `java_build::maven_launch_runs_process_classes_and_reuses_an_unchanged_build`) and one in `ide-run`
  (`gradle_init_scripts::run_debug_and_test_scripts_configure_each_project`). The branch touches no
  file under `crates/ide-build` or `crates/ide-run`, and the same job passed on the two runs before
  (`51296174647`, `51282837618`) with the same code. `Rust checks` is red only because it gates on
  this job (`changes: success, rust: failure`).
- `Plugins` and `Text catalog` are skipped by path, as on `main`.

The three runs before it, on the same code, each had `E2E (3/4)` red on that same `openProject`
assertion and were otherwise green: `51296174647` (head `0230ac14ed`) all green but that shard;
`51282837618` (head `8f4c045688`) also had `E2E (4/4)` cancelled at its 60 minute cap at test 189,
after `e2e/search.spec.ts:136` failed once and passed on retry; `51272017896` (head `563c3ed15c`,
the head this PR was un-drafted on) also had `E2E (1/4)` red on
`e2e/changeSignatureLayout.spec.ts:79` through gopls, which `main` job `158325683684` fails the same
way, and `Frontend` red on `src/platform/startupSplash.ts:8:5` (one oxlint error, a file absent from
this branch's tree; upstream fixed it in `4ae85c984b`, #12409, and `Frontend` has been green since).
Run `51263242210` additionally failed `Rust (windows-latest)` once on the timing test
`ide-workspace unity::editor::tests::reconnects_after_a_domain_reload_and_a_restart`
(`crates/ide-workspace/src/unity/editor/tests.rs:282:5`, `left: []`, `right: [(8, "")]`) and
`e2e/compareWith.spec.ts:68` in `E2E (2/4)`, which `main` fails on its own runs too. An earlier head
with the same code, `2970096378`, had both workflows fully green. The branch touches no frontend
feature code: `src/bindings.ts` is the only file under `src/`. Every head since `4ead403c80` is
documentation only, so the build under test has not changed; what varies between runs is the two
main-borne E2E assertions and the network-dependent Maven and Gradle tests.

The failures seen on earlier heads were upstream or outside the branch. What each one was:

- `Frontend` failed one test out of 27,678 twice on different tests
  (`src/features/dotnet/aspire.cli.test.ts` with `ENOTEMPTY: directory not empty, rmdir
  /tmp/oi-nuget-*/ws` from its own sandbox teardown at `src/features/dotnet/cliTestkit.ts:101`, and
  `src/features/vcs/__tests__/diffHeadMoves.test.tsx` with a `reading 'dispatch'` TypeError from its
  own `editors()` helper). Neither file, feature nor testkit is touched by the branch, both pass
  locally, and upstream raised vitest's `testTimeout` to 15 s for loaded CI runners (`bdc34b30d`,
  #11782) after the same class of failure.
- `E2E (1/4)` hit the job's 45 minute timeout once while its shard was still passing tests (397 of
  465 done, no failure). Upstream raised the shards to 60 minutes the same day (`027cdd815`, #11781)
  for exactly that reason.
- `Rust (windows-latest)` hit its 75 minute timeout once, having passed in 71 minutes on an earlier
  head, and passed on re-run.
- `E2E (2/4)` failed `e2e/compareWith.spec.ts:68` (`clipboard comparison labels the file / the
  selection and its origin`, 30 s `locator.click` timeout, retried once each) and
  `e2e/githubIssuesLayout.spec.ts:4`, on the docs-only heads and again on the current one. `main`'s CI
  run `51205680257` fails the identical tests in the same shard, and the branch touches neither spec
  nor the clipboard comparison.
- `E2E (1/4)` failed `e2e/changeSignatureLayout.spec.ts:79` ("reorders and removes parameters of a Go
  method through gopls", `TypeError: edit.files is not iterable` as an uncaught page error, original
  and retry #1) on run `51238407807` and the head before it. That test came in with `e97d89899c`
  (#12156), which is in `main` and not in this branch (the branch's copy of the spec ends at 77
  lines), and `main`'s own CI run `51213118783` fails the same test the same way.
- `E2E (1/4)` also failed `e2e/findInFilesArrows.spec.ts:9` on `[webkit]` once, its retry passing;
  `E2E (4/4)` failed `e2e/terminal-composition.spec.ts:3` on `[chromium]` twice (original and retry
  #1). Neither spec is touched by the branch and both passed on `2970096378`. E2E is red on `main`
  for the two reasons above, so it cannot be green here until those are fixed upstream.
- `Rust (windows-latest)` failed
  `ide-host::integration mcp::search_file_matches_fs_read_dir_for_ignored_names_excluded_folders_and_gitignore`
  (1.7 s, no assertion output) plus a `(test timed out)`, 10,246 of 10,248 passing. `main`'s CI run
  `51205680257` fails that same test on Windows, and the branch does not touch `ide-host`'s MCP
  search.
- `Language smoke (jvm)` failed on an earlier head while downloading its toolchain, not while testing:
  `curl: (28) Failed to connect to download.eclipse.org port 443 after 132743 ms`, so `tar` exited 2
  before any language ran. `systems` and `scripting` passed on that head, and `jvm` passed on
  `2970096378`.
- `Rust (ubuntu-latest)` failed one test of 11,341 on the docs-only head that followed the green run:
  `ide-host::integration pom_encoding::maven_source_encoding_configures_the_modules_sources`
  (`opened as utf-8`, expected `iso-8859-15`), a timing test that waits 400 x 25 ms for the open
  file to be re-decoded after the POM encodings load. It passed in 0.3 s on the code-identical green
  run, the branch touches neither the test nor POM encoding, and upstream already had to widen that
  same wait once (`a33ab4d321`). The jobs were re-run.
- `E2E (3/4)` was cancelled at its 60 minute cap on an earlier head, having passed 381 tests. Its log
  shows one failing test, `e2e/markdownLargePreview.spec.ts:287` ("large previews preserve table
  navigation and rebuild complete content after mode changes"), twice (original and retry #1, 1.6m
  each). The `main` CI run at `231f433c` fails the same test in the same shard and is cancelled the
  same way (`E2E (3/4)`, 249 passed there), and the branch does not touch that spec or Markdown
  preview.

`Cargo deny` failed on the heads built before `origin/main` carried `b9f1e05500` ("update QuickJS
for RUSTSEC-2026-0709"): `RUSTSEC-2026-0709` is an advisory against `rquickjs-sys` 0.14.0, whose
vendored quickjs-ng snapshot predates upstream's memory-safety fixes of 2026-11-15. The branch
never touched those `Cargo.lock` entries and `main` at `231f433c` failed the same job on the same
advisory id. PR CI builds the merge commit, which now resolves `rquickjs-sys` 0.15.0 and reports
`advisories ok, bans ok, licenses ok, sources ok`.
